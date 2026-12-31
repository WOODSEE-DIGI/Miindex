<p align="center">
  <img src="extension/icon.png" alt="Miindex" width="120" height="120">
</p>

<h1 align="center">Miindex — your own local, customisable Google</h1>

<p align="center">
  <img src="extension/icon16.png" alt="" width="16" height="16">
  Local · Private · Offline-first · No account · No telemetry
</p>

## Screenshots

**Start page** — latest from your favourite channels, websites and Instagram accounts, with search below the divider:

| | |
|---|---|
| <img src="Screenshots/Miindex%20Main%20Page%201%20top.png" alt="Start page favourites grid" width="480"> | <img src="Screenshots/Miindex%20Main%20Page%202%20bottom.png" alt="Start page search section" width="480"> |
| <img src="Screenshots/Miindex%20Main%20Page%203%20source%20filters.png" alt="Source filters" width="480"> | <img src="Screenshots/Miindex%20Main%20Page%204%20Search.png" alt="Search results" width="480"> |

**Settings pages** — tabbed per source type, with confirmation before indexing dropped folders:

| | |
|---|---|
| <img src="Screenshots/Miindex%20Settings%20Page%201%20%20Overview.png" alt="Settings Overview and pinned sources" width="480"> | <img src="Screenshots/Miindex%20Settings%20Page%202%20Youtube.png" alt="Settings YouTube" width="480"> |
| <img src="Screenshots/Miindex%20Settings%20Page%203%20Websites.png" alt="Settings Websites and bookmarks" width="480"> | <img src="Screenshots/Miindex%20Settings%20Page%204%20local%20files.png" alt="Settings Local files" width="480"> |
| <img src="Screenshots/Miindex%20Settings%20Page%205%20Theme%20advanced.png" alt="Settings Theme and advanced" width="480"> | <img src="Screenshots/Miindex%20Chrome%20Extension.png" alt="Chrome extension clipper" width="480"> |

> Licensed under **PolyForm Noncommercial 1.0.0** (see `LICENSE.md`). Personal, research and commentary use only — no commercial resale or paid service.

**Miindex is a personal search engine you build yourself.** Instead of trusting a corporation to decide what the web contains, you feed it the websites, YouTube channels, Instagram accounts, bookmarks, notes and local files you actually care about. It catalogues all of their text in a local SQLite FTS5 index so you can find an exact phrase, a half-remembered sentence or a specific moment **in milliseconds**, completely offline.

And it doesn't stop at what you saved today: **once a source is added, new content published by that source is automatically indexed on your next sync.** Your favourite channels, websites and accounts become a living, personalised search index that grows with you.

> **Everything is local.** No cloud, no account, no API key, no telemetry, no search history leaving your machine. Your data lives in one SQLite file and a folder of local config. You control every source, and you can export your bookmark folder lists to share with mates so they can import the same sources and search them too.

## What you can feed into Miindex

| Source | How you add it | What gets indexed |
|---|---|---|
| **Websites & articles** | Import/tick bookmark folders, or click **✂ Clip this page** on any page you're browsing | Full page text, title, description, author, canonical URL, and outbound links |
| **YouTube channels & playlists** | Paste a channel URL, `@handle`, `UC…` ID or playlist URL in Settings | Every video's full transcript, title, description, upload date, thumbnails, plus **one-click clip export** |
| **Instagram** | Passive capture as you scroll (no clicks, no API calls, no cookies) | Captions, authors, shortcodes, timestamps |
| **Notes & documents** | Drag-and-drop a folder into Settings → **Notes & documents** (or pick one) | `.md`, `.txt`, `.html`, `.pdf` full text |
| **Local audio & video** | Drag-and-drop a folder into Settings → **Local archive** | On-device `whisper.cpp` transcription + clip export |

Every drop zone shows a **confirmation box** before indexing so you never add a folder by accident.

### Your start page: latest from favourites

