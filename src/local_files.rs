use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::config::LocalFilesConfig;
use crate::db::{Segment, Video};

/// Optional sidecar `<media>.meta.json` supplying archival provenance.
#[derive(Debug, Default, Deserialize)]
pub struct LocalMeta {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub channel_label: Option<String>,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub upload_date: Option<String>,
    #[serde(default)]
    pub duration: Option<i64>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WhisperJson {
    #[serde(default)]
    transcription: Vec<WhisperCue>,
}

#[derive(Debug, Deserialize)]
struct WhisperCue {
    #[serde(default)]
    timestamps: WhisperTimestamps,
    #[serde(default)]
    text: String,
}

#[derive(Debug, Default, Deserialize)]
struct WhisperTimestamps {
    #[serde(default)]
    from: String,
    #[serde(default)]
    to: String,
}

/// Deterministic ID for a local file path, so repeated syncs are idempotent.
pub fn local_video_id(path: &Path) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.to_string_lossy().hash(&mut hasher);
    format!("local-{:016x}", hasher.finish())
}

/// Recursively collect media files with supported extensions, sorted by path.
pub fn scan_dirs(cfg: &LocalFilesConfig) -> Result<Vec<PathBuf>> {
    let exts: Vec<String> = cfg.extensions.iter()
        .map(|e| e.trim_start_matches('.').to_ascii_lowercase())
        .collect();
    let mut files = Vec::new();
    for dir in &cfg.dirs {
        if !dir.exists() {
            tracing::warn!("local_files dir missing: {}", dir.display());
            continue;
        }
        collect_recursive(dir, &exts, &mut files, 0)?;
    }
    files.sort();
    files.dedup();
    Ok(files)
}

fn collect_recursive(dir: &Path, exts: &[String], out: &mut Vec<PathBuf>, depth: usize) -> Result<()> {
    if depth > 6 {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_recursive(&path, exts, out, depth + 1)?;
        } else if path.is_file() {
            let ext = path.extension().and_then(|e| e.to_str())
                .unwrap_or("").to_ascii_lowercase();
            if exts.iter().any(|e| *e == ext) {
                out.push(path);
            }
        }
    }
    Ok(())
}

/// Parse whisper.cpp `"00:00:12.340"` (or `"12.340"`) timestamps into seconds.
fn parse_ts(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.trim().split(':').collect();
    if parts.is_empty() {
        return None;
    }
    let mut secs = 0.0;
    for p in parts {
        secs = secs * 60.0 + p.replace(',', ".").parse::<f64>().ok()?;
    }
    Some(secs)
}

/// Convert whisper cues into ~10-20s coherent searchable segments.
pub fn group_cues(cues: Vec<(f64, f64, String)>) -> Vec<Segment> {
    let mut out: Vec<Segment> = Vec::new();
    let mut cur_start = 0.0;
    let mut cur_end = 0.0;
    let mut words: Vec<String> = Vec::new();

    for (start, end, text) in cues {
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        if words.is_empty() {
            cur_start = start;
        } else if start - cur_end > 1.2 || (end - cur_start) > 18.0 {
            flush(&mut out, cur_start, cur_end, &mut words);
            cur_start = start;
        }
        cur_end = end.max(cur_end);
        words.push(text.to_string());
    }
    flush(&mut out, cur_start, cur_end, &mut words);
    out
}

fn flush(out: &mut Vec<Segment>, start: f64, end: f64, words: &mut Vec<String>) {
    if words.is_empty() {
        return;
    }
    let text = words.join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
    if !text.is_empty() {
        out.push(Segment { start_sec: start, end_sec: end.max(start + 0.1), text });
    }
    words.clear();
}

