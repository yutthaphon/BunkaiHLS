<p align="center">
  <a href="https://yutthaphon.github.io/BunkaiHLS/">
    <img src="docs/images/hero-banner.svg" alt="BunkaiHLS — NVENC Demuxed fMP4 HLS &amp; Multi-Track Streaming Studio for Windows 11" width="100%" />
  </a>
</p>

<p align="center">
  <strong>🇬🇧 English</strong> &nbsp;·&nbsp;
  <a href="README.th.md">🇹🇭 ภาษาไทย (Thai README)</a> &nbsp;·&nbsp;
  <a href="https://yutthaphon.github.io/BunkaiHLS/">🌐 Documentation (GitHub Pages)</a> &nbsp;·&nbsp;
  <a href="https://github.com/yutthaphon/BunkaiHLS/releases/latest">⬇ Download v1.3.0</a>
</p>

<p align="center">
  <a href="https://github.com/yutthaphon/BunkaiHLS/releases/latest"><img src="https://img.shields.io/badge/release-v1.3.0-f59e0b?style=flat-square" alt="Release v1.3.0" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-10b981?style=flat-square" alt="MIT License" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2011%20x64-38bdf8?style=flat-square" alt="Windows 11 x64" />
  <img src="https://img.shields.io/badge/stack-Rust%20%2B%20Tauri%20v2%20%2B%20React%2019-6366f1?style=flat-square" alt="Rust + Tauri v2 + React 19" />
  <img src="https://img.shields.io/badge/GPU-NVENC%20%2F%20CUDA%20%2B%20CPU%20Fallback-22d3ee?style=flat-square" alt="NVENC / CUDA + CPU Fallback" />
</p>

---

**BunkaiHLS** is an open-source (`MIT`) native Windows desktop studio that transforms `.mkv` video files into **S3 / Cloudflare R2-ready Demuxed HLS (fMP4 / `.m4s`)** packages with **Multi-Resolution ABR** (`AV1` / `HEVC` / `H.264`), **Multi-Audio**, **Multi-Subtitle** (`WebVTT`, `ASS/SSA` with embedded fonts, and `PGS/VobSub` extraction), **Chapters / Skip Intro & Outro metadata**, **Stealth Anti-IDM packaging**, an **integrated `hls.js` Live Preview Player**, and a **concurrent SigV4 S3 / R2 uploader**.

Built with **Rust 2024 + Tauri v2 + React 19**, BunkaiHLS ships in a single `3.19 MB` per-user Windows installer (`NO Docker required`) featuring an **Ultra-Low-Overhead WebView2 Diet**, **parallel Batch Transcode + Independent Upload Queue**, **optional auto-cleanup after upload**, **bilingual GitHub Pages documentation (`docs/`)**, and **1-click SHA-256 verified silent `/S` auto-updates** inside **About & License**.

---

## S3-Ready Demuxed HLS Output Structure

```text
<output_dir>/
├── master.m3u8              # EXT-X-VERSION: 7 manifest linking ABR video, audio & subtitle groups
├── metadata.json            # Duration, codec, resolutions, audio/sub tracks, chapters, skip_intro/outro, poster, logo
├── poster.webp              # Optional extracted poster image (when libwebp is available)
├── stream_0/                # Video ABR renditions (e.g., 2160p, 1080p, 720p, 480p)
│   ├── playlist.m3u8
│   ├── init.mp4
│   └── seg_000.m4s ...
├── stream_a0/               # Demuxed AAC audio tracks (copy AAC or transcode DTS/TrueHD -> AAC)
│   ├── playlist.m3u8
│   ├── init.mp4
│   └── seg_000.m4s ...
├── subtitles/
│   └── <lang>_<idx>/
│       ├── sub.vtt          # Extracted & UTF-8 normalized WebVTT subtitles
│       ├── sub.ass          # Optional preserved ASS/SSA sidecar for styled rendering
│       └── pgs.json         # Optional bitmap cue metadata for PGS / VobSub tracks
├── fonts/                   # Optional extracted MKV font attachments (.ttf / .otf) for ASS playback
└── thumbs/                  # Optional seekbar preview sprite sheet + thumbnails.vtt
```

---

## Core Capabilities

