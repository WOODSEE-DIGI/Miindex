//! Bulk-fetch page text for indexed bookmarks so their contents are searchable.
//! Only URLs the user explicitly bookmarked are requested; no robots.txt gate,
//! no open-web discovery, no telemetry. Extracted outbound links are stored in
//! `web_links` as the foundation for controlled, trust-seeded expansion.

use anyhow::Result;
use scraper::{Html, Selector};
use std::time::Duration;

use crate::db::{self, WebLinkRecord};

const MAX_BYTES: usize = 5 * 1024 * 1024;
const TIMEOUT_SECS: u64 = 12;
const CONCURRENCY: usize = 12;
const MAX_LINKS_PER_PAGE: usize = 150;

pub struct ExtractedPage {
    pub title: String,
    pub description: String,
    pub author: String,
    pub canonical: String,
    pub text: String,
    pub links: Vec<WebLinkRecord>,
}

/// Skip URLs that are almost never editorial content worth following.
fn skip_href(href: &str) -> bool {
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("mailto:") || lower.starts_with("tel:") || lower.starts_with("javascript:")
        || lower.starts_with("data:") || lower.starts_with("#") {
        return true;
    }
    let path = lower.split("://").nth(1).unwrap_or(&lower)
        .split(['?', '#']).next().unwrap_or("");
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if segments.iter().any(|s| matches!(*s,
        "login" | "signin" | "sign-in" | "logout" | "register" | "signup" | "account"
        | "cart" | "checkout" | "privacy" | "terms" | "cookie" | "cookies" | "contact"
        | "subscribe" | "search" | "tag" | "tags" | "category" | "author" | "calendar"
        | "feed" | "rss" | "wp-json" | "cdn-cgi" | "static" | "assets")) {
        return true;
    }
    if lower.ends_with(".pdf") || lower.ends_with(".jpg") || lower.ends_with(".png")
        || lower.ends_with(".gif") || lower.ends_with(".svg") || lower.ends_with(".mp4")
        || lower.ends_with(".zip") || lower.ends_with(".css") || lower.ends_with(".js") {
        return true;
    }
    false
}

fn extract_page(html: &str, fallback_title: &str, page_url: &str) -> ExtractedPage {
    let doc = Html::parse_document(html);
    let title = doc.select(&Selector::parse("title").unwrap()).next()
        .map(|e| e.text().collect::<String>().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback_title.to_string());
    let description = doc.select(&Selector::parse("meta[name=description]").unwrap()).next()
        .and_then(|e| e.value().attr("content"))
        .unwrap_or("")
        .trim().to_string();
    let author = doc.select(&Selector::parse("meta[name=author]").unwrap()).next()
        .and_then(|e| e.value().attr("content"))
        .unwrap_or("")
        .trim().to_string();
    let canonical = doc.select(&Selector::parse("link[rel=canonical]").unwrap()).next()
        .and_then(|e| e.value().attr("href"))
        .and_then(|h| db::normalise_page_url(h))
        .unwrap_or_else(|| db::normalise_page_url(page_url).unwrap_or_default());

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

    // Extract links from article/main first (body), then remaining content (chrome).
    // Main-body editorial links are higher-trust signals than navigation boilerplate.
    let a_sel = Selector::parse("a[href]").unwrap();
    let body_sel = Selector::parse("article, main, [role=main]").unwrap();
    let mut links: Vec<WebLinkRecord> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    // Only links inside an explicit article/main get `body` status. If the page
    // has no semantic main container (e.g. YouTube's app shell), every link is
    // treated as `chrome` so navigation never masquerades as editorial endorsements.
    let body_root = doc.select(&body_sel).next();
    for (position, use_body) in [("body", body_root.is_some()), ("chrome", false)] {
        let root = if use_body { body_root } else { None };
        let nodes: Box<dyn Iterator<Item = scraper::ElementRef<'_>>> = match root {
            Some(r) => Box::new(r.select(&a_sel)),
            None => Box::new(doc.select(&a_sel)),
        };
        for a in nodes {
            if links.len() >= MAX_LINKS_PER_PAGE { break; }
            let Some(href) = a.value().attr("href") else { continue };
            let rel = a.value().attr("rel").unwrap_or("").to_ascii_lowercase();
            if rel.split_whitespace().any(|r| matches!(r, "nofollow" | "sponsored" | "ugc")) {
                continue;
            }
            let resolved = resolve_href(href, page_url);
            let Some(dst) = resolved else { continue };
            if skip_href(&dst) || seen.contains(&dst) || dst == db::normalise_page_url(page_url).unwrap_or_default() {
                continue;
            }
            seen.insert(dst.clone());
            links.push(WebLinkRecord {
                dst,
                anchor: a.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" "),
                position: position.to_string(),
                rel,
            });
        }
    }

    ExtractedPage { title, description, author, canonical, text, links }
}

