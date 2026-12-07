# IPTV Player

A Tauri + Svelte desktop application for watching IPTV live channels, movies, and series. Built for WebKitGTK on Linux with robust codec detection, automatic transcoding, and audio remuxing.

## Features

- **Live TV, VOD, Series** — Xtream Codes compatible API
- **Smart codec handling** — Automatic probing via `ffprobe`; native HLS for H.264/AAC, audio-only remux for H.264 + Dolby/MP2, full H.264 transcode for MPEG-2/HEVC/other
- **No upscaling** — SD channels stay at native resolution; 4K downscaled to 720p
- **HDR tone-mapping** — Optional PQ/HLG → SDR (BT.709) when source is truly HDR
- **Embedded assets** — Production builds include the frontend via Tauri `custom-protocol` (no dev server on port 1420)
- **Desktop integration** — `.desktop` entries for app menu and desktop shortcut

## Prerequisites

- **Linux** (tested on Ubuntu 24.04 / GNOME / Wayland + XWayland)
- **Rust** ≥ 1.75 (`rustup`)
- **Node.js** ≥ 20 (via `nvm` recommended; system Node 14 is too old for Vite 6)
- **ffmpeg** + `ffprobe` (with `libx264`, `libfdk-aac` or native AAC encoder)
- **GStreamer** 1.24+ with `gstreamer1.0-libav` (for WebKitGTK MSE decoding)
- **WebKitGTK** 2.52+ (provided by `libwebkit2gtk-4.1-0` / `webkit2gtk-4.1`)

```bash
# Ubuntu / Debian
sudo apt update && sudo apt install -y \
  libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev \
  gstreamer1.0-libav gstreamer1.0-plugins-bad gstreamer1.0-plugins-ugly \
  ffmpeg pkg-config libssl-dev build-essential curl
```

## Development

```bash
# Use Node 22 (Vite 6 requires ≥ 18)
export PATH="$HOME/.nvm/versions/node/v22.23.5/bin:$PATH"

# Frontend dev server (port 1420)
npm run dev

# In another terminal, run Tauri with dev frontend
cargo tauri dev
```

## Production Build / Release

Tauri release builds **must** include the `custom-protocol` feature. Without it, the app tries to load the dev server at `http://localhost:1420` instead of the embedded frontend.

### Build release binary

```bash
# From the repository root

# 1. Use a compatible Node version (Vite 6 requires Node >= 18)
export PATH="$HOME/.nvm/versions/node/v22.23.5/bin:$PATH"
node -v
npm -v

# 2. Install dependencies (clean install recommended for releases)
npm ci

# 3. Build the frontend assets into dist/
npm run build

# 4. Build the release binary with embedded frontend assets
cd src-tauri
cargo build --release --features custom-protocol
```

Output:

| Artifact | Path |
|----------|------|
| Release binary | `src-tauri/target/release/iptv-app` |
| Frontend bundle | `dist/` |

### Alternative: Tauri bundler

To build the release binary and platform bundles through the Tauri CLI:

```bash
# From the repository root
export PATH="$HOME/.nvm/versions/node/v22.23.5/bin:$PATH"
npm run tauri -- build --features custom-protocol
```

This uses `beforeBuildCommand` from `src-tauri/tauri.conf.json` (`npm run build`) and produces bundle artifacts under `src-tauri/target/release/bundle/`.

### Verify the release binary

Run these checks before publishing or installing the binary:

```bash
# From the repository root

# 1. No connection to the Vite dev server (port 1420)
strace -f -e trace=connect ./src-tauri/target/release/iptv-app 2>&1 | grep -c "htons(1420)"
# Expected: 0

# 2. Embedded frontend assets are present in the binary
strings ./src-tauri/target/release/iptv-app | grep -oE "index-[A-Za-z0-9_-]+\.(js|css)" | sort -u
# Expected: index-<hash>.js and index-<hash>.css

# 3. Smoke test launch
./src-tauri/target/release/iptv-app
```