The main page opens with a grid of the **latest articles, videos and posts from the sources you've starred** (★), interleaved so no single channel crowds out the rest. Star any channel, website domain or Instagram account from your results, and its newest content appears at the top of Miindex. The search box sits just below a clear divider — type a query and the grid gives way to instant, grouped results.

### Share your curated sources with friends

Your bookmark folders are just lists of URLs. Export a folder's URLs from Miindex and send the file to a friend — they import it into their own Miindex and instantly get the same catalogue of trusted websites, ready to search. No account sync, no shared database, no cloud: just a portable list of *your* taste.

### Video: YouTube channels + export

Add YouTube channels or curated playlists and Miindex indexes their transcripts into the same search index. Search an exact phrase spoken in a video, jump straight to the timestamp (`Watch at MM:SS`), or click **Grab ±4s clip + transcript** to export a Resolve-ready `.mp4` plus a timestamped transcript and citation JSON. Discovered creators from a playlist are filter-only unless you choose to **Track** them, keeping the index focused.

## Why this exists

Google is built to index the whole web and guess what you meant. Miindex is built to index **only what you trust**, and answer exactly. If you bookmark an article, you probably trust the author and want more of their work — Miindex keeps your bookmarks, their sites, their channels and their new output in one fast, private index that you can shape and share.

## Layout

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

## System requirements & recommended hardware

Miindex is a single local Rust binary (~30–80 MB RAM) backed by SQLite FTS5. **No GPU, cloud account, API key or database server is required.** Local transcription is optional and runs entirely on-device via `whisper.cpp`.

### Dependencies

| Component | Needed for | Installed by |
|---|---|---|
| Prebuilt `miindex` binary | Everything | `install.sh` / `install.ps1` |
| `yt-dlp` | YouTube discovery & captions | Homebrew (macOS) / pipx or package manager (Linux/Windows) |
| `ffmpeg` | Video/audio clip export (`Grab ±4s`) | Homebrew / package manager |
| `pdftotext` (poppler) | Indexing `.pdf` notes | Homebrew / `poppler-utils` |
| `whisper-cli` + GGML model | **Optional** — local audio/video transcription only | Manual (see Settings → Local archive) |
| `clamscan` (ClamAV) | Optional installer malware scan | Optional |

### RAM & storage tiers

| Use case | Minimum RAM | Disk |
|---|---|---|
| Websites, bookmarks, YouTube captions, Instagram, notes/docs, search, clip export | **8 GB** | Few hundred MB–few GB (10,000 websites ≈ 1–20 GB of text/FTS/link graph) |
| Local transcription with `tiny.en` / `base.en` (~75–142 MB model) | **8 GB** | +0.2 GB |
| Local transcription with `small.en` (~466 MB model) | **8 GB** (unverified speed on A18 Pro) | +0.5 GB |
| Local transcription with `medium.en` (~1.5 GB) / `large-v3` (~3.1 GB) — **recommended minimum: 16 GB** | **16 GB+** | +1.5–3.5 GB |
| Archiving full local video files in addition to the index | — | 100s of GB–TB (media only; the index stays small) |

Whisper model RAM footprints (CPU AVX2 on x86, Apple Silicon Core ML on M/A-series; no GPU needed):
`tiny.en` ~1 GB · `base.en` ~1.5 GB · `small.en` ~2.5 GB · `medium.en` ~5 GB · `large-v3` ~8–10 GB.

Supported OS: macOS (arm64 / x86_64), Windows 10+ (x86_64), Linux x86_64. Main web UI works in Chrome, Firefox, Safari and Edge; the optional MV3 clipper extension is Chromium-family. On macOS/Linux the installer sets up a login auto-start service (launchd / systemd user); on Windows `install.ps1` prints the background-start command.

### Apple Silicon Macs

All Apple Silicon Macs (M1 through M6, A18 Pro) run the `aarch64-apple-darwin` build. **RAM is the deciding factor for local Whisper transcription, not chip generation** — so even an original M1 works well if it has enough unified memory.