fn resolve_href(href: &str, base: &str) -> Option<String> {
    let trimmed = href.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') { return None; }
    let joined = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else if let Ok(u) = reqwest::Url::parse(base) {
        match u.join(trimmed) {
            Ok(j) => j.to_string(),
            Err(_) => return None,
        }
    } else {
        return None;
    };
    db::normalise_page_url(&joined)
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
            let (status, text, page): (String, String, Option<ExtractedPage>) = match fetch_one(&client, &url).await {
                Ok(html) => {
                    let p = extract_page(&html, &title, &url);
                    let mut combined = format!("{} {} {} {} {}", title, p.title, p.description, url, p.text)
                        .split_whitespace().collect::<Vec<_>>().join(" ");
                    if combined.len() > 200_000 {
                        combined.truncate(200_000);
                    }
                    let s = if p.text.is_empty() { "empty" } else { "ok" };
                    (s.to_string(), combined, Some(p))
                }
                Err(e) => (e, String::new(), None),
            };
            (video_id, title, url, status, text, page)
        }));
    }

    let mut results = Vec::new();
    for h in handles {
        if let Ok(r) = h.await { results.push(r); }
    }
    let mut ok = 0usize;
    let mut failed = 0usize;
    let mut conn = db::open(db_path)?;
    for (video_id, title, url, status, text, page) in results {
        let _ = db::set_bookmark_content(&mut conn, &video_id, &text, &status);
        if status == "ok" { ok += 1; } else { failed += 1; }
        if let Some(p) = page {
            // Video watch URLs are already indexed with transcripts; they are not
            // editorial web pages and their app-shell nav links are not trust signals.
            let host = db::web_domain(&url);
            let is_video_page = host.ends_with("youtube.com") && url.contains("/watch");
            if is_video_page { continue; }
            let canonical = if p.canonical.is_empty() { url.clone() } else { p.canonical.clone() };
            let _ = db::save_web_page(
                &mut conn, &url, &canonical, &p.title, &p.description, &p.author,
                &p.text, &status, &p.links,
            );
            let _ = title;
        }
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
        let p = extract_page(html, "Fallback", "https://example.com/story");
        assert_eq!(p.title, "Page Title");
        assert_eq!(p.description, "A short summary");
        assert!(p.text.contains("Peter Costello discussed the Australian Business Number"));
        assert!(!p.text.contains("Navigation noise"));
        assert!(!p.text.contains("Footer noise"));
        assert!(!p.text.contains("var secret"));
    }

    #[test]
    fn extracts_body_vs_chrome_links_and_skips_tracking() {
        let html = r##"<html><head><link rel="canonical" href="https://example.com/story?utm_source=x"></head>
            <body>
              <nav><a href="/about">About</a><a href="https://other.com/nav" rel="nofollow">NoFollow</a></nav>
              <article>
                <a href="/deep-dive?utm_medium=email">Deep dive</a>
                <a href="https://trusted.org/analysis">Analysis</a>
                <a href="#section">Section</a>
              </article>
              <footer><a href="/privacy">Privacy</a></footer>
            </body></html>"##;
        let p = extract_page(html, "T", "https://example.com/story");
        assert_eq!(p.canonical, "https://example.com/story");
        assert!(p.links.iter().any(|l| l.dst == "https://example.com/deep-dive" && l.position == "body"));
        assert!(p.links.iter().any(|l| l.dst == "https://trusted.org/analysis" && l.position == "body"));
        assert!(!p.links.iter().any(|l| l.dst.contains("nofollow") || l.dst == "https://other.com/nav"));
        assert!(!p.links.iter().any(|l| l.dst.ends_with("/privacy")));
        assert!(p.links.iter().any(|l| l.dst.ends_with("/about") && l.position == "chrome"));
        assert!(!p.links.iter().any(|l| l.dst.contains("utm_")));
    }
}
