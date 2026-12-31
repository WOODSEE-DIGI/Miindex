mod bookmark_crawl;
mod bookmarks;
mod capture;
mod config;
mod db;
mod documents;
mod local_files;
mod mcp;
mod youtube;

use anyhow::{Context, Result};
use axum::extract::{Query, State};
use axum::http::Method;
use axum::routing::{get, post};
use axum::{Json, Router};
use clap::{Parser, Subcommand};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};
use tracing::info;

#[derive(Parser)]
#[command(name = "miindex", about = "Channel-scoped transcript search & clip exporter")]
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
    /// Transcribe and index local archival audio/video files with whisper.cpp.
    SyncLocal {
        /// Re-transcribe files already in the index.
        #[arg(long)]
        full: bool,
    },
    /// Index local notes/documents (.md, .txt, .html, .pdf) into FTS5.
    IndexDocs {
        /// Re-index documents already in the index.
        #[arg(long)]
        full: bool,
    },
    /// Fetch page text for indexed bookmarks so their contents are searchable.
    CrawlBookmarks {
        /// Re-fetch bookmarks already crawled.
        #[arg(long)]
        full: bool,
        /// Limit number of bookmarks to fetch in this run.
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
    /// Inspect or toggle creator-channel filter entries discovered from playlists.
    Sources {
        #[command(subcommand)]
        action: SourceAction,
    },
    /// Start the localhost HTTP bridge for the browser extension.
    Serve,
    /// Start a local MCP server over stdio for your AI assistant.
    Mcp,
    /// Open the Miindex web UI in your default browser.
    Open,
    /// Install or remove the auto-start user service for the local bridge.
    Service {
        #[command(subcommand)]
        action: ServiceAction,
    },
}

#[derive(Subcommand)]
enum ServiceAction {
    /// Auto-start the bridge on login (launchd on macOS, systemd user on Linux).
    Install,
    /// Remove the auto-start service.
    Uninstall,
    /// Show service status and the web UI URL.
    Status,
}

#[derive(Subcommand)]
enum SourceAction {
    /// List discovered creator channels and whether they are enabled.
    List,
    /// Enable syncing a discovered creator channel.
    Enable { channel_id: String },
    /// Stop syncing a discovered creator channel (existing indexed videos remain searchable).
    Disable { channel_id: String },
}

#[derive(rust_embed::RustEmbed)]
#[folder = "extension/"]
struct WebAssets;

#[derive(Clone)]
struct AppState {
    cfg: Arc<std::sync::RwLock<config::Config>>,
    config_path: PathBuf,
    db_path: PathBuf,
    sync: Arc<tokio::sync::Mutex<SyncStatus>>,
}

#[derive(Clone, Default, Serialize)]
struct SyncStatus {
    running: bool,
    started_at: Option<String>,
    finished_at: Option<String>,
    last_result: Option<String>,
    last_error: Option<String>,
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
                .unwrap_or_else(|_| "miindex=info".into()),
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
        Command::Sync { full, limit } => {
            sync_all(&cfg, full, limit)?;
            if cfg.local_files.is_enabled() {
                sync_local(&cfg, full)?;
            }
            if !cfg.doc_dirs.is_empty() {
                index_docs(&cfg, full)?;
            }
        }
        Command::SyncLocal { full } => sync_local(&cfg, full)?,
        Command::IndexDocs { full } => index_docs(&cfg, full)?,
        Command::CrawlBookmarks { full, limit } => {
            let res = bookmark_crawl::crawl_bookmarks(&cfg.db_path, full, limit).await?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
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
                .context("video not in index; run `miindex sync` first")?;
            let segments = db::segments_for_video(&conn, &video_id)?;
            let stem = if video.url.starts_with("file://") || video.channel_id == "local" {
                local_files::grab_clip(&cfg, &video, &segments, start, end)?
            } else {
                youtube::grab_clip(&cfg, &video, &segments, start, end)?
            };
            println!("{}", stem.display());
        }
        Command::Stats => {
            let conn = db::open(&cfg.db_path)?;
            println!("{}", serde_json::to_string_pretty(&db::stats(&conn)?)?);
        }
        Command::Sources { action } => {
            let conn = db::open(&cfg.db_path)?;
            match action {
                SourceAction::List => {
                    println!("{}", serde_json::to_string_pretty(&db::list_channel_sources(&conn, false)?)?);
                }
                SourceAction::Enable { channel_id } => {
                    if !db::set_channel_source_enabled(&conn, &channel_id, true)? {
                        anyhow::bail!("unknown channel source: {}", channel_id);
                    }
                    println!("enabled {}", channel_id);
                }
                SourceAction::Disable { channel_id } => {
                    if !db::set_channel_source_enabled(&conn, &channel_id, false)? {
                        anyhow::bail!("unknown channel source: {}", channel_id);
                    }
                    println!("disabled {}", channel_id);
                }
            }
        }
        Command::Serve => serve(cfg, cfg_path).await?,
        Command::Mcp => mcp::serve_stdio(cfg_path)?,
        Command::Open => open_web_ui(cfg.port)?,
        Command::Service { action } => service_command(&cfg_path, cfg.port, action)?,
    }
    Ok(())
}

fn extract_channel_id_from_url(url: &str) -> Option<&str> {
    let pos = url.rfind("/channel/")?;
    let rest = &url[pos + "/channel/".len()..];
    let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '-').unwrap_or(rest.len());
    let id = &rest[..end];
    (id.starts_with("UC") && id.len() >= 20).then_some(id)
}

/// Index one flat playlist entry using full metadata + reconstructed captions.
/// Returns the real creator channel discovered from YouTube metadata, if any.
fn index_entry(
    conn: &mut rusqlite::Connection,
    cfg: &config::Config,
    temp: &std::path::Path,
    entry: &youtube::FlatEntry,
    fallback_channel_id: Option<&str>,
    fallback_label: &str,
    full: bool,
) -> Result<Option<(String, String)>> {
    if !full && db::has_video(conn, &entry.id)? {
        // Even when the video is already indexed, make sure its creator channel is known.
        let cid = youtube::entry_channel_id(entry);
        let label = youtube::entry_channel_label(entry);
        return Ok(match (cid, label) {
            (Some(c), Some(l)) => Some((c, l)),
            _ => None,
        });
    }
    let upload_date = entry
        .upload_date
        .clone()
        .or_else(|| entry.timestamp.and_then(|t| {
            chrono::DateTime::from_timestamp(t, 0)
                .map(|d| d.format("%Y%m%d").to_string())
        }));
    let (info, segments, source) =
        match youtube::fetch_details_and_captions(cfg, &entry.id, temp) {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!("metadata failed for {}: {:#}", entry.id, e);
                return Ok(None);
            }
        };
    let final_date = info.upload_date.or(upload_date).or_else(|| {
        info.timestamp.and_then(|t| {
            chrono::DateTime::from_timestamp(t, 0)
                .map(|d| d.format("%Y%m%d").to_string())
        })
    });
    let channel_id = info.channel_id.as_deref()
        .or(entry.channel_id.as_deref())
        .or_else(|| info.channel_url.as_deref().and_then(extract_channel_id_from_url))
        .or_else(|| entry.channel_url.as_deref().and_then(extract_channel_id_from_url))
        .or(fallback_channel_id)
        .unwrap_or("");
    // Use the canonical label from channel_sources (config label wins), otherwise
    // fall back to the creator's real YouTube name.
    let canonical = conn.query_row(
        "SELECT channel_label FROM channel_sources WHERE channel_id = ?1",
        params![channel_id],
        |r| r.get::<_, String>(0),
    ).ok();
    let channel_label = canonical.as_deref()
        .or(info.channel.as_deref())
        .or(info.uploader.as_deref())
        .or(entry.channel.as_deref())
        .or(entry.uploader.as_deref())
        .unwrap_or(fallback_label);
    let video = youtube::build_video(
        cfg,
        &info.id,
        info.title.as_deref().or(entry.title.as_deref()),
        Some(channel_id),
        channel_label,
        final_date.as_deref(),
        info.duration.or(entry.duration),
        info.description.as_deref().or(entry.description.as_deref()),
        info.tags.as_deref().or(entry.tags.as_deref()),
        Some(source),
    );
    db::upsert_video(conn, &video, &segments)?;
    Ok(if !channel_id.is_empty() {
        Some((channel_id.to_string(), channel_label.to_string()))
    } else {
        None
    })
}

