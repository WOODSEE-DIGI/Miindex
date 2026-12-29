mod config;
mod db;
mod youtube;

use anyhow::{Context, Result};
use axum::extract::{Query, State};
use axum::http::{HeaderValue, Method};
use axum::routing::{get, post};
use axum::{Json, Router};
use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};
use tracing::info;

#[derive(Parser)]
#[command(name = "newsindex", about = "Channel-scoped transcript search & clip exporter")]
struct Cli {
    /// Path to config.json (defaults to platform config dir).
    #[arg(long, short = 'c')]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Discover new uploads for configured channels and index their transcripts.
    Sync {
        /// Re-index every known video, not just new ones.
        #[arg(long)]
        full: bool,
        /// Limit videos per channel for this run.
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Search transcripts, titles, descriptions and tags.
    Search {
        query: String,
        #[arg(long)]
        channel: Option<String>,
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        to: Option<String>,
        #[arg(long, default_value_t = 30)]
        limit: usize,
    },
    /// Download a clip + timestamped transcript + citation JSON.
    Grab {
        video_id: String,
        start: f64,
        end: f64,
    },
    /// Print index statistics.
    Stats,
    /// Start the localhost HTTP bridge for the browser extension.
    Serve,
}

#[derive(Clone)]
struct AppState {
    cfg: Arc<config::Config>,
    db_path: PathBuf,
}

#[derive(Deserialize)]
struct ApiSearch {
    q: String,
    channel: Option<String>,
    from: Option<String>,
    to: Option<String>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct ApiGrab {
    video_id: String,
    start: f64,
    end: f64,
}

#[derive(Serialize)]
struct ApiError {
    error: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "newsindex=info".into()),
        )
        .init();

    let cli = Cli::parse();
    let cfg_path = match cli.config {
        Some(p) => p,
        None => config::Config::default_path()?,
    };
    let cfg = config::Config::load(&cfg_path)
        .with_context(|| format!("loading config from {}. See README.md for the format.", cfg_path.display()))?;

    match cli.command {
        Command::Sync { full, limit } => sync_all(&cfg, full, limit)?,
        Command::Search {
            query,
            channel,
            from,
            to,
            limit,
        } => {
            let conn = db::open(&cfg.db_path)?;
            let hits = db::search(
                &conn,
                &db::SearchFilter {
                    query,
                    channel,
                    from_date: from,
                    to_date: to,
                    limit,
                },
            )?;
            println!("{}", serde_json::to_string_pretty(&hits)?);
        }
        Command::Grab {
            video_id,
            start,
            end,
        } => {
            let conn = db::open(&cfg.db_path)?;
            let video = db::get_video(&conn, &video_id)?
                .context("video not in index; run `newsindex sync` first")?;
            let segments = db::segments_for_video(&conn, &video_id)?;
            let stem = youtube::grab_clip(&cfg, &video, &segments, start, end)?;
            println!("{}", stem.display());
        }
        Command::Stats => {
            let conn = db::open(&cfg.db_path)?;
            println!("{}", serde_json::to_string_pretty(&db::stats(&conn)?)?);
        }
        Command::Serve => serve(cfg).await?,
    }
    Ok(())
}

fn sync_all(cfg: &config::Config, full: bool, limit: Option<usize>) -> Result<()> {
    let mut conn = db::open(&cfg.db_path)?;
    let temp = cfg.db_path.with_extension("subs");
    let per_channel = limit.unwrap_or(cfg.max_per_channel);

    for ch in &cfg.channels {
        info!("discovering {} ({})", ch.label, ch.id);
        let entries = match youtube::discover(cfg, &ch.id, &ch.label, per_channel) {
            Ok(e) => e,
            Err(e) => {
                tracing::warn!("skipping {}: {:#}", ch.label, e);
                continue;
            }
        };
        let mut added = 0usize;
        for entry in entries {
            if !full && db::has_video(&conn, &entry.id)? {
                continue;
            }
            let upload_date = entry
                .upload_date
                .or_else(|| entry.timestamp.and_then(|t| {
                    chrono::DateTime::from_timestamp(t, 0)
                        .map(|d| d.format("%Y%m%d").to_string())
                }));
            let (info, segments, source) =
                match youtube::fetch_details_and_captions(cfg, &entry.id, &temp) {
                    Ok(v) => v,
                    Err(e) => {
                        tracing::warn!("metadata failed for {}: {:#}", entry.id, e);
                        continue;
                    }
                };
            let final_date = info.upload_date.or(upload_date).or_else(|| {
                info.timestamp.and_then(|t| {
                    chrono::DateTime::from_timestamp(t, 0)
                        .map(|d| d.format("%Y%m%d").to_string())
                })
            });
            let video = youtube::build_video(
                cfg,
                &info.id,
                info.title.as_deref().or(entry.title.as_deref()),
                info.channel_id
                    .as_deref()
                    .or(entry.channel_id.as_deref())
                    .or(Some(&ch.id)),
                &ch.label,
                final_date.as_deref(),
                info.duration.or(entry.duration),
                info.description.as_deref().or(entry.description.as_deref()),
                info.tags.as_deref().or(entry.tags.as_deref()),
                Some(source),
            );
            db::upsert_video(&mut conn, &video, &segments)?;
            added += 1;
        }
        info!("{}: indexed {} new/updated videos", ch.label, added);
    }
    let _ = std::fs::remove_dir_all(&temp);
    println!("{}", serde_json::to_string_pretty(&db::stats(&conn)?)?);
    Ok(())
}

