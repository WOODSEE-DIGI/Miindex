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

/// An existing YouTube playlist used as a seed for videos AND their creator channels.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaylistSource {
    /// Full playlist URL (`https://www.youtube.com/playlist?list=PL...`) or bare PL... ID.
    pub url: String,
    /// Optional display name used in logs.
    #[serde(default)]
    pub label: String,
    /// Discover and enable creator channels of playlist videos for future syncs.
    #[serde(default = "default_true")]
    pub discover_creators: bool,
    /// Max new creator channels to add from this playlist (None = unlimited).
    #[serde(default)]
    pub max_channels: Option<usize>,
    /// Max videos to read from this playlist (None = all).
    #[serde(default)]
    pub max_videos: Option<usize>,
}

fn default_true() -> bool {
    true
}

/// Local audio/video files (e.g. archival footage obtained from NFSA/ABC Archives),
/// transcribed on-device with whisper.cpp and indexed into the same FTS5 database.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalFilesConfig {
    /// Folders to scan recursively for media files, relative to the config file.
    #[serde(default)]
    pub dirs: Vec<PathBuf>,
    /// Path to whisper-cli executable.
    #[serde(default = "default_whisper_cli")]
    pub whisper_cli: String,
    /// Path to a ggml Whisper model (e.g. data/models/ggml-base.en.bin), relative to config file.
    #[serde(default)]
    pub model: Option<PathBuf>,
    /// Whisper language code, e.g. "en" or "auto".
    #[serde(default = "default_lang")]
    pub language: String,
    /// Media extensions to index.
    #[serde(default = "default_extensions")]
    pub extensions: Vec<String>,
}

fn default_whisper_cli() -> String {
    "whisper-cli".into()
}
fn default_lang() -> String {
    "en".into()
}
fn default_extensions() -> Vec<String> {
    ["mp4", "mov", "mkv", "m4v", "mp3", "wav", "m4a", "aac", "flac"]
        .iter().map(|s| s.to_string()).collect()
}

impl Default for LocalFilesConfig {
    fn default() -> Self {
        Self {
            dirs: Vec::new(),
            whisper_cli: default_whisper_cli(),
            model: None,
            language: default_lang(),
            extensions: default_extensions(),
        }
    }
}

impl LocalFilesConfig {
    pub fn is_enabled(&self) -> bool {
        !self.dirs.is_empty() && self.model.is_some()
    }
}

/// A platform adapter enabled for this installation. Credentials are never stored
/// here — auth uses local browser cookies or user-supplied exports.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformAccount {
    pub id: String,
    pub label: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// `cookies_from_browser` (YouTube), `local_files` (archive), or `export` (planned Instagram).
    #[serde(default)]
    pub auth: String,
}