**Mac mini (the ideal always-on local search box)** — memory configs verified from [Wikipedia's Mac mini spec tables](https://en.wikipedia.org/wiki/Mac_mini), [Apple Tech Specs](https://www.apple.com/mac-mini/specs/):

| Model | Unified memory | Miindex fit |
|---|---|---|
| **M1 (2020)** | 8 GB (configurable to 16 GB) | 8 GB: core Miindex + `tiny.en`/`base.en` Whisper. **16 GB config: `medium.en` / `large-v3` viable** — an M1 with 16 GB is still a perfectly good always-on Miindex server |
| **M2 (2023)** | 8 GB (configurable to 16 / 24 GB) | Same as M1; 16/24 GB config handles `medium.en` / `large-v3` |
| **M2 Pro (2023)** | 16 GB (configurable to 32 GB) | 16 GB hits the recommended minimum; 32 GB comfortable for `large-v3` + large index |
| **M4 (2024)** | 16 GB (configurable to 24 GB; 32 GB until May 2026) | Great compact always-on server; `medium.en` on base, `large-v3` with 24/32 GB |
| **M4 Pro (2024)** | 24 GB (configurable to 48 GB; 64 GB until May 2026) | Excellent for heavy local transcription + big FTS5 index |
| **M6 (2026)** | 16 GB (configurable to 24 / 32 GB), 153–170 GB/s, 2.5Gb Ethernet, 3× Thunderbolt 4 | 16 GB base hits the recommended minimum; 24/32 GB comfortable for `large-v3` |
| **M5 Pro (2026)** | 24 GB (configurable to 48 / 64 GB), 307 GB/s, Thunderbolt 5 | Best small-footprint server for heavy transcription |

**Other Apple Silicon machines:**

| Machine | Config | Miindex fit |
|---|---|---|
| **MacBook Neo** | A18 Pro, 8 GB unified, 60 GB/s, 256/512 GB SSD ([Apple specs](https://www.apple.com/macbook-neo/specs/)) | **Full Miindex works** (web/YouTube/bookmarks/docs, favourites, clip export). Use `tiny.en`/`base.en` (or `small.en`) for local transcription; `large-v3` is too large for 8 GB |
| **M1 Max 64 GB / M1 Ultra 128 GB** | Apple Silicon, high unified memory | Run `large-v3` with large headroom and instant FTS5 via page cache |

**Rule of thumb:** **8 GB** = full Miindex + `tiny.en`/`base.en` (or `small.en`); **16 GB or more** = the recommended minimum for `medium.en` / `large-v3`. Chip generation affects transcription *speed*, not whether it works.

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

**Fetch page text:** by default only bookmark titles and URLs are searchable. Click **Fetch page text** in Settings (or run `miindex --config config.json crawl-bookmarks`) to bulk-download the bookmarked pages and index their visible body text too, so you can search article contents. It is resumable (skips already-fetched bookmarks), uses 12 parallel requests with a 12s timeout and 5 MB cap, and records failures (`http_403`, `timeout`, etc.) without deleting the bookmark. `--full` refreshes all; `--limit N` caps a run. Dead or blocked pages remain searchable by their title and URL.

While fetching, Miindex also records each page's author, canonical URL and editorial outbound links in the local `web_pages` / `web_links` graph (`GET /web-graph` shows counts). That's the foundation for controlled, trust-seeded discovery from the sources you chose — never an uncontrolled crawl of the open web.

**Share a bookmark folder:** export the selected folder's URLs as a plain text/JSON list from Settings and send it to a friend — they can import the same list into their own local Miindex and search the same trusted sites. No accounts, no cloud, no shared database.

## Favourites & start page

Click **☆ / ★** beside any result in search mode to pin that source (a YouTube channel, website domain or Instagram account). The main page then opens with **Latest from your favourites** — a responsive grid of thumbnail + summary cards showing the newest content from each pinned source, round-robined so every favourite gets airtime. Pinned sources appear as chips you can remove with `×`.

The API behind it is local-only: `GET/POST/DELETE /favourites` and `GET /feed`.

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