### Create a Release Candidate (RC)

Use a dedicated branch/PR; do **not** commit directly to `master`/`main`. A human maintainer reviews and merges the PR.

```bash
# 1. Start from up-to-date master
git checkout master
git pull origin master

# 2. Create an RC branch
git checkout -b chore/bump-X.Y.Z-rc

# 3. Bump version in all app metadata files
#    - package.json               -> "version": "X.Y.Z-RC"
#    - src-tauri/Cargo.toml       -> version = "X.Y.Z-RC"
#    - src-tauri/tauri.conf.json  -> "version": "X.Y.Z-RC"
#    Update Cargo.lock by running a cargo command after the bump:
cd src-tauri
cargo check
cd ..

# 4. Verify the RC build (custom protocol required)
export PATH="$HOME/.nvm/versions/node/v22.23.5/bin:$PATH"
npm ci
npm run build
cd src-tauri
cargo build --release --features custom-protocol
cd ..

# 5. Commit and push the RC branch
git add package.json src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/tauri.conf.json
git commit -m "chore: bump version to X.Y.Z-RC"
git push -u origin chore/bump-X.Y.Z-rc
```

Then open a PR targeting `master`, e.g. `chore: bump version to X.Y.Z-RC`. After human review/approval, a maintainer merges it to `master`.

### Promote RC to final release

After the RC PR is merged to `master` by a maintainer:

```bash
# 1. Start from merged master
git checkout master
git pull origin master

# 2. Create a release branch
git checkout -b release/X.Y.Z

# 3. Bump versions to the final release (remove -RC)
#    - package.json               -> "version": "X.Y.Z"
#    - src-tauri/Cargo.toml       -> version = "X.Y.Z"
#    - src-tauri/tauri.conf.json  -> "version": "X.Y.Z"
cd src-tauri
cargo check
cd ..

# 4. Build/verify with custom protocol
export PATH="$HOME/.nvm/versions/node/v22.23.5/bin:$PATH"
npm ci
npm run build
cd src-tauri
cargo build --release --features custom-protocol
cd ..

# 5. Commit and push
git add package.json src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/tauri.conf.json
git commit -m "chore: release X.Y.Z"
git push -u origin release/X.Y.Z
```

Open a PR targeting `master`. After a human maintainer merges the release PR, tag the release from `master`:

```bash
git checkout master
git pull origin master
git tag -a vX.Y.Z -m "Release vX.Y.Z"
git push origin vX.Y.Z
```

## Desktop Installation

Installing the `.deb` registers the menu entry automatically (and `apt remove`
removes it). The manual `.desktop` files below are only for running the build
output directly from the source tree — **do not create them if you installed the
`.deb`**, or you'll get a duplicate icon.

For a dev/source-tree launcher, create:

| File | Purpose |
|------|---------|
| `~/.local/share/applications/com.iptv.player.desktop` | App menu entry |
| `~/Bureau/IPTV Player.desktop` | Desktop shortcut |

Both point to the release binary with:
```ini
Exec=/home/mohamed/projects/sam-tv/iptv-app/src-tauri/target/release/iptv-app
Path=/home/mohamed/projects/sam-tv/iptv-app
StartupWMClass=iptv-app
```

Validate and refresh:
```bash
desktop-file-validate ~/.local/share/applications/com.iptv.player.desktop
desktop-file-validate ~/Bureau/"IPTV Player.desktop"
update-desktop-database ~/.local/share/applications
```

Launch from terminal to test:
```bash
gio launch ~/Bureau/"IPTV Player.desktop"
```

## MPV Playback Engine (test branch)

This branch adds an alternative native playback engine backed by **mpv**.
mpv decodes H.264, HEVC, MPEG-2, AC-3/E-AC-3, MP2 and DTS natively (with
hardware acceleration) and needs no `ffprobe` probe or `ffmpeg` transcode
proxy. The existing WebKitGTK + hls.js engine is still available for
comparison.