fn default_platforms() -> Vec<PlatformAccount> {
    vec![
        PlatformAccount {
            id: "youtube".into(),
            label: "YouTube".into(),
            enabled: true,
            auth: "cookies_from_browser".into(),
        },
        PlatformAccount {
            id: "local_archive".into(),
            label: "Local archive".into(),
            enabled: true,
            auth: "local_files".into(),
        },
        PlatformAccount {
            id: "bookmarks".into(),
            label: "Browser bookmarks".into(),
            enabled: true,
            auth: "browser_bookmarks".into(),
        },
        PlatformAccount {
            id: "web_clips".into(),
            label: "Web clips".into(),
            enabled: true,
            auth: "active_tab".into(),
        },
        PlatformAccount {
            id: "documents".into(),
            label: "Notes & documents".into(),
            enabled: true,
            auth: "local_files".into(),
        },
        PlatformAccount {
            id: "instagram".into(),
            label: "Instagram".into(),
            enabled: true,
            auth: "passive_capture".into(),
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Platforms enabled for this installation (YouTube, local archive, future Instagram).
    #[serde(default = "default_platforms")]
    pub platforms: Vec<PlatformAccount>,
    /// Channels the indexer is allowed to crawl. Nothing outside this list is indexed.
    #[serde(default)]
    pub channels: Vec<Channel>,
    /// Existing playlists whose videos are indexed and whose creators become sources.
    #[serde(default)]
    pub playlists: Vec<PlaylistSource>,
    /// Where exported clip MP4 / transcript / citation JSON files are written.
    #[serde(default = "default_clip_dir")]
    pub clip_dir: PathBuf,
    /// Path to the SQLite FTS5 database.
    pub db_path: PathBuf,
    /// Port for the localhost bridge used by the browser extension.
    pub port: u16,
    /// Max videos to discover per channel on each sync.
    #[serde(default = "default_max_per_channel")]
    pub max_per_channel: usize,
    /// Optional browser name for `yt-dlp --cookies-from-browser` (e.g. "chrome", "brave").
    /// Useful when YouTube triggers bot checks on small channels.
    #[serde(default)]
    pub cookies_from_browser: Option<String>,
    /// Seconds to sleep between yt-dlp downloads (passed as `--sleep`). Helps avoid
    /// YouTube rate limits during large playlist syncs.
    #[serde(default)]
    pub ytdlp_sleep: Option<f64>,
    /// On-device transcription of local archival audio/video files.
    #[serde(default)]
    pub local_files: LocalFilesConfig,
    /// Selected browser bookmark folder IDs to index.
    #[serde(default)]
    pub bookmark_folders: Vec<String>,
    /// Folders of local notes/documents (.md, .txt, .html, .pdf) to index directly.
    #[serde(default)]
    pub doc_dirs: Vec<PathBuf>,
    /// Path to yt-dlp executable.
    #[serde(default = "default_ytdlp")]
    pub ytdlp: String,
    /// Path to ffmpeg executable.
    #[serde(default = "default_ffmpeg")]
    pub ffmpeg: String,
}

fn default_clip_dir() -> PathBuf {
    dirs::video_dir().unwrap_or_else(|| {
        dirs::home_dir().map(|h| h.join("Movies")).unwrap_or_else(|| PathBuf::from("Movies"))
    }).join("Miindex Clips")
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
    /// whole Miindex folder can be moved between machines without breaking paths.
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading config {}", path.display()))?;
        let mut cfg: Self = serde_json::from_str(&text)
            .with_context(|| format!("parsing config {}", path.display()))?;
        let base = path.canonicalize().ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        expand_tilde(&mut cfg.clip_dir);
        expand_tilde(&mut cfg.db_path);
        for dir in &mut cfg.local_files.dirs { expand_tilde(dir); }
        for dir in &mut cfg.doc_dirs { expand_tilde(dir); }
        if let Some(model) = &mut cfg.local_files.model { expand_tilde(model); }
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
        for dir in &mut cfg.doc_dirs {
            if dir.is_relative() {
                *dir = base.join(&*dir);
            }
        }
        if let Some(model) = &mut cfg.local_files.model {
            if model.is_relative() {
                *model = base.join(&*model);
            }
        }
        Ok(cfg)
    }
}

fn expand_tilde(p: &mut PathBuf) {
    if let Some(s) = p.to_str() {
        if s == "~" || s.starts_with("~/") {
            if let Some(home) = dirs::home_dir() {
                *p = home.join(s.trim_start_matches("~/"));
            }
        }
    }
}

impl Config {
    /// Common yt-dlp flags shared by every invocation.
    pub fn ytdlp_base_args(&self) -> Vec<String> {
        let mut args = vec!["--no-update".to_string()];
        if let Some(browser) = self.cookies_from_browser.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--cookies-from-browser".to_string());
            args.push(browser.to_string());
        }
        args
    }

    /// Flags only valid for actual media downloads (yt-dlp rejects `--sleep-interval`
    /// on `--flat-playlist` / `--skip-download` calls).
    pub fn ytdlp_download_args(&self) -> Vec<String> {
        let mut args = self.ytdlp_base_args();
        if let Some(secs) = self.ytdlp_sleep.filter(|s| *s > 0.0) {
            args.push("--sleep-interval".to_string());
            args.push(secs.to_string());
        }
        args
    }

    /// Write config back to disk, making paths relative to the config file's
    /// directory when possible so the folder remains portable.
    pub fn save(&self, path: &Path) -> Result<()> {
        let base = path.parent().unwrap_or_else(|| Path::new("."));
        let mut copy = self.clone();
        if let Ok(rel) = copy.db_path.strip_prefix(base) {
            copy.db_path = rel.to_path_buf();
        }
        if let Ok(rel) = copy.clip_dir.strip_prefix(base) {
            copy.clip_dir = rel.to_path_buf();
        }
        for dir in &mut copy.local_files.dirs {
            if let Ok(rel) = dir.strip_prefix(base) {
                *dir = rel.to_path_buf();
            }
        }
        for dir in &mut copy.doc_dirs {
            if let Ok(rel) = dir.strip_prefix(base) {
                *dir = rel.to_path_buf();
            }
        }
        if let Some(model) = &mut copy.local_files.model {
            if let Ok(rel) = model.strip_prefix(base) {
                *model = rel.to_path_buf();
            }
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(&copy)?;
        std::fs::write(path, format!("{}\n", text))
            .with_context(|| format!("writing config {}", path.display()))?;
        Ok(())
    }

    pub fn default_path() -> Result<PathBuf> {
        let dir = dirs::config_dir().context("cannot locate user config dir")?;
        Ok(dir.join("miindex").join("config.json"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_clip_dir_is_movies() {
        let d = default_clip_dir();
        assert!(d.to_string_lossy().contains("Movies"), "got {}", d.display());
        assert!(d.ends_with("Miindex Clips"), "got {}", d.display());
    }

    #[test]
    fn sleep_only_applies_to_downloads() {
        let cfg = Config {
            platforms: default_platforms(),
            channels: vec![],
            playlists: vec![],
            clip_dir: PathBuf::from("clips"),
            db_path: PathBuf::from("db.sqlite"),
            port: 18765,
            max_per_channel: 400,
            cookies_from_browser: Some("chrome".into()),
            ytdlp_sleep: Some(1.5),
            local_files: LocalFilesConfig::default(),
            bookmark_folders: vec![],
            doc_dirs: vec![],
            ytdlp: "yt-dlp".into(),
            ffmpeg: "ffmpeg".into(),
        };
        let base = cfg.ytdlp_base_args();
        let dl = cfg.ytdlp_download_args();
        assert!(base.contains(&"--cookies-from-browser".to_string()));
        assert!(!base.contains(&"--sleep-interval".to_string()));
        assert!(dl.contains(&"--sleep-interval".to_string()));
    }
}