### 1. NVIDIA NVENC / CUDA ABR Encoding with Automatic CPU Fallback
- **3 Video Codecs with Tuned Encoder ABR Ladders**: `H.264 / AVC` (`8-bit`), `HEVC / H.265` (`10-bit`), and `AV1` (`10-bit`, RTX 40+ `av1_nvenc` or `libsvtav1`), each offering `Balanced`, `High / Master`, and `R2 Saver` bitrate presets plus per-rendition custom overrides (`2160p`, `1080p`, `720p`, `480p`).
- **Seamless ABR Keyframe Alignment**: Enforces GOP/keyframe alignment dynamically matched to source framerate and segment length (`-g`, `-keyint_min`, `-sc_threshold 0`) so quality switching never stalls.
- **Hardware Acceleration & Fallback**: Uses `h264_nvenc` / `hevc_nvenc` / `av1_nvenc` + `scale_cuda` (`p1`–`p7` presets, live `nvidia-smi` VRAM/ENC/temperature telemetry) with automatic fallback to CPU (`libx264` / `libx265` / `libsvtav1` + `scale`) when needed, plus optional HDR-to-SDR tone mapping (`zscale` + `tonemap`).

### 2. Multi-Audio Demuxing & Multi-Format Subtitle Studio
- **Smart Audio Pipeline**: Probes every embedded stream (plus external sidecar audio files), stream-copies compatible AAC or transcodes DTS/TrueHD/FLAC/E-AC-3 to AAC Stereo/5.1, with optional **EBU R128 loudness normalization (`loudnorm`)** and editable display names/language badges.
- **Text & Image Subtitle Handling**: Converts text subtitles (`SRT`, `ASS`, `SSA`, `WebVTT`, `mov_text`) to clean UTF-8 `.vtt` with encoding detection, optionally preserves original `.ass` sidecars alongside extracted MKV font attachments, and flags/handles bitmap image subtitles (`PGS` / `VobSub`).

