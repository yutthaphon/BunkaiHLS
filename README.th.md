<p align="center">
  <a href="https://yutthaphon.github.io/BunkaiHLS/?lang=th">
    <img src="docs/images/hero-banner.svg" alt="BunkaiHLS — สตูดิโอแปลงไฟล์ MKV เป็น Demuxed fMP4 HLS ด้วย NVENC สำหรับ Windows 11" width="100%" />
  </a>
</p>

<p align="center">
  <a href="README.md">🇬🇧 English (README)</a> &nbsp;·&nbsp;
  <strong>🇹🇭 ภาษาไทย</strong> &nbsp;·&nbsp;
  <a href="https://yutthaphon.github.io/BunkaiHLS/?lang=th">🌐 คู่มือโครงการ (GitHub Pages)</a> &nbsp;·&nbsp;
  <a href="https://github.com/yutthaphon/BunkaiHLS/releases/latest">⬇ ดาวน์โหลด v1.3.0</a>
</p>

<p align="center">
  <a href="https://github.com/yutthaphon/BunkaiHLS/releases/latest"><img src="https://img.shields.io/badge/release-v1.3.0-f59e0b?style=flat-square" alt="Release v1.3.0" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-10b981?style=flat-square" alt="MIT License" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2011%20x64-38bdf8?style=flat-square" alt="Windows 11 x64" />
  <img src="https://img.shields.io/badge/stack-Rust%20%2B%20Tauri%20v2%20%2B%20React%2019-6366f1?style=flat-square" alt="Rust + Tauri v2 + React 19" />
  <img src="https://img.shields.io/badge/GPU-NVENC%20%2F%20CUDA%20%2B%20CPU%20Fallback-22d3ee?style=flat-square" alt="NVENC / CUDA + CPU Fallback" />
</p>

---

**BunkaiHLS** คือโปรแกรมเดสก์ท็อปโอเพนซอร์ส (`MIT`) สำหรับ Windows ที่แปลงไฟล์วิดีโอ `.mkv` ให้เป็น **Demuxed HLS (fMP4 / `.m4s`) พร้อมอัปโหลดขึ้น S3 / Cloudflare R2** ครบทั้ง **ภาพหลายความละเอียด (ABR: `AV1` / `HEVC` / `H.264`)**, **เสียงหลายภาษา**, **ซับไตเติลหลายรูปแบบ** (`WebVTT`, `ASS/SSA` พร้อมฟอนต์แนบ และข้อมูล `PGS/VobSub`), **ข้อมูลตอน (`metadata.json` + Chapters + Skip Intro/Outro)**, **ระบบ Stealth Anti-IDM**, **ตัวเล่น Live Preview (`hls.js`) ในตัว** และ **ระบบอัปโหลด SigV4 แบบขนานความเร็วสูง**

พัฒนาด้วย **Rust 2024 + Tauri v2 + React 19** บรรจุในตัวติดตั้งขนาดเพียง `3.19 MB` (ไม่ต้องใช้ Docker และไม่ต้องขอสิทธิ์ Administrator) พร้อม **WebView2 Diet ลดภาระ RAM/GPU**, **Batch Queue แยกคิวอัปโหลดอิสระจากงานแปลง**, **ลบไฟล์ชั่วคราวอัตโนมัติหลังอัปโหลดสำเร็จ**, **เว็บไซต์ GitHub Pages สองภาษา (`docs/`)** และ **ระบบอัปเดตเงียบ `/S` ในคลิกเดียวพร้อมตรวจ SHA-256** ในหน้า **About & License**

---

## โครงสร้างไฟล์ Demuxed HLS (พร้อมขึ้น S3 / R2)

