# Miindex installer for Windows — downloads prebuilt binary + MV3 extension.
# Local-only; no telemetry.
param(
  [string]$Repo = "WOODSEE-DIGI/Miindex",
  [string]$Version = "latest",
  [string]$InstallDir = "$env:LOCALAPPDATA\Miindex",
  [string]$ConfigDir = "$env:APPDATA\Miindex"
)
$ErrorActionPreference = "Stop"

if ($Version -eq "latest") {
  $rel = Invoke-RestMethod "https://api.github.com/repos/$Repo/releases/latest"
  $Version = $rel.tag_name
}
$asset = "miindex-$Version-x86_64-pc-windows-msvc.zip"
$url = "https://github.com/$Repo/releases/download/$Version/$asset"
$tmp = Join-Path $env:TEMP ("miindex-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force $tmp | Out-Null
try {
  Write-Host "==> Downloading $url"
  Invoke-WebRequest -Uri $url -OutFile (Join-Path $tmp "release.zip")
  Expand-Archive (Join-Path $tmp "release.zip") -DestinationPath $tmp -Force
  $stage = Get-ChildItem $tmp -Directory -Filter "miindex-*" | Select-Object -First 1
  if (-not $stage) { throw "Archive did not contain a miindex-* directory" }

  New-Item -ItemType Directory -Force $InstallDir | Out-Null
  Copy-Item (Join-Path $stage.FullName "miindex.exe") (Join-Path $InstallDir "miindex.exe") -Force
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

& "$InstallDir\miindex.exe" --config "$config" open | Out-Null

Write-Host @"

Miindex is installed.

Main web UI (any browser — Chrome, Firefox, Edge):
   http://miindex.local:18765
   (fallback: http://localhost:18765)

Start the bridge in the background:
   Start-Process -WindowStyle Hidden "$InstallDir\miindex.exe" -ArgumentList "--config", "$config", "serve"

Optional browser extension (one-click web clipper):
   - Open chrome://extensions -> Developer mode -> Load unpacked
   - Select: $InstallDir\extension

Everything runs locally on 127.0.0.1. No account, API key, or telemetry.
"@
