#!/usr/bin/env bash
# Installs a local, self-contained mpv under tools/mpv/ without root.
#
# The app resolves tools/mpv/usr/bin/mpv automatically (see
# src-tauri/src/mpv.rs), so the desktop shortcut keeps working even when mpv
# is not installed system-wide.
#
# Usage:
#   scripts/setup-mpv.sh           # install if missing
#   scripts/setup-mpv.sh --force   # re-download and re-extract
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEST="$ROOT/tools/mpv"
CACHE="$ROOT/tools/.apt-cache"
DEBS="$ROOT/tools/.apt-debs"

log() { printf '\033[1;34m[mpv-setup]\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m[mpv-setup]\033[0m %s\n' "$*" >&2; exit 1; }

if command -v mpv >/dev/null 2>&1; then
  log "System mpv found: $(command -v mpv)"
  exit 0
fi

if [[ -x "$DEST/usr/bin/mpv" && "${1:-}" != "--force" ]]; then
  LIB_PATH="$(find "$DEST/usr/lib" -maxdepth 1 -type d 2>/dev/null | paste -sd: || true)"
  if LD_LIBRARY_PATH="$LIB_PATH" "$DEST/usr/bin/mpv" --version >/dev/null 2>&1; then
    log "Local mpv already installed at $DEST/usr/bin/mpv"
    exit 0
  fi
fi

command -v apt-get >/dev/null 2>&1 || die "apt-get not found. Install mpv manually (sudo apt install mpv) and re-run."
command -v dpkg >/dev/null 2>&1 || die "dpkg not found."

log "Downloading mpv and its missing runtime dependencies (no root required)…"
rm -rf "$DEBS"
mkdir -p "$DEBS" "$CACHE"

apt-get \
  -o Debug::NoLocking=1 \
  -o Dir::Cache="$CACHE" \
  -o Dir::Cache::archives="$DEBS" \
  install --download-only --reinstall --no-install-recommends -y mpv \
  >/dev/null

shopt -s nullglob
debs=("$DEBS"/*.deb)
[[ ${#debs[@]} -gt 0 ]] || die "No packages were downloaded. Run 'sudo apt update' and retry."

log "Extracting ${#debs[@]} package(s) into $DEST…"
rm -rf "$DEST"
mkdir -p "$DEST"
for deb in "${debs[@]}"; do
  dpkg -x "$deb" "$DEST"
done

# Mirror the packaged runtime into the Tauri resources so a release build can
# bundle mpv out of the box. Only bin/ + lib/ are needed at runtime (share/
# is docs/manpages/desktop files; etc/mpv is harmless but unused).
RES="$ROOT/src-tauri/resources/mpv"
rm -rf "$RES/usr" "$RES/etc"
mkdir -p "$RES/usr"
cp -a "$DEST/usr/bin" "$RES/usr/bin"
cp -a "$DEST/usr/lib" "$RES/usr/lib"
if [[ -d "$DEST/etc/mpv" ]]; then
  cp -a "$DEST/etc" "$RES/etc"
fi
chmod +x "$RES/usr/bin/mpv" 2>/dev/null || true
log "Copied mpv runtime to src-tauri/resources/mpv/ for bundling."

LIB_PATH="$(find "$DEST/usr/lib" -maxdepth 1 -type d | paste -sd:)"
if ! LD_LIBRARY_PATH="$LIB_PATH" "$DEST/usr/bin/mpv" --version >/dev/null 2>&1; then
  missing="$(LD_LIBRARY_PATH="$LIB_PATH" ldd "$DEST/usr/bin/mpv" 2>/dev/null | grep 'not found' | tr '\n' ' ' || true)"
  die "Extracted mpv does not run. Missing libraries: ${missing:-unknown}"
fi

log "OK: $(LD_LIBRARY_PATH="$LIB_PATH" "$DEST/usr/bin/mpv" --version | head -1)"
log "The app resolves $DEST/usr/bin/mpv automatically."
log "For a system-wide install instead: sudo apt install mpv"
