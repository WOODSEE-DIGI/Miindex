//! Passive capture of posts observed in the browser (e.g. Instagram feed/saved/liked).
//! No API calls, no credential extraction — content only from rendered DOM.

use serde::Deserialize;

use crate::db::{Segment, Video};

#[derive(Debug, Clone, Deserialize)]
pub struct CapturedPost {
    /// Stable post identifier (Instagram shortcode or canonical URL).
    pub id: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub caption: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    /// Collection/category label, e.g. "Feed", "Saved", "Liked".
    #[serde(default)]
    pub source: Option<String>,
    /// Unix timestamp in seconds, if rendered.
    #[serde(default)]
    pub timestamp: Option<i64>,
    #[serde(default)]
    pub image_alt: Option<String>,
    #[serde(default)]
    pub image_url: Option<String>,
}

pub fn build_video(post: &CapturedPost, platform: &str) -> Option<(Video, Vec<Segment>)> {
    let url = post.url.as_deref().map(str::trim).filter(|s| !s.is_empty())?;
    let id = format!("{}-{}", platform.to_lowercase(), post.id.trim());
    if post.id.trim().is_empty() {
        return None;
    }
    let source = post.source.as_deref().unwrap_or("Feed");
    let label = format!("{} / {}", platform, source);
    let author = post.author.as_deref().unwrap_or("").trim();
    let caption = post.caption.as_deref().unwrap_or("").trim();
    let alt = post.image_alt.as_deref().unwrap_or("").trim();
    let readable = if !caption.is_empty() { caption.to_string() } else { alt.to_string() };
    let title = if !author.is_empty() && !readable.is_empty() {
        format!("{} — {}", author, readable.chars().take(100).collect::<String>())
    } else if !readable.is_empty() {
        readable.chars().take(120).collect()
    } else {
        id.clone()
    };
    let mut searchable = format!("{} {} {} {}", author, caption, alt, url)
        .split_whitespace().collect::<Vec<_>>().join(" ");
    if searchable.trim().is_empty() {
        searchable = id.clone();
    }
    let upload_date = post.timestamp.and_then(|t| {
        chrono::DateTime::from_timestamp(t, 0)
            .map(|d| d.format("%Y%m%d").to_string())
    });
    let video = Video {
        video_id: id,
        channel_id: format!("capture_{}", platform.to_lowercase()),
        channel_label: label,
        title,
        description: caption.to_string(),
        tags: String::new(),
        upload_date,
        duration: 0,
        url: url.to_string(),
        transcript_source: Some(format!("capture:{}", platform.to_lowercase())),
        synced_at: String::new(),
    };
    let segment = Segment { start_sec: 0.0, end_sec: 1.0, text: searchable };
    Some((video, vec![segment]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_searchable_instagram_post() {
        let post = CapturedPost {
            id: "CzKExample".into(),
            author: Some("some_creator".into()),
            caption: Some("Ray Dalio on debt cycles".into()),
            url: Some("https://www.instagram.com/p/CzKExample/".into()),
            source: Some("Saved".into()),
            timestamp: Some(1700000000),
            image_alt: None,
            image_url: None,
        };
        let (video, segs) = build_video(&post, "Instagram").unwrap();
        assert_eq!(video.channel_label, "Instagram / Saved");
        assert_eq!(video.video_id, "instagram-CzKExample");
        assert!(segs[0].text.contains("Ray Dalio"));
        assert!(segs[0].text.contains("some_creator"));
        assert_eq!(video.upload_date.as_deref(), Some("20231114"));
    }

    #[test]
    fn rejects_post_without_url() {
        let post = CapturedPost {
            id: "x".into(), author: None, caption: None, url: None,
            source: None, timestamp: None, image_alt: None, image_url: None,
        };
        assert!(build_video(&post, "Instagram").is_none());
    }
}
