#!/usr/bin/env bash
# Miindex installer — downloads a prebuilt release binary + MV3 extension,
# checks prerequisites, and writes a starter config. Local-only; no telemetry.
set -euo pipefail

REPO="${MIINDEX_REPO:-WOODSEE-DIGI/Miindex}"
VERSION="${MIINDEX_VERSION:-latest}"
INSTALL_DIR="${MIINDEX_INSTALL_DIR:-$HOME/.local/share/miindex}"
CONFIG_DIR="${MIINDEX_CONFIG_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/miindex}"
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
  say "Miindex installer ($REPO)"
  local target asset url tmp stage
  target="$(detect_target)"

  if ! need curl; then die "curl is required"; fi

  # Release assets are named with the exact tag, so resolve 'latest' first.
  if [ "$VERSION" = "latest" ]; then
    VERSION="$(curl -fsSL "https://api.github.com/repos/$REPO/releases/latest" \
      | sed -n 's/.*"tag_name": "\([^"]*\)".*/\1/p' | head -1)"
    [ -n "$VERSION" ] || die "could not determine latest release tag for $REPO"
  fi
  url="https://github.com/$REPO/releases/download/$VERSION/miindex-$VERSION-$target.tar.gz"

  say "Downloading $url"
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/miindex.XXXXXX")"
  trap 'rm -rf "$tmp"' EXIT
  curl -fL --retry 2 -o "$tmp/release.tar.gz" "$url"
  tar xzf "$tmp/release.tar.gz" -C "$tmp"
  stage="$(find "$tmp" -maxdepth 1 -type d -name 'miindex-*' | head -1)"
  [ -n "$stage" ] || die "archive did not contain a miindex-* directory"

  # Quick scan of downloaded binary before installing.
  if need clamscan; then
    say "Scanning downloaded binary"
    clamscan --no-summary "$stage/miindex" || die "malware scan failed"
  fi

  mkdir -p "$INSTALL_DIR"
  cp "$stage/miindex" "$INSTALL_DIR/miindex"
  chmod +x "$INSTALL_DIR/miindex"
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
  else
    say "Existing config kept at $CONFIG (not overwritten)"
  fi

  # Install auto-start service so the bridge is always available on login.
  say "Installing auto-start service"
  "$INSTALL_DIR/miindex" --config "$CONFIG" service install || warn "could not install auto-start service; start manually with: $INSTALL_DIR/miindex --config $CONFIG serve"

  # Fallback hostname mapping if mDNS is blocked on this network.
  if [ -f "$stage/scripts/setup-hostname.sh" ]; then
    bash "$stage/scripts/setup-hostname.sh" || true
  fi

  # Open the main web UI in the default browser.
  "$INSTALL_DIR/miindex" --config "$CONFIG" open || true

  cat <<EOF

Miindex is installed and starting.

Main web UI (any browser — Chrome, Firefox, Safari, Edge):
   http://miindex.local:18765
   (mDNS resolves it automatically; fallback: http://localhost:18765)

Optional browser extension (one-click web clipper):
   - Open chrome://extensions (or edge://extensions / Brave equivalent)
   - Enable Developer mode -> Load unpacked -> select:
     $INSTALL_DIR/extension

Useful commands:
   "$INSTALL_DIR/miindex" open                    # open the web UI
   "$INSTALL_DIR/miindex" --config "$CONFIG" service status
   "$INSTALL_DIR/miindex" --config "$CONFIG" serve   # run in foreground instead

Everything runs locally on 127.0.0.1. No account, API key, or telemetry.
EOF
}

main "$@"
