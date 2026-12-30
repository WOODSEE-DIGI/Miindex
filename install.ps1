# NewsIndex installer for Windows — downloads prebuilt binary + MV3 extension.
# Local-only; no telemetry.
param(
  [string]$Repo = "WOODSEE-DIGI/NewsIndex",
  [string]$Version = "latest",
  [string]$InstallDir = "$env:LOCALAPPDATA\NewsIndex",
  [string]$ConfigDir = "$env:APPDATA\NewsIndex"
)
$ErrorActionPreference = "Stop"

if ($Version -eq "latest") {
  $rel = Invoke-RestMethod "https://api.github.com/repos/$Repo/releases/latest"
  $Version = $rel.tag_name
}
$asset = "newsindex-$Version-x86_64-pc-windows-msvc.zip"
$url = "https://github.com/$Repo/releases/download/$Version/$asset"
$tmp = Join-Path $env:TEMP ("newsindex-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force $tmp | Out-Null
try {
  Write-Host "==> Downloading $url"
  Invoke-WebRequest -Uri $url -OutFile (Join-Path $tmp "release.zip")
  Expand-Archive (Join-Path $tmp "release.zip") -DestinationPath $tmp -Force
  $stage = Get-ChildItem $tmp -Directory -Filter "newsindex-*" | Select-Object -First 1
  if (-not $stage) { throw "Archive did not contain a newsindex-* directory" }

  New-Item -ItemType Directory -Force $InstallDir | Out-Null
  Copy-Item (Join-Path $stage.FullName "newsindex.exe") (Join-Path $InstallDir "newsindex.exe") -Force
  if (Test-Path (Join-Path $InstallDir "extension")) { Remove-Item (Join-Path $InstallDir "extension") -Recurse -Force }
  Copy-Item (Join-Path $stage.FullName "extension") $InstallDir -Recurse -Force

  foreach ($tool in @("yt-dlp", "ffmpeg")) {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
      Write-Warning "$tool is missing — install it via winget or scoop before syncing"
    }
  }

  New-Item -ItemType Directory -Force $ConfigDir | Out-Null
  $config = Join-Path $ConfigDir "config.json"
  if (-not (Test-Path $config)) {
    Copy-Item (Join-Path $stage.FullName "config.example.json") $config
    Write-Host "==> Created starter config at $config"
  } else {
    Write-Host "==> Existing config kept at $config"
  }
} finally {
  Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host @"

Setup complete.

1. Start the local bridge:
   & "$InstallDir\newsindex.exe" --config "$config" serve

2. Load the browser extension:
   - Open chrome://extensions -> Developer mode -> Load unpacked
   - Select: $InstallDir\extension

3. Click the NewsIndex toolbar icon and press ⚙ Settings to add channels /
   playlists by URL, then "Run sync now".
"@
