# Miindex — channel-scoped transcript search & clip exporter

> Licensed under **PolyForm Noncommercial 1.0.0** (see `LICENSE.md`). Personal, research and commentary use only — no commercial resale or paid service.

A local, cross-platform (macOS / Windows / Linux) Rust tool plus Manifest V3 browser extension for finding an exact phrase spoken in chosen news channels, jumping to the timestamp, and exporting a Resolve-ready clip + timestamped transcript + citation JSON.

**No YouTube API key, no licence fees, no cloud, no telemetry.** It uses `yt-dlp` (which you already have) to discover uploads and fetch captions, and SQLite FTS5 for instant full-text phrase search.

## Why this exists

YouTube search is channel-agnostic, title-optimised, and cannot find a phrase spoken at 04:12 in a video. Miindex indexes transcripts of **only the channels you choose**, reconstructs YouTube's rolling auto-caption windows into coherent sentences, and gives timestamped phrase results + one-click clip export.

## Layout

```
Miindex/
├── Cargo.toml
├── config.example.json      # blank starter template
├── LICENSE.md               # PolyForm Noncommercial 1.0.0
├── install.sh / install.ps1 # prebuilt-release installers
├── src/
│   ├── main.rs              # CLI + localhost HTTP bridge (127.0.0.1:18765)
│   ├── config.rs            # config schema + path resolution
│   ├── db.rs                # SQLite schema, FTS5 search, stats
│   ├── youtube.rs           # yt-dlp discovery, VTT reconstruction, clip export
│   ├── local_files.rs       # on-device whisper.cpp transcription + local clip export
│   └── mcp.rs               # local MCP stdio server for your AI agent
├── extension/
│   ├── manifest.json        # Manifest V3 (Chrome / Edge / Brave; Safari with tweak)
│   ├── sidepanel.html       # side panel UI (grouped results + view controls)
│   ├── results.html         # full-window results view for large result sets
│   ├── settings.html        # settings UI (platforms, sources, sync, MCP)
│   ├── popup.html           # compact popup launcher
│   ├── panel.js / settings.js / panel.css
│   └── background.js
├── data/miindex.sqlite       # local index (created on first sync, gitignored)
└── target/release/miindex    # built binary (gitignored)
```

## Quick install (prebuilt release)

No Rust toolchain needed. Download a release binary + extension automatically:

```bash
# macOS / Linux
curl -fsSL https://raw.githubusercontent.com/WOODSEE-DIGI/Miindex/main/install.sh | bash
```
```powershell
# Windows (PowerShell)
irm https://raw.githubusercontent.com/WOODSEE-DIGI/Miindex/main/install.ps1 | iex
```

The installer downloads the right prebuilt binary and extension into `~/.local/share/miindex` (Windows: `%LOCALAPPDATA%\Miindex`), checks `yt-dlp`/`ffmpeg`, writes a starter `config.json` in your OS config dir if none exists, installs a **login auto-start service** (launchd on macOS, systemd user on Linux), and opens the web UI for you. Then:

1. Use the **main web UI** in any browser (Chrome, Firefox, Safari, Edge): `http://miindex.local:18765` (or `http://localhost:18765`). `miindex.local` resolves automatically via mDNS/Bonjour — no `/etc/hosts` edit or sudo needed.
2. Load the **secondary browser extension** (for one-click page clipping): `chrome://extensions` → **Developer mode** → **Load unpacked** → select `~/.local/share/miindex/extension`. Its popup offers **✂ Clip this page** and **Open Miindex ↗**.
3. In the web UI → **⚙ Settings**, paste account/collection URLs, tick bookmark folders, drag-and-drop local folders, pick a theme, and run syncs.

Handy commands: `miindex open` (open web UI), `miindex --config <path> service status|install|uninstall` (manage auto-start).

Set `MIINDEX_REPO=your-org/Miindex` to install from a fork. To build from source instead, see below.

### One-prompt setup with your own AI agent