fn sync_all(cfg: &config::Config, full: bool, limit: Option<usize>) -> Result<()> {
    let mut conn = db::open(&cfg.db_path)?;
    let temp = cfg.db_path.with_extension("subs");
    let per_channel = limit.unwrap_or(cfg.max_per_channel);

    // Register config channels first so their labels take precedence when
    // YouTube reports a slightly different channel name (e.g. parentheses).
    for ch in &cfg.channels {
        db::upsert_channel_source(&conn, &ch.id, &ch.label, "config")?;
    }

    // 1. Index videos from configured playlists and register their creator channels.
    for pl in &cfg.playlists {
        // Instagram collections and local folders are captured passively by the
        // extension / local_files adapter, not via yt-dlp playlist discovery.
        if pl.url.contains("instagram.com/") {
            continue;
        }
        let pl_label = if pl.label.is_empty() {
            youtube::playlist_url(&pl.url)
        } else {
            pl.label.clone()
        };
        info!("discovering playlist {}", pl_label);
        let entries = match youtube::discover_playlist(cfg, &pl.url, &pl_label, pl.max_videos) {
            Ok(e) => e,
            Err(e) => {
                tracing::warn!("skipping playlist {}: {:#}", pl_label, e);
                continue;
            }
        };
        let mut added = 0usize;
        let mut creators: Vec<(String, String)> = Vec::new();
        for entry in &entries {
            db::add_video_collection(&conn, &entry.id, &pl_label)?;
            match index_entry(&mut conn, cfg, &temp, entry, None, &pl_label, full) {
                Ok(Some(creator)) => {
                    if pl.discover_creators {
                        creators.push(creator);
                    }
                }
                Ok(None) => {}
                Err(e) => tracing::warn!("indexing playlist video {}: {:#}", entry.id, e),
            }
            if db::has_video(&conn, &entry.id)? {
                added += 1;
            }
        }
        let mut seen = std::collections::HashSet::new();
        let mut added_channels = 0usize;
        for (cid, label) in creators {
            if !seen.insert(cid.clone()) {
                continue;
            }
            if let Some(cap) = pl.max_channels {
                if added_channels >= cap {
                    break;
                }
            }
            db::upsert_channel_source(&conn, &cid, &label, "playlist")?;
            db::add_channel_source_membership(&conn, &cid, &pl_label)?;
            added_channels += 1;
        }
        info!(
            "{}: {} videos in index, {} creator channels registered",
            pl_label, added, added_channels
        );
    }

    // 2. Sync full-channel sources from config only. Creator channels discovered from
    // playlists are provenance/filter sources — their videos enter the index strictly via
    // playlist membership, keeping the index focused on curated content rather than every
    // upload from large channels.
    let sources: Vec<(String, String)> = cfg.channels.iter()
        .map(|c| (c.id.clone(), c.label.clone()))
        .collect();

    for (id, label) in sources {
        info!("discovering {} ({})", label, id);
        let entries = match youtube::discover(cfg, &id, &label, per_channel) {
            Ok(e) => e,
            Err(e) => {
                tracing::warn!("skipping {}: {:#}", label, e);
                continue;
            }
        };
        let mut added = 0usize;
        for entry in &entries {
            if !full && db::has_video(&conn, &entry.id)? {
                continue;
            }
            match index_entry(&mut conn, cfg, &temp, entry, Some(&id), &label, full) {
                Ok(_) => added += 1,
                Err(e) => tracing::warn!("indexing {}: {:#}", entry.id, e),
            }
        }
        info!("{}: indexed {} new/updated videos", label, added);
    }
    let _ = std::fs::remove_dir_all(&temp);
    println!("{}", serde_json::to_string_pretty(&db::stats(&conn)?)?);
    Ok(())
}

fn sync_local(cfg: &config::Config, full: bool) -> Result<()> {
    let mut conn = db::open(&cfg.db_path)?;
    let temp = cfg.db_path.with_extension("local-tmp");
    let files = local_files::scan_dirs(&cfg.local_files)?;
    let mut added = 0usize;
    for path in &files {
        let id = local_files::local_video_id(&path.canonicalize().unwrap_or_else(|_| path.to_path_buf()));
        if !full && db::has_video(&conn, &id)? {
            continue;
        }
        match local_files::index_file(&cfg.local_files, &cfg.ffmpeg, path, &temp) {
            Ok((video, segments)) => {
                db::upsert_video(&mut conn, &video, &segments)?;
                added += 1;
                info!("local: indexed {} ({} segments)", video.title, segments.len());
            }
            Err(e) => tracing::warn!("local: failed {}: {:#}", path.display(), e),
        }
    }
    let _ = std::fs::remove_dir_all(&temp);
    info!("local_files: indexed {}/{} files", added, files.len());
    Ok(())
}

fn index_docs(cfg: &config::Config, full: bool) -> Result<()> {
    let mut conn = db::open(&cfg.db_path)?;
    let files = documents::scan_dirs(&cfg.doc_dirs)?;
    let mut added = 0usize;
    for path in &files {
        let id = documents::doc_id(&path.canonicalize().unwrap_or_else(|_| path.to_path_buf()));
        if !full && db::has_video(&conn, &id)? {
            continue;
        }
        let root: &Path = cfg.doc_dirs.iter()
            .find(|d| path.starts_with(d))
            .map(|d| d.as_path())
            .unwrap_or_else(|| path.as_path());
        if let Some((video, segments)) = documents::index_file(path, root) {
            if !full && db::has_video(&conn, &video.video_id)? {
                continue;
            }
            db::upsert_video(&mut conn, &video, &segments)?;
            added += 1;
        }
    }
    info!("documents: indexed {}/{} files", added, files.len());
    Ok(())
}