async fn serve(cfg: config::Config) -> Result<()> {
    let db_path = cfg.db_path.clone();
    let port = cfg.port;
    info!("bridge listening on 127.0.0.1:{} (extension origin allowlist active)", port);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let state = AppState {
        cfg: Arc::new(cfg),
        db_path,
    };

    // Only the local extension origin may call this server. No wildcard origins.
    let cors = CorsLayer::new()
        .allow_origin([
            "chrome-extension://*".parse::<HeaderValue>()?,
            "moz-extension://*".parse::<HeaderValue>()?,
            "safari-extension://*".parse::<HeaderValue>()?,
        ])
        .allow_methods([Method::GET, Method::POST])
        .allow_headers(Any);

    let app = Router::new()
        .route("/health", get(|| async { Json(serde_json::json!({"ok": true})) }))
        .route("/stats", get(api_stats))
        .route("/channels", get(api_channels))
        .route("/search", get(api_search))
        .route("/transcript", get(api_transcript))
        .route("/grab", post(api_grab))
        .layer(cors)
        .with_state(state);

    axum::serve(listener, app).await?;
    Ok(())
}

async fn api_stats(State(state): State<AppState>) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, Json<ApiError>)> {
    let conn = db::open(&state.db_path).map_err(internal)?;
    Ok(Json(db::stats(&conn).map_err(internal)?))
}

async fn api_channels(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::to_value(&state.cfg.channels).unwrap_or_default())
}

async fn api_search(
    State(state): State<AppState>,
    Query(params): Query<ApiSearch>,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, Json<ApiError>)> {
    let conn = db::open(&state.db_path).map_err(internal)?;
    let hits = db::search(
        &conn,
        &db::SearchFilter {
            query: params.q,
            channel: params.channel,
            from_date: params.from,
            to_date: params.to,
            limit: params.limit.unwrap_or(50),
        },
    )
    .map_err(internal)?;
    Ok(Json(serde_json::json!({"hits": hits})))
}

#[derive(Deserialize)]
struct ApiTranscript {
    video_id: String,
}

async fn api_transcript(
    State(state): State<AppState>,
    Query(params): Query<ApiTranscript>,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, Json<ApiError>)> {
    let conn = db::open(&state.db_path).map_err(internal)?;
    let video = db::get_video(&conn, &params.video_id).map_err(internal)?;
    let segments = db::segments_for_video(&conn, &params.video_id).map_err(internal)?;
    Ok(Json(serde_json::json!({"video": video, "segments": segments})))
}

async fn api_grab(
    State(state): State<AppState>,
    Json(body): Json<ApiGrab>,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, Json<ApiError>)> {
    let conn = db::open(&state.db_path).map_err(internal)?;
    let video = db::get_video(&conn, &body.video_id)
        .map_err(internal)?
        .ok_or_else(|| {
            (
                axum::http::StatusCode::NOT_FOUND,
                Json(ApiError { error: "video not in index".into() }),
            )
        })?;
    let segments = db::segments_for_video(&conn, &body.video_id).map_err(internal)?;
    let stem = youtube::grab_clip(&state.cfg, &video, &segments, body.start, body.end)
        .map_err(internal)?;
    Ok(Json(serde_json::json!({
        "path": stem.to_string_lossy(),
        "mp4": format!("{}.mp4", stem.display()),
        "transcript": format!("{}.transcript.txt", stem.display()),
        "citation": format!("{}.citation.json", stem.display()),
    })))
}

fn internal(e: anyhow::Error) -> (axum::http::StatusCode, Json<ApiError>) {
    tracing::error!("{:#}", e);
    (
        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        Json(ApiError { error: format!("{:#}", e) }),
    )
}
