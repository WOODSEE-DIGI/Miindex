//! Index selected Chrome/Edge/Brave bookmark folders into the same FTS5 index.

use serde::Deserialize;
use std::hash::{Hash, Hasher};

use crate::db::{Segment, Video};

#[derive(Debug, Clone, Deserialize)]
pub struct BookmarkNode {
    /// Chrome bookmark folder ID (used by the extension to persist selection).
    #[allow(dead_code)]
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub children: Vec<BookmarkNode>,
}

pub fn bookmark_id(url: &str) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut hasher);
    format!("bm-{:016x}", hasher.finish())
}

/// Flatten a bookmark folder tree, producing (folder_path, title, url) triples.
pub fn flatten(node: &BookmarkNode, path: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let here = match (path, node.title.as_deref().map(str::trim).filter(|s| !s.is_empty())) {
        ("", Some(t)) => t.to_string(),
        (p, Some(t)) => format!("{} / {}", p, t),
        (p, None) => p.to_string(),
    };
    for child in &node.children {
        if child.url.as_deref().map(|u| !u.is_empty()).unwrap_or(false) {
            out.push((
                if here.is_empty() { "Bookmarks".into() } else { here.clone() },
                child.title.clone().unwrap_or_default(),
                child.url.clone().unwrap_or_default(),
            ));
        }
        if !child.children.is_empty() {
            out.extend(flatten(child, &here));
        }
    }
    out
}

pub fn build_video(folder_path: &str, title: &str, url: &str) -> (Video, Vec<Segment>) {
    let id = bookmark_id(url);
    let title = if title.trim().is_empty() { url.to_string() } else { title.to_string() };
    let text = format!("{} {}", title, url);
    let video = Video {
        video_id: id,
        channel_id: "bookmarks".into(),
        channel_label: folder_path.to_string(),
        title: title.clone(),
        description: url.to_string(),
        tags: String::new(),
        upload_date: None,
        duration: 0,
        url: url.to_string(),
        transcript_source: Some("bookmark".into()),
        synced_at: String::new(),
    };
    let segment = Segment {
        start_sec: 0.0,
        end_sec: 1.0,
        text,
    };
    (video, vec![segment])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> BookmarkNode {
        BookmarkNode {
            id: Some("1".into()),
            title: Some("Bookmarks bar".into()),
            url: None,
            children: vec![
                BookmarkNode { id: None, title: Some("RFI".into()), url: Some("https://rfi.example".into()), children: vec![] },
                BookmarkNode {
                    id: Some("2".into()), title: Some("Research".into()), url: None,
                    children: vec![BookmarkNode { id: None, title: Some("Paper".into()), url: Some("https://paper.example".into()), children: vec![] }],
                },
            ],
        }
    }

    #[test]
    fn flattens_folder_tree_with_paths() {
        let items = flatten(&sample(), "");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].0, "Bookmarks bar");
        assert_eq!(items[1].0, "Bookmarks bar / Research");
        assert_eq!(items[1].1, "Paper");
    }

    #[test]
    fn bookmark_id_is_stable() {
        assert_eq!(bookmark_id("https://example.com"), bookmark_id("https://example.com"));
        assert!(bookmark_id("https://example.com").starts_with("bm-"));
    }
}