async fn serve(cfg: config::Config, config_path: PathBuf) -> Result<()> {
    let db_path = cfg.db_path.clone();
    let port = cfg.port;
    info!("bridge listening on 127.0.0.1:{} (extension origin allowlist active)", port);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;

    // Advertise miindex.local via mDNS/Bonjour so any browser on this machine
    // can open http://miindex.local:<port> without editing /etc/hosts.
    let _mdns = match mdns_sd::ServiceDaemon::new() {
        Ok(daemon) => {
            let info = mdns_sd::ServiceInfo::new(
                "_http._tcp.local.", "Miindex", "miindex.local.", "127.0.0.1", port,
                Option::<std::collections::HashMap<String, String>>::None,
            );
            match info.and_then(|i| daemon.register(i)) {
                Ok(()) => { info!("advertising http://miindex.local:{} via mDNS", port); Some(daemon) }
                Err(e) => { tracing::warn!("mDNS registration failed (use localhost:{}): {}", port, e); None }
            }
        }
        Err(e) => { tracing::warn!("mDNS unavailable (use localhost:{}): {}", port, e); None }
    };
    let state = AppState {
        cfg: Arc::new(std::sync::RwLock::new(cfg)),
        config_path,
        db_path,
        sync: Arc::new(tokio::sync::Mutex::new(SyncStatus::default())),
    };

    // Extension pages have host_permissions, but content scripts run under the
    // page's origin (e.g. instagram.com) and need CORS for /capture endpoints.
    let cors = CorsLayer::new()
        .allow_origin(tower_http::cors::AllowOrigin::predicate(|origin, req| {
            let path = req.uri.path();
            let s = origin.to_str().unwrap_or("");
            let is_extension = s.starts_with("chrome-extension://")
                || s.starts_with("moz-extension://")
                || s.starts_with("safari-extension://")
                || s.starts_with("http://miindex.local:")
                || s.starts_with("http://localhost:")
                || s.starts_with("http://127.0.0.1:");
            let is_capture_page = path.starts_with("/capture")
                && (s == "https://www.instagram.com" || s == "https://instagram.com"
                    || s == "http://www.instagram.com" || s == "http://instagram.com");
            is_extension || is_capture_page
        }))
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::PATCH, Method::OPTIONS])
        .allow_headers(Any);

    let app = Router::new()
        .route("/", get(|| async { axum::response::Redirect::temporary("/app/results.html") }))
        .route("/app/{*path}", get(api_web_asset))
        .route("/health", get(|| async { Json(serde_json::json!({"ok": true})) }))
        .route("/stats", get(api_stats))
        .route("/channels", get(api_channels))
        .route("/filters", get(api_filters))
        .route("/search", get(api_search))
        .route("/transcript", get(api_transcript))
        .route("/grab", post(api_grab))
        .route("/config", get(api_get_config).put(api_put_config))
        .route("/resolve", get(api_resolve))
        .route("/sync", post(api_trigger_sync))
        .route("/sync/local", post(api_trigger_sync_local))
        .route("/sync/docs", post(api_trigger_sync_docs))
        .route("/sync/status", get(api_sync_status))
        .route("/sources", get(api_list_sources).patch(api_set_source))
        .route("/platforms", get(api_platforms))
        .route("/bookmarks", post(api_bookmarks))
        .route("/bookmarks/crawl", post(api_bookmarks_crawl))
        .route("/bookmarks/crawl/status", get(api_bookmarks_crawl_status))
        .route("/web-graph", get(api_web_graph))
        .route("/favourites", get(api_favourites_get).post(api_favourites_post).delete(api_favourites_delete))
        .route("/feed", get(api_feed))
        .route("/capture", post(api_capture))
        .route("/capture/ping", post(api_capture_ping))
        .route("/capture/thumbs", post(api_capture_thumbs))
        .route("/clip", post(api_clip_page))
        .route("/capture/diag", get(api_capture_diag))
        .route("/dead", get(api_dead_list).post(api_dead_mark).delete(api_dead_restore))
        .layer(cors)
        .with_state(state);

    axum::serve(listener, app).await?;
    Ok(())
}

async fn api_web_asset(axum::extract::Path(path): axum::extract::Path<String>) -> axum::response::Response {
    use axum::http::header;
    use axum::response::IntoResponse;
    let clean = path.trim_start_matches('/');
    let key = if clean.is_empty() { "results.html".to_string() } else { clean.to_string() };
    match WebAssets::get(&key) {
        Some(asset) => {
            let mime = mime_guess::from_path(&key).first_or_octet_stream();
            (
                [(header::CONTENT_TYPE, mime.as_ref())],
                asset.data.into_owned(),
            ).into_response()
        }
        None => axum::http::StatusCode::NOT_FOUND.into_response(),
    }
}

async fn api_stats(State(state): State<AppState>) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, Json<ApiError>)> {
    let conn = db::open(&state.db_path).map_err(internal)?;
    Ok(Json(db::stats(&conn).map_err(internal)?))
}

async fn api_channels(State(state): State<AppState>) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, Json<ApiError>)> {
    let conn = db::open(&state.db_path).map_err(internal)?;
    let cfg = state.cfg.read().map_err(|_| internal(anyhow::anyhow!("config lock poisoned")))?;
    let mut channels = cfg.channels.clone();
    let has_local = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM videos WHERE channel_id = 'local')",
        [], |r| r.get::<_, i64>(0),
    ).unwrap_or(0) > 0;
    if has_local && !channels.iter().any(|c| c.id == "local") {
        channels.push(config::Channel {
            id: "local".into(),
            label: "Local archive".into(),
            tag: "local".into(),
        });
    }
    let discovered = db::list_channel_sources(&conn, true).map_err(internal)?;
    let mut seen: std::collections::HashSet<String> = channels.iter().map(|c| c.id.clone()).collect();
    for src in discovered {
        if seen.insert(src.channel_id.clone()) {
            channels.push(config::Channel {
                id: src.channel_id,
                label: src.channel_label,
                tag: "playlist".into(),
            });
        }
    }
    Ok(Json(serde_json::to_value(channels).unwrap_or_default()))
}

#[derive(Serialize)]
struct FilterOption {
    id: String,
    label: String,
    count: i64,
}