### 3. Stealth v2 Anti-IDM Packaging, Private Vault Bucket & Key Gateway v3
- **3 Active Security Modes**: `None`, standard `AES-128`, and **`Stealth v2` (per-episode secret vault + obfuscated manifests/segments)** — legacy `Stealth v1` static master key has been retired from active UI, player, and gateway templates.
- **Private Vault Bucket Isolation**: Optionally route `key.bin`, `vault.bin`, and `enc.key` to a separate Private R2/S3 Vault Bucket so sensitive key material never sits on a public CDN bucket.
- **Key Gateway v3 (ECDH P-256) Export**: Generates ready-to-deploy **Cloudflare Worker** (`worker.ts` with Private R2 Binding, `wrangler.toml`) and **Bun Docker** (AWS SigV4 Private Vault, `TRUST_PROXY`, bounded rate buckets) bundles using `POST /api/session` ECDH P-256 + `BNKW3\x01` key wrapping, paired with [**`bunkai-player v1.3.0`**](https://yutthaphon.github.io/bunkai-player/) (**Direct MP4/WebM/MKV + Multi-Quality `<source>` + Sidecar Audio Sync + Local File Drop**, **ASS `\t(...)` keyframes + Collision Stacking + Dual PGS**, **built-in Ambient Glow Canvas & Standalone Theater**, **Apple AirPlay**, and **Custom Google Cast CAF Receiver Web App `cast-receiver.html`**).
- **Client-Side Logo Overlay & Forensic Watermark**: Stores logo position (`top-left`, `top-right`, `bottom-left`, `bottom-right`), opacity, size, and link inside `metadata.json` instead of burning into video frames, alongside immutable forensic watermark metadata (composited into player screenshots).

### 4. Unified Batch Queue with Independent Background Upload
- **Folder Import & Unified Presets**: Drag-and-drop folders or multiple `.mkv` files, configure destination root, series slug, encoder ABR ladder, audio/sub rules, branding, and security in one place — with optional per-episode overrides.
- **Decoupled Transcode & Upload Pipeline**: As soon as an episode finishes transcoding, it enters the S3/R2 upload queue independently while the GPU immediately moves on to the next episode.
- **Pause, Resume, Restart & Auto-Cleanup**: Pause/resume active transcodes or uploads, restart stopped/failed episodes, persist queue state safely across restarts, and optionally delete local HLS output automatically once upload succeeds to save disk space (tracking total GB freed).

### 5. Integrated Live Preview Player (`hls.js` + Local HTTP Range Server)
- **Exact S3 MIME Local Server**: Embedded Axum server on `127.0.0.1` (ephemeral port) serves `.m3u8` (`application/vnd.apple.mpegurl`), `.m4s` (`video/iso.segment`), `.vtt` (`text/vtt; charset=utf-8`), and `.json` (`application/json; charset=utf-8`) with CORS headers.
- **Full Track & Chapter Controls**: Switch Video Quality (Auto / manual), Audio Tracks, Subtitles (incl. external subtitle loading), jump to Chapters / Skip Intro & Outro markers, and inspect `metadata.json` directly inside the app.

### 6. High-Throughput Concurrent S3 & Cloudflare R2 Uploader
- **AWS SigV4 Compatible**: Works with Cloudflare R2, AWS S3, SeaweedFS, MinIO, and S3-compatible object stores with configurable concurrency (default `64` workers), skip-existing resume, automatic cross-shard retry (`MAX_RETRIES = 8`, keep-alive tuning), connection testing, and optional CORS configuration.
- **Real-Time Progress & Export JSON**: Displays live file count, bytes, MB/s speed, ETA, and exports clean episode metadata JSON for external CMS / website ingestion.

### 7. Studio Hygiene, GitHub Pages Docs & 1-Click SHA-256 `/S` Auto-Updater
- **WebView2 Stability Diet**: Bounded renderer flags, `<StudioErrorBoundary>`, debounced queue persistence (`350ms` + `10s` checkpoints), throttled progress IPC (`250ms` visible / `1500ms` hidden), and occlusion-aware `nvidia-smi` polling keep UI memory lean even during multi-hour batch runs.
- **1-Click SHA-256 Verified Silent `/S` Auto-Installer & About View**: Checks `yutthaphon/BunkaiHLS` releases 3 seconds after launch, downloads installers strictly from HTTPS GitHub URLs, verifies PE (`MZ`) header and SHA-256 sidecar checksum, refuses to interrupt active FFmpeg/S3 jobs, runs silent `/S` upgrade & relaunches automatically, and ships a bilingual **GitHub Pages** site in `docs/`.

---

## Feature Comparison

| Feature / Capability | **BunkaiHLS** | FFmpeg CLI | HandBrake | Shaka Packager | MKVToolNix |
|---|:---:|:---:|:---:|:---:|:---:|
| **License & Cost** | **Free (`MIT`)** | Free (`LGPL/GPL`) | Free (`GPL-2.0`) | Free (`BSD-3`) | Free (`GPL-2.0`) |
| **Demuxed fMP4 HLS v7 + `metadata.json`** | ✅ Automated | ⚠️ Manual scripting | ❌ MP4/MKV only | ✅ CLI only | ❌ MKV only |
| **NVENC / CUDA + Auto CPU Fallback** | ✅ + Live VRAM | ⚠️ Manual flags | ✅ | ❌ No encoding | ❌ |
| **AV1 / HEVC / H.264 Tuned ABR Presets** | ✅ 3 Tiers + Custom | ❌ Manual | ⚠️ Single output | ❌ | ❌ |
| **Multi-Audio + `VTT` / `ASS` / `PGS` + Fonts** | ✅ Visual Editor | ⚠️ Manual mapping | ⚠️ Limited | ⚠️ Basic | ✅ Remux only |
| **Stealth Anti-IDM + Gateway Bundle Export** | ✅ Built-in | ❌ | ❌ | ⚠️ DRM only | ❌ |
| **Integrated `hls.js` Live Preview Player** | ✅ Built-in | ❌ | ❌ | ❌ | ❌ |
| **Parallel Batch + Independent S3/R2 Upload** | ✅ + Auto-Cleanup | ❌ | ⚠️ Queue only | ❌ | ❌ |
| **GitHub Auto-Update Checker** | ✅ Built-in | ❌ | ✅ | ❌ | ✅ |

---

## Architecture

```mermaid
flowchart TD
    UI["BunkaiHLS Studio UI (Tauri v2 + React 19 + Tailwind v4)<br/>WebView2 Diet · Error Boundary · Throttled IPC · About &amp; Auto-Updater"]
    IPC["Tauri v2 Commands &amp; Events<br/>transcode-progress · s3-upload-progress · bunkai://update-status"]
    Probe["probe.rs &amp; subtitles.rs &amp; pgs.rs<br/>FFprobe Track Inspection · ASS/SRT/VTT Encoding · PGS Bitmap Metadata"]
    Tx["transcode.rs &amp; stealth.rs &amp; gpu.rs<br/>NVENC/CUDA + CPU Fallback · Aligned-GOP fMP4 · Stealth v2 · nvidia-smi"]
    Prev["preview_server.rs<br/>Embedded Axum HTTP Range Server (Exact S3 MIME + CORS)"]
    S3["s3_upload.rs &amp; gateway_export.rs<br/>SigV4 Public/Vault Uploader · Key Gateway v3 (ECDH P-256)"]
    Upd["updater.rs &amp; settings.rs<br/>GitHub Releases API (reqwest 8s) · Per-User Config &amp; Track Presets"]
    FF["External FFmpeg / FFprobe<br/>(PATH or sibling executable)"]

    UI <--> IPC
    IPC <--> Probe
    IPC <--> Tx
    IPC <--> Prev
    IPC <--> S3
    IPC <--> Upd
    Probe --> FF
    Tx --> FF
    Prev --> UI
```

---

## Download & Installation

### Recommended: Windows Per-User Setup Installer (`v1.3.0`)
Download from [**GitHub Releases (v1.3.0)**](https://github.com/yutthaphon/BunkaiHLS/releases/latest) *(no administrator rights required — installs to `%LOCALAPPDATA%\BunkaiHLS\`)*:

| Artifact | Size | Description |
|---|---:|---|
| [**`BunkaiHLS_1.3.0_x64-setup.exe`**](https://github.com/yutthaphon/BunkaiHLS/releases/download/v1.3.0/BunkaiHLS_1.3.0_x64-setup.exe) | `3.19 MB` | Native NSIS per-user Setup Wizard & Uninstaller for Windows 11 x64 (`custom-protocol` self-contained bundle) |
| [`BunkaiHLS_1.3.0_x64-setup.exe.sha256`](https://github.com/yutthaphon/BunkaiHLS/releases/download/v1.3.0/BunkaiHLS_1.3.0_x64-setup.exe.sha256) | — | SHA-256 checksum (`d2a52ed8360383bd6a0a6fb872343191cd069f2ffaf02fd9bc0311bcabda510c`) |

> **External Requirement:** Place `ffmpeg.exe` and `ffprobe.exe` (with NVENC support recommended) in your system `PATH`, alongside `BunkaiHLS.exe`, or configure their exact paths inside **Settings**.

#### Silent Install & CLI Automation Flags
```powershell
# Silent per-user install / in-place upgrade (no elevation needed)
.\BunkaiHLS_1.3.0_x64-setup.exe /S

# Open GUI straight into Live Preview or S3 Season Upload
"$env:LOCALAPPDATA\BunkaiHLS\BunkaiHLS.exe" --preview "D:\Videos\Episode01_hls"
"$env:LOCALAPPDATA\BunkaiHLS\BunkaiHLS.exe" --upload-season "D:\Videos\Season1_hls"

# Headless single-episode transcode or batch season upload
"$env:LOCALAPPDATA\BunkaiHLS\BunkaiHLS.exe" --headless-ep "D:\jobs\ep01.json" --log "D:\logs\ep01.log"
"$env:LOCALAPPDATA\BunkaiHLS\BunkaiHLS.exe" --headless-upload-season "D:\Videos\Season1_hls" --concurrency 64 --log "D:\logs\upload.log"
```

---

## Build from Source

### Prerequisites
- Windows 10/11 (x64)
- Rust toolchain (`x86_64-pc-windows-msvc` + Visual Studio C++ Build Tools)
- [Bun](https://bun.sh/) (v1.2+) or Node.js 20+
- `ffmpeg.exe` & `ffprobe.exe` (for runtime transcoding / optional e2e tests)

### Steps
```powershell
# 1. Clone repository
git clone https://github.com/yutthaphon/BunkaiHLS.git
cd BunkaiHLS

# 2. Build frontend production bundle (required for Tauri custom-protocol)
cd ui
bun install
bun run build
cd ..

# 3. Run Rust release test suite (36 passed; 0 failed; 2 ignored) + bunkai-player tests (4/4)
cargo test --release

# 4. Build standalone Windows NSIS Setup installer
bun x @tauri-apps/cli@2.13.0 build --bundles nsis
```

---

## Open-Source Components & Credits
- **[Tauri v2](https://tauri.app/)** (`MIT / Apache-2.0`) — Native Windows 11 desktop shell & standalone WebView2 bundle
- **[FFmpeg / FFprobe](https://ffmpeg.org/)** (`LGPL / GPL`, external binary) — NVENC/CUDA fMP4 HLS ABR encoding, audio & subtitle demuxing
- **[`hls.js`](https://github.com/video-dev/hls.js)** (`Apache-2.0`) — Integrated Live Preview Player & multi-track ABR switching
- **[`axum`](https://github.com/tokio-rs/axum) & [`tokio`](https://tokio.rs/)** (`MIT`) — Async process engine & local HTTP range preview server
- **[`reqwest`](https://github.com/seanmonstar/reqwest) & [`serde`](https://serde.rs/)** (`MIT / Apache-2.0`) — S3/R2 SigV4 uploader, GitHub Releases updater & JSON schema
- **[React 19](https://react.dev/), [Vite](https://vite.dev/) & [Lucide](https://lucide.dev/)** (`MIT / ISC`) — Modern dark studio UI, state management & vector iconography
