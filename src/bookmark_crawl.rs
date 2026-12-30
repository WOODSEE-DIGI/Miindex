//! Bulk-fetch page text for indexed bookmarks so their contents are searchable.
//! Only URLs the user explicitly bookmarked are requested; no robots.txt gate,
//! no open-web discovery, no telemetry.

use anyhow::Result;
use scraper::{Html, Selector};
use std::time::Duration;

use crate::db;

const MAX_BYTES: usize = 5 * 1024 * 1024;
const TIMEOUT_SECS: u64 = 12;
const CONCURRENCY: usize = 12;

fn extract_text(html: &str, fallback_title: &str) -> (String, String, String) {
    let doc = Html::parse_document(html);
    let title = doc.select(&Selector::parse("title").unwrap()).next()
        .map(|e| e.text().collect::<String>().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback_title.to_string());
    let description = doc.select(&Selector::parse("meta[name=description]").unwrap()).next()
        .and_then(|e| e.value().attr("content"))
        .unwrap_or("")
        .trim().to_string();

    let remove_sel = Selector::parse("script, style, nav, footer, header, aside, noscript, svg, iframe, template").unwrap();
    let mut text = String::new();
    fn walk(node: ego_tree::NodeRef<'_, scraper::Node>, skip: &Selector, out: &mut String) {
        if let Some(el) = scraper::ElementRef::wrap(node) {
            if skip.matches(&el) { return; }
        }
        if let Some(t) = node.value().as_text() {
            let s = t.text.trim();
            if !s.is_empty() {
                out.push_str(s);
                out.push(' ');
            }
        }
        for child in node.children() { walk(child, skip, out); }
    }
    walk(doc.tree.root(), &remove_sel, &mut text);
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (title, description, text)
}

async fn fetch_one(client: &reqwest::Client, url: &str) -> Result<String, String> {
    let resp = client.get(url).send().await.map_err(|e| {
        if e.is_timeout() { "timeout".to_string() } else { format!("error: {}", e) }
    })?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("http_{}", status.as_u16()));
    }
    let ct = resp.headers().get("content-type")
        .and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    if !ct.contains("text/html") && !ct.contains("application/xhtml") && !ct.is_empty() {
        return Err(format!("non_html:{}", ct.split(';').next().unwrap_or("")));
    }
    let bytes = resp.bytes().await.map_err(|e| format!("error: {}", e))?;
    if bytes.len() > MAX_BYTES {
        return Err("too_large".into());
    }
    let html = String::from_utf8_lossy(&bytes);
    let _ = status;
    let _ = ct;
    Ok(html.into_owned())
}

/// Crawl all indexed bookmarks that haven't been fetched yet (or all if `full`).
pub async fn crawl_bookmarks(db_path: &std::path::Path, full: bool, limit: Option<usize>) -> Result<serde_json::Value> {
    let items: Vec<(String, String, String)> = {
        let conn = db::open(db_path)?;
        let mut stmt = conn.prepare(
            "SELECT v.video_id, v.title, v.url FROM videos v
             WHERE v.channel_id = 'bookmarks'
               AND (?1 OR NOT EXISTS (SELECT 1 FROM bookmark_crawl_state c WHERE c.video_id = v.video_id))
             ORDER BY v.title",
        )?;
        stmt.query_map([full], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let items = match limit {
        Some(n) => items.into_iter().take(n).collect(),
        None => items,
    };

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(TIMEOUT_SECS))
        .user_agent("Mozilla/5.0 (compatible; Miindex/0.2; +local personal bookmark indexer)")
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()?;

    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(CONCURRENCY));
    let mut handles = Vec::new();
    for (video_id, title, url) in items {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            continue;
        }
        let client = client.clone();
        let sem = sem.clone();
        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire().await.unwrap();
            let (status, text): (String, String) = match fetch_one(&client, &url).await {
                Ok(html) => {
                    let (page_title, desc, body) = extract_text(&html, &title);
                    let mut combined = format!("{} {} {} {} {}", title, page_title, desc, url, body)
                        .split_whitespace().collect::<Vec<_>>().join(" ");
                    if combined.len() > 200_000 {
                        combined.truncate(200_000);
                    }
                    let s = if body.is_empty() { "empty" } else { "ok" };
                    (s.to_string(), combined)
                }
                Err(e) => (e, String::new()),
            };
            (video_id, status, text)
        }));
    }

    let mut results = Vec::new();
    for h in handles {
        if let Ok(r) = h.await { results.push(r); }
    }
    let mut ok = 0usize;
    let mut failed = 0usize;
    let mut conn = db::open(db_path)?;
    for (video_id, status, text) in results {
        if status == "ok" { ok += 1; } else { failed += 1; }
        let _ = db::set_bookmark_content(&mut conn, &video_id, &text, &status);
    }
    let stats = db::bookmark_crawl_stats(&conn)?;
    Ok(serde_json::json!({"ok": ok, "failed": failed, "stats": stats}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_title_description_and_body_without_boilerplate() {
        let html = r#"<html><head><title>Page Title</title>
            <meta name="description" content="A short summary"></head>
            <body><nav>Navigation noise</nav><article><h1>Real Content</h1>
            <p>Peter Costello discussed the Australian Business Number.</p></article>
            <script>var secret = 1;</script><footer>Footer noise</footer></body></html>"#;
        let (title, desc, text) = extract_text(html, "Fallback");
        assert_eq!(title, "Page Title");
        assert_eq!(desc, "A short summary");
        assert!(text.contains("Peter Costello discussed the Australian Business Number"));
        assert!(!text.contains("Navigation noise"));
        assert!(!text.contains("Footer noise"));
        assert!(!text.contains("var secret"));
    }
}
