use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use crate::config::Config;
use crate::db::{Segment, Video};

/// Full metadata + captions from one `yt-dlp` invocation for a single video.
#[derive(Debug, Deserialize)]
pub struct VideoInfo {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub channel_id: Option<String>,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub uploader: Option<String>,
    #[serde(default)]
    pub channel_url: Option<String>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub upload_date: Option<String>,
    #[serde(default)]
    pub timestamp: Option<i64>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
}

/// Minimal subset of `yt-dlp --dump-single-json --flat-playlist` output.
#[derive(Debug, Deserialize)]
pub struct FlatEntry {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub channel_id: Option<String>,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub uploader: Option<String>,
    #[serde(default)]
    pub channel_url: Option<String>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub timestamp: Option<i64>,
    #[serde(default)]
    pub upload_date: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
}

/// Resolve a channel identifier from a flat playlist entry: prefer ` UC...` ID,
/// then extract from `channel_url`, then fall back to an `@handle`.
pub fn entry_channel_id(entry: &FlatEntry) -> Option<String> {
    if let Some(id) = entry.channel_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return Some(id.to_string());
    }
    if let Some(url) = entry.channel_url.as_deref() {
        if let Some(pos) = url.rfind("/channel/") {
            let rest = &url[pos + "/channel/".len()..];
            let id: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
            if id.starts_with("UC") && id.len() >= 20 {
                return Some(id);
            }
        }
    }
    None
}