```text
<output_dir>/
├── master.m3u8              # EXT-X-VERSION: 7 เชื่อมกลุ่มวิดีโอ ABR เสียง และซับไตเติล
├── metadata.json            # ความยาว, codec, ความละเอียด, แทร็กเสียง/ซับ, chapters, skip_intro/outro, poster, logo
├── poster.webp              # ภาพโปสเตอร์ที่ดึงอัตโนมัติ (เมื่อมี libwebp)
├── stream_0/                # ไฟล์ภาพ ABR แต่ละความละเอียด (เช่น 2160p, 1080p, 720p, 480p)
│   ├── playlist.m3u8
│   ├── init.mp4
│   └── seg_000.m4s ...
├── stream_a0/               # ไฟล์เสียง AAC แยกอิสระ (Copy AAC หรือแปลง DTS/TrueHD -> AAC)
│   ├── playlist.m3u8
│   ├── init.mp4
│   └── seg_000.m4s ...
├── subtitles/
│   └── <lang>_<idx>/
│       ├── sub.vtt          # ซับไตเติล WebVTT (UTF-8)
│       ├── sub.ass          # ไฟล์ ASS/SSA ต้นฉบับสำหรับเรนเดอร์สไตล์ครบ (ตัวเลือกเสริม)
│       └── pgs.json         # ข้อมูลซับภาพ PGS / VobSub (ตัวเลือกเสริม)
├── fonts/                   # ฟอนต์ที่ดึงออกจาก MKV (.ttf / .otf) สำหรับซับ ASS
└── thumbs/                  # ภาพตัวอย่างสำหรับ Seekbar และไฟล์ thumbnails.vtt (ตัวเลือกเสริม)
```

---

## ความสามารถหลักทั้ง 7 ด้าน

### 1. เข้ารหัส ABR ด้วย NVIDIA NVENC / CUDA และสลับไป CPU อัตโนมัติ
- **รองรับ 3 Codec พร้อมชุด Bitrate ABR เฉพาะตัว**: `H.264 / AVC` (`8-bit`), `HEVC / H.265` (`10-bit`) และ `AV1` (`10-bit`, `av1_nvenc` บน RTX 40+ หรือ `libsvtav1`) เลือกโปรไฟล์ `Balanced`, `High / Master`, `R2 Saver` หรือปรับบิตเรตแยกแต่ละความละเอียด (`2160p`, `1080p`, `720p`, `480p`) ได้เอง
- **Aligned GOP / Keyframe**: ล็อกจังหวะคีย์เฟรมตามเฟรมเรตและความยาวเซกเมนต์ (`-g`, `-keyint_min`, `-sc_threshold 0`) เพื่อให้สลับความละเอียดได้เนียนไร้สะดุด
- **NVENC + Fallback & HDR-to-SDR**: เร่งความเร็วด้วย `h264_nvenc` / `hevc_nvenc` / `av1_nvenc` + `scale_cuda` (พรีเซ็ต `p1`–`p7` พร้อมแสดง VRAM / ENC / อุณหภูมิจาก `nvidia-smi` แบบเรียลไทม์), ถอยกลับ CPU (`libx264` / `libx265` / `libsvtav1`) อัตโนมัติเมื่อจำเป็น และรองรับการแปลงสี HDR เป็น SDR (`zscale` + `tonemap`)

### 2. แยกเสียงหลายแทร็กและจัดการซับไตเติลหลากหลายรูปแบบ
- **ระบบจัดการเสียงอัจฉริยะ**: สแกนแทร็กใน MKV และรองรับไฟล์เสียงภายนอก, Copy AAC โดยตรงหรือแปลง DTS/TrueHD/FLAC/E-AC-3 เป็น AAC Stereo/5.1 พร้อมตัวเลือก **ปรับความดังมาตรฐาน EBU R128 (`loudnorm`)** และแก้ชื่อแสดงผล/ป้ายภาษาได้
- **รองรับทั้งซับข้อความและซับภาพ**: แปลงซับข้อความ (`SRT`, `ASS`, `SSA`, `WebVTT`, `mov_text`) เป็น `.vtt` UTF-8 พร้อมตรวจจับ encoding, เก็บไฟล์ `.ass` ต้นฉบับพร้อมดึงฟอนต์แนบใน MKV ได้ และตรวจจับแจ้งเตือนซับภาพ (`PGS` / `VobSub`) ชัดเจน

