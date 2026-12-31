use anyhow::{Context, Result};
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Video {
    pub video_id: String,
    pub channel_id: String,
    pub channel_label: String,
    pub title: String,
    pub description: String,
    pub tags: String,
    pub upload_date: Option<String>,
    pub duration: i64,
    pub url: String,
    pub transcript_source: Option<String>,
    pub synced_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Segment {
    pub start_sec: f64,
    pub end_sec: f64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub video_id: String,
    pub channel_id: String,
    pub channel_label: String,
    pub source_type: String,
    pub title: String,
    pub upload_date: Option<String>,
    pub duration: i64,
    pub start_sec: f64,
    pub end_sec: f64,
    pub snippet: String,
    pub url: String,
    pub score: f64,
    #[serde(default)]
    pub thumb_url: Option<String>,
}

pub fn open(path: &std::path::Path) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA foreign_keys = ON;

        CREATE TABLE IF NOT EXISTS videos (
            video_id TEXT PRIMARY KEY,
            channel_id TEXT NOT NULL,
            channel_label TEXT NOT NULL,
            title TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '',
            tags TEXT NOT NULL DEFAULT '',
            upload_date TEXT,
            duration INTEGER NOT NULL DEFAULT 0,
            url TEXT NOT NULL,
            transcript_source TEXT,
            synced_at TEXT NOT NULL,
            dead INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS segments (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            video_id TEXT NOT NULL REFERENCES videos(video_id) ON DELETE CASCADE,
            start_sec REAL NOT NULL,
            end_sec REAL NOT NULL,
            text TEXT NOT NULL
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS segments_fts USING fts5(
            text,
            content='segments',
            content_rowid='id',
            tokenize='porter unicode61 remove_diacritics 2'
        );

        CREATE TRIGGER IF NOT EXISTS segments_ai AFTER INSERT ON segments BEGIN
            INSERT INTO segments_fts(rowid, text) VALUES (new.id, new.text);
        END;
        CREATE TRIGGER IF NOT EXISTS segments_ad AFTER DELETE ON segments BEGIN
            INSERT INTO segments_fts(segments_fts, rowid, text)
                VALUES ('delete', old.id, old.text);
        END;
        CREATE TRIGGER IF NOT EXISTS segments_au AFTER UPDATE ON segments BEGIN
            INSERT INTO segments_fts(segments_fts, rowid, text)
                VALUES ('delete', old.id, old.text);
            INSERT INTO segments_fts(rowid, text) VALUES (new.id, new.text);
        END;

        CREATE VIRTUAL TABLE IF NOT EXISTS videos_fts USING fts5(
            title, description, tags,
            content='videos',
            content_rowid='rowid',
            tokenize='porter unicode61 remove_diacritics 2'
        );
        CREATE TRIGGER IF NOT EXISTS videos_ai AFTER INSERT ON videos BEGIN
            INSERT INTO videos_fts(rowid, title, description, tags)
                VALUES (new.rowid, new.title, new.description, new.tags);
        END;
        CREATE TRIGGER IF NOT EXISTS videos_ad AFTER DELETE ON videos BEGIN
            INSERT INTO videos_fts(videos_fts, rowid, title, description, tags)
                VALUES ('delete', old.rowid, old.title, old.description, old.tags);
        END;
        CREATE TRIGGER IF NOT EXISTS videos_au AFTER UPDATE ON videos BEGIN
            INSERT INTO videos_fts(videos_fts, rowid, title, description, tags)
                VALUES ('delete', old.rowid, old.title, old.description, old.tags);
            INSERT INTO videos_fts(rowid, title, description, tags)
                VALUES (new.rowid, new.title, new.description, new.tags);
        END;

        CREATE TABLE IF NOT EXISTS channel_sources (
            channel_id TEXT PRIMARY KEY,
            channel_label TEXT NOT NULL,
            origin TEXT NOT NULL DEFAULT 'playlist',
            enabled INTEGER NOT NULL DEFAULT 1,
            added_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS channel_source_memberships (
            channel_id TEXT NOT NULL,
            collection TEXT NOT NULL,
            PRIMARY KEY (channel_id, collection)
        );

        CREATE TABLE IF NOT EXISTS video_collections (
            video_id TEXT NOT NULL,
            collection TEXT NOT NULL,
            PRIMARY KEY (video_id, collection)
        );

        CREATE TABLE IF NOT EXISTS dead_videos (
            video_id TEXT PRIMARY KEY,
            marked_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS thumb_urls (
            video_id TEXT PRIMARY KEY,
            url TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS bookmark_crawl_state (
            video_id TEXT PRIMARY KEY,
            status TEXT NOT NULL,
            fetched_at TEXT NOT NULL
        );

        -- Trust-seeded web graph foundation. Only URLs reached from user-selected
        -- bookmarks (or explicitly accepted discoveries) are ever stored here.
        CREATE TABLE IF NOT EXISTS web_pages (
            url TEXT PRIMARY KEY,
            canonical_url TEXT NOT NULL,
            domain TEXT NOT NULL,
            author TEXT NOT NULL DEFAULT '',
            title TEXT NOT NULL DEFAULT '',
            description TEXT NOT NULL DEFAULT '',
            text TEXT NOT NULL DEFAULT '',
            word_count INTEGER NOT NULL DEFAULT 0,
            content_hash TEXT NOT NULL DEFAULT '',
            origin TEXT NOT NULL DEFAULT 'bookmark',
            seed_url TEXT NOT NULL DEFAULT '',
            trust_score REAL NOT NULL DEFAULT 0.0,
            discovered_at TEXT NOT NULL,
            fetched_at TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'ok'
        );

        -- Directed links extracted from fetched pages. `position` distinguishes
        -- main-body editorial links (high signal) from nav/footer boilerplate.
        CREATE TABLE IF NOT EXISTS web_links (
            src TEXT NOT NULL,
            dst TEXT NOT NULL,
            anchor TEXT NOT NULL DEFAULT '',
            position TEXT NOT NULL DEFAULT 'body',
            rel TEXT NOT NULL DEFAULT '',
            first_seen TEXT NOT NULL,
            PRIMARY KEY (src, dst)
        );

        CREATE INDEX IF NOT EXISTS idx_segments_video ON segments(video_id, start_sec);
        CREATE INDEX IF NOT EXISTS idx_videos_channel ON videos(channel_id, upload_date);
        CREATE INDEX IF NOT EXISTS idx_web_pages_domain ON web_pages(domain);
        CREATE INDEX IF NOT EXISTS idx_web_pages_origin ON web_pages(origin, trust_score);
        -- User-pinned favourite sources for the home feed (no credentials, local only).
        CREATE TABLE IF NOT EXISTS favourites (
            kind TEXT NOT NULL,
            key TEXT NOT NULL,
            label TEXT NOT NULL DEFAULT '',
            thumb_url TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL,
            PRIMARY KEY (kind, key)
        );

        CREATE INDEX IF NOT EXISTS idx_web_links_dst ON web_links(dst);
        CREATE INDEX IF NOT EXISTS idx_web_links_src ON web_links(src);
        ",
    )?;
    unify_channel_labels(&conn)?;
    Ok(conn)
}

/// Keep one display label per channel_id so config labels and YouTube's own
/// channel name don't split the same channel into two filter entries.
fn unify_channel_labels(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare(
        "SELECT channel_id, COUNT(DISTINCT channel_label) AS n
         FROM videos WHERE channel_id != '' GROUP BY channel_id HAVING n > 1",
    )?;
    let split: Vec<String> = stmt
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);

    for cid in split {
        // Prefer the label already registered in channel_sources, otherwise the most common one.
        let preferred: Option<String> = conn
            .query_row(
                "SELECT channel_label FROM channel_sources WHERE channel_id = ?1 AND enabled = 1",
                params![cid],
                |r| r.get(0),
            )
            .optional()?;
        let preferred = match preferred {
            Some(l) => l,
            None => conn.query_row(
                "SELECT channel_label FROM videos WHERE channel_id = ?1
                 GROUP BY channel_label ORDER BY COUNT(*) DESC LIMIT 1",
                params![cid],
                |r| r.get(0),
            )?,
        };
        conn.execute(
            "UPDATE videos SET channel_label = ?2 WHERE channel_id = ?1",
            params![cid, preferred],
        )?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct ChannelSource {
    pub channel_id: String,
    pub channel_label: String,
    pub origin: String,
    pub enabled: bool,
    pub added_at: String,
    #[serde(default)]
    pub collections: Vec<String>,
}

pub fn add_channel_source_membership(conn: &Connection, channel_id: &str, collection: &str) -> Result<()> {
    if channel_id.trim().is_empty() || collection.trim().is_empty() {
        return Ok(());
    }
    conn.execute(
        "INSERT OR IGNORE INTO channel_source_memberships (channel_id, collection) VALUES (?1, ?2)",
        params![channel_id, collection],
    )?;
    Ok(())
}

pub fn add_video_collection(conn: &Connection, video_id: &str, collection: &str) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO video_collections (video_id, collection) VALUES (?1, ?2)",
        params![video_id, collection],
    )?;
    Ok(())
}

/// Replace a bookmark's searchable segment with fetched page text and record crawl status.
pub fn set_bookmark_content(conn: &mut Connection, video_id: &str, text: &str, status: &str) -> Result<()> {
    let tx = conn.transaction()?;
    let now = Utc::now().to_rfc3339();
    tx.execute(
        "INSERT OR REPLACE INTO bookmark_crawl_state (video_id, status, fetched_at) VALUES (?1, ?2, ?3)",
        params![video_id, status, now],
    )?;
    if !text.is_empty() {
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM segments WHERE video_id = ?1)",
            params![video_id], |r| r.get(0),
        )?;
        if exists {
            tx.execute("UPDATE segments SET text = ?2 WHERE video_id = ?1", params![video_id, text])?;
        } else {
            tx.execute(
                "INSERT INTO segments (video_id, start_sec, end_sec, text) VALUES (?1, 0.0, 1.0, ?2)",
                params![video_id, text],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn bookmark_crawl_stats(conn: &Connection) -> Result<serde_json::Value> {
    let mut stmt = conn.prepare(
        "SELECT status, COUNT(*) FROM bookmark_crawl_state GROUP BY status",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    let mut map = serde_json::Map::new();
    for r in rows {
        let (k, v) = r?;
        map.insert(k, serde_json::json!(v));
    }
    Ok(serde_json::Value::Object(map))
}

/// Registrable-ish host for trust grouping: strip `www.` and common subdomain
/// prefixes conservatively (keep meaningful subdomains like `docs.` separate
/// only when they are not the standard web aliases).
pub fn web_domain(url: &str) -> String {
    let host = url.split("://").nth(1).unwrap_or(url)
        .split('/').next().unwrap_or("")
        .split('?').next().unwrap_or("")
        .split('#').next().unwrap_or("")
        .split('@').last().unwrap_or("")
        .split(':').next().unwrap_or("")
        .to_ascii_lowercase();
    let host = host.trim_start_matches("www.");
    host.to_string()
}

/// Normalise a URL for dedupe: lowercase scheme+host, strip fragment and common
/// tracking query params, drop trailing slash on non-root paths.
pub fn normalise_page_url(raw: &str) -> Option<String> {
    let parsed = raw.trim();
    if !parsed.starts_with("http://") && !parsed.starts_with("https://") {
        return None;
    }
    let (base, frag) = match parsed.split_once('#') { Some((a, _)) => (a, false), None => (parsed, false) };
    let _ = frag;
    let (path_part, query) = match base.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (base, None),
    };
    let scheme_end = path_part.find("://")? + 3;
    let (scheme, rest) = path_part.split_at(scheme_end);
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let host = host.to_ascii_lowercase();
    if host.is_empty() { return None; }
    let filtered_query: Vec<&str> = query.map(|q| q.split('&')
        .filter(|kv| {
            let k = kv.split('=').next().unwrap_or("").to_ascii_lowercase();
            !matches!(k.as_str(),
                "utm_source" | "utm_medium" | "utm_campaign" | "utm_term" | "utm_content"
                | "fbclid" | "gclid" | "ref" | "ref_src" | "mc_cid" | "mc_eid" | "igshid")
        })
        .collect()).unwrap_or_default();
    let mut out = format!("{}{}{}", scheme.to_ascii_lowercase(), host, path);
    if out.len() > 1 && out.ends_with('/') && path != "/" {
        out.pop();
    }
    if !filtered_query.is_empty() {
        out.push('?');
        out.push_str(&filtered_query.join("&"));
    }
    Some(out)
}

#[derive(Debug)]
pub struct WebLinkRecord {
    pub dst: String,
    pub anchor: String,
    pub position: String,
    pub rel: String,
}

/// Store one fetched page and its extracted links atomically.
pub fn save_web_page(
    conn: &mut Connection,
    url: &str,
    canonical_url: &str,
    title: &str,
    description: &str,
    author: &str,
    text: &str,
    status: &str,
    links: &[WebLinkRecord],
) -> Result<()> {
    let now = Utc::now().to_rfc3339();
    let domain = web_domain(url);
    // Simple FNV-1a 64-bit content fingerprint for near-duplicate detection later.
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    let content_hash = format!("{:016x}", h);
    let word_count = text.split_whitespace().count() as i64;
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO web_pages
         (url, canonical_url, domain, author, title, description, text, word_count,
          content_hash, origin, seed_url, trust_score, discovered_at, fetched_at, status)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'bookmark', ?1, 1.0, ?10, ?10, ?11)
         ON CONFLICT(url) DO UPDATE SET
           canonical_url=excluded.canonical_url, title=excluded.title,
           description=excluded.description, author=excluded.author,
           text=excluded.text, word_count=excluded.word_count,
           content_hash=excluded.content_hash, fetched_at=excluded.fetched_at,
           status=excluded.status",
        params![url, canonical_url, domain, author, title, description, text,
                word_count, content_hash, now, status],
    )?;
    for link in links {
        tx.execute(
            "INSERT INTO web_links (src, dst, anchor, position, rel, first_seen)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(src, dst) DO UPDATE SET
               anchor=excluded.anchor, position=excluded.position, rel=excluded.rel",
            params![url, link.dst, link.anchor, link.position, link.rel, now],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub fn add_favourite(conn: &Connection, kind: &str, key: &str, label: &str, thumb_url: &str) -> Result<()> {
    if kind.is_empty() || key.is_empty() { return Ok(()); }
    conn.execute(
        "INSERT INTO favourites (kind, key, label, thumb_url, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(kind, key) DO UPDATE SET label=excluded.label, thumb_url=excluded.thumb_url",
        params![kind, key, label, thumb_url, Utc::now().to_rfc3339()],
    )?;
    Ok(())
}

pub fn remove_favourite(conn: &Connection, kind: &str, key: &str) -> Result<()> {
    conn.execute("DELETE FROM favourites WHERE kind = ?1 AND key = ?2", params![kind, key])?;
    Ok(())
}

pub fn list_favourites(conn: &Connection) -> Result<Vec<serde_json::Value>> {
    let mut stmt = conn.prepare("SELECT kind, key, label, thumb_url, created_at FROM favourites ORDER BY created_at DESC")?;
    let rows = stmt.query_map([], |r| {
        Ok(serde_json::json!({
            "kind": r.get::<_, String>(0)?,
            "key": r.get::<_, String>(1)?,
            "label": r.get::<_, String>(2)?,
            "thumb_url": r.get::<_, String>(3)?,
            "created_at": r.get::<_, String>(4)?,
        }))
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
}

/// Latest items from the user's favourite sources, interleaved by recency.
/// Returns up to `limit` cards with thumbnail, title, summary and source label.
pub fn favourites_feed(conn: &Connection, limit: usize) -> Result<Vec<serde_json::Value>> {
    let favs = list_favourites(conn)?;
    if favs.is_empty() { return Ok(Vec::new()); }
    let channels: Vec<String> = favs.iter().filter(|f| f["kind"] == "channel")
        .map(|f| f["key"].as_str().unwrap_or("").to_string()).collect();
    let domains: Vec<String> = favs.iter().filter(|f| f["kind"] == "domain")
        .map(|f| f["key"].as_str().unwrap_or("").to_string()).collect();
    let ig_labels: Vec<String> = favs.iter().filter(|f| f["kind"] == "instagram")
        .map(|f| f["label"].as_str().unwrap_or("").to_string()).collect();

    let mut items: Vec<(String, serde_json::Value)> = Vec::new();

    if !channels.is_empty() {
        let placeholders = vec!["?"; channels.len()].join(",");
        let sql = format!(
            "SELECT v.video_id, v.title, v.description, v.channel_label, v.upload_date,
                    v.synced_at, v.url, COALESCE(t.url, '') AS thumb
             FROM videos v LEFT JOIN thumb_urls t ON t.video_id = v.video_id
             WHERE v.channel_id IN ({})
               AND NOT EXISTS (SELECT 1 FROM dead_videos d WHERE d.video_id = v.video_id)
             ORDER BY COALESCE(v.upload_date, '') DESC, v.synced_at DESC LIMIT 120",
            placeholders
        );
        let params: Vec<&dyn rusqlite::ToSql> = channels.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params.as_slice(), |r| {
            Ok((
                format!("{}{}", r.get::<_, String>(3)?, r.get::<_, Option<String>>(4)?.unwrap_or_default()),
                serde_json::json!({
                    "kind": "youtube",
                    "video_id": r.get::<_, String>(0)?,
                    "title": r.get::<_, String>(1)?,
                    "snippet": r.get::<_, String>(2)?,
                    "source": r.get::<_, String>(3)?,
                    "date": r.get::<_, Option<String>>(4)?,
                    "url": r.get::<_, String>(6)?,
                    "thumb": r.get::<_, String>(7)?,
                })
            ))
        })?;
        for r in rows { let (sort, v) = r?; items.push((sort, v)); }
    }

    if !domains.is_empty() {
        let placeholders = vec!["?"; domains.len()].join(",");
        let sql = format!(
            "SELECT url, title, description, text, domain, fetched_at
             FROM web_pages WHERE domain IN ({}) AND status = 'ok'
             ORDER BY fetched_at DESC LIMIT 120",
            placeholders
        );
        let params: Vec<&dyn rusqlite::ToSql> = domains.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params.as_slice(), |r| {
            let desc: String = r.get(2)?;
            let text: String = r.get(3)?;
            let snippet = if !desc.is_empty() { desc } else { text.chars().take(260).collect() };
            Ok((
                r.get::<_, String>(5)?,
                serde_json::json!({
                    "kind": "web",
                    "title": r.get::<_, String>(1)?,
                    "snippet": snippet,
                    "source": r.get::<_, String>(4)?,
                    "date": r.get::<_, String>(5)?,
                    "url": r.get::<_, String>(0)?,
                    "thumb": "",
                })
            ))
        })?;
        for r in rows { let (sort, v) = r?; items.push((sort, v)); }
    }

    if !ig_labels.is_empty() {
        let placeholders = vec!["?"; ig_labels.len()].join(",");
        let sql = format!(
            "SELECT v.video_id, v.title, v.description, v.channel_label, v.upload_date,
                    v.synced_at, v.url, COALESCE(t.url, '') AS thumb
             FROM videos v LEFT JOIN thumb_urls t ON t.video_id = v.video_id
             WHERE v.channel_label IN ({}) AND v.channel_id LIKE 'instagram%'
               AND NOT EXISTS (SELECT 1 FROM dead_videos d WHERE d.video_id = v.video_id)
             ORDER BY COALESCE(v.upload_date, '') DESC, v.synced_at DESC LIMIT 120",
            placeholders
        );
        let params: Vec<&dyn rusqlite::ToSql> = ig_labels.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params.as_slice(), |r| {
            Ok((
                r.get::<_, String>(4)?.clone(),
                serde_json::json!({
                    "kind": "instagram",
                    "video_id": r.get::<_, String>(0)?,
                    "title": r.get::<_, String>(1)?,
                    "snippet": r.get::<_, String>(2)?,
                    "source": r.get::<_, String>(3)?,
                    "date": r.get::<_, Option<String>>(4)?,
                    "url": r.get::<_, String>(6)?,
                    "thumb": r.get::<_, String>(7)?,
                })
            ))
        })?;
        for r in rows { let (sort, v) = r?; items.push((sort, v)); }
    }

    items.sort_by(|a, b| b.0.cmp(&a.0));
    // Round-robin across sources so one prolific channel cannot crowd out the
    // other favourites in the start-page grid.
    let mut by_source: std::collections::BTreeMap<String, Vec<serde_json::Value>> =
        std::collections::BTreeMap::new();
    for (_, v) in items {
        let key = v["source"].as_str().unwrap_or("").to_string();
        by_source.entry(key).or_default().push(v);
    }
    let mut out = Vec::new();
    loop {
        let mut added = false;
        for bucket in by_source.values_mut() {
            if !bucket.is_empty() {
                out.push(bucket.remove(0));
                added = true;
                if out.len() >= limit { break; }
            }
        }
        if !added || out.len() >= limit { break; }
    }
    Ok(out)
}

pub fn web_graph_stats(conn: &Connection) -> Result<serde_json::Value> {
    let pages: i64 = conn.query_row("SELECT COUNT(*) FROM web_pages", [], |r| r.get(0))?;
    let links: i64 = conn.query_row("SELECT COUNT(*) FROM web_links", [], |r| r.get(0))?;
    let domains: i64 = conn.query_row("SELECT COUNT(DISTINCT domain) FROM web_pages", [], |r| r.get(0))?;
    Ok(serde_json::json!({"pages": pages, "links": links, "domains": domains}))
}

pub fn set_thumb_url(conn: &Connection, video_id: &str, url: &str) -> Result<()> {
    if url.is_empty() { return Ok(()); }
    conn.execute(
        "INSERT OR REPLACE INTO thumb_urls (video_id, url) VALUES (?1, ?2)",
        params![video_id, url],
    )?;
    Ok(())
}

pub fn mark_dead(conn: &Connection, video_id: &str) -> Result<()> {
    let now = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT OR REPLACE INTO dead_videos (video_id, marked_at) VALUES (?1, ?2)",
        params![video_id, now],
    )?;
    Ok(())
}

pub fn unmark_dead(conn: &Connection, video_id: &str) -> Result<()> {
    conn.execute("DELETE FROM dead_videos WHERE video_id = ?1", params![video_id])?;
    Ok(())
}

pub fn list_dead(conn: &Connection) -> Result<Vec<(String, String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT v.video_id, v.title, v.url FROM dead_videos d
         JOIN videos v ON v.video_id = d.video_id ORDER BY d.marked_at DESC",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    rows.collect::<rusqlite::Result<Vec<_>>>().context("reading dead videos")
}

pub fn channel_source_memberships(conn: &Connection, channel_id: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT collection FROM channel_source_memberships WHERE channel_id = ?1 ORDER BY collection",
    )?;
    let rows = stmt.query_map(params![channel_id], |r| r.get(0))?;
    rows.collect::<rusqlite::Result<Vec<_>>>().context("reading memberships")
}

/// Register (or refresh the display label of) a creator channel discovered from a playlist.
pub fn upsert_channel_source(
    conn: &Connection,
    channel_id: &str,
    channel_label: &str,
    origin: &str,
) -> Result<()> {
    if channel_id.trim().is_empty() || channel_label.trim().is_empty() {
        return Ok(());
    }
    let now = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT INTO channel_sources (channel_id, channel_label, origin, enabled, added_at)
         VALUES (?1, ?2, ?3, 1, ?4)
         ON CONFLICT(channel_id) DO UPDATE SET
             channel_label = CASE WHEN channel_sources.origin = 'config'
                                 THEN channel_sources.channel_label
                                 ELSE excluded.channel_label END,
             origin = CASE WHEN channel_sources.origin = 'config'
                           THEN 'config' ELSE excluded.origin END,
             enabled=1",
        params![channel_id, channel_label, origin, now],
    )
    .context("upserting channel source")?;
    Ok(())
}

pub fn list_channel_sources(conn: &Connection, enabled_only: bool) -> Result<Vec<ChannelSource>> {
    let sql = if enabled_only {
        "SELECT channel_id, channel_label, origin, enabled, added_at
         FROM channel_sources WHERE enabled = 1 ORDER BY channel_label"
    } else {
        "SELECT channel_id, channel_label, origin, enabled, added_at
         FROM channel_sources ORDER BY enabled DESC, channel_label"
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([], |r| {
        let channel_id: String = r.get(0)?;
        let collections = channel_source_memberships(conn, &channel_id).unwrap_or_default();
        Ok(ChannelSource {
            channel_id,
            channel_label: r.get(1)?,
            origin: r.get(2)?,
            enabled: r.get(3)?,
            added_at: r.get(4)?,
            collections,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("reading channel sources")
}

pub fn set_channel_source_enabled(
    conn: &Connection,
    channel_id: &str,
    enabled: bool,
) -> Result<bool> {
    let changed = conn.execute(
        "UPDATE channel_sources SET enabled = ?2 WHERE channel_id = ?1",
        params![channel_id, enabled as i64],
    )?;
    Ok(changed > 0)
}

pub fn upsert_video(conn: &mut Connection, video: &Video, segments: &[Segment]) -> Result<()> {
    let tx = conn.transaction()?;
    let now = Utc::now().to_rfc3339();
    tx.execute(
        "INSERT INTO videos (video_id, channel_id, channel_label, title, description, tags,
                             upload_date, duration, url, transcript_source, synced_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT(video_id) DO UPDATE SET
             channel_id=excluded.channel_id,
             channel_label=excluded.channel_label,
             title=excluded.title,
             description=excluded.description,
             tags=excluded.tags,
             upload_date=excluded.upload_date,
             duration=excluded.duration,
             url=excluded.url,
             transcript_source=excluded.transcript_source,
             synced_at=excluded.synced_at",
        params![
            video.video_id,
            video.channel_id,
            video.channel_label,
            video.title,
            video.description,
            video.tags,
            video.upload_date,
            video.duration,
            video.url,
            video.transcript_source,
            now,
        ],
    )?;
    // Replace segments atomically so a re-sync with corrected captions never duplicates.
    tx.execute(
        "DELETE FROM segments WHERE video_id = ?1",
        params![video.video_id],
    )?;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO segments (video_id, start_sec, end_sec, text) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for seg in segments {
            stmt.execute(params![
                video.video_id,
                seg.start_sec,
                seg.end_sec,
                seg.text,
            ])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn has_video(conn: &Connection, video_id: &str) -> Result<bool> {
    let found: Option<String> = conn
        .query_row(
            "SELECT video_id FROM videos WHERE video_id = ?1",
            params![video_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

/// Quote-safe FTS5 token: wraps the phrase in double quotes and escapes internal quotes.
fn fts_phrase(query: &str) -> String {
    format!("\"{}\"", query.replace('"', "\"\""))
}

#[derive(Debug, Clone, Default)]
pub struct SearchFilter {
    pub query: String,
    pub channel: Option<String>,
    pub from_date: Option<String>,
    pub to_date: Option<String>,
    pub limit: usize,
}

/// Search transcript segments (and titles/descriptions when no phrase match is found).
/// Exact quoted phrases are honoured; plain words are ANDed with prefix matching.
pub fn search(conn: &Connection, filter: &SearchFilter) -> Result<Vec<SearchHit>> {
    let limit = filter.limit.clamp(1, 1000);
    let q = filter.query.trim();
    let mut sql = String::from(
        "SELECT s.video_id, v.channel_id, v.channel_label, v.transcript_source, v.title,
                v.upload_date, v.duration, s.start_sec, s.end_sec, s.text, v.url,
                bm25(segments_fts) AS rank, t.url
         FROM segments_fts
         JOIN segments s ON s.id = segments_fts.rowid
         JOIN videos v ON v.video_id = s.video_id
         LEFT JOIN thumb_urls t ON t.video_id = s.video_id
         WHERE segments_fts MATCH ?1
         AND NOT EXISTS (SELECT 1 FROM dead_videos d WHERE d.video_id = s.video_id)",
    );
    let mut args: Vec<String> = Vec::new();

    let fts_query = if q.starts_with('"') && q.ends_with('"') && q.len() > 2 {
        fts_phrase(&q[1..q.len() - 1])
    } else {
        // Every word must appear (prefix match on last term for type-ahead friendliness).
        q.split_whitespace()
            .filter(|w| !w.is_empty())
            .map(|w| format!("{}*", w.replace('"', "")))
            .collect::<Vec<_>>()
            .join(" AND ")
    };
    args.push(fts_query);

    if let Some(ch) = &filter.channel {
        if let Some(platform) = ch.strip_prefix("platform:") {
            match platform {
                "youtube" => sql.push_str(" AND v.channel_id NOT IN ('bookmarks','local') AND v.channel_id NOT LIKE 'capture_%'"),
                "bookmarks" => sql.push_str(" AND v.channel_id = 'bookmarks'"),
                "instagram" => sql.push_str(" AND v.channel_id LIKE 'capture_%'"),
                "local" => sql.push_str(" AND v.channel_id = 'local'"),
                "documents" => sql.push_str(" AND v.channel_id = 'documents'"),
                "web_clips" => sql.push_str(" AND v.channel_id = 'web_clips'"),
                _ => {}
            }
        } else if let Some(label) = ch.strip_prefix("collection:").or_else(|| ch.strip_prefix("publisher:")) {
            sql.push_str(" AND v.channel_label = ?");
            args.push(label.to_string());
        } else {
            sql.push_str(" AND (v.channel_id = ? OR v.channel_label = ?)");
            args.push(ch.clone());
            args.push(ch.clone());
        }
    }
    if let Some(d) = &filter.from_date {
        sql.push_str(" AND v.upload_date >= ?");
        args.push(d.clone());
    }
    if let Some(d) = &filter.to_date {
        sql.push_str(" AND v.upload_date <= ?");
        args.push(d.clone());
    }
    sql.push_str(" ORDER BY rank, v.upload_date DESC LIMIT ?");
    args.push(limit.to_string());

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(
        rusqlite::params_from_iter(args.iter()),
        |r| {
            let source_type: Option<String> = r.get(3)?;
            let channel_id: String = r.get(1)?;
            let source = source_type.unwrap_or_else(|| {
                if channel_id == "bookmarks" { "bookmark".into() }
                else if channel_id.starts_with("capture_") { format!("capture:{}", channel_id.trim_start_matches("capture_")) }
                else if channel_id == "local" { "local".into() }
                else { "youtube".into() }
            });
            Ok(SearchHit {
                video_id: r.get(0)?,
                channel_id,
                channel_label: r.get(2)?,
                source_type: source,
                title: r.get(4)?,
                upload_date: r.get(5)?,
                duration: r.get(6)?,
                start_sec: r.get(7)?,
                end_sec: r.get(8)?,
                snippet: r.get(9)?,
                url: r.get(10)?,
                score: r.get(11)?,
                thumb_url: r.get(12).ok(),
            })
        },
    )?;
    let mut hits = Vec::new();
    for row in rows {
        hits.push(row?);
    }
    Ok(hits)
}

pub fn stats(conn: &Connection) -> Result<serde_json::Value> {
    let videos: i64 = conn.query_row("SELECT COUNT(*) FROM videos", [], |r| r.get(0))?;
    let segments: i64 = conn.query_row("SELECT COUNT(*) FROM segments", [], |r| r.get(0))?;
    let channels: i64 = conn.query_row(
        "SELECT COUNT(DISTINCT channel_id) FROM videos",
        [],
        |r| r.get(0),
    )?;
    let last_sync: Option<String> = conn
        .query_row("SELECT MAX(synced_at) FROM videos", [], |r| r.get(0))?;
    let mut ch_stmt = conn.prepare(
        "SELECT channel_label, COUNT(*) FROM videos GROUP BY channel_label ORDER BY COUNT(*) DESC",
    )?;
    let per_channel: Vec<(String, i64)> = ch_stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(serde_json::json!({
        "videos": videos,
        "segments": segments,
        "channels": channels,
        "last_sync": last_sync,
        "per_channel": per_channel,
    }))
}

pub fn segments_for_video(conn: &Connection, video_id: &str) -> Result<Vec<Segment>> {
    let mut stmt = conn.prepare(
        "SELECT start_sec, end_sec, text FROM segments WHERE video_id = ?1 ORDER BY start_sec",
    )?;
    let rows = stmt.query_map(params![video_id], |r| {
        Ok(Segment {
            start_sec: r.get(0)?,
            end_sec: r.get(1)?,
            text: r.get(2)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>().context("reading segments")
}

pub fn get_video(conn: &Connection, video_id: &str) -> Result<Option<Video>> {
    conn.query_row(
        "SELECT video_id, channel_id, channel_label, title, description, tags,
                upload_date, duration, url, transcript_source, synced_at
         FROM videos WHERE video_id = ?1",
        params![video_id],
        |r| {
            Ok(Video {
                video_id: r.get(0)?,
                channel_id: r.get(1)?,
                channel_label: r.get(2)?,
                title: r.get(3)?,
                description: r.get(4)?,
                tags: r.get(5)?,
                upload_date: r.get(6)?,
                duration: r.get(7)?,
                url: r.get(8)?,
                transcript_source: r.get(9)?,
                synced_at: r.get(10)?,
            })
        },
    )
    .optional()
    .context("reading video")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_sources_upsert_list_and_toggle() {
        let conn = open(std::path::Path::new(":memory:")).unwrap();
        assert!(list_channel_sources(&conn, false).unwrap().is_empty());

        upsert_channel_source(&conn, "UCaaaaaaaaaaaaaaaaaaaaaa", "Small Creator", "playlist").unwrap();
        upsert_channel_source(&conn, "UCbbbbbbbbbbbbbbbbbbbbbb", "Another Creator", "playlist").unwrap();
        // Refreshing label keeps enabled state and avoids duplicates.
        upsert_channel_source(&conn, "UCaaaaaaaaaaaaaaaaaaaaaa", "Renamed Creator", "playlist").unwrap();

        let enabled = list_channel_sources(&conn, true).unwrap();
        assert_eq!(enabled.len(), 2);
        assert!(enabled.iter().any(|s| s.channel_label == "Renamed Creator"));

        assert!(set_channel_source_enabled(&conn, "UCbbbbbbbbbbbbbbbbbbbbbb", false).unwrap());
        assert_eq!(list_channel_sources(&conn, true).unwrap().len(), 1);
        assert_eq!(list_channel_sources(&conn, false).unwrap().len(), 2);

        // Re-registering a disabled source re-enables it.
        upsert_channel_source(&conn, "UCbbbbbbbbbbbbbbbbbbbbbb", "Another Creator", "playlist").unwrap();
        assert_eq!(list_channel_sources(&conn, true).unwrap().len(), 2);

        assert!(!set_channel_source_enabled(&conn, "UCdoesnotexist", true).unwrap());
    }

    #[test]
    fn empty_channel_source_is_ignored() {
        let conn = open(std::path::Path::new(":memory:")).unwrap();
        upsert_channel_source(&conn, "", "Nobody", "playlist").unwrap();
        upsert_channel_source(&conn, "UCaaaaaaaaaaaaaaaaaaaaaa", "", "playlist").unwrap();
        assert!(list_channel_sources(&conn, false).unwrap().is_empty());
    }
}