fn probe_duration(ffmpeg: &str, path: &Path) -> i64 {
    let ffprobe = ffmpeg.replace("ffmpeg", "ffprobe");
    Command::new(&ffprobe)
        .args(["-v", "error", "-show_entries", "format=duration",
               "-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(path)
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<f64>().ok())
        .map(|d| d as i64)
        .unwrap_or(0)
}

/// Transcribe one local media file on-device with whisper.cpp and build a Video record.
pub fn index_file(
    cfg: &LocalFilesConfig,
    ffmpeg: &str,
    path: &Path,
    temp_dir: &Path,
) -> Result<(Video, Vec<Segment>)> {
    let model = cfg.model.as_deref().context("local_files.model is not configured")?;
    let abs = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let video_id = local_video_id(&abs);
    let stem = abs.file_stem().and_then(|s| s.to_str()).unwrap_or("(untitled)");

    let meta_path = abs.with_extension("meta.json");
    let meta: LocalMeta = std::fs::read_to_string(&meta_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    std::fs::create_dir_all(temp_dir)?;
    let wav = temp_dir.join(format!("{}.wav", video_id));
    let wav_result = Command::new(ffmpeg)
        .args(["-y", "-loglevel", "error", "-i"])
        .arg(&abs)
        .args(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
        .arg(&wav)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .context("running ffmpeg to extract audio")?;
    if !wav_result.status.success() {
        bail!("ffmpeg audio extraction failed for {}: {}",
              abs.display(), String::from_utf8_lossy(&wav_result.stderr).trim());
    }

    let json_out = Command::new(&cfg.whisper_cli)
        .args(["-m"])
        .arg(model)
        .arg("-f")
        .arg(&wav)
        .args(["-l", &cfg.language, "-oj"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .with_context(|| format!("running {} (is whisper-cli installed?)", cfg.whisper_cli))?;
    let _ = std::fs::remove_file(&wav);
    if !json_out.status.success() {
        bail!("whisper transcription failed for {}: {}",
              abs.display(), String::from_utf8_lossy(&json_out.stderr).trim());
    }
    let json_path = temp_dir.join(format!("{}.wav.json", video_id));
    let parsed: WhisperJson = serde_json::from_slice(
        &std::fs::read(&json_path).with_context(|| "reading whisper JSON output")?
    ).context("parsing whisper JSON")?;
    let _ = std::fs::remove_file(&json_path);

    let cues: Vec<(f64, f64, String)> = parsed.transcription.into_iter().filter_map(|c| {
        let from = parse_ts(&c.timestamps.from)?;
        let to = parse_ts(&c.timestamps.to).unwrap_or(from + 1.0);
        let text = c.text.trim().trim_matches('[').trim_matches(']').to_string();
        Some((from, to, text))
    }).collect();
    let segments = group_cues(cues);
    let source = if segments.is_empty() { "none" } else { "whisper" };

    let title = meta.title.unwrap_or_else(|| stem.replace('_', " "));
    let channel_label = meta.channel_label.unwrap_or_else(|| "Local archive".into());
    let source_url = meta.source_url.unwrap_or_else(|| format!("file://{}", abs.display()));
    let duration = meta.duration.unwrap_or_else(|| probe_duration(ffmpeg, &abs));

    let video = Video {
        video_id,
        channel_id: "local".into(),
        channel_label,
        title,
        description: meta.description.unwrap_or_default(),
        tags: String::new(),
        upload_date: meta.upload_date,
        duration,
        url: source_url,
        transcript_source: Some(source.into()),
        synced_at: String::new(),
    };
    Ok((video, segments))
}

/// Cut a local archival media segment with ffmpeg and write the same transcript +
/// citation JSON sidecars as YouTube grabs.
pub fn grab_clip(
    cfg: &crate::config::Config,
    video: &Video,
    segments: &[Segment],
    start: f64,
    end: f64,
) -> Result<PathBuf> {
    if end <= start {
        bail!("end must be greater than start");
    }
    let source = video.url.strip_prefix("file://").unwrap_or(&video.url);
    let source_path = Path::new(source);
    if !source_path.exists() {
        bail!("local source file no longer exists: {}", source);
    }
    std::fs::create_dir_all(&cfg.clip_dir)?;
    let stem = format!(
        "{}_{}-{}_{}",
        video.video_id,
        start as i64,
        end as i64,
        sanitize_stem(&video.title)
    );
    let mp4 = cfg.clip_dir.join(format!("{}.mp4", stem));
    let txt = cfg.clip_dir.join(format!("{}.transcript.txt", stem));
    let json = cfg.clip_dir.join(format!("{}.citation.json", stem));

    let cut = Command::new(&cfg.ffmpeg)
        .args(["-y", "-loglevel", "error", "-ss", &start.to_string(), "-i"])
        .arg(source_path)
        .args(["-t", &(end - start).to_string(), "-c:v", "libx264", "-preset", "medium",
               "-crf", "20", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"])
        .arg(&mp4)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .context("running ffmpeg for local clip")?;
    if !cut.status.success() {
        bail!("ffmpeg local clip failed: {}", String::from_utf8_lossy(&cut.stderr).trim());
    }

    let clipped: Vec<Segment> = segments.iter()
        .filter(|s| s.end_sec > start && s.start_sec < end)
        .map(|s| Segment {
            start_sec: s.start_sec.max(start),
            end_sec: s.end_sec.min(end),
            text: s.text.clone(),
        })
        .collect();
    let transcript_text = clipped.iter()
        .map(|s| format!("[{:02}:{:02}] {}", s.start_sec as i64 / 60, s.start_sec as i64 % 60, s.text))
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(&txt, format!(
        "{}\n{}\n\n{}\n",
        video.title, video.url, transcript_text
    ))?;
    let citation = serde_json::json!({
        "source_url": video.url,
        "clip_url": format!("file://{}&t={}s", source, start as i64),
        "channel": video.channel_label,
        "channel_id": video.channel_id,
        "title": video.title,
        "upload_date": video.upload_date,
        "clip_start_sec": start,
        "clip_end_sec": end,
        "transcript_source": video.transcript_source,
        "clip_file": mp4.file_name().unwrap_or_default().to_string_lossy(),
        "transcript_file": txt.file_name().unwrap_or_default().to_string_lossy(),
        "transcript_excerpt": clipped,
        "exported_at": chrono::Utc::now().to_rfc3339(),
        "note": "Short attributed excerpt for criticism/commentary; verify wording against source before publishing."
    });
    std::fs::write(&json, serde_json::to_string_pretty(&citation)?)?;
    Ok(cfg.clip_dir.join(stem))
}

fn sanitize_stem(s: &str) -> String {
    let out: String = s.chars().map(|c| {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c }
        else if c.is_whitespace() || "/\\:".contains(c) { '_' }
        else { '_' }
    }).collect();
    out.trim_matches('_').chars().take(80).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_whisper_timestamps() {
        assert_eq!(parse_ts("00:01:23.500"), Some(83.5));
        assert_eq!(parse_ts("00:12.250"), Some(12.25));
        assert_eq!(parse_ts("9.750"), Some(9.75));
        assert_eq!(parse_ts("00:00:04,520"), Some(4.52));
        assert_eq!(parse_ts(""), None);
    }

    #[test]
    fn groups_cues_into_coherent_segments() {
        let cues = vec![
            (0.0, 2.0, "Peter Costello said".into()),
            (2.0, 4.0, "the ABN would simplify".into()),
            (4.0, 6.0, "tax for sole traders".into()),
            (30.0, 32.0, "A later separate point".into()),
        ];
        let segs = group_cues(cues);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].text, "Peter Costello said the ABN would simplify tax for sole traders");
        assert_eq!(segs[0].start_sec, 0.0);
        assert_eq!(segs[1].start_sec, 30.0);
    }

    #[test]
    fn local_id_is_stable() {
        let a = local_video_id(Path::new("/tmp/archive/costello_1998.mp4"));
        let b = local_video_id(Path::new("/tmp/archive/costello_1998.mp4"));
        assert_eq!(a, b);
        assert!(a.starts_with("local-"));
    }
}