**Packaged installs:** the `.deb` bundles the mpv runtime and declares the
system libraries mpv links against (`ffmpeg` for `ffprobe`, plus
`libarchive13t64`, `libdvdnav4`, `libuchardet0`,
`libpipewire-0.3-0t64`), so
`apt install ./IPTV-Player_*.deb` works out of the box.

**Dev / from source:** install mpv either system-wide or locally (no root):

```bash
sudo apt install mpv          # option A
./scripts/setup-mpv.sh        # option B: extracts mpv into tools/mpv/
```

`setup-mpv.sh` also copies the runtime to `src-tauri/resources/mpv/` so a
release `.deb` bundles mpv. The app resolves mpv in this order:
`IPTV_MPV_BIN` → local `tools/mpv/` → bundled `resources/mpv/` → system `mpv`.

In the player header, use the **MPV / WebKit** switch to compare engines on
the same channel. With MPV selected the video is rendered in mpv's own
window; the app modal mirrors mpv's state and provides transport controls.

See [`docs/mpv-player.md`](docs/mpv-player.md) for architecture, troubleshooting
and limitations.

## Configuration

On first launch, a config modal asks for:
- **Server URL** — e.g. `http://zertytv.ink:8080`
- **Username / Password** — Xtream Codes credentials

Stored in `~/.local/share/com.iptv.player/config.json`.

## Codec Support Matrix

| Source Video | Source Audio | Playback Mode | Notes |
|--------------|--------------|---------------|-------|
| H.264 | AAC / MP3 / Opus / Vorbis / FLAC | **Native HLS** | Direct via hls.js / MSE |
| H.264 | AC-3 / E-AC-3 / DTS / MP2 / AC-4 | **Audio Remux** | Video copied, audio → AAC 192k |
| HEVC (≤1080p) | Any | **Transcode** | → H.264 720p25 AAC 128k |
| HEVC (4K) | Any | **Transcode + Warn** | → H.264 720p25, buffering likely |
| MPEG-2 / MPEG-4 / VC-1 | Any | **Transcode** | → H.264 720p25 AAC 128k |
| No video (radio) | Any | **Native** | Audio only |

Logs appear in the terminal running the app:
```
[codec] /live/.../645.m3u8 video=mpeg2video profile=Main 720x576 yuv420p fps=25/1 hdr=-/- audio=mp2 ch=2 rate=48000
[codec] proxy requested: mpeg2video 720x576 is not supported by WebKitGTK; converting to H.264
[transcode] mode=video max_height=720 hdr_tonemap=false url=/live/.../645.m3u8
```

See `docs/codecs.md` for full methodology, benchmarks, and HDR tone-mapping details.

## Known Limitations

- **4K channels** — Transcoding 4K HEVC → 720p H.264 in real time depends on CDN throughput (~200 KB/s observed). Prefer HD variants.
- **VAAPI** — Not used; Intel iGPU driver on test machine only supports CQP mode which fails with fragmented MP4 output. CPU `libx264` is more reliable.
- **Probe latency** — `ffprobe` reads one segment before playback starts (adds ~1–3 s).
- **HDR** — Tone-mapping chain (`zscale` + `tonemap=hable`) validated on synthetic PQ source; no true HDR channel observed from this provider.

## Project Structure

```
├── src/
│   ├── App.svelte       # Main UI, player, codec decision logic
│   ├── app.css          # Styles (incl. codec badge, player notes)
│   └── main.ts          # Entry point
├── src-tauri/
│   ├── src/
│   │   └── main.rs      # Tauri commands: probe_stream_info, get_transcode_url, ffmpeg proxy server
│   ├── Cargo.toml       # Features: custom-protocol
│   └── tauri.conf.json  # Identifier, embedded assets
├── docs/
│   └── codecs.md        # Deep dive on codec detection & transcoding rules
└── package.json         # npm scripts, hls.js dependency
```

## License

MIT (or your choice)