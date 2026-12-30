#!/usr/bin/env bash
# NewsIndex installer — downloads a prebuilt release binary + MV3 extension,
# checks prerequisites, and writes a starter config. Local-only; no telemetry.
set -euo pipefail

REPO="${NEWSINDEX_REPO:-WOODSEE-DIGI/NewsIndex}"
VERSION="${NEWSINDEX_VERSION:-latest}"
INSTALL_DIR="${NEWSINDEX_INSTALL_DIR:-$HOME/.local/share/newsindex}"
CONFIG_DIR="${NEWSINDEX_CONFIG_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/newsindex}"
CONFIG="$CONFIG_DIR/config.json"

say() { printf '\n==> %s\n' "$*"; }
warn() { printf 'warning: %s\n' "$*" >&2; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

need() { command -v "$1" >/dev/null 2>&1; }

detect_target() {
  local os arch
  os="$(uname -s)"
  arch="$(uname -m)"
  case "$os" in
    Darwin) [ "$arch" = arm64 ] && echo aarch64-apple-darwin || echo x86_64-apple-darwin ;;
    Linux)  [ "$arch" = x86_64 ] && echo x86_64-unknown-linux-gnu || die "unsupported Linux arch: $arch" ;;
    *) die "unsupported OS: $os (Windows users: see install.ps1)" ;;
  esac
}

install_brew_pkg() {
  if ! need "$1"; then
    if need brew; then
      say "Installing $1 via Homebrew"
      brew install "$1"
    else
      warn "$1 is missing — install it manually (https://brew.sh or $1's site)"
    fi
  fi
}

main() {
  say "NewsIndex installer ($REPO)"
  local target asset url tmp stage
  target="$(detect_target)"

  if ! need curl; then die "curl is required"; fi

  if [ "$VERSION" = "latest" ]; then
    url="https://github.com/$REPO/releases/latest/download/newsindex-latest-$target.tar.gz"
  else
    url="https://github.com/$REPO/releases/download/$VERSION/newsindex-$VERSION-$target.tar.gz"
  fi
  # Fallback: release asset names include the exact tag, so resolve the tag when 'latest'.
  if [ "$VERSION" = "latest" ]; then
    tag="$(curl -fsSL "https://api.github.com/repos/$REPO/releases/latest" | sed -n 's/.*"tag_name": "\([^"]*\)".*/\1/p' | head -1)"
    [ -n "$tag" ] || die "could not determine latest release tag for $REPO"
    url="https://github.com/$REPO/releases/download/$tag/newsindex-$tag-$target.tar.gz"
    VERSION="$tag"
  fi

  say "Downloading $url"
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/newsindex.XXXXXX")"
  trap 'rm -rf "$tmp"' EXIT
  curl -fL --retry 2 -o "$tmp/release.tar.gz" "$url"
  tar xzf "$tmp/release.tar.gz" -C "$tmp"
  stage="$(find "$tmp" -maxdepth 1 -type d -name 'newsindex-*' | head -1)"
  [ -n "$stage" ] || die "archive did not contain a newsindex-* directory"

  # Quick scan of downloaded binary before installing.
  if need clamscan; then
    say "Scanning downloaded binary"
    clamscan --no-summary "$stage/newsindex" || die "malware scan failed"
  fi

  mkdir -p "$INSTALL_DIR"
  cp "$stage/newsindex" "$INSTALL_DIR/newsindex"
  chmod +x "$INSTALL_DIR/newsindex"
  rm -rf "$INSTALL_DIR/extension"
  cp -R "$stage/extension" "$INSTALL_DIR/extension"
  say "Installed binary + extension to $INSTALL_DIR"

  if [ "$(uname -s)" = "Darwin" ]; then
    install_brew_pkg yt-dlp
    install_brew_pkg ffmpeg
    install_brew_pkg whisper-cli   # optional, for local archival transcription
  else
    need yt-dlp || warn "yt-dlp missing — install via pipx/pip or your package manager"
    need ffmpeg || warn "ffmpeg missing — install via your package manager"
  fi

  mkdir -p "$CONFIG_DIR"
  if [ ! -f "$CONFIG" ]; then
    cp "$stage/config.example.json" "$CONFIG"
    say "Created starter config at $CONFIG"
    say "Edit it to add your channels and playlists — or use the extension's ⚙ Settings page."
  else
    say "Existing config kept at $CONFIG (not overwritten)"
  fi

  cat <<EOF

Setup complete.

1. Start the local bridge:
   "$INSTALL_DIR/newsindex" --config "$CONFIG" serve

2. Load the browser extension:
   - Open chrome://extensions (or edge://extensions / Brave equivalent)
   - Enable Developer mode
   - Click Load unpacked -> select:
     $INSTALL_DIR/extension

3. Click the NewsIndex toolbar icon and press ⚙ Settings to add channels /
   playlists by URL, then "Run sync now".

Everything runs locally on 127.0.0.1. No account, API key, or telemetry.
EOF
}

main "$@"