/// Structured filter groups for the search UI: platforms, collections, publishers.
async fn api_filters(State(state): State<AppState>) -> ApiResult<serde_json::Value> {
    let conn = db::open(&state.db_path).map_err(internal)?;
    let count = |sql: &str| -> i64 {
        conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0)
    };
    let platforms = vec![
        FilterOption {
            id: "platform:youtube".into(), label: "YouTube".into(),
            count: count("SELECT COUNT(*) FROM videos WHERE channel_id NOT IN ('bookmarks','local') AND channel_id NOT LIKE 'capture_%'"),
        },
        FilterOption {
            id: "platform:bookmarks".into(), label: "Web bookmarks".into(),
            count: count("SELECT COUNT(*) FROM videos WHERE channel_id = 'bookmarks'"),
        },
        FilterOption {
            id: "platform:instagram".into(), label: "Instagram".into(),
            count: count("SELECT COUNT(*) FROM videos WHERE channel_id LIKE 'capture_%'"),
        },
        FilterOption {
            id: "platform:local".into(), label: "Local archive".into(),
            count: count("SELECT COUNT(*) FROM videos WHERE channel_id = 'local'"),
        },
        FilterOption {
            id: "platform:documents".into(), label: "Notes & documents".into(),
            count: count("SELECT COUNT(*) FROM videos WHERE channel_id = 'documents'"),
        },
        FilterOption {
            id: "platform:web_clips".into(), label: "Web clips".into(),
            count: count("SELECT COUNT(*) FROM videos WHERE channel_id = 'web_clips'"),
        },
    ];
    let mut coll_stmt = conn.prepare(
        "SELECT channel_label, COUNT(*) FROM videos
         WHERE channel_id IN ('bookmarks','local','documents') OR channel_id LIKE 'capture_%'
         GROUP BY channel_label ORDER BY COUNT(*) DESC LIMIT 100",
    ).map_err(internal)?;
    let collections: Vec<FilterOption> = coll_stmt.query_map([], |r| {
        let label: String = r.get(0)?;
        let n: i64 = r.get(1)?;
        Ok(FilterOption { id: format!("collection:{}", label), label, count: n })
    }).map_err(internal)?.collect::<rusqlite::Result<Vec<_>>>().map_err(internal)?;
    drop(coll_stmt);

    let mut pub_stmt = conn.prepare(
        "SELECT channel_label, COUNT(*) FROM videos
         WHERE channel_id NOT IN ('bookmarks','local') AND channel_id NOT LIKE 'capture_%'
         GROUP BY channel_label ORDER BY channel_label LIMIT 1000",
    ).map_err(internal)?;
    let publishers: Vec<FilterOption> = pub_stmt.query_map([], |r| {
        let label: String = r.get(0)?;
        let n: i64 = r.get(1)?;
        Ok(FilterOption { id: format!("publisher:{}", label), label, count: n })
    }).map_err(internal)?.collect::<rusqlite::Result<Vec<_>>>().map_err(internal)?;
    drop(pub_stmt);

    Ok(Json(serde_json::json!({
        "platforms": platforms,
        "collections": collections,
        "publishers": publishers,
    })))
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
    let cfg = state.cfg.read().map_err(|_| internal(anyhow::anyhow!("config lock poisoned")))?;
    let stem = if video.url.starts_with("file://") || video.channel_id == "local" {
        local_files::grab_clip(&cfg, &video, &segments, body.start, body.end)
    } else {
        youtube::grab_clip(&cfg, &video, &segments, body.start, body.end)
    }.map_err(internal)?;
    Ok(Json(serde_json::json!({
        "path": stem.to_string_lossy(),
        "mp4": format!("{}.mp4", stem.display()),
        "transcript": format!("{}.transcript.txt", stem.display()),
        "citation": format!("{}.citation.json", stem.display()),
    })))
}

fn internal(e: impl Into<anyhow::Error>) -> (axum::http::StatusCode, Json<ApiError>) {
    let e = e.into();
    tracing::error!("{:#}", e);
    (
        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        Json(ApiError { error: format!("{:#}", e) }),
    )
}

type ApiResult<T> = Result<Json<T>, (axum::http::StatusCode, Json<ApiError>)>;

fn bad_request(msg: impl Into<String>) -> (axum::http::StatusCode, Json<ApiError>) {
    (axum::http::StatusCode::BAD_REQUEST, Json(ApiError { error: msg.into() }))
}

async fn api_get_config(State(state): State<AppState>) -> ApiResult<serde_json::Value> {
    let cfg = state.cfg.read().map_err(|_| internal(anyhow::anyhow!("config lock poisoned")))?;
    let abs_config = state.config_path.canonicalize()
        .unwrap_or_else(|_| state.config_path.clone());
    let abs_bin = std::env::current_exe()
        .unwrap_or_else(|_| PathBuf::from("miindex"));
    Ok(Json(serde_json::json!({
        "config": &*cfg,
        "config_path": abs_config.to_string_lossy(),
        "binary_path": abs_bin.to_string_lossy(),
    })))
}

async fn api_put_config(
    State(state): State<AppState>,
    Json(new_cfg): Json<config::Config>,
) -> ApiResult<serde_json::Value> {
    if new_cfg.port == 0 {
        return Err(bad_request("port must be > 0"));
    }
    // Resolve relative paths against the config file's directory, matching Config::load.
    let mut cfg = new_cfg;
    let base = state.config_path.parent().unwrap_or_else(|| Path::new("."));
    if cfg.db_path.is_relative() {
        cfg.db_path = base.join(&cfg.db_path);
    }
    if cfg.clip_dir.is_relative() {
        cfg.clip_dir = base.join(&cfg.clip_dir);
    }
    for dir in &mut cfg.local_files.dirs {
        if dir.is_relative() {
            *dir = base.join(&*dir);
        }
    }
    if let Some(model) = &mut cfg.local_files.model {
        if model.is_relative() {
            *model = base.join(&*model);
        }
    }
    cfg.save(&state.config_path).map_err(internal)?;
    *state.cfg.write().map_err(|_| internal(anyhow::anyhow!("config lock poisoned")))? = cfg.clone();
    Ok(Json(serde_json::json!({"ok": true, "config": cfg})))
}

/// Recognize `https://www.instagram.com/<user>/saved/<year>/<id>/` and return
/// (collection_id, year, canonical_url). No regex crate needed.
fn regex_free_instagram_collection(input: &str) -> Option<(String, String, String)> {
    let rest = input.trim().trim_start_matches("https://").trim_start_matches("http://");
    let rest = rest.strip_prefix("www.instagram.com/")?;
    let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() >= 4 && parts[1] == "saved" && parts[2].len() == 4 && parts[2].chars().all(|c| c.is_ascii_digit()) {
        let id = parts[3].to_string();
        let year = parts[2].to_string();
        let url = format!("https://www.instagram.com/{}/saved/{}/{}/", parts[0], year, id);
        Some((id, year, url))
    } else {
        None
    }
}

#[derive(Deserialize)]
struct ResolveQuery {
    url: String,
}

