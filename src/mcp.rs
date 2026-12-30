//! Minimal local MCP (Model Context Protocol) server over stdio so a user's own
//! AI agent can help configure and operate Miindex. No credentials, no network
//! listener — talks only to the local config file and SQLite index.

use anyhow::Result;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;

use crate::config::{Channel, Config, PlaylistSource};
use crate::{db, sync_all, sync_local, youtube};

pub const TOOLS: &[(&str, &str)] = &[
    ("miindex_status", "Index statistics: videos, segments, channels and last sync time"),
    ("miindex_platforms", "Check which platform adapters (YouTube, local archive, Instagram) are ready"),
    ("miindex_get_config", "Read the current Miindex configuration (never returns secrets)"),
    ("miindex_set_config", "Replace the configuration with a validated JSON object"),
    ("miindex_resolve_source", "Resolve a YouTube URL, @handle, UC... ID or PL... ID to canonical id/label/kind"),
    ("miindex_add_source", "Add a tracked account or collection by URL/handle/ID and save config"),
    ("miindex_sync", "Run a full sync (tracked accounts, collections, local archive) and return stats"),
    ("miindex_search", "Search indexed transcripts: query, optional channel, from/to (YYYYMMDD), limit"),
    ("miindex_list_publishers", "List discovered creator publishers and whether they are enabled in the filter"),
    ("miindex_set_publisher_enabled", "Enable or disable a discovered publisher in the search filter"),
];

fn tool_list() -> Value {
    json!({
        "tools": TOOLS.iter().map(|(name, desc)| json!({
            "name": name,
            "description": desc,
            "inputSchema": match *name {
                "miindex_set_config" => json!({"type": "object", "properties": {"config": {"type": "object"}}, "required": ["config"]}),
                "miindex_resolve_source" => json!({"type": "object", "properties": {"url": {"type": "string"}}, "required": ["url"]}),
                "miindex_add_source" => json!({"type": "object", "properties": {
                    "kind": {"type": "string", "enum": ["account", "collection"]},
                    "url": {"type": "string"},
                    "label": {"type": "string"}
                }, "required": ["kind", "url"]}),
                "miindex_search" => json!({"type": "object", "properties": {
                    "query": {"type": "string"},
                    "channel": {"type": "string"},
                    "from": {"type": "string"},
                    "to": {"type": "string"},
                    "limit": {"type": "integer"}
                }, "required": ["query"]}),
                "miindex_set_publisher_enabled" => json!({"type": "object", "properties": {
                    "channel_id": {"type": "string"}, "enabled": {"type": "boolean"}
                }, "required": ["channel_id", "enabled"]}),
                _ => json!({"type": "object", "properties": {}}),
            }
        })).collect::<Vec<_>>()
    })
}

fn resolve_cfg_paths(cfg: &mut Config, base: &std::path::Path) {
    if cfg.db_path.is_relative() { cfg.db_path = base.join(&cfg.db_path); }
    if cfg.clip_dir.is_relative() { cfg.clip_dir = base.join(&cfg.clip_dir); }
    for d in &mut cfg.local_files.dirs {
        if d.is_relative() { *d = base.join(&*d); }
    }
    if let Some(m) = &mut cfg.local_files.model {
        if m.is_relative() { *m = base.join(&*m); }
    }
}

