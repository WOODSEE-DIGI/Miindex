# NewsIndex — channel-scoped transcript search & clip exporter

> Licensed under **PolyForm Noncommercial 1.0.0** (see `LICENSE.md`). Personal, research and commentary use only — no commercial resale or paid service.

A local, cross-platform (macOS / Windows / Linux) Rust tool plus Manifest V3 browser extension for finding an exact phrase spoken in chosen news channels, jumping to the timestamp, and exporting a Resolve-ready clip + timestamped transcript + citation JSON.

**No YouTube API key, no licence fees, no cloud, no telemetry.** It uses `yt-dlp` (which you already have) to discover uploads and fetch captions, and SQLite FTS5 for instant full-text phrase search.

## Why this exists

YouTube search is channel-agnostic, title-optimised, and cannot find a phrase spoken at 04:12 in a video. NewsIndex indexes transcripts of **only the channels you choose**, reconstructs YouTube's rolling auto-caption windows into coherent sentences, and gives timestamped phrase results + one-click clip export.

## Layout

```
NewsIndex/
├── Cargo.toml
├── config.example.json      # template to copy to config.json
├── config.json              # your channel allowlist, clip_dir, db_path, port (gitignored)
├── LICENSE.md               # PolyForm Noncommercial 1.0.0
├── src/
│   ├── main.rs              # CLI + localhost HTTP bridge (127.0.0.1:18765)
│   ├── config.rs
│   ├── db.rs                # SQLite schema, FTS5 search, stats
│   └── youtube.rs           # yt-dlp discovery, VTT reconstruction, clip export
├── extension/
│   ├── manifest.json        # Manifest V3 (Chrome / Edge / Brave; Safari with tweak)
│   ├── sidepanel.html       # side panel UI
│   ├── popup.html           # compact popup UI
│   ├── panel.js / panel.css
│   └── background.js
├── data/newsindex.sqlite    # local index (created on first sync)
└── target/release/newsindex # built binary
```

## Prerequisites

- **Rust** (`cargo`, `rustc`) — to build
- **`yt-dlp`** — for discovery, subtitles and clip download (`brew install yt-dlp`)
- **`ffmpeg`** — for H.264/AAC normalisation (`brew install ffmpeg`)

## Build

```bash
cd "NewsIndex"
cargo build --release
```

The binary is `target/release/newsindex` (or `newsindex.exe` on Windows). Optionally copy it to `/usr/local/bin` or `~/.local/bin` so `newsindex` works from anywhere.

## Configure channels

Edit `config.json`. Use **channel IDs** (`UC...`), not handles, when a handle is ambiguous — `@abcnews` is ABC News (US), not ABC News Australia. Verified IDs for this project:

| Channel | ID |
|---|---|
| ABC News (Australia) | `UCVgO39Bk5sMo66-6o6Spn6Q` |
| CHOICE Australia | `UCLxnSYCXG6DRD77NnYH3sAw` |

To find any channel's ID:
```bash
yt-dlp --flat-playlist --dump-single-json --playlist-end 1 "https://www.youtube.com/@handle/videos" | python3 -c "import json,sys; d=json.load(sys.stdin); print(d['channel'], d['channel_id'])"
```

*ABC The Business* is a segment on ABC News Australia, not a separate YouTube channel — its videos are already included.

Paths (`clip_dir`, `db_path`) are relative to `NewsIndex/`, so the folder can be moved between machines.

## Commands

```bash
# Index new uploads for all configured channels (resumable; skips known videos)
newsindex --config config.json sync

# First run: limit to the 50 newest videos per channel
newsindex --config config.json sync --limit 50

# Re-index everything (e.g. after improving caption reconstruction)
newsindex --config config.json sync --full

# Exact phrase or keyword phrase search
newsindex --config config.json search '"network tokens remain valid"'
newsindex --config config.json search "data breach" --channel "ABC News Australia" --from 20260101 --limit 50

# Export a clip + transcript + citation JSON
newsindex --config config.json grab VIDEO_ID 12.5 22.0

# Index stats
newsindex --config config.json stats

# Start the localhost bridge for the browser extension
newsindex --config config.json serve
```

## Browser extension setup

1. Open `chrome://extensions` (or `edge://extensions` / Brave equivalent).
2. Enable **Developer mode**.
3. Click **Load unpacked** → select the `NewsIndex/extension` folder.
4. Run `newsindex --config config.json serve` in the background (leave it running while you use the extension).
5. Click the NewsIndex toolbar icon, or press **Alt+Shift+N** to open the side panel.
6. Type an exact phrase in quotes, filter by channel/date, click **Watch at MM:SS** to jump straight to the moment, or **Grab ±4s clip + transcript** to export.

The extension talks only to `http://127.0.0.1:18765`. The bridge has an explicit extension-origin CORS allowlist, so ordinary web pages cannot read your local index. If you change `port` in `config.json`, update `const BASE` in `extension/panel.js` to match.

## Export format

Each grab writes three files into `clip_dir` (default `../ABC Clips`, i.e. the video's `ABC Clips/` folder):

- `<video_id>_<start>-<end>_<title>.mp4` — H.264/AAC, Resolve-ready, cut to exact section
- `<video_id>_<start>-<end>_<title>.transcript.txt` — title, source URL, timestamped transcript excerpt
- `<video_id>_<start>-<end>_<title>.citation.json` — source URL, clip timestamp URL, channel, upload date, exact transcript excerpt and export time

## How transcript accuracy works

YouTube's WebVTT captions (both manual and auto) encode cues in a specific shape:
- Line 1 of a cue = previous caption (rolling context)
- Line 2 = **newly spoken words**, with word-level `<timestamp><c>` tags
- Separate 0.01s "continuation" cues that repeat the previous line

`parse_vtt` drops the zero-duration continuation cues, takes only the last line of each real cue (stripping tags and `>>` speaker markers), then groups consecutive speech into coherent ~10–20s segments with accurate start/end timestamps. This eliminates the duplicate rolling text that otherwise breaks exact-phrase search. `transcript_source` in the DB records `manual`, `auto`, or `none`.

## Fair-dealing note

This tool is for locating and exporting **short attributed excerpts for criticism, commentary and review** (Australian *Copyright Act 1968* §103AA / fair use in the US). Keep clips short, attribute on screen and in the description, verify exact wording against the source before publishing, and do not redistribute full videos.

## Troubleshooting

- **"bridge offline"** in extension → run `newsindex --config config.json serve`.
- **No transcript hits** → check `stats` to see segment count; run `sync --full` if the index was built with an older parser. Some videos have captions disabled (`transcript_source = none`).
- **`yt-dlp` bot checks** → update `yt-dlp` (`brew upgrade yt-dlp`). For stubborn channels, add `--cookies-from-browser chrome` to the `yt-dlp` invocations in `src/youtube.rs`.
- **Wrong channel indexed** → use the `UC...` channel ID in `config.json` rather than a handle.