Copy and paste this into OpenCode (or Claude Code / another coding agent) to have it install and wire up Miindex for you:

```text
Install Miindex from https://github.com/WOODSEE-DIGI/Miindex for this machine.
Run the prebuilt-release installer (install.sh on macOS/Linux, install.ps1 on Windows),
check that yt-dlp and ffmpeg are available, start the local bridge
`miindex --config <config path> serve`, and tell me the exact folder to load as an
unpacked Manifest V3 extension in Chrome/Edge/Brave. Also add the local Miindex MCP
server (`miindex --config <config path> mcp`) to this agent's MCP config so you can
help me add accounts, collections and run syncs later. Do not store credentials in
the config; use browser cookies only if I ask. Verify `/health` responds on 127.0.0.1.
```

### Let an AI agent set it up (MCP)

Miindex ships a local [MCP](https://modelcontextprotocol.io) server over stdio. Add this to your agent's MCP config (Claude Desktop, OpenCode, etc.), then ask it to "add my YouTube playlist to Miindex" or "sync and search for X":

```json
{
  "mcpServers": {
    "miindex": {
      "command": "~/.local/share/miindex/miindex",
      "args": ["--config", "~/.config/miindex/config.json", "mcp"]
    }
  }
}
```

The Settings page shows the exact snippet with your installed path and a copy button. Tools: `miindex_status`, `miindex_platforms`, `miindex_get_config`, `miindex_set_config`, `miindex_resolve_source`, `miindex_add_source`, `miindex_sync`, `miindex_search`, `miindex_list_publishers`, `miindex_set_publisher_enabled`. The MCP server talks only to the local config and SQLite index — no cloud, no stored credentials.

## Prerequisites (building from source)

- **Rust** (`cargo`, `rustc`) — to build
- **`yt-dlp`** — for discovery, subtitles and clip download (`brew install yt-dlp`)
- **`ffmpeg`** — for H.264/AAC normalisation (`brew install ffmpeg`)
- **Optional — only for local audio/video files:** `whisper-cli` (whisper.cpp) + a GGML model. YouTube accounts and collections use caption tracks and do **not** need Whisper. Settings → Local archive includes a **copy-and-paste prompt for your own coding agent** (OpenCode, Claude Code, etc.) — copy it manually into your agent's chat and it will research and install the current best Whisper setup for your system. Miindex does not run this prompt itself.

## Build

```bash
cd "Miindex"
cargo build --release
```

The binary is `target/release/miindex` (or `miindex.exe` on Windows). Optionally copy it to `/usr/local/bin` or `~/.local/bin` so `miindex` works from anywhere.

## Configure channels and playlists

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

Paths (`clip_dir`, `db_path`) are relative to `Miindex/`, so the folder can be moved between machines.

### Seed from an existing YouTube playlist (small creators, any topic)

Add a `playlists` array to `config.json`. Each playlist is a **curated video source** (every video in it gets indexed) and a **creator-provenance seed**: the real creator channel of each video is registered in SQLite so it shows up in the extension's channel filter. Only videos in your playlists are pulled for those creators — `sync` does **not** bulk-crawl their entire upload history, keeping the index focused on the content you actually chose, whether the creator is small or large. To follow a creator's full channel, add it explicitly to `channels`.

```json
"playlists": [
  {
    "url": "https://www.youtube.com/playlist?list=PL...",
    "label": "My skill library",
    "discover_creators": true,
    "max_channels": 100,
    "max_videos": null
  }
]
```

| Field | Meaning |
|---|---|
| `url` | Full playlist URL, or just the `PL...` ID |
| `label` | Optional name used in logs |
| `discover_creators` | Default `true`; register each video's creator channel as a filterable source |
| `max_channels` | Optional cap on creator channels added from this playlist |
| `max_videos` | Optional cap on videos read from the playlist (`null` = all) |

Discovered creator channels are stored in the local SQLite DB (`channel_sources`), not written back to `config.json`. They appear automatically in the extension's channel filter. Manage them with:

```bash
miindex --config config.json sources list
miindex --config config.json sources disable UCxxxxxxxxxxxxxxxxxxxxxx
miindex --config config.json sources enable  UCxxxxxxxxxxxxxxxxxxxxxx
```

Disabling a creator hides it from the extension's channel filter; its already-indexed videos remain searchable under All channels, and playlist membership remains a source (playlist videos are still indexed even if their creator channel is disabled).

If YouTube triggers a bot check (`Sign in to confirm you're not a bot`), set `"cookies_from_browser": "chrome"` (or `"brave"`, `"safari"`, etc.) in `config.json` to pass `--cookies-from-browser` to `yt-dlp`. For large syncs, `"ytdlp_sleep": 1.5` adds a delay between video requests to avoid YouTube's rate limit. Keep both unset if you don't need them.

### Local archival footage (pre-YouTube / NFSA / ABC Archives)

Files you obtain from broadcast archives can be transcribed **on-device** with `whisper.cpp` and indexed into the same SQLite FTS5 database, so `/search` and clip export work identically.

```json
"local_files": {
  "dirs": ["../Archive Clips"],
  "whisper_cli": "whisper-cli",
  "model": "data/models/ggml-base.en.bin",
  "language": "en"
}
```

- `dirs` are scanned recursively for `mp4/mov/mkv/m4v/mp3/wav/m4a/aac/flac` (override with `extensions`).
- Put an optional `<filename>.meta.json` beside a media file to supply `title`, `channel_label`, `source_url` (e.g. the NFSA catalogue URL), `upload_date`, `duration`, `description`.
- `sync-local` transcribes new files and adds them as `"Local archive"` (or the sidecar's `channel_label`); `sync-local --full` re-transcribes everything. `sync` also runs `sync-local` when configured.
- **Grab** on a local hit cuts the original local file with `ffmpeg` and writes the same `.mp4`, `.transcript.txt`, `.citation.json` trio. The extension hides the "Watch at" button for local hits (browsers cannot open `file://` URLs) but keeps Grab working.

## Commands

```bash
# Index new uploads for all configured channels (resumable; skips known videos)
miindex --config config.json sync

# First run: limit to the 50 newest videos per channel
miindex --config config.json sync --limit 50

# Re-index everything (e.g. after improving caption reconstruction)
miindex --config config.json sync --full

# Exact phrase or keyword phrase search
miindex --config config.json search '"network tokens remain valid"'
miindex --config config.json search "data breach" --channel "ABC News Australia" --from 20260101 --limit 50

# Export a clip + transcript + citation JSON
miindex --config config.json grab VIDEO_ID 12.5 22.0

# Index stats
miindex --config config.json stats

# Inspect / toggle creator channels discovered from playlists
miindex --config config.json sources list
miindex --config config.json sources disable CHANNEL_ID

# Transcribe and index local archival media files (whisper.cpp)
miindex --config config.json sync-local
miindex --config config.json sync-local --full

# Start the localhost bridge for the browser extension
miindex --config config.json serve
```

## Browser extension setup

1. Open `chrome://extensions` (or `edge://extensions` / Brave equivalent).
2. Enable **Developer mode**.
3. Click **Load unpacked** → select the `Miindex/extension` folder.
4. Run `miindex --config config.json serve` in the background (leave it running while you use the extension).
5. Click the Miindex toolbar icon, or press **Alt+Shift+N** to open the side panel.
6. Press **⚙ Settings** to add channels or playlists by URL, `@handle`, `UC…` or `PL…` ID, edit bridge/local-archive options, toggle discovered creator channels, and trigger **Run sync now**. No JSON editing required.
7. Type an exact phrase in quotes, filter by channel/date, click **Watch at MM:SS** to jump straight to the moment, or **Grab ±4s clip + transcript** to export.

The Settings UI talks to the localhost bridge (`/config`, `/resolve`, `/sync`, `/sync/status`, `/sources`), which writes your `config.json` and applies changes immediately without restarting the bridge. Only local extension origins are allowed to call the bridge (CORS allowlist).

### Working with lots of results

- **Full tab ↗** (side panel / popup) opens `results.html` in a full browser tab for much more reading room; the side panel itself also expands when you drag its divider.
- **Group by video** (on by default) collapses repeated video titles into one collapsible section per video with a hit count (`18×`), so 60 hits from 4 videos become 4 scannable rows.
- **Show 60 / 120 / 250 / 500** sets the initial result cap; **Load N more** appends the next page when more matches exist.
- **Density: Compact** tightens row padding for maximum hits on screen.
- Click a timestamp (`04:00`) or **Watch at MM:SS** to jump to that moment.

The extension talks only to `http://127.0.0.1:18765`. The bridge has an explicit extension-origin CORS allowlist, so ordinary web pages cannot read your local index. If you change `port` in `config.json`, update `const BASE` in `extension/panel.js` to match.

## Themes

Miindex ships with a **Tequila Sunrise** default (plum, magenta, lavender, coral and amber) plus all 20 palettes from `extension/themes/ThemeSwatches.json` (copied from the canonical Apex Flow swatch catalogue). Settings → **Theme** lets you switch palettes or load your own theme JSON in the same format; text contrast is checked automatically.

## Web clipper (extension popup)

The browser extension is a lightweight secondary UI: click **✂ Clip this page** to index the current page's title, URL and visible text into the local DB under `Web clips / <domain>`. It uses the `activeTab` permission (temporary access only when you click) — no broad browsing-history permission, no cloud.

## Browser bookmarks (selected folders only)

The extension requests the `bookmarks` permission so you can pick **specific** bookmark folders in Settings. Selected folders are sent to the local bridge and their titles + URLs are indexed into the same FTS5 database, showing up in search under `Bookmarks bar / <Folder>` etc. Only ticked folders are indexed, and re-running "Index selected folders" replaces the previous bookmark set. No bookmarks leave your machine.

**Fetch page text:** by default only bookmark titles and URLs are searchable. Click **Fetch page text** in Settings (or run `miindex --config config.json crawl-bookmarks`) to bulk-download the bookmarked pages and index their visible body text too, so you can search article contents. It is resumable (skips already-fetched bookmarks), uses 6 parallel requests with a 12s timeout and 5 MB cap, and records failures (`http_403`, `timeout`, etc.) without deleting the bookmark. `--full` refreshes all; `--limit N` caps a run. Dead or blocked pages remain searchable by their title and URL.

## Instagram (passive capture)

Enable **Instagram passive capture** in Settings → Connected platforms (stored in extension `chrome.storage.local`). A content script on `instagram.com` observes posts rendered in your feed, Saved and Liked pages as you scroll — **no clicking, no GraphQL calls, no credential extraction**. Captured captions, authors, shortcodes and timestamps are deduplicated and sent to the local `/capture` endpoint, appearing in search under `Instagram / Feed`, `Instagram / Saved`, `Instagram / Liked`, etc.

Only posts you actually scroll past are captured. A parser for your full **Meta data export** (historical posts, likes and saves you haven't scrolled through) is planned.

## Export format

Each grab writes three files into `clip_dir` (default `~/Movies/Miindex Clips`, created automatically on first grab):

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

- **"bridge offline"** in extension → run `miindex --config config.json serve`.
- **No transcript hits** → check `stats` to see segment count; run `sync --full` if the index was built with an older parser. Some videos have captions disabled (`transcript_source = none`).
- **`yt-dlp` bot checks** → update `yt-dlp` (`brew upgrade yt-dlp`). For stubborn channels, add `--cookies-from-browser chrome` to the `yt-dlp` invocations in `src/youtube.rs`.
- **Wrong channel indexed** → use the `UC...` channel ID in `config.json` rather than a handle.