/// Resolve a pasted YouTube URL, @handle, UC... channel ID or PL... playlist ID
/// into the canonical ID and display name, using yt-dlp (no API key).
async fn api_resolve(
    State(state): State<AppState>,
    Query(params): Query<ResolveQuery>,
) -> ApiResult<serde_json::Value> {
    let input = params.url.trim();
    if input.is_empty() {
        return Err(bad_request("url is required"));
    }
    let cfg = state.cfg.read().map_err(|_| internal(anyhow::anyhow!("config lock poisoned")))?.clone();

    // Instagram saved collection URL, e.g. /<user>/saved/<year>/<collection_id>/
    if let Some(m) = regex_free_instagram_collection(input) {
        return Ok(Json(serde_json::json!({
            "kind": "collection",
            "id": m.0,
            "label": format!("Instagram Saved {}", m.1),
            "url": m.2,
            "platform": "instagram",
        })));
    }

    // Bare IDs / handles can be resolved without a network call.
    if input.starts_with("PL") && !input.contains('/') {
        return Ok(Json(serde_json::json!({
            "kind": "playlist", "id": input, "label": input, "url": youtube::playlist_url(input)
        })));
    }
    if input.starts_with("UC") && input.len() >= 20 && !input.contains('/') {
        return Ok(Json(serde_json::json!({
            "kind": "channel", "id": input, "label": input,
            "url": format!("https://www.youtube.com/channel/{}/videos", input)
        })));
    }

    // Normalize @handle input.
    let url = if input.starts_with('@') && !input.contains('/') {
        format!("https://www.youtube.com/{}/videos", input)
    } else if !input.starts_with("http") {
        format!("https://www.youtube.com/{}", input.trim_start_matches('/'))
    } else {
        input.to_string()
    };

    let info = tokio::task::spawn_blocking(move || youtube::resolve_url(&cfg, &url))
        .await
        .map_err(|e| internal(anyhow::Error::from(e)))?
        .map_err(|e| bad_request(format!("{:#}", e)))?;
    Ok(Json(serde_json::json!(info)))
}

async fn api_trigger_sync(State(state): State<AppState>) -> ApiResult<serde_json::Value> {
    {
        let mut status = state.sync.lock().await;
        if status.running {
            return Ok(Json(serde_json::json!({"started": false, "reason": "already running"})));
        }
        *status = SyncStatus {
            running: true,
            started_at: Some(chrono::Utc::now().to_rfc3339()),
            finished_at: None,
            last_result: None,
            last_error: None,
        };
    }
    let bg = state.clone();
    tokio::spawn(async move {
        let cfg = bg.cfg.read().map(|c| c.clone()).unwrap_or_else(|_| {
            tracing::error!("config lock poisoned during sync");
            return config::Config {
                platforms: vec![], channels: vec![], playlists: vec![],
                clip_dir: PathBuf::new(), db_path: PathBuf::new(), port: 18765,
                max_per_channel: 0, cookies_from_browser: None, ytdlp_sleep: None,
                local_files: config::LocalFilesConfig::default(),
                bookmark_folders: vec![], doc_dirs: vec![],
                ytdlp: "yt-dlp".into(), ffmpeg: "ffmpeg".into(),
            };
        });
        let result = tokio::task::spawn_blocking(move || -> Result<String> {
            sync_all(&cfg, false, None)?;
            if cfg.local_files.is_enabled() {
                sync_local(&cfg, false)?;
            }
            if !cfg.doc_dirs.is_empty() {
                index_docs(&cfg, false)?;
            }
            let conn = db::open(&cfg.db_path)?;
            let stats = db::stats(&conn)?;
            Ok(format!("{} videos · {} segments",
                stats["videos"].as_i64().unwrap_or(0),
                stats["segments"].as_i64().unwrap_or(0)))
        }).await;
        let mut status = bg.sync.lock().await;
        status.running = false;
        status.finished_at = Some(chrono::Utc::now().to_rfc3339());
        match result {
            Ok(Ok(summary)) => status.last_result = Some(summary),
            Ok(Err(e)) => status.last_error = Some(format!("{:#}", e)),
            Err(e) => status.last_error = Some(format!("{:#}", e)),
        }
    });
    Ok(Json(serde_json::json!({"started": true})))
}

async fn api_trigger_sync_local(State(state): State<AppState>) -> ApiResult<serde_json::Value> {
    {
        let mut status = state.sync.lock().await;
        if status.running {
            return Ok(Json(serde_json::json!({"started": false, "reason": "already running"})));
        }
        *status = SyncStatus {
            running: true,
            started_at: Some(chrono::Utc::now().to_rfc3339()),
            finished_at: None,
            last_result: None,
            last_error: None,
        };
    }
    let bg = state.clone();
    tokio::spawn(async move {
        let cfg = bg.cfg.read().map(|c| c.clone()).unwrap_or_else(|_| return config::Config {
            platforms: vec![], channels: vec![], playlists: vec![],
            clip_dir: PathBuf::new(), db_path: PathBuf::new(), port: 18765,
            max_per_channel: 0, cookies_from_browser: None, ytdlp_sleep: None,
            local_files: config::LocalFilesConfig::default(), bookmark_folders: vec![], doc_dirs: vec![],
            ytdlp: "yt-dlp".into(), ffmpeg: "ffmpeg".into(),
        });
        let result = tokio::task::spawn_blocking(move || sync_local(&cfg, false))
            .await;
        let mut status = bg.sync.lock().await;
        status.running = false;
        status.finished_at = Some(chrono::Utc::now().to_rfc3339());
        match result {
            Ok(Ok(())) => status.last_result = Some("local archive transcribed".into()),
            Ok(Err(e)) => status.last_error = Some(format!("{:#}", e)),
            Err(e) => status.last_error = Some(format!("{:#}", e)),
        }
    });
    Ok(Json(serde_json::json!({"started": true})))
}

async fn api_trigger_sync_docs(State(state): State<AppState>) -> ApiResult<serde_json::Value> {
    {
        let mut status = state.sync.lock().await;
        if status.running {
            return Ok(Json(serde_json::json!({"started": false, "reason": "already running"})));
        }
        *status = SyncStatus {
            running: true,
            started_at: Some(chrono::Utc::now().to_rfc3339()),
            finished_at: None,
            last_result: None,
            last_error: None,
        };
    }
    let bg = state.clone();
    tokio::spawn(async move {
        let cfg = bg.cfg.read().map(|c| c.clone()).unwrap_or_else(|_| return config::Config {
            platforms: vec![], channels: vec![], playlists: vec![],
            clip_dir: PathBuf::new(), db_path: PathBuf::new(), port: 18765,
            max_per_channel: 0, cookies_from_browser: None, ytdlp_sleep: None,
            local_files: config::LocalFilesConfig::default(), bookmark_folders: vec![], doc_dirs: vec![],
            ytdlp: "yt-dlp".into(), ffmpeg: "ffmpeg".into(),
        });
        let result = tokio::task::spawn_blocking(move || index_docs(&cfg, false)).await;
        let mut status = bg.sync.lock().await;
        status.running = false;
        status.finished_at = Some(chrono::Utc::now().to_rfc3339());
        match result {
            Ok(Ok(())) => status.last_result = Some("notes & documents indexed".into()),
            Ok(Err(e)) => status.last_error = Some(format!("{:#}", e)),
            Err(e) => status.last_error = Some(format!("{:#}", e)),
        }
    });
    Ok(Json(serde_json::json!({"started": true})))
}

async fn api_sync_status(State(state): State<AppState>) -> Json<serde_json::Value> {
    let s = state.sync.lock().await;
    Json(serde_json::json!({
        "running": s.running,
        "started_at": s.started_at,
        "finished_at": s.finished_at,
        "last_result": s.last_result,
        "last_error": s.last_error,
    }))
}

async fn api_list_sources(State(state): State<AppState>) -> ApiResult<serde_json::Value> {
    let conn = db::open(&state.db_path).map_err(internal)?;
    Ok(Json(serde_json::to_value(db::list_channel_sources(&conn, false).map_err(internal)?).unwrap_or_default()))
}