fn call_tool(name: &str, args: &Value, cfg_path: &PathBuf) -> Result<Value> {
    let mut cfg = Config::load(cfg_path)?;
    let base = cfg_path.parent().unwrap_or_else(|| std::path::Path::new("."));
    match name {
        "miindex_status" => {
            let conn = db::open(&cfg.db_path)?;
            Ok(db::stats(&conn)?)
        }
        "miindex_platforms" => {
            let mut out = Vec::new();
            for p in &cfg.platforms {
                let detail = match p.id.as_str() {
                    "youtube" => format!("yt-dlp: {}, css: {}",
                        tool_ok(&cfg.ytdlp), cfg.cookies_from_browser.as_deref().unwrap_or("none")),
                    "local_archive" => format!("whisper-cli: {}, model: {}",
                        tool_ok(&cfg.local_files.whisper_cli),
                        cfg.local_files.model.as_ref().map(|m| m.exists()).unwrap_or(false)),
                    "instagram" => "planned".into(),
                    _ => "unknown".into(),
                };
                out.push(json!({"id": p.id, "label": p.label, "enabled": p.enabled, "detail": detail}));
            }
            Ok(json!({"platforms": out}))
        }
        "miindex_get_config" => Ok(serde_json::to_value(&cfg)?),
        "miindex_set_config" => {
            let mut new_cfg: Config = serde_json::from_value(
                args.get("config").cloned().ok_or_else(|| anyhow::anyhow!("missing config"))?
            )?;
            resolve_cfg_paths(&mut new_cfg, base);
            new_cfg.save(cfg_path)?;
            Ok(json!({"ok": true}))
        }
        "miindex_resolve_source" => {
            let url = args.get("url").and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("missing url"))?;
            let url = if url.starts_with("PL") && !url.contains('/') { youtube::playlist_url(url) }
                else if url.starts_with('@') && !url.contains('/') { format!("https://www.youtube.com/{}/videos", url) }
                else if !url.starts_with("http") { format!("https://www.youtube.com/{}", url.trim_start_matches('/')) }
                else { url.to_string() };
            Ok(youtube::resolve_url(&cfg, &url)?)
        }
        "miindex_add_source" => {
            let kind = args.get("kind").and_then(|v| v.as_str()).unwrap_or("");
            let raw = args.get("url").and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("missing url"))?;
            let label = args.get("label").and_then(|v| v.as_str()).map(str::to_string);
            let url = if raw.starts_with("PL") && !raw.contains('/') { youtube::playlist_url(raw) }
                else if raw.starts_with('@') && !raw.contains('/') { format!("https://www.youtube.com/{}/videos", raw) }
                else if !raw.starts_with("http") { format!("https://www.youtube.com/{}", raw.trim_start_matches('/')) }
                else { raw.to_string() };
            let info = youtube::resolve_url(&cfg, &url)?;
            let resolved_kind = info["kind"].as_str().unwrap_or("");
            if resolved_kind != kind {
                anyhow::bail!("expected {} but URL resolved to {}", kind, resolved_kind);
            }
            let id = info["id"].as_str().unwrap_or("").to_string();
            let resolved_label = info["label"].as_str().unwrap_or(&id).to_string();
            let label = label.filter(|s| !s.is_empty()).unwrap_or(resolved_label);
            match kind {
                "account" => {
                    if !cfg.channels.iter().any(|c| c.id == id) {
                        cfg.channels.push(Channel { id: id.clone(), label: label.clone(), tag: String::new() });
                    }
                }
                "collection" => {
                    let final_url = info["url"].as_str().unwrap_or(&url).to_string();
                    if !cfg.playlists.iter().any(|p| p.url.contains(&id)) {
                        cfg.playlists.push(PlaylistSource {
                            url: final_url, label: label.clone(), discover_creators: true,
                            max_channels: None, max_videos: None,
                        });
                    }
                }
                _ => anyhow::bail!("kind must be account or collection"),
            }
            cfg.save(cfg_path)?;
            Ok(json!({"ok": true, "added": {"kind": kind, "id": id, "label": label}}))
        }
        "miindex_sync" => {
            sync_all(&cfg, false, None)?;
            if cfg.local_files.is_enabled() { sync_local(&cfg, false)?; }
            let conn = db::open(&cfg.db_path)?;
            Ok(db::stats(&conn)?)
        }
        "miindex_search" => {
            let conn = db::open(&cfg.db_path)?;
            let hits = db::search(&conn, &db::SearchFilter {
                query: args.get("query").and_then(|v| v.as_str()).unwrap_or("").into(),
                channel: args.get("channel").and_then(|v| v.as_str()).map(str::to_string),
                from_date: args.get("from").and_then(|v| v.as_str()).map(str::to_string),
                to_date: args.get("to").and_then(|v| v.as_str()).map(str::to_string),
                limit: args.get("limit").and_then(|v| v.as_u64()).unwrap_or(30) as usize,
            })?;
            Ok(json!({"hits": hits}))
        }
        "miindex_list_publishers" => {
            let conn = db::open(&cfg.db_path)?;
            let sources = db::list_channel_sources(&conn, false)?;
            Ok(serde_json::to_value(sources)?)
        }
        "miindex_set_publisher_enabled" => {
            let id = args.get("channel_id").and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("missing channel_id"))?;
            let enabled = args.get("enabled").and_then(|v| v.as_bool())
                .ok_or_else(|| anyhow::anyhow!("missing enabled"))?;
            let conn = db::open(&cfg.db_path)?;
            if !db::set_channel_source_enabled(&conn, id, enabled)? {
                anyhow::bail!("unknown publisher: {}", id);
            }
            Ok(json!({"ok": true}))
        }
        _ => anyhow::bail!("unknown tool: {}", name),
    }
}

fn tool_ok(name: &str) -> bool {
    std::process::Command::new(name)
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok()
}

pub fn serve_stdio(cfg_path: PathBuf) -> Result<()> {
    let stdin = std::io::stdin();
    let mut reader = BufReader::new(stdin.lock());
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let mut line = String::new();

    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 { break; }
        let trimmed = line.trim();
        if trimmed.is_empty() { continue; }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let id = req.get("id").cloned();
        let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
        let response = match method {
            "initialize" => json!({
                "jsonrpc": "2.0", "id": id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "miindex", "version": env!("CARGO_PKG_VERSION")}
                }
            }),
            "notifications/initialized" => continue,
            "tools/list" => json!({"jsonrpc": "2.0", "id": id, "result": tool_list()}),
            "tools/call" => {
                let name = req.get("params").and_then(|p| p.get("name")).and_then(|v| v.as_str()).unwrap_or("");
                let args = req.get("params").and_then(|p| p.get("arguments")).cloned().unwrap_or_else(|| json!({}));
                match call_tool(name, &args, &cfg_path) {
                    Ok(value) => json!({
                        "jsonrpc": "2.0", "id": id,
                        "result": {"content": [{"type": "text", "text": serde_json::to_string_pretty(&value)?}], "isError": false}
                    }),
                    Err(e) => json!({
                        "jsonrpc": "2.0", "id": id,
                        "result": {"content": [{"type": "text", "text": format!("{:#}", e)}], "isError": true}
                    }),
                }
            }
            _ => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "method not found"}}),
        };
        writeln!(out, "{}", serde_json::to_string(&response)?)?;
        out.flush()?;
    }
    Ok(())
}
