//! Index local notes and documents (.md, .txt, .html, .pdf) into the same FTS5 DB.
//! No scraping, no network, no transcription — direct local text extraction.

use anyhow::Result;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::db::{Segment, Video};

const SUPPORTED: &[&str] = &["md", "markdown", "txt", "html", "htm", "pdf"];
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
const CHUNK_CHARS: usize = 1800;

pub fn doc_id(path: &Path) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.to_string_lossy().hash(&mut hasher);
    format!("doc-{:016x}", hasher.finish())
}

fn scan_dir(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) -> Result<()> {
    if depth > 8 { return Ok(()); }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.starts_with('.') { continue; }
            scan_dir(&path, out, depth + 1)?;
        } else if path.is_file() {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            if SUPPORTED.contains(&ext.as_str()) {
                let meta = std::fs::metadata(&path)?;
                if meta.len() <= MAX_FILE_BYTES {
                    out.push(path);
                }
            }
        }
    }
    Ok(())
}

pub fn scan_dirs(dirs: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for dir in dirs {
        if !dir.exists() {
            tracing::warn!("doc_dirs folder missing: {}", dir.display());
            continue;
        }
        scan_dir(dir, &mut files, 0)?;
    }
    files.sort();
    files.dedup();
    Ok(files)
}

fn strip_markdown(s: &str) -> String {
    // Lightweight cleanup: drop markdown link syntax, code fences, image tags.
    let mut out = String::with_capacity(s.len());
    let mut in_code = false;
    for line in s.lines() {
        let t = line.trim();
        if t.starts_with("```") { in_code = !in_code; continue; }
        if in_code || t.starts_with("![](") { continue; }
        out.push_str(t);
        out.push('\n');
    }
    // Remove simple [text](url) wrappers keeping the text.
    let mut clean = String::with_capacity(out.len());
    let bytes = out.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some(close) = out[i + 1..].find("](") {
                let text_start = i + 1;
                let text_end = i + 1 + close;
                if let Some(url_end) = out[text_end + 2..].find(')') {
                    clean.push_str(&out[text_start..text_end]);
                    i = text_end + 2 + url_end + 1;
                    continue;
                }
            }
        }
        let ch = out[i..].chars().next().unwrap();
        clean.push(ch);
        i += ch.len_utf8();
    }
    clean.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extract_text(path: &Path) -> Option<String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "pdf" => {
            let path = path.to_path_buf();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(Command::new("pdftotext")
                    .arg("-layout").arg(&path).arg("-")
                    .stdout(Stdio::piped()).stderr(Stdio::null())
                    .output());
            });
            match rx.recv_timeout(std::time::Duration::from_secs(8)) {
                Ok(Ok(out)) if out.status.success() => Some(String::from_utf8_lossy(&out.stdout).into_owned()),
                _ => None, // timeout or failure — skip this PDF
            }
        }
        "html" | "htm" => {
            let raw = std::fs::read_to_string(path).ok()?;
            // Strip tags crudely; scraper is already a dependency if needed later.
            let mut text = String::new();
            let mut in_tag = false;
            for ch in raw.chars() {
                match ch {
                    '<' => in_tag = true,
                    '>' => in_tag = false,
                    _ if !in_tag => text.push(ch),
                    _ => {}
                }
            }
            Some(text)
        }
        _ => std::fs::read_to_string(path).ok(),
    }
}

fn chunk_text(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut chunks = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let end = (start + CHUNK_CHARS).min(chars.len());
        let slice: String = chars[start..end].iter().collect();
        let trimmed = slice.trim();
        if !trimmed.is_empty() { chunks.push(trimmed.to_string()); }
        start = end;
    }
    chunks
}

pub fn index_file(path: &Path, root: &Path) -> Option<(Video, Vec<Segment>)> {
    let abs = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let raw = extract_text(&abs)?;
    let title = abs.file_stem().and_then(|s| s.to_str()).unwrap_or("(untitled)")
        .replace('_', " ");
    let folder = abs.parent()
        .and_then(|p| p.strip_prefix(root).ok())
        .map(|rel| rel.to_string_lossy().replace('/', " / "))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Notes".into());
    let text = if path.extension().and_then(|e| e.to_str()).unwrap_or("").eq_ignore_ascii_case("md") {
        strip_markdown(&raw)
    } else {
        raw.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let chunks = chunk_text(&text);
    if chunks.is_empty() { return None; }
    let segments = chunks.into_iter().enumerate().map(|(i, c)| Segment {
        start_sec: i as f64,
        end_sec: (i + 1) as f64,
        text: format!("{} {}", title, c),
    }).collect();
    let video = Video {
        video_id: doc_id(&abs),
        channel_id: "documents".into(),
        channel_label: format!("Notes / {}", folder),
        title,
        description: String::new(),
        tags: String::new(),
        upload_date: None,
        duration: 0,
        url: format!("file://{}", abs.display()),
        transcript_source: Some("notes".into()),
        synced_at: String::new(),
    };
    Some((video, segments))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_markdown_links() {
        let s = "See [Costello speech](https://example.com/costello) and ![img](x.png)\n```\ncode\n```";
        let clean = strip_markdown(s);
        assert!(clean.contains("Costello speech"));
        assert!(!clean.contains("https://example.com"));
        assert!(!clean.contains("code"));
    }

    #[test]
    fn chunks_long_text() {
        let text = "a ".repeat(2000);
        let c = chunk_text(&text);
        assert!(c.len() >= 2);
        assert_eq!(c.join(" ").chars().count(), text.trim().chars().count());
    }
}