#[derive(Deserialize)]
struct SourcePatch {
    channel_id: String,
    enabled: bool,
}

async fn api_set_source(
    State(state): State<AppState>,
    Json(body): Json<SourcePatch>,
) -> ApiResult<serde_json::Value> {
    let conn = db::open(&state.db_path).map_err(internal)?;
    if !db::set_channel_source_enabled(&conn, &body.channel_id, body.enabled).map_err(internal)? {
        return Err(bad_request("unknown channel source"));
    }
    Ok(Json(serde_json::json!({"ok": true})))
}

fn open_web_ui(port: u16) -> Result<()> {
    let url = format!("http://miindex.local:{}/", port);
    #[cfg(target_os = "macos")]
    let status = std::process::Command::new("open").arg(&url).status();
    #[cfg(target_os = "windows")]
    let status = std::process::Command::new("cmd").args(["/C", "start", "", &url]).status();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let status = std::process::Command::new("xdg-open").arg(&url).status();
    match status {
        Ok(s) if s.success() => println!("Opened {}", url),
        _ => println!("Open {} in your browser", url),
    }
    Ok(())
}

fn service_command(cfg_path: &PathBuf, port: u16, action: ServiceAction) -> Result<()> {
    let exe = std::env::current_exe()?.to_string_lossy().to_string();
    let cfg = cfg_path.canonicalize().unwrap_or_else(|_| cfg_path.clone()).to_string_lossy().to_string();
    let url = format!("http://miindex.local:{}/", port);

    #[cfg(target_os = "macos")]
    {
        let label = "com.woodseedigi.miindex";
        let plist_dir = dirs::home_dir().context("no home dir")?.join("Library/LaunchAgents");
        let plist = plist_dir.join(format!("{}.plist", label));
        match action {
            ServiceAction::Install => {
                std::fs::create_dir_all(&plist_dir)?;
                let xml = format!(r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>{label}</string>
  <key>ProgramArguments</key><array><string>{exe}</string><string>--config</string><string>{cfg}</string><string>serve</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardOutPath</key><string>{home}/.local/share/miindex/bridge.log</string>
  <key>StandardErrorPath</key><string>{home}/.local/share/miindex/bridge.err.log</string>
</dict></plist>"#, label = label, exe = exe, cfg = cfg,
   home = dirs::home_dir().unwrap_or_default().display());
                std::fs::write(&plist, xml)?;
                let _ = std::process::Command::new("launchctl").args(["unload", &plist.to_string_lossy()]).status();
                let _ = std::process::Command::new("launchctl").args(["load", &plist.to_string_lossy()]).status();
                println!("Installed auto-start service at {}\nBridge starting at {}", plist.display(), url);
            }
            ServiceAction::Uninstall => {
                let _ = std::process::Command::new("launchctl").args(["unload", &plist.to_string_lossy()]).status();
                if plist.exists() { std::fs::remove_file(&plist)?; }
                println!("Removed auto-start service");
            }
            ServiceAction::Status => {
                let out = std::process::Command::new("launchctl").args(["list", label]).output();
                println!("Service {}: {}", label, match out { Ok(o) if o.status.success() => "loaded", _ => "not loaded" });
                println!("Web UI: {}", url);
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        let unit_dir = dirs::config_dir().unwrap_or_else(|| PathBuf::from(".config")).join("systemd/user");
        let unit = unit_dir.join("miindex.service");
        match action {
            ServiceAction::Install => {
                std::fs::create_dir_all(&unit_dir)?;
                let text = format!("[Unit]\nDescription=Miindex local bridge\nAfter=network.target\n\n[Service]\nExecStart={exe} --config {cfg} serve\nRestart=always\n\n[Install]\nWantedBy=default.target\n", exe = exe, cfg = cfg);
                std::fs::write(&unit, text)?;
                let _ = std::process::Command::new("systemctl").args(["--user", "daemon-reload"]).status();
                let _ = std::process::Command::new("systemctl").args(["--user", "enable", "--now", "miindex.service"]).status();
                println!("Installed auto-start service at {}\nBridge starting at {}", unit.display(), url);
            }
            ServiceAction::Uninstall => {
                let _ = std::process::Command::new("systemctl").args(["--user", "disable", "--now", "miindex.service"]).status();
                if unit.exists() { std::fs::remove_file(&unit)?; }
                println!("Removed auto-start service");
            }
            ServiceAction::Status => {
                let out = std::process::Command::new("systemctl").args(["--user", "is-active", "miindex.service"]).output();
                println!("Service: {}", match out {
                    Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
                    Err(e) => format!("error: {}", e),
                });
                println!("Web UI: {}", url);
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        println!("Windows service auto-start is not configured; run `{} --config {} serve` on startup.\nWeb UI: {}", exe, cfg, url);
    }
    Ok(())
}

fn tool_ok(name: &str) -> bool {
    std::process::Command::new(name)
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok()
}

/// Live status of platform adapters: which tools/models are available locally.
/// Never returns credentials, cookie values or personal paths beyond configured ones.
async fn api_platforms(State(state): State<AppState>) -> Json<serde_json::Value> {
    let cfg = match state.cfg.read().map(|c| c.clone()) {
        Ok(c) => c,
        Err(_) => return Json(serde_json::json!({"platforms": []})),
    };
    let count = |sql: &str| -> i64 {
        db::open(&state.db_path).ok()
            .and_then(|c| c.query_row(sql, [], |r| r.get(0)).ok())
            .unwrap_or(0)
    };
    let platforms: Vec<serde_json::Value> = cfg.platforms.iter().map(|p| {
        let (ready, detail) = match p.id.as_str() {
            "youtube" => {
                let ytdlp = tool_ok(&cfg.ytdlp);
                let ffmpeg = tool_ok(&cfg.ffmpeg);
                let cookies = cfg.cookies_from_browser.as_deref().filter(|s| !s.is_empty());
                let ready = ytdlp && ffmpeg;
                let n = count("SELECT COUNT(*) FROM videos WHERE channel_id NOT IN ('bookmarks','local') AND channel_id NOT LIKE 'capture_%'");
                let detail = match (ytdlp, ffmpeg) {
                    (false, _) => format!("{} not found", cfg.ytdlp),
                    (_, false) => format!("{} not found", cfg.ffmpeg),
                    _ => format!("{} indexed · cookies{}", n,
                        cookies.map(|b| format!(" from {}", b)).unwrap_or_default()),
                };
                (ready, detail)
            }
            "local_archive" => {
                let cli = tool_ok(&cfg.local_files.whisper_cli);
                let model = cfg.local_files.model.as_deref().map(|m| Path::new(m).exists()).unwrap_or(false);
                let n = count("SELECT COUNT(*) FROM videos WHERE channel_id = 'local'");
                (cli && model, format!("{} indexed · whisper-cli {} · model {}",
                    n, if cli { "ok" } else { "missing" }, if model { "ok" } else { "missing" }))
            }
            "bookmarks" => {
                let n = count("SELECT COUNT(*) FROM videos WHERE channel_id = 'bookmarks'");
                (true, format!("{} indexed · {} folder(s) selected", n, cfg.bookmark_folders.len()))
            }
            "instagram" => {
                let n = count("SELECT COUNT(*) FROM videos WHERE channel_id LIKE 'capture_%'");
                let active = LAST_PING.lock().ok().and_then(|g| g.clone()).is_some();
                (p.enabled, format!("{} indexed · passive capture {}", n,
                    if active { "active" } else { "waiting for scroll" }))
            }
            "documents" => {
                let n = count("SELECT COUNT(*) FROM videos WHERE channel_id = 'documents'");
                (true, format!("{} indexed · {} folder(s)", n, cfg.doc_dirs.len()))
            }
            "web_clips" => {
                let n = count("SELECT COUNT(*) FROM videos WHERE channel_id = 'web_clips'");
                (true, format!("{} clipped", n))
            }
            _ => (false, "unknown platform".into()),
        };
        serde_json::json!({
            "id": p.id, "label": p.label, "enabled": p.enabled,
            "ready": ready, "detail": detail,
        })
    }).collect();
    Json(serde_json::json!({"platforms": platforms}))
}

#[derive(Deserialize)]
struct ApiBookmarks {
    /// Selected folder roots as sent by the extension (chrome.bookmarks subtree).
    folders: Vec<bookmarks::BookmarkNode>,
}

/// Replace indexed bookmarks with the currently selected browser bookmark folders.
async fn api_bookmarks(
    State(state): State<AppState>,
    Json(body): Json<ApiBookmarks>,
) -> ApiResult<serde_json::Value> {
    let mut conn = db::open(&state.db_path).map_err(internal)?;
    conn.execute("DELETE FROM videos WHERE channel_id = 'bookmarks'", [])
        .map_err(internal)?;
    conn.execute("DELETE FROM bookmark_crawl_state", []).map_err(internal)?;
    let mut count = 0usize;
    for folder in &body.folders {
        for (path, title, url) in bookmarks::flatten(folder, "") {
            let (video, segments) = bookmarks::build_video(&path, &title, &url);
            db::upsert_video(&mut conn, &video, &segments).map_err(internal)?;
            count += 1;
        }
    }
    drop(conn);
    // Automatically fetch page text for all newly indexed bookmarks.
    let crawl = bookmark_crawl::crawl_bookmarks(&state.db_path, false, None).await;
    let crawl_summary = match &crawl {
        Ok(v) => format!("bookmarks: {} ok, {} failed", v["ok"], v["failed"]),
        Err(e) => format!("{:#}", e),
    };
    {
        let mut status = state.sync.lock().await;
        status.last_result = Some(crawl_summary);
    }
    Ok(Json(serde_json::json!({"ok": true, "bookmarks": count, "crawl": crawl.unwrap_or_default()})))
}

#[derive(Deserialize)]
struct ApiCapture {
    platform: String,
    posts: Vec<capture::CapturedPost>,
}

/// Upsert posts passively observed by the browser content script.
/// Deduped by platform + post ID; never deletes previously captured posts.
async fn api_capture(
    State(state): State<AppState>,
    Json(body): Json<ApiCapture>,
) -> ApiResult<serde_json::Value> {
    if body.posts.len() > 500 {
        return Err(bad_request("too many posts in one batch (max 500)"));
    }
    let platform = body.platform.trim();
    if platform.is_empty() || !platform.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(bad_request("invalid platform"));
    }
    let mut conn = db::open(&state.db_path).map_err(internal)?;
    let mut added = 0usize;
    for post in &body.posts {
        if let Some((video, segments)) = capture::build_video(post, platform) {
            if !db::has_video(&conn, &video.video_id).map_err(internal)? {
                db::upsert_video(&mut conn, &video, &segments).map_err(internal)?;
                if let Some(thumb) = post.image_url.as_deref()
                    .filter(|u| u.starts_with("https://") && u.len() < 4000)
                {
                    db::set_thumb_url(&conn, &video.video_id, thumb).map_err(internal)?;
                }
                added += 1;
            }
        }
    }
    Ok(Json(serde_json::json!({"ok": true, "added": added, "seen": body.posts.len()})))
}

#[derive(Deserialize)]
struct DeadBody {
    video_id: String,
}

async fn api_dead_list(State(state): State<AppState>) -> ApiResult<serde_json::Value> {
    let conn = db::open(&state.db_path).map_err(internal)?;
    let items = db::list_dead(&conn).map_err(internal)?;
    Ok(Json(serde_json::to_value(items).unwrap_or_default()))
}

async fn api_dead_mark(
    State(state): State<AppState>,
    Json(body): Json<DeadBody>,
) -> ApiResult<serde_json::Value> {
    let conn = db::open(&state.db_path).map_err(internal)?;
    db::mark_dead(&conn, &body.video_id).map_err(internal)?;
    Ok(Json(serde_json::json!({"ok": true})))
}

async fn api_dead_restore(
    State(state): State<AppState>,
    Json(body): Json<DeadBody>,
) -> ApiResult<serde_json::Value> {
    let conn = db::open(&state.db_path).map_err(internal)?;
    db::unmark_dead(&conn, &body.video_id).map_err(internal)?;
    Ok(Json(serde_json::json!({"ok": true})))
}

#[derive(Deserialize)]
struct CapturePing {
    url: String,
}

static LAST_PING: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);

async fn api_capture_ping(Json(body): Json<CapturePing>) -> Json<serde_json::Value> {
    if let Ok(mut guard) = LAST_PING.lock() {
        *guard = Some((chrono::Utc::now().to_rfc3339(), body.url));
    }
    Json(serde_json::json!({"ok": true}))
}

#[derive(Deserialize)]
struct CaptureThumbs {
    items: Vec<ThumbItem>,
}
#[derive(Deserialize)]
struct ThumbItem {
    id: String,
    image_url: Option<String>,
}

/// Update preview URLs for already-captured posts without duplicating rows.
async fn api_capture_thumbs(
    State(state): State<AppState>,
    Json(body): Json<CaptureThumbs>,
) -> Json<serde_json::Value> {
    let Ok(conn) = db::open(&state.db_path) else {
        return Json(serde_json::json!({"ok": false, "updated": 0}));
    };
    let mut updated = 0usize;
    for item in &body.items {
        if let Some(url) = item.image_url.as_deref().filter(|u| u.starts_with("https://") && u.len() < 4000) {
            let vid = format!("instagram-{}", item.id);
            if db::has_video(&conn, &vid).unwrap_or(false) && db::set_thumb_url(&conn, &vid, url).is_ok() {
                updated += 1;
            }
        }
    }
    Json(serde_json::json!({"ok": true, "updated": updated}))
}

async fn api_capture_diag() -> Json<serde_json::Value> {
    let ping = LAST_PING.lock().ok().and_then(|g| g.clone());
    Json(serde_json::json!({
        "last_ping": ping.map(|(t, u)| serde_json::json!({"at": t, "url": u})),
    }))
}

#[derive(Deserialize)]
struct CrawlBookmarksBody {
    #[serde(default)]
    full: bool,
    #[serde(default)]
    limit: Option<usize>,
}

async fn api_bookmarks_crawl(
    State(state): State<AppState>,
    Json(body): Json<CrawlBookmarksBody>,
) -> ApiResult<serde_json::Value> {
    {
        let mut status = state.sync.lock().await;
        if status.running {
            return Err((axum::http::StatusCode::CONFLICT,
                Json(ApiError { error: "sync already running".into() })));
        }
        *status = SyncStatus {
            running: true,
            started_at: Some(chrono::Utc::now().to_rfc3339()),
            finished_at: None,
            last_result: None,
            last_error: None,
        };
    }
    let db_path = state.db_path.clone();
    let sync_state = state.sync.clone();
    tokio::spawn(async move {
        let res = bookmark_crawl::crawl_bookmarks(&db_path, body.full, body.limit).await;
        let mut status = sync_state.lock().await;
        status.running = false;
        status.finished_at = Some(chrono::Utc::now().to_rfc3339());
        match res {
            Ok(v) => status.last_result = Some(format!("bookmarks: {} ok, {} failed", v["ok"], v["failed"])),
            Err(e) => status.last_error = Some(format!("{:#}", e)),
        }
    });
    Ok(Json(serde_json::json!({"started": true})))
}

async fn api_bookmarks_crawl_status(State(state): State<AppState>) -> Json<serde_json::Value> {
    let conn = db::open(&state.db_path).ok();
    let raw = conn.as_ref().and_then(|c| db::bookmark_crawl_stats(c).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    let mut buckets = serde_json::Map::new();
    let mut total = 0i64;
    for (k, v) in raw.as_object().unwrap_or(&serde_json::Map::new()) {
        let n = v.as_i64().unwrap_or(0);
        total += n;
        let bucket = if k == "ok" { "ok" }
            else if k == "empty" { "empty" }
            else if k == "timeout" { "timeout" }
            else if k.starts_with("http_429") { "rate_limited" }
            else if k.starts_with("http_4") { "http_4xx" }
            else if k.starts_with("http_5") { "http_5xx" }
            else if k.starts_with("non_html") { "non_html" }
            else { "connection_error" };
        *buckets.entry(bucket.to_string()).or_insert(serde_json::json!(0)) =
            serde_json::json!(buckets.get(bucket).and_then(|x| x.as_i64()).unwrap_or(0) + n);
    }
    let stats = serde_json::json!({"total": total, "buckets": buckets});
    let s = state.sync.lock().await;
    Json(serde_json::json!({
        "running": s.running,
        "last_result": s.last_result,
        "last_error": s.last_error,
        "stats": stats,
    }))
}

async fn api_web_graph(State(state): State<AppState>) -> Json<serde_json::Value> {
    match db::open(&state.db_path).and_then(|c| db::web_graph_stats(&c)) {
        Ok(v) => Json(v),
        Err(e) => Json(serde_json::json!({"error": format!("{:#}", e)})),
    }
}

#[derive(Deserialize)]
struct FavouriteBody {
    kind: String,
    key: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    thumb_url: Option<String>,
}

async fn api_favourites_get(State(state): State<AppState>) -> Json<serde_json::Value> {
    match db::open(&state.db_path).and_then(|c| db::list_favourites(&c)) {
        Ok(v) => Json(serde_json::json!({"favourites": v})),
        Err(e) => Json(serde_json::json!({"error": format!("{:#}", e)})),
    }
}

async fn api_favourites_post(State(state): State<AppState>, Json(body): Json<FavouriteBody>) -> Json<serde_json::Value> {
    match db::open(&state.db_path).and_then(|c| db::add_favourite(&c, &body.kind, &body.key, body.label.as_deref().unwrap_or(""), body.thumb_url.as_deref().unwrap_or(""))) {
        Ok(()) => Json(serde_json::json!({"ok": true})),
        Err(e) => Json(serde_json::json!({"error": format!("{:#}", e)})),
    }
}

async fn api_favourites_delete(State(state): State<AppState>, Json(body): Json<FavouriteBody>) -> Json<serde_json::Value> {
    match db::open(&state.db_path).and_then(|c| db::remove_favourite(&c, &body.kind, &body.key)) {
        Ok(()) => Json(serde_json::json!({"ok": true})),
        Err(e) => Json(serde_json::json!({"error": format!("{:#}", e)})),
    }
}

async fn api_feed(State(state): State<AppState>) -> Json<serde_json::Value> {
    match db::open(&state.db_path).and_then(|c| {
        let favourites = db::list_favourites(&c)?;
        let items = db::favourites_feed(&c, 24)?;
        Ok(serde_json::json!({"favourites": favourites, "items": items}))
    }) {
        Ok(v) => Json(v),
        Err(e) => Json(serde_json::json!({"error": format!("{:#}", e)})),
    }
}

#[derive(Deserialize)]
struct ClipPage {
    url: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    text: Option<String>,
}

/// Web-clipper endpoint: index the current page's visible text from the browser.
async fn api_clip_page(
    State(state): State<AppState>,
    Json(body): Json<ClipPage>,
) -> ApiResult<serde_json::Value> {
    if !body.url.starts_with("http://") && !body.url.starts_with("https://") {
        return Err(bad_request("invalid page URL"));
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    use std::hash::{Hash, Hasher};
    body.url.hash(&mut hasher);
    let id = format!("clip-{:016x}", hasher.finish());
    let domain = body.url.split('/').nth(2).unwrap_or("web").to_string();
    let title = body.title.unwrap_or_else(|| domain.clone());
    let text = body.text.unwrap_or_default()
        .split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chunks = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() && chunks.len() < 200 {
        let end = (i + 1800).min(chars.len());
        chunks.push(format!("{} {}", title, chars[i..end].iter().collect::<String>()));
        i = end;
    }
    let segments: Vec<db::Segment> = chunks.into_iter().enumerate().map(|(n, c)| db::Segment {
        start_sec: n as f64, end_sec: (n + 1) as f64, text: c,
    }).collect();
    let video = db::Video {
        video_id: id.clone(),
        channel_id: "web_clips".into(),
        channel_label: format!("Web clips / {}", domain),
        title,
        description: body.url.clone(),
        tags: String::new(),
        upload_date: None,
        duration: 0,
        url: body.url,
        transcript_source: Some("web_clip".into()),
        synced_at: String::new(),
    };
    let mut conn = db::open(&state.db_path).map_err(internal)?;
    db::upsert_video(&mut conn, &video, &segments).map_err(internal)?;
    Ok(Json(serde_json::json!({"ok": true, "id": id, "segments": segments.len()})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_id_from_youtube_url() {
        assert_eq!(
            extract_channel_id_from_url("https://www.youtube.com/channel/UCbbbbbbbbbbbbbbbbbbbbbb/videos"),
            Some("UCbbbbbbbbbbbbbbbbbbbbbb")
        );
        assert_eq!(extract_channel_id_from_url("https://www.youtube.com/@handle/videos"), None);
        assert_eq!(extract_channel_id_from_url("https://www.youtube.com/channel/UCshort"), None);
    }
}