### 3. ระบบ Stealth v2, Private Vault Bucket และ Key Gateway v3
- **3 โหมดความปลอดภัยหลัก**: `None`, `AES-128` และ **`Stealth v2` (แยกความลับรายตอนใน Vault + เข้ารหัส/พราง Manifest และ Segment)** — ปลดระวาง `Stealth v1` ที่ฝังคีย์คงที่ออกจาก UI, Player และ Gateway แล้ว
- **แยก Private Vault Bucket**: เลือกส่งไฟล์ความลับ (`key.bin`, `vault.bin`, `enc.key`) ไปยัง Private R2/S3 Vault Bucket แยกออกจาก Public CDN Bucket ได้โดยตรง
- **สร้างชุด Key Gateway v3 (ECDH P-256) อัตโนมัติ**: ส่งออกไฟล์ **Cloudflare Worker** (`worker.ts` รองรับ Private R2 Binding, `wrangler.toml`) และ **Bun Docker** (AWS SigV4 Private Vault, `TRUST_PROXY`, จำกัดขนาด rate buckets) ที่ห่อกุญแจผ่าน `POST /api/session` + `BNKW3\x01` ใช้คู่กับ [**`bunkai-player v1.3.0`**](https://yutthaphon.github.io/bunkai-player/?lang=th) (**เล่นลิงก์ตรง MP4/WebM/MKV + สลับความละเอียด `<source>` + เสียงพากย์แยกไฟล์ + ลากไฟล์เล่นในเครื่อง**, **ASS `\t(...)` Keyframes + Collision Stacking + Dual PGS**, **Ambient Glow Canvas & Theater Mode ในตัว**, **Apple AirPlay** และ **Custom Google Cast CAF Receiver Web App `cast-receiver.html`**)
- **Logo Overlay & Forensic Watermark**: บันทึกตำแหน่งโลโก้ (`top-left`, `top-right`, `bottom-left`, `bottom-right`), ความทึบ, ขนาด และลิงก์ลง `metadata.json` แทนการฝังลงเฟรมวิดีโอ พร้อมลายน้ำอ้างอิงที่แก้ไขไม่ได้และติดลงภาพ screenshot อัตโนมัติ

### 4. Batch Queue อัจฉริยะพร้อมคิวอัปโหลดแยกอิสระ
- **Import ทั้งโฟลเดอร์และตั้งค่ารวมในที่เดียว**: ลากทั้งโฟลเดอร์หรือหลายไฟล์ `.mkv` กำหนดปลายทาง, slug, ชุด ABR, กฎเลือกเสียง/ซับ, โลโก้ และโหมดป้องกันในหน้าเดียว พร้อมปรับแต่งเฉพาะตอน (per-file override) ได้
- **แปลงเสร็จอัปโหลดแยกทันที**: เมื่อแต่ละตอนแปลงเสร็จจะส่งเข้าคิวอัปโหลด S3/R2 ทันทีโดยไม่บล็อกการ์ดจอ ทำให้แปลงตอนถัดไปควบคู่กันได้
- **Pause / Resume / Restart & ลบไฟล์อัตโนมัติ**: หยุดพักแล้วแปลง/อัปโหลดต่อได้, เริ่มใหม่เฉพาะตอนที่หยุดหรือพลาดได้, จำสถานะคิวข้ามการเปิดโปรแกรมใหม่ และเลือก **ลบไฟล์ HLS หลังอัปโหลดสำเร็จอัตโนมัติ** พร้อมนับพื้นที่ที่คืนให้

### 5. Live Preview Player ในตัว (`hls.js` + Local HTTP Range Server)
- **เสิร์ฟด้วย MIME Type ตรงมาตรฐาน S3**: ใช้ Axum บน `127.0.0.1` (พอร์ตสุ่ม) เสิร์ฟ `.m3u8` (`application/vnd.apple.mpegurl`), `.m4s` (`video/iso.segment`), `.vtt` (`text/vtt; charset=utf-8`) และ `.json` (`application/json; charset=utf-8`) พร้อม CORS
- **ควบคุมครบจบในโปรแกรม**: สลับความละเอียด (Auto / Manual), เลือกแทร็กเสียง, เลือกซับไตเติล (รวมถึงโหลดซับภายนอก), ข้าม Chapter / Skip Intro & Outro และตรวจข้อมูล `metadata.json` ได้ทันที

### 6. ตัวอัปโหลด S3 / Cloudflare R2 ความเร็วสูง (AWS SigV4)
- **รองรับ S3-Compatible ทุกค่าย**: ทั้ง Cloudflare R2, AWS S3, SeaweedFS, MinIO ปรับจำนวนเวิร์กเกอร์พร้อมกันได้ (ค่าเริ่มต้น `64`), ข้ามไฟล์ที่อัปโหลดแล้วอัตโนมัติ (resume), retry ข้าม shard (`MAX_RETRIES = 8` พร้อมจูน keep-alive), ทดสอบการเชื่อมต่อ และตั้งค่า CORS ได้
- **แถบความคืบหน้าและส่งออก JSON**: แสดงจำนวนไฟล์ ขนาด MB/s และ ETA แบบสด พร้อมส่งออกรายการตอนเป็นไฟล์ JSON สำหรับนำไปอัปเดตเว็บไซต์หรือ AI Service ภายนอก

### 7. เสถียรภาพ WebView2, GitHub Pages และระบบอัปเดตเงียบ `/S` ตรวจ SHA-256
- **WebView2 Diet ลดภาระเครื่อง**: จำกัดโปรเซส WebView2, ครอบ `<StudioErrorBoundary>`, ลดความถี่บันทึก `localStorage` (`350ms` + checkpoint ทุก `10s`), throttle event `250ms` (`1500ms` เมื่อซ่อนหน้าต่าง) และพัก poll `nvidia-smi` เมื่อพับจอ
- **อัปเดตในคลิกเดียวตรวจ SHA-256 & เว็บไซต์ `docs/`**: ตรวจหาเวอร์ชันใหม่จาก `yutthaphon/BunkaiHLS` หลังเปิดโปรแกรม 3 วินาที ดาวน์โหลดเฉพาะ HTTPS GitHub Releases ตรวจ PE (`MZ`) + SHA-256 sidecar ป้องกันการปิดทับระหว่างมีงาน FFmpeg/S3 รันอยู่ รันติดตั้งเงียบ `/S` แล้วเปิดโปรแกรมใหม่ให้อัตโนมัติ พร้อมหน้าเว็บคู่มือสองภาษา (`docs/index.html`)

---

## ตารางเปรียบเทียบความสามารถ

| ความสามารถ / ฟีเจอร์ | **BunkaiHLS** | FFmpeg CLI | HandBrake | Shaka Packager | MKVToolNix |
|---|:---:|:---:|:---:|:---:|:---:|
| **ลิขสิทธิ์และราคา** | **ฟรี (`MIT`)** | ฟรี (`LGPL/GPL`) | ฟรี (`GPL-2.0`) | ฟรี (`BSD-3`) | ฟรี (`GPL-2.0`) |
| **Demuxed fMP4 HLS v7 + `metadata.json`** | ✅ อัตโนมัติ | ⚠️ เขียนสคริปต์เอง | ❌ MP4/MKV เท่านั้น | ✅ CLI เท่านั้น | ❌ MKV เท่านั้น |
| **NVENC / CUDA + ถอยกลับ CPU อัตโนมัติ** | ✅ + ดู VRAM สด | ⚠️ ใส่ flag เอง | ✅ | ❌ ไม่เข้ารหัสภาพ | ❌ |
| **โปรไฟล์ ABR แยก AV1 / HEVC / H.264** | ✅ 3 ระดับ + ปรับเอง | ❌ ตั้งเอง | ⚠️ ออกได้ขนาดเดียว | ❌ | ❌ |
| **Multi-Audio + `VTT` / `ASS` / `PGS` + ฟอนต์** | ✅ จัดการผ่าน UI | ⚠️ แมพเอง | ⚠️ จำกัด | ⚠️ พื้นฐาน | ✅ Remux เท่านั้น |
| **Stealth Anti-IDM + ส่งออก Key Gateway** | ✅ ในตัว | ❌ | ❌ | ⚠️ DRM เท่านั้น | ❌ |
| **ตัวเล่น Live Preview (`hls.js`) ในตัว** | ✅ ในตัว | ❌ | ❌ | ❌ | ❌ |
| **Batch Queue + อัปโหลด S3/R2 แยกอิสระ** | ✅ + ลบอัตโนมัติ | ❌ | ⚠️ เฉพาะคิวแปลง | ❌ | ❌ |
| **ตรวจอัปเดตอัตโนมัติจาก GitHub** | ✅ ในตัว | ❌ | ✅ | ❌ | ✅ |

---

## สถาปัตยกรรมระบบ

```mermaid
flowchart TD
    UI["BunkaiHLS Studio UI (Tauri v2 + React 19 + Tailwind v4)<br/>WebView2 Diet · Error Boundary · Throttled IPC · About &amp; Auto-Updater"]
    IPC["Tauri v2 Commands &amp; Events<br/>transcode-progress · s3-upload-progress · bunkai://update-status"]
    Probe["probe.rs &amp; subtitles.rs &amp; pgs.rs<br/>ตรวจสอบแทร็กด้วย FFprobe · แปลง ASS/SRT/VTT · ดึงข้อมูล PGS"]
    Tx["transcode.rs &amp; stealth.rs &amp; gpu.rs<br/>NVENC/CUDA + CPU Fallback · Aligned-GOP fMP4 · Stealth v2 · nvidia-smi"]
    Prev["preview_server.rs<br/>Axum HTTP Range Server ในตัว (MIME มาตรฐาน S3 + CORS)"]
    S3["s3_upload.rs &amp; gateway_export.rs<br/>SigV4 Public/Vault Uploader · Key Gateway v3 (ECDH P-256)"]
    Upd["updater.rs &amp; settings.rs<br/>GitHub Releases API (reqwest 8s) · ตั้งค่าและ Track Presets"]
    FF["FFmpeg / FFprobe ภายนอก<br/>(PATH หรือวางข้างไฟล์โปรแกรม)"]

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

## ดาวน์โหลดและติดตั้ง

### แนะนำ: ตัวติดตั้ง Windows แบบ Per-User (`v1.3.0`)
ดาวน์โหลดได้จาก [**GitHub Releases (v1.3.0)**](https://github.com/yutthaphon/BunkaiHLS/releases/latest) *(ติดตั้งลง `%LOCALAPPDATA%\BunkaiHLS\` โดยไม่ต้องขอสิทธิ์ Administrator)*:

| ไฟล์ดาวน์โหลด | ขนาด | รายละเอียด |
|---|---:|---|
| [**`BunkaiHLS_1.3.0_x64-setup.exe`**](https://github.com/yutthaphon/BunkaiHLS/releases/download/v1.3.0/BunkaiHLS_1.3.0_x64-setup.exe) | `3.19 MB` | ตัวติดตั้ง NSIS พร้อมตัวถอนการติดตั้งสำหรับ Windows 11 x64 (ฝัง UI แบบ `custom-protocol` เปิดใช้งานได้ทันที) |
| [`BunkaiHLS_1.3.0_x64-setup.exe.sha256`](https://github.com/yutthaphon/BunkaiHLS/releases/download/v1.3.0/BunkaiHLS_1.3.0_x64-setup.exe.sha256) | — | ค่าตรวจสอบความถูกต้อง SHA-256 (`d2a52ed8360383bd6a0a6fb872343191cd069f2ffaf02fd9bc0311bcabda510c`) |

> **โปรแกรมเสริมที่ต้องมี:** ติดตั้ง `ffmpeg.exe` และ `ffprobe.exe` (แนะนำรุ่นที่รองรับ NVENC) ไว้ใน `PATH`, วางข้าง `BunkaiHLS.exe` หรือระบุตำแหน่งไฟล์ในหน้า **Settings**

#### คำสั่งติดตั้งแบบเงียบ (Silent CLI) และโหมดอัตโนมัติ (Headless)
```powershell
# ติดตั้งหรืออัปเกรดทับแบบเงียบ (ไม่ต้องรัน Administrator)
.\BunkaiHLS_1.3.0_x64-setup.exe /S

# เปิดเข้าหน้า Live Preview หรือหน้า S3 Season Upload โดยตรง
"$env:LOCALAPPDATA\BunkaiHLS\BunkaiHLS.exe" --preview "D:\Videos\Episode01_hls"
"$env:LOCALAPPDATA\BunkaiHLS\BunkaiHLS.exe" --upload-season "D:\Videos\Season1_hls"

# รันแปลงตอนเดียวหรืออัปโหลดทั้งซีซันแบบไม่เปิดหน้าต่าง UI (Headless)
"$env:LOCALAPPDATA\BunkaiHLS\BunkaiHLS.exe" --headless-ep "D:\jobs\ep01.json" --log "D:\logs\ep01.log"
"$env:LOCALAPPDATA\BunkaiHLS\BunkaiHLS.exe" --headless-upload-season "D:\Videos\Season1_hls" --concurrency 64 --log "D:\logs\upload.log"
```

---

## คอมไพล์เองจากซอร์สโค้ด (Build from Source)

### สิ่งที่ต้องมี
- Windows 10/11 (x64)
- Rust toolchain (`x86_64-pc-windows-msvc` + Visual Studio C++ Build Tools)
- [Bun](https://bun.sh/) (v1.2+) หรือ Node.js 20+
- `ffmpeg.exe` และ `ffprobe.exe` (สำหรับใช้งานจริงหรือรัน e2e test)

### ขั้นตอนการบิลด์
```powershell
# 1. โคลนซอร์สโค้ด
git clone https://github.com/yutthaphon/BunkaiHLS.git
cd BunkaiHLS

# 2. คอมไพล์หน้าเว็บ production bundle (จำเป็นสำหรับโหมด custom-protocol ของ Tauri)
cd ui
bun install
bun run build
cd ..

# 3. รันชุดทดสอบ Rust (36 passed; 0 failed; 2 ignored) + bunkai-player tests (4/4)
cargo test --release

# 4. สร้างตัวติดตั้ง Windows NSIS Setup (.exe)
bun x @tauri-apps/cli@2.13.0 build --bundles nsis
```

---

## โอเพนซอร์สและเครดิตไลบรารี
- **[Tauri v2](https://tauri.app/)** (`MIT / Apache-2.0`) — เฟรมเวิร์กเดสก์ท็อป Windows 11 พร้อมชุดฝัง WebView2 แบบสแตนด์อโลน
- **[FFmpeg / FFprobe](https://ffmpeg.org/)** (`LGPL / GPL`, ไฟล์ภายนอก) — แปลงภาพ NVENC/CUDA fMP4 HLS ABR, เสียง และแยกซับไตเติล
- **[`hls.js`](https://github.com/video-dev/hls.js)** (`Apache-2.0`) — ตัวเล่น Live Preview และสลับแทร็ก ABR ในโปรแกรม
- **[`axum`](https://github.com/tokio-rs/axum) และ [`tokio`](https://tokio.rs/)** (`MIT`) — รันโปรเซสแบบ async และเซิร์ฟเวอร์ HTTP Range ในตัว
- **[`reqwest`](https://github.com/seanmonstar/reqwest) และ [`serde`](https://serde.rs/)** (`MIT / Apache-2.0`) — ตัวอัปโหลด S3/R2 SigV4, ระบบตรวจอัปเดต GitHub Releases และจัดการ JSON
- **[React 19](https://react.dev/), [Vite](https://vite.dev/) และ [Lucide](https://lucide.dev/)** (`MIT / ISC`) — ส่วนติดต่อผู้ใช้โหมดมืดสไตล์สตูดิโอและชุดไอคอนเวกเตอร์
