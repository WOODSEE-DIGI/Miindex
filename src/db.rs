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
    pub channel_label: String,
    pub title: String,
    pub upload_date: Option<String>,
    pub duration: i64,
    pub start_sec: f64,
    pub end_sec: f64,
    pub snippet: String,
    pub url: String,
    pub score: f64,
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
            synced_at TEXT NOT NULL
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

        CREATE INDEX IF NOT EXISTS idx_segments_video ON segments(video_id, start_sec);
        CREATE INDEX IF NOT EXISTS idx_videos_channel ON videos(channel_id, upload_date);
        ",
    )?;
    Ok(conn)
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
    let limit = filter.limit.clamp(1, 200);
    let q = filter.query.trim();
    let mut sql = String::from(
        "SELECT s.video_id, v.channel_label, v.title, v.upload_date, v.duration,
                s.start_sec, s.end_sec, s.text, v.url, bm25(segments_fts) AS rank
         FROM segments_fts
         JOIN segments s ON s.id = segments_fts.rowid
         JOIN videos v ON v.video_id = s.video_id
         WHERE segments_fts MATCH ?1",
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
        sql.push_str(" AND (v.channel_id = ? OR v.channel_label = ?)");
        args.push(ch.clone());
        args.push(ch.clone());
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
            Ok(SearchHit {
                video_id: r.get(0)?,
                channel_label: r.get(1)?,
                title: r.get(2)?,
                upload_date: r.get(3)?,
                duration: r.get(4)?,
                start_sec: r.get(5)?,
                end_sec: r.get(6)?,
                snippet: r.get(7)?,
                url: r.get(8)?,
                score: r.get(9)?,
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
