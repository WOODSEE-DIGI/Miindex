use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Channel {
    /// YouTube channel handle or ID, e.g. "@abcnews" or "UC...".
    pub id: String,
    /// Display name shown in search results.
    pub label: String,
    /// Optional short tag used for filtering in the extension.
    #[serde(default)]
    pub tag: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Channels the indexer is allowed to crawl. Nothing outside this list is indexed.
    pub channels: Vec<Channel>,
    /// Where exported clip MP4 / transcript / citation JSON files are written.
    pub clip_dir: PathBuf,
    /// Path to the SQLite FTS5 database.
    pub db_path: PathBuf,
    /// Port for the localhost bridge used by the browser extension.
    pub port: u16,
    /// Max videos to discover per channel on each sync.
    #[serde(default = "default_max_per_channel")]
    pub max_per_channel: usize,
    /// Path to yt-dlp executable.
    #[serde(default = "default_ytdlp")]
    pub ytdlp: String,
    /// Path to ffmpeg executable.
    #[serde(default = "default_ffmpeg")]
    pub ffmpeg: String,
}

fn default_max_per_channel() -> usize {
    400
}
fn default_ytdlp() -> String {
    "yt-dlp".into()
}
fn default_ffmpeg() -> String {
    "ffmpeg".into()
}

impl Config {
    /// Resolve config relative to the directory containing the config file, so the
    /// whole NewsIndex folder can be moved between machines without breaking paths.
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading config {}", path.display()))?;
        let mut cfg: Self = serde_json::from_str(&text)
            .with_context(|| format!("parsing config {}", path.display()))?;
        let base = path.parent().unwrap_or_else(|| Path::new("."));
        if cfg.db_path.is_relative() {
            cfg.db_path = base.join(&cfg.db_path);
        }
        if cfg.clip_dir.is_relative() {
            cfg.clip_dir = base.join(&cfg.clip_dir);
        }
        Ok(cfg)
    }

    pub fn default_path() -> Result<PathBuf> {
        let dir = dirs::config_dir().context("cannot locate user config dir")?;
        Ok(dir.join("newsindex").join("config.json"))
    }

}