pub fn entry_channel_label(entry: &FlatEntry) -> Option<String> {
    entry.channel.as_deref()
        .or(entry.uploader.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

/// Resolve a YouTube URL (channel, playlist, @handle, or video) to a canonical
/// source descriptor using one flat yt-dlp call. No API key required.
pub fn resolve_url(cfg: &Config, url: &str) -> Result<serde_json::Value> {
    #[derive(Deserialize)]
    struct Top {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        channel: Option<String>,
        #[serde(default)]
        channel_id: Option<String>,
        #[serde(default)]
        channel_url: Option<String>,
        #[serde(default)]
        uploader: Option<String>,
        #[serde(default)]
        _type: Option<String>,
        #[serde(default)]
        entries: Vec<FlatEntry>,
    }
    let mut args = cfg.ytdlp_base_args();
    args.extend([
        "--flat-playlist".to_string(),
        "--dump-single-json".to_string(),
        "--playlist-end".to_string(),
        "1".to_string(),
        "--no-warnings".to_string(),
        url.to_string(),
    ]);
    let output = Command::new(&cfg.ytdlp)
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .with_context(|| format!("running {}", cfg.ytdlp))?;
    if !output.status.success() {
        bail!("could not resolve URL: {}", String::from_utf8_lossy(&output.stderr).trim());
    }
    let top: Top = serde_json::from_slice(&output.stdout)
        .context("parsing yt-dlp resolution JSON")?;

    let is_playlist = top.id.as_deref().map(|s| s.starts_with("PL") || s.starts_with("UU") || s.starts_with("LL") || s.starts_with("FL") || s.starts_with("RD"))
        .unwrap_or(false) || top.entries.len() > 1;

    if is_playlist {
        let id = top.id.unwrap_or_default();
        return Ok(serde_json::json!({
            "kind": "playlist",
            "id": id,
            "label": top.title.unwrap_or_else(|| id.clone()),
            "url": playlist_url(&id),
        }));
    }

    let first = top.entries.into_iter().next();
    let cid = top.channel_id
        .or_else(|| first.as_ref().and_then(entry_channel_id))
        .or_else(|| top.channel_url.as_deref().and_then(|u| extract_uc_from_url(u)))
        .unwrap_or_default();
    let label = top.channel
        .or(top.uploader)
        .or_else(|| first.as_ref().and_then(entry_channel_label))
        .unwrap_or_default();
    if cid.is_empty() {
        bail!("could not determine channel ID from URL");
    }
    Ok(serde_json::json!({
        "kind": "channel",
        "id": cid,
        "label": label,
        "url": format!("https://www.youtube.com/channel/{}/videos", cid),
    }))
}

fn extract_uc_from_url(url: &str) -> Option<String> {
    let pos = url.rfind("/channel/")?;
    let rest = &url[pos + "/channel/".len()..];
    let id: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    (id.starts_with("UC") && id.len() >= 20).then_some(id)
}

/// Normalize a playlist URL or bare `PL...` ID to a full YouTube playlist URL.
pub fn playlist_url(input: &str) -> String {
    let s = input.trim();
    if s.starts_with("http://") || s.starts_with("https://") {
        s.to_string()
    } else {
        format!("https://www.youtube.com/playlist?list={}", s.trim_start_matches("list="))
    }
}

fn sanitize_stem(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else if ch.is_whitespace() || ch == '/' || ch == '\\' || ch == ':' {
            out.push('_');
        }
    }
    out.trim_matches('_').chars().take(80).collect()
}

/// Discover videos for one channel via its /videos tab. No API key required.
/// `--flat-playlist` avoids downloading any media.
pub fn discover(cfg: &Config, channel_id: &str, label: &str, limit: usize) -> Result<Vec<FlatEntry>> {
    let channel_url = if channel_id.starts_with('@') {
        format!("https://www.youtube.com/{}/videos", channel_id)
    } else if channel_id.starts_with("UC") {
        format!("https://www.youtube.com/channel/{}/videos", channel_id)
    } else {
        format!("https://www.youtube.com/{}/videos", channel_id)
    };
    discover_url(cfg, &channel_url, label, Some(limit))
}

/// Discover videos from an existing YouTube playlist URL or bare `PL...` ID.
/// Pass `None` for `limit` to read the whole playlist.
pub fn discover_playlist(
    cfg: &Config,
    url_or_id: &str,
    label: &str,
    limit: Option<usize>,
) -> Result<Vec<FlatEntry>> {
    discover_url(cfg, &playlist_url(url_or_id), label, limit)
}

fn discover_url(
    cfg: &Config,
    url: &str,
    label: &str,
    limit: Option<usize>,
) -> Result<Vec<FlatEntry>> {
    let mut args = cfg.ytdlp_base_args();
    args.push("--flat-playlist".into());
    args.push("--dump-single-json".into());
    if let Some(n) = limit {
        args.push("--playlist-end".into());
        args.push(n.to_string());
    }
    args.push("--ignore-errors".into());
    args.push(url.to_string());

    let output = Command::new(&cfg.ytdlp)
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .with_context(|| format!("running {} (is yt-dlp installed?)", cfg.ytdlp))?;

    if !output.status.success() {
        bail!(
            "yt-dlp discovery failed for {}: {}",
            label,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }

    #[derive(Deserialize)]
    struct Playlist {
        #[serde(default)]
        entries: Vec<FlatEntry>,
    }
    let playlist: Playlist = serde_json::from_slice(&output.stdout)
        .with_context(|| format!("parsing yt-dlp playlist JSON for {}", label))?;
    Ok(playlist.entries)
}

/// Fetch full metadata and subtitles for one video in a single `yt-dlp` call (no media downloaded).
/// Returns (metadata, reconstructed transcript segments, "manual"|"auto"|"none").
pub fn fetch_details_and_captions(
    cfg: &Config,
    video_id: &str,
    temp_dir: &Path,
) -> Result<(VideoInfo, Vec<Segment>, String)> {
    std::fs::create_dir_all(temp_dir)?;
    let template = temp_dir.join(format!("{}.%(ext)s", video_id));
    let template_str = template.to_string_lossy().to_string();

    let url = format!("https://www.youtube.com/watch?v={}", video_id);

    // yt-dlp suppresses subtitle file writing when --dump-single-json is present,
    // so metadata and captions are two lightweight calls (no media is downloaded).
    let mut meta_args = cfg.ytdlp_base_args();
    meta_args.extend([
        "--skip-download".to_string(),
        "--dump-single-json".to_string(),
        url.clone(),
    ]);
    let meta = Command::new(&cfg.ytdlp)
        .args(&meta_args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .context("running yt-dlp for metadata")?;
    let info: VideoInfo = serde_json::from_slice(&meta.stdout)
        .with_context(|| format!("parsing yt-dlp info for {}", video_id))?;

    // Prefer manual subtitles; fall back to auto-generated English captions.
    let mut sub_args = cfg.ytdlp_base_args();
    sub_args.extend([
        "--skip-download".to_string(),
        "--write-subs".to_string(),
        "--write-auto-subs".to_string(),
        "--sub-langs".to_string(),
        "en.*,en".to_string(),
        "--sub-format".to_string(),
        "vtt".to_string(),
        "--output".to_string(),
        template_str,
        url,
    ]);
    let _subs = Command::new(&cfg.ytdlp)
        .args(&sub_args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .context("running yt-dlp for subtitles")?;

    let mut candidates: Vec<(bool, PathBuf)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(temp_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                if name.starts_with(video_id) && name.ends_with(".vtt") {
                    let manual = !name.contains(".auto.");
                    candidates.push((manual, p));
                }
            }
        }
    }
    candidates.sort_by_key(|(manual, _)| !manual);

    let (segments, source) = match candidates.into_iter().next() {
        Some((manual, path)) => {
            let vtt = std::fs::read_to_string(&path)?;
            let segs = parse_vtt(&vtt);
            let _ = std::fs::remove_file(&path);
            (segs, if manual { "manual" } else { "auto" }.to_string())
        }
        None => (Vec::new(), "none".to_string()),
    };
    Ok((info, segments, source))
}

/// Parse WebVTT cues into coherent, timestamped transcript lines.
/// YouTube auto-captions emit rolling overlapping windows ("A man has been charged with
/// murder after" → "A man has been charged with murder after the discovery..."). We
/// reconstruct full sentences by extending the current line only with the newly revealed
/// suffix, then flush on pauses or when a line grows long enough to be searchable.
pub fn parse_vtt(vtt: &str) -> Vec<Segment> {
    let mut cues: Vec<(f64, f64, String)> = Vec::new();
    let mut lines = vtt.lines().peekable();

    while let Some(line) = lines.next() {
        if !line.contains("-->") {
            continue;
        }
        let mut parts = line.split("-->");
        let start_part = parts.next().unwrap_or("").trim();
        let end_part = parts
            .next()
            .unwrap_or("")
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim();
        let start_sec = match parse_timestamp(start_part) {
            Some(s) => s,
            None => continue,
        };
        let end_sec = parse_timestamp(end_part).unwrap_or(start_sec + 2.0);
        // Skip zero-duration continuation cues (0.01s) that repeat the previous caption.
        if end_sec - start_sec < 0.05 {
            while let Some(next) = lines.peek() {
                if next.trim().is_empty() {
                    lines.next();
                    break;
                }
                lines.next();
            }
            continue;
        }

        // YouTube's VTT cues have two shapes:
        //   1. Rolling window: line 1 = previous caption (context), line 2 = NEW words
        //      carrying word-level <timestamp><c> tags, duration ~2-3s.
        //   2. Zero-duration continuation cue (0.01s) repeating the previous line — discard.
        // Taking only the last non-empty cue line gives clean, non-overlapping speech.
        let mut cue_lines: Vec<String> = Vec::new();
        while let Some(next) = lines.peek() {
            if next.trim().is_empty() {
                lines.next();
                break;
            }
            cue_lines.push(strip_vtt_tags(next));
            lines.next();
        }
        let text = cue_lines
            .into_iter()
            .last()
            .unwrap_or_default()
            .trim()
            .to_string();
        if !text.is_empty() && end_sec - start_sec >= 0.05 {
            cues.push((start_sec, end_sec, text));
        }
    }

    let mut segments: Vec<Segment> = Vec::new();
    let mut cur_start = 0.0;
    let mut cur_end = 0.0;
    let mut cur_text = String::new();

    for (start, end, text) in cues {
        if cur_text.is_empty() {
            cur_start = start;
            cur_end = end;
            cur_text = text;
            continue;
        }
        let suffix = overlap_suffix(&cur_text, &text);
        let gap = start - cur_end;
        let words = cur_text.split_whitespace().count();
        // Flush when a new sentence begins (large gap or no rolling overlap),
        // or when the accumulated line is long enough to be a clean search unit.
        if gap > 1.0 || words >= 30 {
            segments.push(Segment {
                start_sec: cur_start,
                end_sec: cur_end,
                text: cur_text,
            });
            cur_start = start;
            cur_end = end;
            cur_text = text;
        } else {
            cur_end = end;
            if !suffix.is_empty() {
                cur_text.push(' ');
                cur_text.push_str(&suffix);
            } else {
                cur_text.push(' ');
                cur_text.push_str(&text);
            }
        }
    }
    if !cur_text.is_empty() {
        segments.push(Segment {
            start_sec: cur_start,
            end_sec: cur_end,
            text: cur_text,
        });
    }
    // Collapse consecutive identical lines (some auto-caption tracks repeat).
    segments.dedup_by(|a, b| a.text == b.text);
    segments
}

/// Given prev="A man has been charged with murder after" and next="A man has been
/// charged with murder after the discovery of", return "the discovery of".
fn overlap_suffix(prev: &str, next: &str) -> String {
    let p: Vec<&str> = prev.split_whitespace().collect();
    let n: Vec<&str> = next.split_whitespace().collect();
    if p.is_empty() || n.is_empty() {
        return next.to_string();
    }
    // Try longest common word overlap of prev's tail with next's head.
    let max = p.len().min(n.len()).min(12);
    for k in (1..=max).rev() {
        if p[p.len() - k..] == n[..k] {
            return n[k..].join(" ");
        }
    }
    // If next is fully contained in prev, there is nothing new.
    if next.len() <= prev.len() && prev.to_lowercase().contains(&next.to_lowercase()) {
        return String::new();
    }
    next.to_string()
}

fn strip_vtt_tags(line: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in line.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace(">>", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_timestamp(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    let mut secs = 0.0;
    for p in parts {
        secs = secs * 60.0 + p.replace(',', ".").parse::<f64>().ok()?;
    }
    Some(secs)
}

pub fn build_video(
    _cfg: &Config,
    id: &str,
    title: Option<&str>,
    channel_id: Option<&str>,
    channel_label: &str,
    upload_date: Option<&str>,
    duration: Option<f64>,
    description: Option<&str>,
    tags: Option<&[String]>,
    transcript_source: Option<String>,
) -> Video {
    let date = upload_date.map(|d| d.to_string());
    Video {
        video_id: id.to_string(),
        channel_id: channel_id.unwrap_or("").to_string(),
        channel_label: channel_label.to_string(),
        title: title.unwrap_or("(untitled)").to_string(),
        description: description.unwrap_or("").to_string(),
        tags: tags.map(|t| t.join(", ")).unwrap_or_default(),
        upload_date: date,
        duration: duration.unwrap_or(0.0) as i64,
        url: format!("https://www.youtube.com/watch?v={}", id),
        transcript_source,
        synced_at: String::new(),
    }
}

/// Download just the requested segment as an H.264/AAC MP4, plus timestamped transcript
/// and a citation JSON sidecar. Returns the stem of the written files.
/// Turn multi-line yt-dlp stderr into one short, actionable error message.
pub fn friendly_ytdlp_error(stderr: &str) -> String {
    let low = stderr.to_ascii_lowercase();
    if low.contains("cookies are no longer valid") || low.contains("sign in to confirm") || low.contains("not a bot") {
        return "YouTube rejected the browser cookies (bot check or rotated cookies). \
                Re-open the YouTube tab in Chrome so cookies refresh, or set \
                \"cookies_from_browser\": \"chrome\" in config, then retry.".into();
    }
    if low.contains("http error 403") || low.contains("403 forbidden") {
        return "YouTube returned 403. Refresh YouTube in Chrome, then retry.".into();
    }
    if low.contains("unable to download video data") || low.contains("timed out") {
        return "YouTube download timed out or was interrupted — retry in a moment.".into();
    }
    if low.contains("requested format is not available") {
        return "No matching video/audio format for this section — retry with a slightly wider range.".into();
    }
    let last = stderr.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("WARNING:") && !l.contains("github.com/yt-dlp"))
        .last()
        .unwrap_or("yt-dlp failed");
    format!("Clip download failed: {}", last.chars().take(220).collect::<String>())
}

pub fn grab_clip(
    cfg: &Config,
    video: &Video,
    segments: &[Segment],
    start: f64,
    end: f64,
) -> Result<PathBuf> {
    if end <= start {
        bail!("end must be greater than start");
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

    let section = format!("*{:.3}-{:.3}", start, end);
    let mut grab_args = cfg.ytdlp_download_args();
    grab_args.extend([
        "--force-overwrites".to_string(),
        "--download-sections".to_string(),
        section,
        "--force-keyframes-at-cuts".to_string(),
        "-f".to_string(),
        "bv*[height<=1080]+ba/b[height<=1080]/best".to_string(),
        "--merge-output-format".to_string(),
        "mp4".to_string(),
        "--no-playlist".to_string(),
        "--output".to_string(),
        cfg.clip_dir.join(format!("{}.%(ext)s", stem)).to_string_lossy().into_owned(),
        video.url.clone(),
    ]);
    let output = Command::new(&cfg.ytdlp)
        .args(&grab_args)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .context("running yt-dlp for clip")?;

    if !output.status.success() {
        bail!("{}", friendly_ytdlp_error(&String::from_utf8_lossy(&output.stderr)));
    }

    // Normalise to H.264/AAC MP4 for DaVinci Resolve compatibility.
    let raw_candidates = ["webm", "mkv", "mp4"]
        .iter()
        .map(|ext| cfg.clip_dir.join(format!("{}.{}", stem, ext)))
        .find(|p| p.exists() && p != &mp4);
    if let Some(raw) = raw_candidates {
        let conv = Command::new(&cfg.ffmpeg)
            .args([
                "-y",
                "-loglevel",
                "error",
                "-i",
                &raw.to_string_lossy(),
                "-c:v",
                "libx264",
                "-preset",
                "medium",
                "-crf",
                "20",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-movflags",
                "+faststart",
                &mp4.to_string_lossy(),
            ])
            .output()
            .context("running ffmpeg")?;
        if !conv.status.success() {
            bail!("ffmpeg conversion failed: {}", String::from_utf8_lossy(&conv.stderr));
        }
        let _ = std::fs::remove_file(raw);
    }

    let clipped: Vec<Segment> = segments
        .iter()
        .filter(|s| s.end_sec > start && s.start_sec < end)
        .map(|s| Segment {
            start_sec: s.start_sec.max(start),
            end_sec: s.end_sec.min(end),
            text: s.text.clone(),
        })
        .collect();
    let transcript_text = clipped
        .iter()
        .map(|s| format!("[{:02}:{:02}] {}", s.start_sec as i64 / 60, s.start_sec as i64 % 60, s.text))
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(&txt, format!("{}\n{}\n\n{}\n", video.title, video.url, transcript_text))?;

    let citation = serde_json::json!({
        "source_url": video.url,
        "clip_url": format!("{}&t={}s", video.url, start as i64),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(channel_id: Option<&str>, channel_url: Option<&str>, channel: Option<&str>, uploader: Option<&str>) -> FlatEntry {
        FlatEntry {
            id: "abc123".into(),
            title: None,
            channel_id: channel_id.map(str::to_string),
            channel: channel.map(str::to_string),
            uploader: uploader.map(str::to_string),
            channel_url: channel_url.map(str::to_string),
            duration: None,
            timestamp: None,
            upload_date: None,
            description: None,
            tags: None,
        }
    }

    #[test]
    fn channel_id_prefers_explicit_field() {
        let e = entry(Some("UCaaaaaaaaaaaaaaaaaaaaaa"), Some("https://www.youtube.com/channel/UCbbbbbbbbbbbbbbbbbbbbbb"), None, None);
        assert_eq!(entry_channel_id(&e).as_deref(), Some("UCaaaaaaaaaaaaaaaaaaaaaa"));
    }

    #[test]
    fn channel_id_falls_back_to_channel_url() {
        let e = entry(None, Some("https://www.youtube.com/channel/UCbbbbbbbbbbbbbbbbbbbbbb/videos"), None, None);
        assert_eq!(entry_channel_id(&e).as_deref(), Some("UCbbbbbbbbbbbbbbbbbbbbbb"));
    }

    #[test]
    fn channel_id_none_for_handle_only_entry() {
        let e = entry(None, Some("https://www.youtube.com/@smallcreator"), Some("Small Creator"), None);
        assert_eq!(entry_channel_id(&e), None);
        assert_eq!(entry_channel_label(&e).as_deref(), Some("Small Creator"));
    }

    #[test]
    fn channel_label_falls_back_to_uploader() {
        let e = entry(None, None, None, Some("Uploader Name"));
        assert_eq!(entry_channel_label(&e).as_deref(), Some("Uploader Name"));
    }

    #[test]
    fn playlist_url_accepts_id_and_full_url() {
        assert_eq!(playlist_url("PL12345"), "https://www.youtube.com/playlist?list=PL12345");
        assert_eq!(playlist_url("list=PL12345"), "https://www.youtube.com/playlist?list=PL12345");
        let full = "https://www.youtube.com/playlist?list=PL12345&si=xyz";
        assert_eq!(playlist_url(full), full);
    }
}

