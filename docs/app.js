(function () {
  const STORAGE_KEY = "bunkaihls_docs_lang";

  const STUDIO_PANELS = [
    {
      id: "transcode",
      img: "images/module-transcode.svg",
      titleEn: "AV1 / HEVC / H.264 NVENC ABR Ladder with Auto CPU Fallback",
      titleTh: "เข้ารหัส ABR ด้วย AV1 / HEVC / H.264 NVENC และสลับ CPU อัตโนมัติ",
      descEn:
        "Encode 4K, 1080p, 720p, and 480p demuxed fMP4 HLS v7 renditions with keyframe alignment matched dynamically to framerate and segment length. Monitors live VRAM/ENC telemetry via nvidia-smi.",
      descTh:
        "แปลงภาพ 4K, 1080p, 720p และ 480p แบบ Demuxed fMP4 HLS v7 พร้อมล็อกจังหวะคีย์เฟรมตามเฟรมเรตจริง สลับไป CPU (libx264/libx265/libsvtav1) อัตโนมัติหากการ์ดจอไม่รองรับ พร้อมดูค่า VRAM/ENC สด",
      bulletsEn: [
        "Three tuned bitrate profiles per encoder (Balanced, High / Master, R2 Saver) plus custom per-rendition overrides.",
        "Optional HDR-to-SDR tone mapping via zscale + tonemap and clip range preview encoding.",
        "Smart poster.webp thumbnail extraction and seekbar sprite thumbs.vtt generation.",
      ],
      bulletsTh: [
        "ชุด Bitrate แยกเฉพาะตามแต่ละ Codec (Balanced, High / Master, R2 Saver) ปรับแยกความละเอียดได้เอง",
        "รองรับแปลงสี HDR เป็น SDR (zscale + tonemap) และตัดช่วงเวลาทดลองแปลง",
        "ดึงภาพโปสเตอร์ poster.webp และภาพตัวอย่าง seekbar sprite thumbs.vtt อัตโนมัติ",
      ],
    },
    {
      id: "subs",
      img: "images/module-subs.svg",
      titleEn: "Multi-Audio & Full ASS \\t(...) Animation + Collision Stacking + Dual PGS",
      titleTh: "เสียงหลายภาษา & ซับ ASS \\t(...) แอนิเมชัน + จัดเรียงไม่ทับซ้อน + Dual PGS",
      descEn:
        "Demuxes unlimited audio tracks with optional EBU R128 loudness normalization, extracts MKV font attachments (.ttf/.otf), preserves styled ASS sidecars, and renders full Blu-ray PGS bitmaps.",
      descTh:
        "แยกเสียงหลายภาษาพร้อมปรับความดังมาตรฐาน EBU R128 ดึงฟอนต์ใน MKV (.ttf/.otf) เก็บซับ ASS ต้นฉบับ และเรนเดอร์ซับภาพ Blu-ray PGS พร้อมกันได้ถึง 2 ภาษา",
      bulletsEn: [
        "Balanced-parenthesis ASS override parser interpolates chained \\t(t1,t2,accel,\\tags) for scale, rotation, color, blur, and alpha.",
        "Automatic vertical collision stacking for overlapping bottom, top, and middle cues without shifting \\pos/\\move signs.",
        "Dual PGS bitmap overlay and PNG screenshot compositing with forensic watermark.",
      ],
      bulletsTh: [
        "ตัวแยกแท็ก ASS แบบจับคู่วงเล็บ รองรับ \\t(t1,t2,accel,\\tags) ซ้อนกันได้ทั้งขยาย หมุน เปลี่ยนสี เบลอ และโปร่งใส",
        "ระบบจัดเรียงบรรทัดซับอัตโนมัติ (Collision Stacking) ไม่ให้ซับทับซ้อน โดยไม่กระทบป้าย \\pos/\\move",
        "รองรับซับภาพ Dual PGS สองภาษาและรวมลงไฟล์ PNG Screenshot พร้อมลายน้ำอัตโนมัติ",
      ],
    },
    {
      id: "batch",
      img: "images/module-batch.svg",
      titleEn: "Parallel Batch Queue + Independent Background S3 / R2 Upload",
      titleTh: "Batch Queue แปลงพร้อมอัปโหลด S3 / R2 แยกคิวอิสระ",
      descEn:
        "Import entire season folders at once, apply unified encoder/audio/sub/branding presets with per-episode overrides, and stream completed episodes to Cloudflare R2 while the GPU starts the next episode.",
      descTh:
        "ลากนำเข้าทั้งโฟลเดอร์ซีซัน ตั้งค่าการแปลง ปลายทาง โลโก้ และความปลอดภัยทีเดียว เมื่อแต่ละตอนแปลงเสร็จจะถูกส่งเข้าคิวอัปโหลดแยกทันทีโดยไม่รอคิวการ์ดจอ",
      bulletsEn: [
        "Pause, resume, restart stopped episodes, and persist queue state safely across restarts.",
        "Cross-shard retry logic (MAX_RETRIES=8) with configurable worker concurrency (default 64).",
        "Optional permanent local cleanup after verified upload with cumulative GB-freed counter.",
      ],
      bulletsTh: [
        "หยุดพัก/ทำต่อ/เริ่มใหม่เฉพาะตอนที่หยุดได้ และบันทึกสถานะคิวข้ามการเปิดโปรแกรมใหม่",
        "ระบบอัปโหลดขนาน (ค่าเริ่มต้น 64 เวิร์กเกอร์) พร้อม Retry ข้าม shard สูงสุด 8 รอบ",
        "ตัวเลือกลบไฟล์ HLS ถาวรหลังอัปโหลดสำเร็จเพื่อประหยัดพื้นที่ดิสก์พร้อมตัวนับ GB ที่คืนให้",
      ],
    },
    {
      id: "stealth",
      img: "images/module-stealth.svg",
      titleEn: "Stealth v2 Anti-IDM + Private Vault Bucket + Key Gateway v3 (ECDH)",
      titleTh: "Stealth v2 Anti-IDM + Private Vault Bucket + Key Gateway v3 (ECDH)",
      descEn:
        "Hardens VOD streams against generic downloaders by isolating key.bin/vault.bin in a Private Vault Bucket and wrapping AES-128 keys per-viewer using ephemeral ECDH P-256 handshakes.",
      descTh:
        "ปกป้องไฟล์วิดีโอจากการดูดด้วย IDM/yt-dlp โดยแยก key.bin และ vault.bin ไปไว้ใน Private Vault Bucket และห่อกุญแจ AES-128 เฉพาะเซสชันด้วย ECDH P-256",
      bulletsEn: [
        "Legacy Stealth v1 static master key retired from UI, player, and exported gateways.",
        "Generates ready-to-deploy Cloudflare Worker (Private R2 Binding) and Bun Docker (SigV4 Vault) bundles.",
        "Closed Shadow DOM, WeakMap secret vault, MSE hook guard, and write-once forensic watermark.",
      ],
      bulletsTh: [
        "ปลดระวาง Stealth v1 คีย์คงที่ออกจาก UI, Player และชุด Gateway ทั้งหมดแล้ว",
        "ส่งออกชุด Cloudflare Worker (Private R2 Binding) และ Bun Docker (SigV4 Vault) พร้อมใช้งานได้ทันที",
        "Closed Shadow DOM, WeakMap Secret Vault, MSE hook guard และลายน้ำ Forensic แบบ Write-Once",
      ],
    },
    {
      id: "player",
      img: "images/module-player.svg",
      titleEn: "bunkai-player v1.3.0 · Direct MP4/WebM, Ambient Glow, Theater & Cast Receiver",
      titleTh: "bunkai-player v1.3.0 · Direct MP4/WebM, Ambient Glow, Theater และ Cast Receiver",
      descEn:
        "Embeddable zero-dependency Web Component featuring built-in EMA-smoothed ambient canvas glow, standalone Theater Mode, Apple AirPlay, and a Custom Google Cast CAF Receiver Web App supporting Stealth v2 on TVs.",
      descTh:
        "Web Component น้ำหนักเบาที่มาพร้อมแสงเรือง Ambient Canvas ในตัว, ปุ่ม Theater Mode, Apple AirPlay และ Custom Google Cast CAF Receiver Web App ที่ถอดรหัส Stealth v2 + ECDH บนทีวีได้โดยตรง",
      bulletsEn: [
        "Cancelable bunkai:ambient and bunkai:theater events let host websites opt into event-only mode seamlessly.",
        "Custom Cast namespace urn:x-cast:com.bunkaihls.player syncs playback, audio, primary & dual subtitles, and logos.",
        "Touch-first gestures: hold-left 2× rewind, hold-right 2× speed, double-tap ±10s, and forced-landscape mobile fullscreen.",
      ],
      bulletsTh: [
        "Event bunkai:ambient และ bunkai:theater แบบยกเลิกได้ (event-only) ไม่ซ้อนกับดีไซน์ของเว็บหลัก",
        "Namespace urn:x-cast:com.bunkaihls.player ควบคุมเล่น/พัก เสียง ซับคู่ และโลโก้บนทีวีแบบเรียลไทม์",
        "รองรับมือถือเต็มรูปแบบ: กดค้างซ้ายย้อน 2×, ขวาเร่ง 2×, แตะสองครั้ง ±10 วิ และหมุนแนวนอนอัตโนมัติ",
      ],
    },
    {
      id: "updater",
      img: "images/module-updater.svg",
      titleEn: "1-Click SHA-256 Verified Silent /S Auto-Installer & MIT About Studio",
      titleTh: "อัปเดตในคลิกเดียวพร้อมตรวจ SHA-256 และติดตั้งแบบเงียบ (/S)",
      descEn:
        "Checks GitHub Releases automatically 3 seconds after launch (toggleable). Downloads setup installers strictly from HTTPS GitHub URLs, verifies PE headers and SHA-256 checksums, installs silently with /S, and relaunches.",
      descTh:
        "ตรวจสอบเวอร์ชันใหม่จาก GitHub Releases อัตโนมัติหลังเปิดโปรแกรม 3 วินาที ดาวน์โหลดเฉพาะจาก HTTPS GitHub ตรวจหัวไฟล์ PE และ SHA-256 ก่อนรันติดตั้งทับแบบเงียบ (/S) และเปิดโปรแกรมใหม่ให้เอง",
      bulletsEn: [
        "Refuses to restart/update while FFmpeg transcoding or S3/R2 uploads are actively running.",
        "Deletes temporary installer and PowerShell helper script immediately after upgrade completes.",
        "Includes version copy button, release notes viewer, Skip Version toggle, credits, and verbatim MIT License.",
      ],
      bulletsTh: [
        "ป้องกันการปิดโปรแกรมทับขณะมีงานแปลง FFmpeg หรืออัปโหลด S3/R2 ทำงานอยู่",
        "ลบไฟล์ติดตั้งและสคริปต์ช่วยชั่วคราวออกจาก %TEMP% ทันทีเมื่ออัปเดตเสร็จ",
        "ครบทั้งปุ่มคัดลอกเวอร์ชัน บันทึกการเปลี่ยนแปลง ข้ามเวอร์ชัน เครดิตโอเพนซอร์ส และ MIT License",
      ],
    },
  ];

  let currentLang = "en";
  let currentTab = "transcode";

  function detectLang() {
    const q = new URLSearchParams(window.location.search).get("lang");
    if (q === "th" || q === "en") return q;
    const saved = localStorage.getItem(STORAGE_KEY);
    if (saved === "th" || saved === "en") return saved;
    return (navigator.language || "").toLowerCase().startsWith("th") ? "th" : "en";
  }

  function renderPanel(tabId) {
    const panel = STUDIO_PANELS.find((p) => p.id === tabId) || STUDIO_PANELS[0];
    currentTab = panel.id;
    document.querySelectorAll(".rack-tab").forEach((btn) => {
      btn.setAttribute("aria-selected", btn.getAttribute("data-tab") === panel.id ? "true" : "false");
    });
    const img = document.getElementById("rack-image");
    if (img) {
      img.src = panel.img;
      img.alt = currentLang === "th" ? panel.titleTh : panel.titleEn;
    }
    const titleEl = document.getElementById("rack-title");
    const descEl = document.getElementById("rack-desc");
    const bulletsEl = document.getElementById("rack-bullets");
    if (titleEl) titleEl.textContent = currentLang === "th" ? panel.titleTh : panel.titleEn;
    if (descEl) descEl.textContent = currentLang === "th" ? panel.descTh : panel.descEn;
    if (bulletsEl) {
      const items = currentLang === "th" ? panel.bulletsTh : panel.bulletsEn;
      bulletsEl.innerHTML = items.map((t) => `<li><span class="spec-bullet">›</span><span>${t}</span></li>`).join("");
    }
  }

  function applyLang(lang) {
    currentLang = lang === "th" ? "th" : "en";
    localStorage.setItem(STORAGE_KEY, currentLang);
    document.documentElement.lang = currentLang;
    document.title =
      currentLang === "th"
        ? "BunkaiHLS — สตูดิโอแปลง MKV เป็น Demuxed fMP4 HLS ด้วย NVENC สำหรับ Windows 11"
        : "BunkaiHLS — NVENC Demuxed fMP4 HLS & Multi-Track Streaming Studio for Windows 11";
    document.querySelectorAll("[data-en][data-th]").forEach((el) => {
      const val = el.getAttribute(currentLang === "th" ? "data-th" : "data-en");
      if (val !== null) el.textContent = val;
    });
    const btn = document.getElementById("lang-toggle-btn");
    if (btn) btn.textContent = currentLang === "th" ? "🌐 ไทย (TH)" : "🌐 English (EN)";
    renderPanel(currentTab);
  }

  document.addEventListener("DOMContentLoaded", () => {
    document.getElementById("lang-toggle-btn")?.addEventListener("click", () => {
      applyLang(currentLang === "th" ? "en" : "th");
    });
    const tabs = Array.from(document.querySelectorAll(".rack-tab"));
    tabs.forEach((btn, idx) => {
      btn.addEventListener("click", () => renderPanel(btn.getAttribute("data-tab") || "transcode"));
      btn.addEventListener("keydown", (ev) => {
        if (ev.key === "ArrowRight") {
          const next = tabs[(idx + 1) % tabs.length];
          next.focus();
          renderPanel(next.getAttribute("data-tab") || "transcode");
        } else if (ev.key === "ArrowLeft") {
          const prev = tabs[(idx - 1 + tabs.length) % tabs.length];
          prev.focus();
          renderPanel(prev.getAttribute("data-tab") || "transcode");
        }
      });
    });
    document.querySelectorAll("[data-copy-target]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const el = document.getElementById(btn.getAttribute("data-copy-target") || "");
        if (!el) return;
        try {
          await navigator.clipboard.writeText(el.textContent || "");
          const orig = btn.getAttribute(currentLang === "th" ? "data-th" : "data-en") || "Copy";
          btn.textContent = currentLang === "th" ? "✓ คัดลอกแล้ว" : "✓ Copied";
          setTimeout(() => { btn.textContent = orig; }, 1600);
        } catch { /* ignore */ }
      });
    });
    applyLang(detectLang());
  });
})();
