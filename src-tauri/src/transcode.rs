use crate::probe::{run_probe_mkv, ChapterInfo, ProbeResult, TimeRange};
use crate::settings::{no_window_tokio, normalize_slashes, resolve_ffmpeg, AppSettings};
use crate::subtitles::{
    ass_to_vtt, build_subtitle_playlist, convert_file_to_vtt, normalize_vtt, shift_and_clip_ass,
    shift_and_clip_vtt,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::{Mutex, RwLock};

#[derive(Clone, Default)]
pub struct TranscodeController {
    pub active_pid: Arc<Mutex<Option<u32>>>,
    pub cancel_requested: Arc<AtomicBool>,
    pub paused: Arc<AtomicBool>,
    pub pause_notify: Arc<tokio::sync::Notify>,
    pub running: Arc<AtomicBool>,
}

#[cfg(windows)]
mod win_suspend {
    use std::ffi::c_void;

    type Handle = *mut c_void;
    const INVALID_HANDLE_VALUE: Handle = -1isize as Handle;
    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const PROCESS_SUSPEND_RESUME: u32 = 0x0800;

    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; 260],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> Handle;
        fn Process32FirstW(h_snapshot: Handle, lppe: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(h_snapshot: Handle, lppe: *mut ProcessEntry32W) -> i32;
        fn OpenProcess(dw_desired_access: u32, b_inherit_handle: i32, dw_process_id: u32)
            -> Handle;
        fn CloseHandle(h_object: Handle) -> i32;
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtSuspendProcess(process_handle: Handle) -> i32;
        fn NtResumeProcess(process_handle: Handle) -> i32;
    }

    fn collect_process_tree(root_pid: u32) -> Vec<u32> {
        let mut pairs: Vec<(u32, u32)> = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if !snap.is_null() && snap != INVALID_HANDLE_VALUE {
                let mut entry: ProcessEntry32W = std::mem::zeroed();
                entry.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
                if Process32FirstW(snap, &mut entry) != 0 {
                    loop {
                        pairs.push((entry.th32_process_id, entry.th32_parent_process_id));
                        if Process32NextW(snap, &mut entry) == 0 {
                            break;
                        }
                    }
                }
                CloseHandle(snap);
            }
        }
        let mut result = vec![root_pid];
        let mut idx = 0;
        while idx < result.len() {
            let parent = result[idx];
            idx += 1;
            for &(pid, ppid) in &pairs {
                if ppid == parent && !result.contains(&pid) {
                    result.push(pid);
                }
            }
        }
        result
    }

    pub fn set_process_tree_suspended(root_pid: u32, suspend: bool) -> Result<(), String> {
        let mut pids = collect_process_tree(root_pid);
        if suspend {
            // Suspend children first, then root
            pids.reverse();
        }
        let mut last_err: Option<String> = None;
        for pid in pids {
            unsafe {
                let handle = OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid);
                if handle.is_null() {
                    if pid == root_pid {
                        last_err = Some(format!("OpenProcess failed for pid {pid}"));
                    }
                    continue;
                }
                let status = if suspend {
                    NtSuspendProcess(handle)
                } else {
                    NtResumeProcess(handle)
                };
                CloseHandle(handle);
                if status != 0 && pid == root_pid {
                    last_err = Some(format!(
                        "{} failed for pid {pid} (NTSTATUS=0x{status:08X})",
                        if suspend {
                            "NtSuspendProcess"
                        } else {
                            "NtResumeProcess"
                        }
                    ));
                }
            }
        }
        match last_err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

#[cfg(not(windows))]
mod win_suspend {
    pub fn set_process_tree_suspended(root_pid: u32, suspend: bool) -> Result<(), String> {
        let sig = if suspend { "-STOP" } else { "-CONT" };
        let status = std::process::Command::new("kill")
            .args([sig, &root_pid.to_string()])
            .status()
            .map_err(|e| format!("kill {sig} failed: {e}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("kill {sig} exited with {status}"))
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolutionTarget {
    pub label: String,
    pub height: u32,
    pub bitrate_kbps: u32,
    pub maxrate_kbps: u32,
    pub bufsize_kbps: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioSelection {
    pub enabled: bool,
    pub source_type: String, // "embedded" | "external"
    pub stream_index: Option<usize>,
    pub audio_ordinal: Option<usize>,
    pub source_path: Option<String>,
    pub name: String,
    pub language: String,
    pub is_default: bool,
    pub target_codec: String, // "aac" | "eac3" | "ac3" | "opus" | "flac" | "mp3" | "copy"
    pub target_channels: u32, // 2 or 6
    pub bitrate_kbps: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleSelection {
    pub enabled: bool,
    pub source_type: String, // "embedded" | "external"
    pub stream_index: Option<usize>,
    pub source_path: Option<String>,
    pub name: String,
    pub language: String,
    pub is_default: bool,
    pub is_forced: bool,
    pub is_ass: bool,
    pub preserve_ass: bool,
    pub kind: String, // "text" | "image"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetadataInput {
    pub title: String,
    pub chapters: Vec<ChapterInfo>,
    pub skip_intro: Option<TimeRange>,
    pub skip_outro: Option<TimeRange>,
}

fn default_true() -> bool {
    true
}

fn default_lufs() -> f32 {
    -14.0
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LogoOverlayConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub source_path: String,
    #[serde(default)]
    pub position: String, // "top-left" | "top-right" | "bottom-left" | "bottom-right"
    #[serde(default)]
    pub opacity: f32,
    #[serde(default)]
    pub size_px: u32,
    #[serde(default)]
    pub href: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputLogoMeta {
    pub uri: String,
    pub position: String,
    pub opacity: f32,
    pub size_px: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub href: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscodeConfig {
    pub input_path: String,
    pub output_dir: String,
    pub resolutions: Vec<ResolutionTarget>,
    pub video_codec: String, // "h264" | "hevc" | "av1"
    pub use_nvenc: bool,
    pub nvenc_preset: String, // "p1".."p7"
    pub segment_duration: u32,
    pub audio_tracks: Vec<AudioSelection>,
    pub subtitle_tracks: Vec<SubtitleSelection>,
    pub metadata_override: MetadataInput,
    #[serde(default)]
    pub clip_start_sec: Option<f64>,
    #[serde(default)]
    pub clip_duration_sec: Option<f64>,
    #[serde(default = "default_true")]
    pub generate_thumbnails: bool,
    #[serde(default = "default_true")]
    pub generate_poster: bool,
    #[serde(default = "default_true")]
    pub extract_fonts: bool,
    #[serde(default)]
    pub hdr_to_sdr: bool,
    #[serde(default)]
    pub normalize_audio: bool,
    #[serde(default = "default_lufs")]
    pub loudness_target_lufs: f32,
    #[serde(default)]
    pub encrypt_aes128: bool,
    #[serde(default)]
    pub aes128_key_url: String,
    #[serde(default)]
    pub stealth_mode: bool,
    #[serde(default = "default_true")]
    pub dynamic_stealth_secret: bool,
    #[serde(default)]
    pub logo_overlay: Option<LogoOverlayConfig>,
    #[serde(default)]
    pub forensic_watermark: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscodeProgressEvent {
    pub status: String,
    pub percent: f64,
    pub speed: String,
    pub fps: f64,
    pub eta_sec: f64,
    pub current_time_sec: f64,
    pub total_duration_sec: f64,
    pub encoder_label: String,
    pub bitrate: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputVideoMeta {
    pub id: String,
    pub label: String,
    pub width: u32,
    pub height: u32,
    pub bitrate_kbps: u32,
    pub codec: String,
    pub playlist: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputAudioMeta {
    pub id: String,
    pub name: String,
    pub language: String,
    pub codec: String,
    pub channels: u32,
    pub bitrate_kbps: u32,
    pub is_default: bool,
    pub playlist: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputSubtitleMeta {
    pub id: String,
    pub name: String,
    pub language: String,
    pub format: String,
    pub is_default: bool,
    pub is_forced: bool,
    pub uri: String,
    pub playlist: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ass_uri: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pgs_uri: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputFontMeta {
    pub file_name: String,
    pub family: String,
    pub uri: String,
    pub mime_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HlsMetadataJson {
    pub title: String,
    pub duration: f64,
    #[serde(default)]
    pub fps: f64,
    pub video_codec: String,
    pub encoder_used: String,
    pub segment_duration: u32,
    pub resolutions: Vec<OutputVideoMeta>,
    pub audio_tracks: Vec<OutputAudioMeta>,
    pub subtitle_tracks: Vec<OutputSubtitleMeta>,
    pub chapters: Vec<ChapterInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skip_intro: Option<TimeRange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skip_outro: Option<TimeRange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnails_vtt: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fonts: Vec<OutputFontMeta>,
    #[serde(default)]
    pub encrypted_aes128: bool,
    #[serde(default)]
    pub stealth_mode: bool,
    #[serde(default)]
    pub dynamic_stealth_v2: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poster: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_overlay: Option<OutputLogoMeta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forensic_watermark: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscodeCompleteSummary {
    pub output_dir: String,
    pub master_playlist: String,
    pub metadata_path: String,
    pub encoder_used: String,
    pub video_count: usize,
    pub audio_count: usize,
    pub subtitle_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoPipelineTier {
    ZeroCopyCuda,
    SwDecodeCudaScaleNvenc,
    CpuFallback,
}

impl VideoPipelineTier {
    pub fn label(&self, video_codec: &str, preset: &str) -> String {
        match self {
            VideoPipelineTier::ZeroCopyCuda => format!(
                "{} (Zero-Copy CUDA + {preset})",
                match video_codec {
                    "hevc" => "hevc_nvenc",
                    "av1" => "av1_nvenc",
                    _ => "h264_nvenc",
                }
            ),
            VideoPipelineTier::SwDecodeCudaScaleNvenc => format!(
                "{} (SW Decode → scale_cuda + {preset})",
                match video_codec {
                    "hevc" => "hevc_nvenc",
                    "av1" => "av1_nvenc",
                    _ => "h264_nvenc",
                }
            ),
            VideoPipelineTier::CpuFallback => format!(
                "{} (CPU Fallback)",
                match video_codec {
                    "hevc" => "libx265",
                    "av1" => "libsvtav1",
                    _ => "libx264",
                }
            ),
        }
    }
}

fn sanitize_lang(lang: &str) -> String {
    let cleaned: String = lang
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if cleaned.is_empty() {
        "und".to_string()
    } else {
        cleaned
    }
}

fn round_even(v: u32) -> u32 {
    let clamped = v.max(2);
    ((clamped + 1) / 2) * 2
}

/// Scales source dimensions proportionally inside the standard 16:9 bounding box
/// for the given resolution preset (swapping box axes for portrait video).
/// Prevents CinemaScope (e.g. 1920x800) from being upscaled to 2592x1080!
pub fn compute_scaled_dimensions(src_w: u32, src_h: u32, preset_short_edge: u32) -> (u32, u32) {
    if src_w == 0 || src_h == 0 {
        let w = round_even(preset_short_edge * 16 / 9);
        let h = round_even(preset_short_edge);
        return (w, h);
    }
    let (box_w, box_h) = match preset_short_edge {
        2160 => (3840u32, 2160u32),
        1080 => (1920u32, 1080u32),
        720 => (1280u32, 720u32),
        480 => (854u32, 480u32),
        h => (round_even(h * 16 / 9), round_even(h)),
    };
    let (max_w, max_h) = if src_h > src_w {
        (box_h, box_w)
    } else {
        (box_w, box_h)
    };
    let scale = (max_w as f64 / src_w as f64).min(max_h as f64 / src_h as f64);
    let out_w = round_even((src_w as f64 * scale).round() as u32);
    let out_h = round_even((src_h as f64 * scale).round() as u32);
    (out_w, out_h)
}

fn rfc6381_video_codec(video_codec: &str, width: u32, height: u32, ten_bit: bool) -> String {
    if video_codec == "av1" {
        if ten_bit {
            if width >= 3800 || height >= 2100 {
                "av01.0.12M.10".to_string()
            } else {
                "av01.0.08M.10".to_string()
            }
        } else if width >= 3800 || height >= 2100 {
            "av01.0.12M.08".to_string()
        } else if width >= 1900 || height >= 1000 {
            "av01.0.08M.08".to_string()
        } else {
            "av01.0.05M.08".to_string()
        }
    } else if video_codec == "hevc" {
        if ten_bit {
            "hvc1.2.4.L123.B0".to_string()
        } else {
            "hvc1.1.6.L120.B0".to_string()
        }
    } else if width >= 3800 || height >= 2100 {
        "avc1.640033".to_string()
    } else if width >= 1900 || height >= 1000 {
        "avc1.640028".to_string()
    } else if width >= 1200 || height >= 680 {
        "avc1.64001f".to_string()
    } else {
        "avc1.4d401f".to_string()
    }
}

fn rfc6381_audio_codec(codec: &str) -> &'static str {
    match codec.to_lowercase().as_str() {
        "eac3" | "ec3" => "ec-3",
        "ac3" => "ac-3",
        "opus" => "opus",
        "flac" => "fLaC",
        "mp3" => "mp4a.40.34",
        _ => "mp4a.40.2",
    }
}

fn clean_stream_dir(dir: &Path) -> Result<(), String> {
    if dir.exists() {
        std::fs::remove_dir_all(dir)
            .map_err(|e| format!("Failed cleaning {}: {e}", dir.display()))?;
    }
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Failed creating {}: {e}", dir.display()))?;
    Ok(())
}

/// Ensures `init.mp4` resides inside the stream directory and `#EXT-X-MAP:URI="init.mp4"` is clean.
/// For AES-128 encrypted streams, checks whether `init.mp4` is unencrypted (`ftyp` box) and
/// places `#EXT-X-MAP` immediately before the first `#EXT-X-KEY` so `hls.js` does not try to decrypt it.
fn normalize_hls_stream_playlist(output_root: &Path, stream_dir: &Path) -> Result<(), String> {
    let pl_path = stream_dir.join("playlist.m3u8");
    if !pl_path.exists() {
        return Err(format!("Missing expected playlist: {}", pl_path.display()));
    }

    // Locate init.mp4 first so we can inspect its ftyp header
    let target_init = stream_dir.join("init.mp4");
    if !target_init.exists() {
        if let Ok(entries) = std::fs::read_dir(stream_dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().and_then(|x| x.to_str()) == Some("mp4") {
                    let _ = std::fs::rename(&p, &target_init);
                    break;
                }
            }
        }
    }
    if !target_init.exists() {
        let root_init = output_root.join("init.mp4");
        if root_init.exists() {
            let _ = std::fs::rename(&root_init, &target_init);
        }
    }

    let init_is_unencrypted = std::fs::read(&target_init)
        .ok()
        .map(|b| b.len() >= 8 && &b[4..8] == b"ftyp")
        .unwrap_or(true);

    let content = std::fs::read_to_string(&pl_path)
        .map_err(|e| format!("Failed reading {}: {e}", pl_path.display()))?;

    let mut has_ext_key = false;
    let mut has_ext_map = false;
    let mut raw_lines = Vec::new();
    for line in content.lines() {
        if line.starts_with("#EXT-X-KEY:") {
            has_ext_key = true;
            raw_lines.push(line.to_string());
        } else if line.starts_with("#EXT-X-MAP:") {
            has_ext_map = true;
            raw_lines.push("#EXT-X-MAP:URI=\"init.mp4\"".to_string());
        } else {
            let clean = line.replace('\\', "/");
            if !clean.starts_with('#') && clean.contains('/') {
                if let Some(base) = clean.rsplit('/').next() {
                    raw_lines.push(base.to_string());
                    continue;
                }
            }
            raw_lines.push(clean);
        }
    }

    let mut fixed_lines = Vec::with_capacity(raw_lines.len() + 1);
    if has_ext_key && has_ext_map && init_is_unencrypted {
        let mut inserted_map = false;
        for line in raw_lines {
            if line.starts_with("#EXT-X-MAP:") {
                continue;
            }
            if !inserted_map && line.starts_with("#EXT-X-KEY:") {
                fixed_lines.push("#EXT-X-MAP:URI=\"init.mp4\"".to_string());
                inserted_map = true;
            }
            fixed_lines.push(line);
        }
    } else {
        fixed_lines = raw_lines;
    }

    let mut out = fixed_lines.join("\n");
    out.push('\n');
    std::fs::write(&pl_path, out)
        .map_err(|e| format!("Failed writing normalized {}: {e}", pl_path.display()))?;
    Ok(())
}

fn generate_master_m3u8(
    videos: &[OutputVideoMeta],
    audios: &[OutputAudioMeta],
    subs: &[OutputSubtitleMeta],
    fps: f64,
    ten_bit: bool,
) -> String {
    let mut lines = vec![
        "#EXTM3U".to_string(),
        "#EXT-X-VERSION:7".to_string(),
        "#EXT-X-INDEPENDENT-SEGMENTS".to_string(),
        String::new(),
    ];

    let has_audio = !audios.is_empty();
    let has_subs = !subs.is_empty();

    if has_audio {
        let default_audio_idx = audios.iter().position(|a| a.is_default).unwrap_or(0);
        for (idx, a) in audios.iter().enumerate() {
            let def = if idx == default_audio_idx { "YES" } else { "NO" };
            let safe_name = a.name.replace('"', "'");
            let ch = format!("{}", a.channels);
            lines.push(format!(
                "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"audio\",NAME=\"{safe_name}\",LANGUAGE=\"{}\",DEFAULT={def},AUTOSELECT=YES,CHANNELS=\"{ch}\",URI=\"{}\"",
                a.language, a.playlist
            ));
        }
        lines.push(String::new());
    }

    if has_subs {
        let default_sub_idx = subs.iter().position(|s| s.is_default);
        for (idx, s) in subs.iter().enumerate() {
            let def = if Some(idx) == default_sub_idx { "YES" } else { "NO" };
            let auto = if Some(idx) == default_sub_idx || (default_sub_idx.is_none() && idx == 0) {
                "YES"
            } else {
                "NO"
            };
            let forced = if s.is_forced { "YES" } else { "NO" };
            let safe_name = s.name.replace('"', "'");
            lines.push(format!(
                "#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID=\"subs\",NAME=\"{safe_name}\",LANGUAGE=\"{}\",DEFAULT={def},AUTOSELECT={auto},FORCED={forced},URI=\"{}\"",
                s.language, s.playlist
            ));
        }
        lines.push(String::new());
    }

    let default_audio_idx = audios.iter().position(|a| a.is_default).unwrap_or(0);
    let primary_audio_codec = audios
        .get(default_audio_idx)
        .or_else(|| audios.first())
        .map(|a| rfc6381_audio_codec(&a.codec))
        .unwrap_or("mp4a.40.2");

    for v in videos {
        let audio_bw = audios
            .get(default_audio_idx)
            .or_else(|| audios.first())
            .map(|a| a.bitrate_kbps)
            .unwrap_or(0);
        let total_bw = (v.bitrate_kbps + audio_bw) as u64 * 1000;
        let avg_bw = (total_bw as f64 * 0.88).round() as u64;
        let vc = rfc6381_video_codec(&v.codec, v.width, v.height, ten_bit);
        let codecs = if has_audio {
            format!("{vc},{primary_audio_codec}")
        } else {
            vc
        };
        let mut attrs = format!(
            "BANDWIDTH={total_bw},AVERAGE-BANDWIDTH={avg_bw},RESOLUTION={}x{},FRAME-RATE={fps:.3},CODECS=\"{codecs}\"",
            v.width, v.height
        );
        if has_audio {
            attrs.push_str(",AUDIO=\"audio\"");
        }
        if has_subs {
            attrs.push_str(",SUBTITLES=\"subs\"");
        }
        lines.push(format!("#EXT-X-STREAM-INF:{attrs}"));
        lines.push(v.playlist.clone());
    }

    lines.push(String::new());
    lines.join("\n")
}

pub fn build_ffmpeg_args(
    config: &TranscodeConfig,
    probe: &ProbeResult,
    tier: VideoPipelineTier,
    enabled_audios: &[&AudioSelection],
) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "warning".into(),
        "-nostats".into(),
        "-progress".into(),
        "pipe:1".into(),
    ];

    match tier {
        VideoPipelineTier::ZeroCopyCuda => {
            args.extend([
                "-hwaccel".into(),
                "cuda".into(),
                "-hwaccel_output_format".into(),
                "cuda".into(),
            ]);
        }
        VideoPipelineTier::SwDecodeCudaScaleNvenc => {
            args.extend(["-hwaccel".into(), "cuda".into()]);
        }
        VideoPipelineTier::CpuFallback => {}
    }

    let clip_start = config.clip_start_sec.unwrap_or(0.0).max(0.0);
    let clip_dur = config.clip_duration_sec.filter(|&d| d > 0.0);
    if clip_start > 0.0 {
        args.extend(["-ss".into(), format!("{clip_start:.3}")]);
    }
    if let Some(d) = clip_dur {
        // Must sit BEFORE -i so it applies as an input limit to ALL multi-output streams!
        args.extend(["-t".into(), format!("{d:.3}")]);
    }
    args.extend(["-i".into(), normalize_slashes(Path::new(&config.input_path))]);

    // Add external audio file inputs (input indices 1..=K)
    let mut ext_input_indices: Vec<Option<usize>> = Vec::with_capacity(enabled_audios.len());
    let mut next_input_idx = 1usize;
    for a in enabled_audios {
        if a.source_type == "external" {
            if let Some(ref sp) = a.source_path {
                if clip_start > 0.0 {
                    args.extend(["-ss".into(), format!("{clip_start:.3}")]);
                }
                if let Some(d) = clip_dur {
                    args.extend(["-t".into(), format!("{d:.3}")]);
                }
                args.extend(["-i".into(), normalize_slashes(Path::new(sp))]);
                ext_input_indices.push(Some(next_input_idx));
                next_input_idx += 1;
                continue;
            }
        }
        ext_input_indices.push(None);
    }

    // Build filter_complex for multi-resolution bounding-box scaling using exact video stream_index
    let n_res = config.resolutions.len();
    let v_idx = probe.video.stream_index;
    let is_hevc = config.video_codec == "hevc";
    let is_av1 = config.video_codec == "av1";
    let active_hdr_tonemap = config.hdr_to_sdr && probe.video.is_hdr;
    let ten_bit = (is_hevc || is_av1) && probe.video.bit_depth >= 10 && !active_hdr_tonemap;
    let cuda_fmt = if ten_bit { "p010le" } else { "nv12" };
    let cpu_fmt = if ten_bit { "yuv420p10le" } else { "yuv420p" };
    let hdr_tm_chain = "zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,";

    let scaled_dims: Vec<(u32, u32)> = config
        .resolutions
        .iter()
        .map(|r| compute_scaled_dimensions(probe.video.width, probe.video.height, r.height))
        .collect();

    let filter_complex = match tier {
        VideoPipelineTier::ZeroCopyCuda => {
            if n_res == 1 {
                let (ow, oh) = scaled_dims[0];
                format!("[0:{v_idx}]scale_cuda={ow}:{oh}:interp_algo=lanczos:format={cuda_fmt}[vout0]")
            } else {
                let split_labels: String = (0..n_res).map(|i| format!("[vs{i}]")).collect();
                let mut parts = vec![format!("[0:{v_idx}]split={n_res}{split_labels}")];
                for (i, &(ow, oh)) in scaled_dims.iter().enumerate() {
                    parts.push(format!(
                        "[vs{i}]scale_cuda={ow}:{oh}:interp_algo=lanczos:format={cuda_fmt}[vout{i}]"
                    ));
                }
                parts.join(";")
            }
        }
        VideoPipelineTier::SwDecodeCudaScaleNvenc => {
            let prefix = if active_hdr_tonemap {
                format!("{hdr_tm_chain}format=nv12,hwupload_cuda")
            } else {
                "hwupload_cuda".to_string()
            };
            if n_res == 1 {
                let (ow, oh) = scaled_dims[0];
                format!("[0:{v_idx}]{prefix},scale_cuda={ow}:{oh}:interp_algo=lanczos:format={cuda_fmt}[vout0]")
            } else {
                let split_labels: String = (0..n_res).map(|i| format!("[vs{i}]")).collect();
                let mut parts = vec![format!("[0:{v_idx}]{prefix},split={n_res}{split_labels}")];
                for (i, &(ow, oh)) in scaled_dims.iter().enumerate() {
                    parts.push(format!(
                        "[vs{i}]scale_cuda={ow}:{oh}:interp_algo=lanczos:format={cuda_fmt}[vout{i}]"
                    ));
                }
                parts.join(";")
            }
        }
        VideoPipelineTier::CpuFallback => {
            let tm_prefix = if active_hdr_tonemap { hdr_tm_chain } else { "" };
            if n_res == 1 {
                let (ow, oh) = scaled_dims[0];
                format!("[0:{v_idx}]{tm_prefix}scale={ow}:{oh}:flags=lanczos,setsar=1,format={cpu_fmt}[vout0]")
            } else {
                let split_labels: String = (0..n_res).map(|i| format!("[vs{i}]")).collect();
                let mut parts = vec![format!("[0:{v_idx}]{tm_prefix}split={n_res}{split_labels}")];
                for (i, &(ow, oh)) in scaled_dims.iter().enumerate() {
                    parts.push(format!(
                        "[vs{i}]scale={ow}:{oh}:flags=lanczos,setsar=1,format={cpu_fmt}[vout{i}]"
                    ));
                }
                parts.join(";")
            }
        }
    };

    args.extend(["-filter_complex".into(), filter_complex]);

    let seg_dur = config.segment_duration.clamp(2, 12);
    // Align GOP cleanly to exact frame count (~2s) so 2s/4s/6s HLS segments hit IDR frames without NTSC wall-clock drift
    let gop = ((probe.video.fps * 2.0).round() as u32).max(24);
    let preset = if matches!(
        config.nvenc_preset.as_str(),
        "p1" | "p2" | "p3" | "p4" | "p5" | "p6" | "p7"
    ) {
        config.nvenc_preset.as_str()
    } else {
        "p4"
    };

    let out_root = Path::new(&config.output_dir);

    // Video HLS output blocks
    for (i, r) in config.resolutions.iter().enumerate() {
        let stream_dir = out_root.join(format!("stream_{i}"));
        let seg_pattern = normalize_slashes(&stream_dir.join("seg_%03d.m4s"));
        let pl_path = normalize_slashes(&stream_dir.join("playlist.m3u8"));
        let maxrate = if r.maxrate_kbps > 0 {
            r.maxrate_kbps
        } else {
            (r.bitrate_kbps as f64 * 1.25).round() as u32
        };
        let bufsize = if r.bufsize_kbps > 0 {
            r.bufsize_kbps
        } else {
            r.bitrate_kbps * 2
        };

        args.extend(["-map".into(), format!("[vout{i}]"), "-an".into(), "-sn".into()]);

        match tier {
            VideoPipelineTier::ZeroCopyCuda | VideoPipelineTier::SwDecodeCudaScaleNvenc => {
                let enc = if is_av1 {
                    "av1_nvenc"
                } else if is_hevc {
                    "hevc_nvenc"
                } else {
                    "h264_nvenc"
                };
                let baseline_kbps: u32 = match (is_av1, is_hevc, r.height) {
                    (true, _, h) if h >= 2160 => 7500,
                    (true, _, h) if h >= 1080 => 2700,
                    (true, _, h) if h >= 720 => 1500,
                    (true, _, _) => 750,
                    (_, true, h) if h >= 2160 => 9500,
                    (_, true, h) if h >= 1080 => 3400,
                    (_, true, h) if h >= 720 => 1900,
                    (_, true, _) => 950,
                    (false, false, h) if h >= 2160 => 14000,
                    (false, false, h) if h >= 1080 => 5000,
                    (false, false, h) if h >= 720 => 2800,
                    (false, false, _) => 1400,
                };
                let is_high = r.bitrate_kbps >= baseline_kbps * 115 / 100;
                let is_saver = r.bitrate_kbps <= baseline_kbps * 82 / 100;
                let cq = if is_av1 {
                    if is_high { "24" } else if is_saver { "31" } else { "28" }
                } else if is_hevc {
                    if is_high { "21" } else if is_saver { "27" } else { "24" }
                } else if is_high {
                    "19"
                } else if is_saver {
                    "25"
                } else {
                    "22"
                };
                args.extend([
                    "-c:v".into(),
                    enc.into(),
                    "-preset".into(),
                    preset.into(),
                    "-tune".into(),
                    "hq".into(),
                    "-rc".into(),
                    "vbr".into(),
                    "-cq".into(),
                    cq.into(),
                    "-b:v".into(),
                    format!("{}k", r.bitrate_kbps),
                    "-maxrate".into(),
                    format!("{maxrate}k"),
                    "-bufsize".into(),
                    format!("{bufsize}k"),
                    "-g".into(),
                    gop.to_string(),
                    "-keyint_min".into(),
                    gop.to_string(),
                    "-no-scenecut".into(),
                    "1".into(),
                    "-forced-idr".into(),
                    "1".into(),
                    "-strict_gop".into(),
                    "1".into(),
                ]);
                if is_hevc {
                    args.extend(["-tag:v".into(), "hvc1".into()]);
                }
            }
            VideoPipelineTier::CpuFallback => {
                if is_av1 {
                    args.extend([
                        "-c:v".into(),
                        "libsvtav1".into(),
                        "-preset".into(),
                        "8".into(),
                        "-crf".into(),
                        "28".into(),
                        "-g".into(),
                        gop.to_string(),
                    ]);
                } else {
                    let enc = if is_hevc { "libx265" } else { "libx264" };
                    let crf = if is_hevc { "23" } else { "21" };
                    let cpu_preset = if is_hevc { "fast" } else { "veryfast" };
                    args.extend([
                        "-c:v".into(),
                        enc.into(),
                        "-preset".into(),
                        cpu_preset.into(),
                        "-crf".into(),
                        crf.into(),
                        "-maxrate".into(),
                        format!("{maxrate}k"),
                        "-bufsize".into(),
                        format!("{bufsize}k"),
                        "-g".into(),
                        gop.to_string(),
                        "-keyint_min".into(),
                        gop.to_string(),
                        "-sc_threshold".into(),
                        "0".into(),
                    ]);
                    if is_hevc {
                        args.extend(["-tag:v".into(), "hvc1".into()]);
                    }
                }
            }
        }
        if active_hdr_tonemap {
            args.extend([
                "-colorspace".into(),
                "bt709".into(),
                "-color_primaries".into(),
                "bt709".into(),
                "-color_trc".into(),
                "bt709".into(),
            ]);
        }

        args.extend([
            "-f".into(),
            "hls".into(),
            "-hls_time".into(),
            seg_dur.to_string(),
            "-hls_playlist_type".into(),
            "vod".into(),
            "-hls_flags".into(),
            "independent_segments".into(),
            "-hls_segment_type".into(),
            "fmp4".into(),
            "-hls_fmp4_init_filename".into(),
            "init.mp4".into(),
            "-hls_segment_filename".into(),
            seg_pattern,
            pl_path,
        ]);
    }

    // Audio HLS output blocks (demuxed stream_a0, stream_a1, ...)
    for (j, a) in enabled_audios.iter().enumerate() {
        let stream_dir = out_root.join(format!("stream_a{j}"));
        let seg_pattern = normalize_slashes(&stream_dir.join("seg_%03d.m4s"));
        let pl_path = normalize_slashes(&stream_dir.join("playlist.m3u8"));

        let map_spec = if let Some(ext_idx) = ext_input_indices[j] {
            format!("{ext_idx}:a:0")
        } else if let Some(st_idx) = a.stream_index {
            format!("0:{st_idx}")
        } else if let Some(ord) = a.audio_ordinal {
            format!("0:a:{ord}")
        } else {
            format!("0:a:{j}")
        };

        args.extend(["-map".into(), map_spec, "-vn".into(), "-sn".into()]);

        let target_ch = if a.target_channels >= 6 { 6 } else { 2 };
        let br = if a.bitrate_kbps > 0 {
            a.bitrate_kbps
        } else if target_ch >= 6 {
            384
        } else {
            192
        };

        let mut needs_delay_moov = false;
        let loudnorm_lufs = config.loudness_target_lufs.clamp(-24.0, -9.0);
        let effective_target = if config.normalize_audio && a.target_codec.eq_ignore_ascii_case("copy") {
            "aac"
        } else {
            a.target_codec.as_str()
        };
        let mut af_parts: Vec<String> = Vec::new();
        if config.normalize_audio {
            af_parts.push(format!("loudnorm=I={loudnorm_lufs:.1}:TP=-1.5:LRA=11"));
        }

        match effective_target.to_lowercase().as_str() {
            "copy" => {
                args.extend(["-c:a".into(), "copy".into()]);
                if a.source_type == "embedded" {
                    if let Some(src) = probe
                        .audio_tracks
                        .iter()
                        .find(|t| Some(t.stream_index) == a.stream_index)
                    {
                        needs_delay_moov = matches!(
                            src.codec_name.to_ascii_lowercase().as_str(),
                            "ac3" | "eac3" | "ec3"
                        );
                    }
                }
            }
            "eac3" | "ec3" => {
                needs_delay_moov = true;
                args.extend([
                    "-c:a".into(),
                    "eac3".into(),
                    "-b:a".into(),
                    format!("{br}k"),
                    "-ac".into(),
                    target_ch.to_string(),
                    "-ar".into(),
                    "48000".into(),
                ]);
            }
            "ac3" => {
                needs_delay_moov = true;
                args.extend([
                    "-c:a".into(),
                    "ac3".into(),
                    "-b:a".into(),
                    format!("{br}k"),
                    "-ac".into(),
                    target_ch.to_string(),
                    "-ar".into(),
                    "48000".into(),
                ]);
            }
            "opus" => {
                args.extend([
                    "-c:a".into(),
                    "libopus".into(),
                    "-b:a".into(),
                    format!("{br}k"),
                    "-ar".into(),
                    "48000".into(),
                ]);
                if target_ch >= 6 {
                    // Normalize Blu-ray 5.1(side) layout into standard 5.1 for libopus mapping_family 1
                    af_parts.push("aformat=channel_layouts=5.1".into());
                    args.extend(["-mapping_family".into(), "1".into()]);
                } else {
                    args.extend(["-ac".into(), "2".into()]);
                }
            }
            "flac" => {
                args.extend([
                    "-c:a".into(),
                    "flac".into(),
                    "-ac".into(),
                    target_ch.to_string(),
                    "-ar".into(),
                    "48000".into(),
                ]);
            }
            "mp3" => {
                args.extend([
                    "-c:a".into(),
                    "libmp3lame".into(),
                    "-b:a".into(),
                    format!("{br}k"),
                    "-ac".into(),
                    "2".into(),
                    "-ar".into(),
                    "48000".into(),
                ]);
            }
            _ => {
                args.extend([
                    "-c:a".into(),
                    "aac".into(),
                    "-b:a".into(),
                    format!("{br}k"),
                    "-ac".into(),
                    target_ch.to_string(),
                    "-ar".into(),
                    "48000".into(),
                ]);
            }
        }
        if !af_parts.is_empty() {
            args.extend(["-af".into(), af_parts.join(",")]);
        }

        args.extend([
            "-f".into(),
            "hls".into(),
            "-hls_time".into(),
            seg_dur.to_string(),
            "-hls_playlist_type".into(),
            "vod".into(),
            "-hls_flags".into(),
            "independent_segments".into(),
            "-hls_segment_type".into(),
            "fmp4".into(),
            "-hls_fmp4_init_filename".into(),
            "init.mp4".into(),
            "-hls_segment_filename".into(),
            seg_pattern,
        ]);
        if needs_delay_moov {
            args.extend(["-hls_segment_options".into(), "movflags=+delay_moov".into()]);
        }
        args.push(pl_path);
    }

    args
}

struct EmbeddedSubJob {
    id: String,
    lang: String,
    name: String,
    stream_index: usize,
    is_default: bool,
    is_forced: bool,
    is_ass: bool,
    preserve_ass: bool,
    vtt_path: PathBuf,
    ass_path: PathBuf,
    pl_path: PathBuf,
}

async fn extract_subtitles(
    ffmpeg: &Path,
    config: &TranscodeConfig,
    probe: &ProbeResult,
    out_root: &Path,
    clip_start: f64,
    effective_duration: f64,
    is_clipped: bool,
    controller: &TranscodeController,
    on_progress: &(dyn Fn(TranscodeProgressEvent) + Send + Sync),
    on_log: &(dyn Fn(String) + Send + Sync),
) -> Result<Vec<OutputSubtitleMeta>, String> {
    let mut outputs = Vec::new();
    let mut embedded_jobs: Vec<EmbeddedSubJob> = Vec::new();

    let enabled_subs: Vec<&SubtitleSelection> = config
        .subtitle_tracks
        .iter()
        .filter(|s| s.enabled)
        .collect();

    for (idx, sub) in enabled_subs.iter().enumerate() {
        let lang = sanitize_lang(&sub.language);
        let id = format!("{lang}_{idx}");
        let sub_dir = out_root.join("subtitles").join(&id);
        clean_stream_dir(&sub_dir)?;

        let vtt_path = sub_dir.join("sub.vtt");
        let ass_path = sub_dir.join("sub.ass");
        let pl_path = sub_dir.join("playlist.m3u8");

        if sub.kind == "image" {
            let meta_codec = probe
                .subtitle_tracks
                .iter()
                .find(|t| Some(t.stream_index) == sub.stream_index)
                .map(|t| t.codec_name.as_str())
                .unwrap_or("");
            if sub.source_type != "external"
                && !meta_codec.is_empty()
                && !crate::probe::is_supported_pgs_codec(meta_codec)
            {
                on_log(format!(
                    "[pgs] Skipping unsupported bitmap subtitle {} ({meta_codec} — only Blu-ray PGS is supported)",
                    sub.name
                ));
                continue;
            }
            let ext_p = if sub.source_type == "external" {
                sub.source_path.as_deref()
            } else {
                None
            };
            match crate::pgs::extract_image_subtitle_track(
                ffmpeg,
                &config.input_path,
                sub.stream_index,
                ext_p,
                &sub_dir,
                clip_start,
                effective_duration,
                is_clipped,
                probe.video.width,
                probe.video.height,
            )
            .await
            {
                Ok((cue_count, vtt_txt)) => {
                    let _ = std::fs::write(&vtt_path, vtt_txt);
                    let pl_content = build_subtitle_playlist(effective_duration);
                    let _ = std::fs::write(&pl_path, pl_content);
                    on_log(format!(
                        "[pgs] Extracted image subtitle {} → subtitles/{id}/pgs.json ({cue_count} PNG cues)",
                        sub.name
                    ));
                    outputs.push(OutputSubtitleMeta {
                        id: id.clone(),
                        name: sub.name.clone(),
                        language: lang,
                        format: "pgs".to_string(),
                        is_default: sub.is_default,
                        is_forced: sub.is_forced,
                        uri: format!("subtitles/{id}/sub.vtt"),
                        playlist: format!("subtitles/{id}/playlist.m3u8"),
                        ass_uri: None,
                        pgs_uri: Some(format!("subtitles/{id}/pgs.json")),
                    });
                }
                Err(err) => {
                    on_log(format!("[pgs] Skipping image subtitle {}: {err}", sub.name));
                }
            }
            continue;
        }

        if sub.source_type == "external" {
            let Some(ref sp) = sub.source_path else {
                continue;
            };
            let payload = convert_file_to_vtt(Path::new(sp), probe.video.fps)
                .map_err(|e| format!("Failed converting external subtitle {}: {e}", sp))?;
            let (final_vtt, cue_count) = if is_clipped {
                shift_and_clip_vtt(&payload.vtt_content, clip_start, effective_duration)
            } else {
                (payload.vtt_content, payload.cue_count)
            };
            std::fs::write(&vtt_path, &final_vtt)
                .map_err(|e| format!("Failed writing {}: {e}", vtt_path.display()))?;
            let mut ass_uri: Option<String> = None;
            if sub.preserve_ass {
                if let Some(ref ass_txt) = payload.ass_content {
                    let final_ass = if is_clipped {
                        shift_and_clip_ass(ass_txt, clip_start, effective_duration)
                    } else {
                        ass_txt.clone()
                    };
                    std::fs::write(&ass_path, final_ass)
                        .map_err(|e| format!("Failed writing {}: {e}", ass_path.display()))?;
                    ass_uri = Some(format!("subtitles/{id}/sub.ass"));
                }
            }
            let pl_content = build_subtitle_playlist(effective_duration);
            std::fs::write(&pl_path, pl_content)
                .map_err(|e| format!("Failed writing {}: {e}", pl_path.display()))?;
            on_log(format!(
                "[sub] Converted external {} ({}, {}) → subtitles/{id}/sub.vtt ({cue_count} cues)",
                payload.file_name, payload.detected_format, payload.detected_encoding
            ));
            outputs.push(OutputSubtitleMeta {
                id: id.clone(),
                name: sub.name.clone(),
                language: lang,
                format: if ass_uri.is_some() { "webvtt+ass".to_string() } else { "webvtt".to_string() },
                is_default: sub.is_default,
                is_forced: sub.is_forced,
                uri: format!("subtitles/{id}/sub.vtt"),
                playlist: format!("subtitles/{id}/playlist.m3u8"),
                ass_uri,
                pgs_uri: None,
            });
        } else if let Some(st_idx) = sub.stream_index {
            embedded_jobs.push(EmbeddedSubJob {
                id,
                lang,
                name: sub.name.clone(),
                stream_index: st_idx,
                is_default: sub.is_default,
                is_forced: sub.is_forced,
                is_ass: sub.is_ass,
                preserve_ass: sub.preserve_ass,
                vtt_path,
                ass_path,
                pl_path,
            });
        }
    }

    if !embedded_jobs.is_empty() {
        // Single-pass demux of ALL embedded subtitle tracks (54x faster on 27-sub 4K MKV!)
        // For ASS tracks, extract raw .ass once and convert to WebVTT instantaneously in Rust.
        let mut args: Vec<String> = vec![
            "-y".into(),
            "-hide_banner".into(),
            "-loglevel".into(),
            "error".into(),
            "-nostats".into(),
            "-progress".into(),
            "pipe:1".into(),
            "-i".into(),
            config.input_path.clone(),
        ];
        for job in &embedded_jobs {
            args.extend(["-map".into(), format!("0:{}", job.stream_index)]);
            if job.is_ass {
                args.extend(["-c:s".into(), "copy".into(), job.ass_path.to_string_lossy().to_string()]);
            } else {
                args.extend(["-c:s".into(), "webvtt".into(), job.vtt_path.to_string_lossy().to_string()]);
            }
        }

        let batch_label = format!("Extracting {} subtitle tracks (single-pass)", embedded_jobs.len());
        on_log(format!("[sub] {batch_label}..."));
        let batch_res = run_ffmpeg_once(
            ffmpeg,
            &args,
            probe.duration_sec,
            &batch_label,
            controller,
            on_progress,
            on_log,
        )
        .await;

        let batch_ok = match batch_res {
            Ok(()) => true,
            Err((true, msg)) => return Err(msg),
            Err((false, err)) => {
                on_log(format!("[sub] Single-pass batch failed ({err}); falling back to per-track extraction"));
                false
            }
        };

        for job in &embedded_jobs {
            if !batch_ok {
                let mut single_args = vec![
                    "-y".to_string(),
                    "-v".to_string(),
                    "error".to_string(),
                    "-i".to_string(),
                    config.input_path.clone(),
                    "-map".to_string(),
                    format!("0:{}", job.stream_index),
                ];
                if job.is_ass {
                    single_args.extend(["-c:s".into(), "copy".into(), job.ass_path.to_string_lossy().to_string()]);
                } else {
                    single_args.extend(["-c:s".into(), "webvtt".into(), job.vtt_path.to_string_lossy().to_string()]);
                }
                let st = no_window_tokio(
                    tokio::process::Command::new(ffmpeg)
                        .args(&single_args)
                        .stdout(Stdio::null())
                        .stderr(Stdio::piped()),
                )
                .output()
                .await;
                match st {
                    Ok(o) if o.status.success() => {}
                    _ => {
                        on_log(format!("[sub] Skipping unreadable track 0:{}", job.stream_index));
                        continue;
                    }
                }
            }

            let mut ass_uri: Option<String> = None;
            if job.is_ass {
                let Ok(raw_ass) = std::fs::read_to_string(&job.ass_path) else {
                    continue;
                };
                let final_ass = if is_clipped {
                    shift_and_clip_ass(&raw_ass, clip_start, effective_duration)
                } else {
                    raw_ass
                };
                let (vtt_txt, _) = ass_to_vtt(&final_ass);
                std::fs::write(&job.vtt_path, vtt_txt)
                    .map_err(|e| format!("Failed writing {}: {e}", job.vtt_path.display()))?;
                if job.preserve_ass {
                    std::fs::write(&job.ass_path, final_ass)
                        .map_err(|e| format!("Failed writing {}: {e}", job.ass_path.display()))?;
                    ass_uri = Some(format!("subtitles/{}/sub.ass", job.id));
                } else {
                    let _ = std::fs::remove_file(&job.ass_path);
                }
            } else if let Ok(raw_vtt) = std::fs::read_to_string(&job.vtt_path) {
                let (clean_vtt, _) = if is_clipped {
                    shift_and_clip_vtt(&raw_vtt, clip_start, effective_duration)
                } else {
                    normalize_vtt(&raw_vtt)
                };
                let _ = std::fs::write(&job.vtt_path, clean_vtt);
            } else {
                continue;
            }

            let pl_content = build_subtitle_playlist(effective_duration);
            std::fs::write(&job.pl_path, pl_content)
                .map_err(|e| format!("Failed writing {}: {e}", job.pl_path.display()))?;

            outputs.push(OutputSubtitleMeta {
                id: job.id.clone(),
                name: job.name.clone(),
                language: job.lang.clone(),
                format: if ass_uri.is_some() { "webvtt+ass".to_string() } else { "webvtt".to_string() },
                is_default: job.is_default,
                is_forced: job.is_forced,
                uri: format!("subtitles/{}/sub.vtt", job.id),
                playlist: format!("subtitles/{}/playlist.m3u8", job.id),
                ass_uri,
                pgs_uri: None,
            });
        }
        on_log(format!("[sub] Completed {} embedded subtitles → subtitles/*", embedded_jobs.len()));
    }

    Ok(outputs)
}

fn parse_progress_time_us(val: &str) -> Option<f64> {
    val.trim().parse::<f64>().ok().map(|us| (us / 1_000_000.0).max(0.0))
}

async fn run_ffmpeg_once(
    ffmpeg: &Path,
    args: &[String],
    total_duration: f64,
    encoder_label: &str,
    controller: &TranscodeController,
    on_progress: &(dyn Fn(TranscodeProgressEvent) + Send + Sync),
    on_log: &(dyn Fn(String) + Send + Sync),
) -> Result<(), (bool, String)> {
    while controller.paused.load(Ordering::SeqCst) {
        if controller.cancel_requested.load(Ordering::SeqCst) {
            return Err((true, "Cancelled by user".to_string()));
        }
        controller.pause_notify.notified().await;
    }

    let mut child = no_window_tokio(
        tokio::process::Command::new(ffmpeg)
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )
    .spawn()
    .map_err(|e| (false, format!("Failed spawning ffmpeg: {e}")))?;

    if let Some(pid) = child.id() {
        *controller.active_pid.lock().await = Some(pid);
        if controller.paused.load(Ordering::SeqCst) {
            let _ = win_suspend::set_process_tree_suspended(pid, true);
        }
    }

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stderr_tail = Arc::new(Mutex::new(Vec::<String>::new()));
    let (log_tx, mut log_rx) = tokio::sync::mpsc::unbounded_channel::<String>();

    let err_task = stderr.map(|err_pipe| {
        let tail = stderr_tail.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(err_pipe).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = log_tx.send(line.clone());
                let mut guard = tail.lock().await;
                guard.push(line);
                if guard.len() > 40 {
                    guard.remove(0);
                }
            }
        })
    });

    if let Some(out_pipe) = stdout {
        let mut lines = BufReader::new(out_pipe).lines();
        let mut cur_sec = 0.0f64;
        let mut speed_str = "0x".to_string();
        let mut fps_val = 0.0f64;
        let mut bitrate_str = String::new();
        let mut last_emit = std::time::Instant::now() - std::time::Duration::from_secs(1);

        loop {
            tokio::select! {
                maybe_log = log_rx.recv() => {
                    if let Some(l) = maybe_log {
                        on_log(l);
                    }
                }
                res = lines.next_line() => {
                    match res {
                        Ok(Some(line)) => {
                            if let Some((k, v)) = line.split_once('=') {
                                match k.trim() {
                                    "out_time_us" | "out_time_ms" => {
                                        if let Some(sec) = parse_progress_time_us(v) {
                                            cur_sec = sec;
                                        }
                                    }
                                    "fps" => {
                                        if let Ok(f) = v.trim().parse::<f64>() {
                                            fps_val = f;
                                        }
                                    }
                                    "speed" => {
                                        speed_str = v.trim().to_string();
                                    }
                                    "bitrate" => {
                                        bitrate_str = v.trim().to_string();
                                    }
                                    "progress" => {
                                        let is_end = v.trim() == "end";
                                        if is_end || last_emit.elapsed() >= std::time::Duration::from_millis(120) {
                                            last_emit = std::time::Instant::now();
                                            let percent = if total_duration > 0.0 {
                                                ((cur_sec / total_duration) * 100.0).clamp(0.0, 99.9)
                                            } else {
                                                0.0
                                            };
                                            let speed_num = speed_str
                                                .trim_end_matches('x')
                                                .parse::<f64>()
                                                .unwrap_or(0.0);
                                            let eta_sec = if speed_num > 0.01 && total_duration > cur_sec {
                                                (total_duration - cur_sec) / speed_num
                                            } else {
                                                0.0
                                            };
                                            on_progress(TranscodeProgressEvent {
                                                status: "encoding".to_string(),
                                                percent,
                                                speed: speed_str.clone(),
                                                fps: fps_val,
                                                eta_sec,
                                                current_time_sec: cur_sec,
                                                total_duration_sec: total_duration,
                                                encoder_label: encoder_label.to_string(),
                                                bitrate: bitrate_str.clone(),
                                            });
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        _ => break,
                    }
                }
            }
        }
    }

    let status = child
        .wait()
        .await
        .map_err(|e| (false, format!("Failed waiting on ffmpeg: {e}")))?;
    *controller.active_pid.lock().await = None;

    if let Some(t) = err_task {
        let _ = t.await;
    }
    while let Ok(l) = log_rx.try_recv() {
        on_log(l);
    }

    let tail_lines = stderr_tail.lock().await.clone();

    if controller.cancel_requested.load(Ordering::SeqCst) {
        return Err((true, "Cancelled by user".to_string()));
    }

    if !status.success() {
        let msg = if tail_lines.is_empty() {
            format!("ffmpeg exited with status {status}")
        } else {
            tail_lines
                .iter()
                .rev()
                .take(6)
                .rev()
                .cloned()
                .collect::<Vec<_>>()
                .join(" | ")
        };
        return Err((false, msg));
    }

    Ok(())
}

fn read_be_u16(data: &[u8], off: usize) -> Option<u16> {
    let slice = data.get(off..off + 2)?;
    Some(u16::from_be_bytes([slice[0], slice[1]]))
}

fn read_be_u32(data: &[u8], off: usize) -> Option<u32> {
    let slice = data.get(off..off + 4)?;
    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Pure-Rust TrueType / OpenType / TTC font family name reader (`name` table, nameID == 1).
pub fn parse_ttf_family_name(data: &[u8]) -> Option<String> {
    if data.len() < 12 {
        return None;
    }
    let sfnt_offset = if &data[0..4] == b"ttcf" {
        if data.len() < 16 {
            return None;
        }
        read_be_u32(data, 12)? as usize
    } else {
        0
    };
    let tag = data.get(sfnt_offset..sfnt_offset + 4)?;
    if tag != [0, 1, 0, 0] && tag != b"OTTO" && tag != b"true" {
        return None;
    }
    let num_tables = read_be_u16(data, sfnt_offset + 4)? as usize;
    let mut name_table_off = None;
    let mut name_table_len = 0usize;
    for i in 0..num_tables {
        let rec_off = sfnt_offset + 12 + i * 16;
        let tbl_tag = data.get(rec_off..rec_off + 4)?;
        if tbl_tag == b"name" {
            name_table_off = Some(read_be_u32(data, rec_off + 8)? as usize);
            name_table_len = read_be_u32(data, rec_off + 12)? as usize;
            break;
        }
    }
    let base = name_table_off?;
    let table_end = base.checked_add(name_table_len)?.min(data.len());
    if base + 6 > table_end {
        return None;
    }
    let count = read_be_u16(data, base + 2)? as usize;
    let str_storage = base + read_be_u16(data, base + 4)? as usize;
    let mut fallback_family: Option<String> = None;

    for i in 0..count {
        let rec = base + 6 + i * 12;
        if rec + 12 > table_end {
            break;
        }
        let platform_id = read_be_u16(data, rec)?;
        let language_id = read_be_u16(data, rec + 4)?;
        let name_id = read_be_u16(data, rec + 6)?;
        let length = read_be_u16(data, rec + 8)? as usize;
        let offset = read_be_u16(data, rec + 10)? as usize;
        if name_id != 1 {
            continue;
        }
        let start = str_storage.checked_add(offset)?;
        let end = start.checked_add(length)?;
        let raw = data.get(start..end)?;
        if raw.is_empty() {
            continue;
        }
        if platform_id == 3 && raw.len() % 2 == 0 {
            let u16s: Vec<u16> = raw
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            let decoded = String::from_utf16_lossy(&u16s).trim().to_string();
            if !decoded.is_empty() {
                if language_id == 0x0409 {
                    return Some(decoded);
                }
                if fallback_family.is_none() {
                    fallback_family = Some(decoded);
                }
            }
        } else if platform_id == 1 && fallback_family.is_none() {
            let decoded = String::from_utf8_lossy(raw).trim().to_string();
            if !decoded.is_empty() {
                fallback_family = Some(decoded);
            }
        }
    }
    fallback_family
}

fn font_mime_from_ext(ext: &str) -> Option<&'static str> {
    match ext {
        "ttf" => Some("font/ttf"),
        "otf" => Some("font/otf"),
        "ttc" => Some("font/collection"),
        "woff" => Some("font/woff"),
        "woff2" => Some("font/woff2"),
        _ => None,
    }
}

async fn extract_mkv_fonts(
    ffmpeg: &Path,
    input_path: &str,
    probe: &ProbeResult,
    out_root: &Path,
    on_log: &(dyn Fn(String) + Send + Sync),
) -> Vec<OutputFontMeta> {
    if probe.attachments.is_empty() {
        return Vec::new();
    }
    let fonts_dir = out_root.join("fonts");
    if clean_stream_dir(&fonts_dir).is_err() {
        return Vec::new();
    }
    on_log(format!(
        "[fonts] Extracting {} MKV font attachments...",
        probe.attachments.len()
    ));

    // `-dump_attachment:t ""` writes all attachments into current_dir. Using `-t 0.001 -f null -` lets ffmpeg exit cleanly.
    let _ = no_window_tokio(
        tokio::process::Command::new(ffmpeg)
            .current_dir(&fonts_dir)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-dump_attachment:t",
                "",
                "-i",
                input_path,
                "-t",
                "0.001",
                "-f",
                "null",
                "-",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped()),
    )
    .output()
    .await;

    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&fonts_dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            let Some(mime_type) = font_mime_from_ext(&ext) else {
                let _ = std::fs::remove_file(&path);
                continue;
            };
            let orig_name = entry.file_name().to_string_lossy().to_string();
            let safe_name: String = orig_name
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let final_path = if safe_name != orig_name {
                let target = fonts_dir.join(&safe_name);
                if std::fs::rename(&path, &target).is_ok() {
                    target
                } else {
                    path
                }
            } else {
                path
            };
            let file_name = final_path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or(safe_name);
            let stem = final_path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| file_name.clone());
            let family = std::fs::read(&final_path)
                .ok()
                .and_then(|bytes| parse_ttf_family_name(&bytes))
                .unwrap_or(stem);
            out.push(OutputFontMeta {
                uri: format!("fonts/{file_name}"),
                file_name,
                family,
                mime_type: mime_type.to_string(),
            });
        }
    }
    out.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    if out.is_empty() {
        let _ = std::fs::remove_dir_all(&fonts_dir);
    } else {
        on_log(format!("[fonts] Extracted {} fonts → fonts/*", out.len()));
    }
    out
}

fn fmt_vtt_time(sec: f64) -> String {
    let total_ms = (sec.max(0.0) * 1000.0).round() as u64;
    let h = total_ms / 3_600_000;
    let m = (total_ms % 3_600_000) / 60_000;
    let s = (total_ms % 60_000) / 1000;
    let ms = total_ms % 1000;
    format!("{h:02}:{m:02}:{s:02}.{ms:03}")
}

async fn generate_thumbnail_sprites(
    ffmpeg: &Path,
    config: &TranscodeConfig,
    probe: &ProbeResult,
    out_root: &Path,
    output_videos: &[OutputVideoMeta],
    clip_start: f64,
    effective_duration: f64,
    on_log: &(dyn Fn(String) + Send + Sync),
) -> Option<String> {
    let thumb_dir = out_root.join("thumbnails");
    if clean_stream_dir(&thumb_dir).is_err() {
        return None;
    }

    let thumb_w = 160u32;
    let thumb_h = round_even(
        ((thumb_w as f64 * probe.video.height.max(1) as f64) / probe.video.width.max(1) as f64)
            .round() as u32,
    )
    .clamp(68, 120);
    let interval = ((effective_duration / 100.0).ceil() as u32).max(2);
    let count = ((effective_duration / interval as f64).ceil() as u32).clamp(1, 100);
    let cols = count.min(10).max(1);
    let rows = ((count + cols - 1) / cols).max(1);
    let sprite_path = thumb_dir.join("sprites.jpg");
    let vf = format!(
        "fps=1/{interval},scale={thumb_w}:{thumb_h}:flags=fast_bilinear,tile={cols}x{rows}"
    );

    let mut generated = false;
    // Fast path: read lowest-res HLS playlist already transcoded (still unencrypted at this stage!)
    if let Some(lowest) = output_videos.last() {
        let pl = out_root.join(&lowest.playlist);
        if pl.exists() {
            on_log(format!(
                "[thumbs] Generating {cols}×{rows} ({count} tiles, every {interval}s) from {}...",
                lowest.label
            ));
            let out = no_window_tokio(
                tokio::process::Command::new(ffmpeg)
                    .args([
                        "-y",
                        "-hide_banner",
                        "-loglevel",
                        "error",
                        "-i",
                        &normalize_slashes(&pl),
                        "-vf",
                        &vf,
                        "-frames:v",
                        "1",
                        "-q:v",
                        "5",
                        &normalize_slashes(&sprite_path),
                    ])
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped()),
            )
            .output()
            .await;
            generated = out
                .ok()
                .map(|o| {
                    o.status.success()
                        && std::fs::metadata(&sprite_path)
                            .map(|m| m.len() > 0)
                            .unwrap_or(false)
                })
                .unwrap_or(false);
        }
    }

    // Fallback: decode directly from source MKV (also used when output HLS is AES-128 encrypted)
    if !generated {
        on_log(format!(
            "[thumbs] Generating {cols}×{rows} ({count} tiles, every {interval}s) from source..."
        ));
        let mut args = vec![
            "-y".to_string(),
            "-hide_banner".to_string(),
            "-loglevel".to_string(),
            "error".to_string(),
        ];
        if clip_start > 0.0 {
            args.extend(["-ss".into(), format!("{clip_start:.3}")]);
        }
        args.extend([
            "-t".into(),
            format!("{effective_duration:.3}"),
            "-i".into(),
            normalize_slashes(Path::new(&config.input_path)),
            "-map".into(),
            format!("0:{}", probe.video.stream_index),
            "-vf".into(),
            vf,
            "-frames:v".into(),
            "1".into(),
            "-q:v".into(),
            "5".into(),
            normalize_slashes(&sprite_path),
        ]);
        let out = no_window_tokio(
            tokio::process::Command::new(ffmpeg)
                .args(&args)
                .stdout(Stdio::null())
                .stderr(Stdio::piped()),
        )
        .output()
        .await;
        generated = out
            .ok()
            .map(|o| {
                o.status.success()
                    && std::fs::metadata(&sprite_path)
                        .map(|m| m.len() > 0)
                        .unwrap_or(false)
            })
            .unwrap_or(false);
    }

    if !generated {
        let _ = std::fs::remove_dir_all(&thumb_dir);
        on_log("[thumbs] Skipped thumbnail generation (ffmpeg did not emit sprites.jpg)".to_string());
        return None;
    }

    let mut vtt = String::from("WEBVTT\n\n");
    for k in 0..count {
        let t0 = (k * interval) as f64;
        let t1 = ((k + 1) * interval) as f64;
        let t1_clamped = t1.min(effective_duration.max(t0 + 0.5));
        let x = (k % cols) * thumb_w;
        let y = (k / cols) * thumb_h;
        vtt.push_str(&format!(
            "{} --> {}\nsprites.jpg#xywh={x},{y},{thumb_w},{thumb_h}\n\n",
            fmt_vtt_time(t0),
            fmt_vtt_time(t1_clamped)
        ));
    }
    let vtt_path = thumb_dir.join("thumbs.vtt");
    if std::fs::write(&vtt_path, vtt).is_err() {
        return None;
    }
    on_log(format!(
        "[thumbs] Created thumbnails/sprites.jpg & thumbnails/thumbs.vtt ({thumb_w}×{thumb_h} × {count})"
    ));
    Some("thumbnails/thumbs.vtt".to_string())
}

async fn generate_poster_webp(
    ffmpeg: &Path,
    config: &TranscodeConfig,
    probe: &ProbeResult,
    out_root: &Path,
    clip_start: f64,
    effective_duration: f64,
    on_log: &(dyn Fn(String) + Send + Sync),
) -> Option<String> {
    let poster_path = out_root.join("poster.webp");
    let offset_in_clip = (effective_duration * 0.22).clamp(0.0, effective_duration.saturating_sub_f64_safe());
    let seek_sec = (clip_start + offset_in_clip).max(0.0);
    let vf = "thumbnail=24,scale='min(1280,iw)':-2";
    let args = vec![
        "-y".to_string(),
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-ss".to_string(),
        format!("{seek_sec:.3}"),
        "-i".to_string(),
        normalize_slashes(Path::new(&config.input_path)),
        "-map".to_string(),
        format!("0:{}", probe.video.stream_index),
        "-vf".to_string(),
        vf.to_string(),
        "-frames:v".to_string(),
        "1".to_string(),
        "-c:v".to_string(),
        "libwebp".to_string(),
        "-quality".to_string(),
        "84".to_string(),
        normalize_slashes(&poster_path),
    ];
    let out = no_window_tokio(
        tokio::process::Command::new(ffmpeg)
            .args(&args)
            .stdout(Stdio::null())
            .stderr(Stdio::piped()),
    )
    .output()
    .await;
    let ok = out
        .ok()
        .map(|o| {
            o.status.success()
                && std::fs::metadata(&poster_path)
                    .map(|m| m.len() > 256)
                    .unwrap_or(false)
        })
        .unwrap_or(false);
    if ok {
        on_log("[poster] Generated poster.webp (smart thumbnail frame)".to_string());
        Some("poster.webp".to_string())
    } else {
        let _ = std::fs::remove_file(&poster_path);
        None
    }
}

trait SaturatingSubF64 {
    fn saturating_sub_f64_safe(self) -> f64;
}
impl SaturatingSubF64 for f64 {
    fn saturating_sub_f64_safe(self) -> f64 {
        (self - 1.0).max(0.0)
    }
}

fn prepare_logo_overlay(
    logo_cfg: Option<&LogoOverlayConfig>,
    out_root: &Path,
    on_log: &(dyn Fn(String) + Send + Sync),
) -> Option<OutputLogoMeta> {
    let cfg = logo_cfg?;
    if !cfg.enabled || cfg.source_path.trim().is_empty() {
        return None;
    }
    let pos = match cfg.position.trim().to_ascii_lowercase().as_str() {
        "top-left" | "top-right" | "bottom-left" | "bottom-right" => {
            cfg.position.trim().to_ascii_lowercase()
        }
        _ => "top-right".to_string(),
    };
    let opacity = if cfg.opacity > 0.0 {
        cfg.opacity.clamp(0.1, 1.0)
    } else {
        0.85
    };
    let size_px = if cfg.size_px > 0 {
        cfg.size_px.clamp(20, 140)
    } else {
        48
    };
    let src = cfg.source_path.trim();
    let uri = if src.starts_with("http://")
        || src.starts_with("https://")
        || src.starts_with("data:")
    {
        src.to_string()
    } else {
        let sp = Path::new(src);
        if !sp.exists() {
            on_log(format!("[logo] Warning: Logo file not found: {src}"));
            return None;
        }
        let ext = sp
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .filter(|e| matches!(e.as_str(), "png" | "webp" | "svg" | "jpg" | "jpeg" | "gif"))
            .unwrap_or_else(|| "png".to_string());
        let file_name = format!("logo.{ext}");
        let dst = out_root.join(&file_name);
        if std::fs::copy(sp, &dst).is_err() {
            on_log(format!("[logo] Failed copying logo asset: {src}"));
            return None;
        }
        on_log(format!("[logo] Copied dynamic overlay {file_name} (pos={pos}, {size_px}px)"));
        file_name
    };
    Some(OutputLogoMeta {
        uri,
        position: pos,
        opacity,
        size_px,
        href: cfg.href.trim().to_string(),
    })
}

// ============================================================
// Pure-Rust AES-128-CBC + PKCS#7 fMP4 Segment Encryption (RFC 8216 §5.2)
// FFmpeg 9.1 does not support encrypted fMP4 directly, so we encode clean fMP4
// with Zero-Copy NVENC first and encrypt seg_*.m4s post-mux while leaving init.mp4 clear.
// ============================================================

pub fn aes128_cbc_pkcs7_encrypt(plaintext: &[u8], key: &[u8; 16], iv: &[u8; 16]) -> Vec<u8> {
    use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};

    let cipher = aes::Aes128::new(GenericArray::from_slice(key));
    let pad_len = 16 - (plaintext.len() % 16);
    let total_len = plaintext.len() + pad_len;
    let mut padded = Vec::with_capacity(total_len);
    padded.extend_from_slice(plaintext);
    padded.resize(total_len, pad_len as u8);

    let mut out = Vec::with_capacity(total_len);
    let mut prev = *iv;
    for chunk in padded.chunks_exact(16) {
        let mut block = [0u8; 16];
        for i in 0..16 {
            block[i] = chunk[i] ^ prev[i];
        }
        let ga = GenericArray::from_mut_slice(&mut block);
        cipher.encrypt_block(ga);
        prev = block;
        out.extend_from_slice(&block);
    }
    out
}

#[cfg(test)]
pub fn aes128_cbc_pkcs7_decrypt(
    ciphertext: &[u8],
    key: &[u8; 16],
    iv: &[u8; 16],
) -> Result<Vec<u8>, String> {
    use aes::cipher::{generic_array::GenericArray, BlockDecrypt, KeyInit};

    if ciphertext.is_empty() || ciphertext.len() % 16 != 0 {
        return Err("Ciphertext length must be a positive multiple of 16 bytes".to_string());
    }
    let cipher = aes::Aes128::new(GenericArray::from_slice(key));
    let mut out = Vec::with_capacity(ciphertext.len());
    let mut prev = *iv;
    for chunk in ciphertext.chunks_exact(16) {
        let mut ct = [0u8; 16];
        ct.copy_from_slice(chunk);
        let mut block = ct;
        let ga = GenericArray::from_mut_slice(&mut block);
        cipher.decrypt_block(ga);
        for i in 0..16 {
            block[i] ^= prev[i];
        }
        prev = ct;
        out.extend_from_slice(&block);
    }
    let pad = *out.last().unwrap_or(&0) as usize;
    if pad == 0 || pad > 16 || pad > out.len() {
        return Err("Invalid PKCS#7 padding length".to_string());
    }
    if !out[out.len() - pad..].iter().all(|&b| b as usize == pad) {
        return Err("Invalid PKCS#7 padding bytes".to_string());
    }
    out.truncate(out.len() - pad);
    Ok(out)
}

fn encrypt_hls_stream_dir(
    stream_dir: &Path,
    key: &[u8; 16],
    iv: &[u8; 16],
    key_uri: &str,
) -> Result<usize, String> {
    let mut seg_paths = Vec::new();
    let rd = std::fs::read_dir(stream_dir)
        .map_err(|e| format!("Failed reading {}: {e}", stream_dir.display()))?;
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.eq_ignore_ascii_case("m4s"))
                .unwrap_or(false)
        {
            seg_paths.push(path);
        }
    }
    seg_paths.sort();

    for p in &seg_paths {
        let plain = std::fs::read(p)
            .map_err(|e| format!("Failed reading segment {}: {e}", p.display()))?;
        let cipher = aes128_cbc_pkcs7_encrypt(&plain, key, iv);
        let tmp = p.with_extension("m4s.enc.tmp");
        std::fs::write(&tmp, &cipher)
            .map_err(|e| format!("Failed writing encrypted temp {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, p)
            .map_err(|e| format!("Failed replacing segment {}: {e}", p.display()))?;
    }

    let pl_path = stream_dir.join("playlist.m3u8");
    let content = std::fs::read_to_string(&pl_path)
        .map_err(|e| format!("Failed reading playlist {}: {e}", pl_path.display()))?;
    let key_tag = format!(
        "#EXT-X-KEY:METHOD=AES-128,URI=\"{key_uri}\",IV=0x{}",
        hex::encode(iv)
    );

    let mut out_lines = Vec::new();
    let mut inserted = false;
    for line in content.lines() {
        if line.starts_with("#EXT-X-KEY:") {
            continue;
        }
        out_lines.push(line.to_string());
        if !inserted && line.starts_with("#EXT-X-MAP:") {
            out_lines.push(key_tag.clone());
            inserted = true;
        }
    }
    if !inserted {
        // Fallback if no EXT-X-MAP exists: place before first EXTINF
        let pos = out_lines
            .iter()
            .position(|l| l.starts_with("#EXTINF:"))
            .unwrap_or(out_lines.len());
        out_lines.insert(pos, key_tag);
    }
    let mut final_txt = out_lines.join("\n");
    final_txt.push('\n');
    std::fs::write(&pl_path, final_txt)
        .map_err(|e| format!("Failed writing encrypted playlist {}: {e}", pl_path.display()))?;
    Ok(seg_paths.len())
}

fn sweep_old_hls_artifacts(out_root: &Path) -> Result<(), String> {
    if let Ok(rd) = std::fs::read_dir(out_root) {
        for entry in rd.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir()
                && (name.starts_with("stream_")
                    || matches!(name.as_str(), "subtitles" | "thumbnails" | "fonts"))
            {
                std::fs::remove_dir_all(&path)
                    .map_err(|e| format!("Failed removing old folder {}: {e}", path.display()))?;
            } else if path.is_file()
                && matches!(
                    name.as_str(),
                    "master.m3u8"
                        | "manifest.bin"
                        | "metadata.json"
                        | "enc.key"
                        | "key.bin"
                        | "vault.bin"
                        | "poster.webp"
                        | "logo.png"
                        | "logo.webp"
                        | "logo.svg"
                        | "logo.jpg"
                        | "logo.jpeg"
                        | "logo.gif"
                        | ".enc.keyinfo"
                )
            {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    Ok(())
}

pub async fn execute_transcode_pipeline(
    settings: &AppSettings,
    config: &TranscodeConfig,
    controller: &TranscodeController,
    on_progress: impl Fn(TranscodeProgressEvent) + Send + Sync,
    on_log: impl Fn(String) + Send + Sync,
    on_fallback: impl Fn(String) + Send + Sync,
) -> Result<TranscodeCompleteSummary, String> {
    if config.resolutions.is_empty() {
        return Err("Select at least one target resolution.".to_string());
    }
    if controller
        .running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("A transcode job is already running.".to_string());
    }
    controller.cancel_requested.store(false, Ordering::SeqCst);
    controller.paused.store(false, Ordering::SeqCst);

    let result = execute_transcode_inner(settings, config, controller, &on_progress, &on_log, &on_fallback).await;

    controller.paused.store(false, Ordering::SeqCst);
    controller.running.store(false, Ordering::SeqCst);
    *controller.active_pid.lock().await = None;
    result
}

async fn execute_transcode_inner(
    settings: &AppSettings,
    config: &TranscodeConfig,
    controller: &TranscodeController,
    on_progress: &(dyn Fn(TranscodeProgressEvent) + Send + Sync),
    on_log: &(dyn Fn(String) + Send + Sync),
    on_fallback: &(dyn Fn(String) + Send + Sync),
) -> Result<TranscodeCompleteSummary, String> {
    let ffmpeg = resolve_ffmpeg(settings);
    let probe = run_probe_mkv(settings, &config.input_path).await?;
    let out_root = PathBuf::from(&config.output_dir);
    std::fs::create_dir_all(&out_root)
        .map_err(|e| format!("Failed creating output directory: {e}"))?;

    // Sweep stale stream_*/subtitles/master.m3u8/metadata.json so re-transcoding with fewer tracks leaves no orphans
    sweep_old_hls_artifacts(&out_root)?;

    // Clean & create stream directories
    for i in 0..config.resolutions.len() {
        clean_stream_dir(&out_root.join(format!("stream_{i}")))?;
    }
    let enabled_audios: Vec<&AudioSelection> = config
        .audio_tracks
        .iter()
        .filter(|a| a.enabled)
        .collect();
    for j in 0..enabled_audios.len() {
        clean_stream_dir(&out_root.join(format!("stream_a{j}")))?;
    }

    let clip_start = config.clip_start_sec.unwrap_or(0.0).max(0.0);
    let is_clipped = clip_start > 0.0 || config.clip_duration_sec.unwrap_or(0.0) > 0.0;
    let effective_duration = match config.clip_duration_sec {
        Some(d) if d > 0.0 => d.min((probe.duration_sec - clip_start).max(1.0)),
        _ => (probe.duration_sec - clip_start).max(1.0),
    };

    on_progress(TranscodeProgressEvent {
        status: "extracting_subtitles".to_string(),
        percent: 0.0,
        speed: "—".to_string(),
        fps: 0.0,
        eta_sec: 0.0,
        current_time_sec: 0.0,
        total_duration_sec: effective_duration,
        encoder_label: "Preparing subtitles".to_string(),
        bitrate: String::new(),
    });

    let mut output_subs = extract_subtitles(
        &ffmpeg,
        config,
        &probe,
        &out_root,
        clip_start,
        effective_duration,
        is_clipped,
        controller,
        on_progress,
        on_log,
    )
    .await?;

    let output_fonts = if config.extract_fonts {
        extract_mkv_fonts(&ffmpeg, &config.input_path, &probe, &out_root, on_log).await
    } else {
        Vec::new()
    };

    // Determine ordered tier attempts
    let active_hdr_tonemap = config.hdr_to_sdr && probe.video.is_hdr;
    let tiers: Vec<VideoPipelineTier> = if config.use_nvenc {
        if active_hdr_tonemap {
            on_log(
                "[hdr] HDR10/HLG detected — starting at SW zscale/tonemap → CUDA scale + NVENC SDR BT.709."
                    .to_string(),
            );
            vec![
                VideoPipelineTier::SwDecodeCudaScaleNvenc,
                VideoPipelineTier::CpuFallback,
            ]
        } else if probe.video.hwdecode_compatible {
            vec![
                VideoPipelineTier::ZeroCopyCuda,
                VideoPipelineTier::SwDecodeCudaScaleNvenc,
                VideoPipelineTier::CpuFallback,
            ]
        } else {
            on_log(format!(
                "[info] Source {} ({} {}-bit) is not NVDEC-compatible; starting at SW Decode → scale_cuda + NVENC.",
                probe.video.codec_name, probe.video.pix_fmt, probe.video.bit_depth
            ));
            vec![
                VideoPipelineTier::SwDecodeCudaScaleNvenc,
                VideoPipelineTier::CpuFallback,
            ]
        }
    } else {
        vec![VideoPipelineTier::CpuFallback]
    };

    let mut chosen_tier = tiers[0];
    let mut last_err = String::new();
    let mut succeeded = false;

    for (attempt_idx, &tier) in tiers.iter().enumerate() {
        if controller.cancel_requested.load(Ordering::SeqCst) {
            return Err("Cancelled by user".to_string());
        }
        let label = tier.label(&config.video_codec, &config.nvenc_preset);
        if attempt_idx > 0 {
            let reason = format!(
                "Switching to {label} after previous tier failed: {last_err}"
            );
            on_log(format!("[fallback] {reason}"));
            on_fallback(reason);
            // Reset stream directories before retry
            for i in 0..config.resolutions.len() {
                clean_stream_dir(&out_root.join(format!("stream_{i}")))?;
            }
            for j in 0..enabled_audios.len() {
                clean_stream_dir(&out_root.join(format!("stream_a{j}")))?;
            }
        } else {
            on_log(format!("[encode] Starting {label}"));
        }

        let args = build_ffmpeg_args(config, &probe, tier, &enabled_audios);
        on_log(format!("[cmd] {} {}", ffmpeg.display(), args.join(" ")));

        match run_ffmpeg_once(
            &ffmpeg,
            &args,
            effective_duration,
            &label,
            controller,
            on_progress,
            on_log,
        )
        .await
        {
            Ok(()) => {
                chosen_tier = tier;
                succeeded = true;
                break;
            }
            Err((true, msg)) => return Err(msg),
            Err((false, msg)) => {
                last_err = msg;
            }
        }
    }

    if !succeeded {
        return Err(format!("All transcode tiers failed. Last error: {last_err}"));
    }

    // Post-process every video and audio playlist.m3u8
    let mut output_videos = Vec::with_capacity(config.resolutions.len());
    for (i, r) in config.resolutions.iter().enumerate() {
        let dir = out_root.join(format!("stream_{i}"));
        normalize_hls_stream_playlist(&out_root, &dir)?;
        let (width, height) = compute_scaled_dimensions(probe.video.width, probe.video.height, r.height);
        output_videos.push(OutputVideoMeta {
            id: format!("stream_{i}"),
            label: r.label.clone(),
            width,
            height,
            bitrate_kbps: r.bitrate_kbps,
            codec: config.video_codec.clone(),
            playlist: format!("stream_{i}/playlist.m3u8"),
        });
    }

    let default_audio_idx = enabled_audios.iter().position(|a| a.is_default).unwrap_or(0);
    let mut output_audios = Vec::with_capacity(enabled_audios.len());
    for (j, a) in enabled_audios.iter().enumerate() {
        let dir = out_root.join(format!("stream_a{j}"));
        normalize_hls_stream_playlist(&out_root, &dir)?;
        let effective_codec = if a.target_codec == "copy" {
            if config.normalize_audio {
                "aac".to_string()
            } else if a.source_type == "embedded" {
                probe
                    .audio_tracks
                    .iter()
                    .find(|t| Some(t.stream_index) == a.stream_index)
                    .map(|t| t.codec_name.clone())
                    .unwrap_or_else(|| "aac".to_string())
            } else {
                "aac".to_string()
            }
        } else {
            a.target_codec.clone()
        };
        output_audios.push(OutputAudioMeta {
            id: format!("stream_a{j}"),
            name: a.name.clone(),
            language: sanitize_lang(&a.language),
            codec: effective_codec,
            channels: if a.target_channels >= 6 { 6 } else { 2 },
            bitrate_kbps: a.bitrate_kbps,
            is_default: j == default_audio_idx,
            playlist: format!("stream_a{j}/playlist.m3u8"),
        });
    }

    let ten_bit = (config.video_codec == "hevc" || config.video_codec == "av1")
        && probe.video.bit_depth >= 10
        && !active_hdr_tonemap;

    let shift_range = |r: &TimeRange| -> Option<TimeRange> {
        let s = (r.start - clip_start).max(0.0);
        let e = (r.end - clip_start).min(effective_duration);
        if e > s + 0.1 {
            Some(TimeRange {
                start: (s * 100.0).round() / 100.0,
                end: (e * 100.0).round() / 100.0,
            })
        } else {
            None
        }
    };

    let adjusted_chapters: Vec<ChapterInfo> = if is_clipped {
        config
            .metadata_override
            .chapters
            .iter()
            .filter_map(|ch| {
                let s = (ch.start - clip_start).max(0.0);
                let e = (ch.end - clip_start).min(effective_duration);
                if e > s + 0.05 {
                    Some(ChapterInfo {
                        id: ch.id,
                        title: ch.title.clone(),
                        start: (s * 100.0).round() / 100.0,
                        end: (e * 100.0).round() / 100.0,
                    })
                } else {
                    None
                }
            })
            .collect()
    } else {
        config.metadata_override.chapters.clone()
    };

    let thumbnails_vtt = if config.generate_thumbnails {
        generate_thumbnail_sprites(
            &ffmpeg,
            config,
            &probe,
            &out_root,
            &output_videos,
            clip_start,
            effective_duration,
            on_log,
        )
        .await
    } else {
        None
    };

    let poster_rel = if config.generate_poster {
        generate_poster_webp(
            &ffmpeg,
            config,
            &probe,
            &out_root,
            clip_start,
            effective_duration,
            on_log,
        )
        .await
    } else {
        None
    };

    let logo_meta = prepare_logo_overlay(config.logo_overlay.as_ref(), &out_root, on_log);

    // Pure-Rust AES-128-CBC + PKCS#7 encryption AFTER thumbnails are generated from clear fMP4
    let effective_aes = config.encrypt_aes128 || config.stealth_mode;
    let mut aes_key_bytes = [0u8; 16];
    if effective_aes {
        let mut iv_bytes = [0u8; 16];
        getrandom::fill(&mut aes_key_bytes)
            .map_err(|e| format!("Failed generating CSPRNG AES-128 key: {e}"))?;
        getrandom::fill(&mut iv_bytes)
            .map_err(|e| format!("Failed generating CSPRNG AES-128 IV: {e}"))?;
        if !config.stealth_mode {
            let enc_key_path = out_root.join("enc.key");
            std::fs::write(&enc_key_path, aes_key_bytes)
                .map_err(|e| format!("Failed writing enc.key: {e}"))?;
        }
        let key_uri = if config.aes128_key_url.trim().is_empty() {
            "../enc.key".to_string()
        } else {
            config.aes128_key_url.trim().to_string()
        };

        let mut dirs_to_encrypt = Vec::with_capacity(output_videos.len() + output_audios.len());
        for i in 0..output_videos.len() {
            dirs_to_encrypt.push(out_root.join(format!("stream_{i}")));
        }
        for j in 0..output_audios.len() {
            dirs_to_encrypt.push(out_root.join(format!("stream_a{j}")));
        }
        let key_uri_clone = key_uri.clone();
        let key_copy = aes_key_bytes;
        let encrypted_count = tokio::task::spawn_blocking(move || -> Result<usize, String> {
            let mut total = 0usize;
            for d in dirs_to_encrypt {
                total += encrypt_hls_stream_dir(&d, &key_copy, &iv_bytes, &key_uri_clone)?;
            }
            Ok(total)
        })
        .await
        .map_err(|e| format!("AES-128 encrypt task failed: {e}"))??;
        on_log(format!(
            "[crypto] Encrypted {encrypted_count} fMP4 segments with AES-128-CBC (URI={key_uri})"
        ));
    }

    // Optional Stealth Anti-IDM Camouflage (zero .m3u8/.mp4/.m4s/.key extensions)
    let dynamic_stealth_v2 = config.stealth_mode && config.dynamic_stealth_secret;
    let master_path = if config.stealth_mode {
        let out_root_clone = out_root.clone();
        let custom_uri = config.aes128_key_url.clone();
        let mut v_clone = output_videos.clone();
        let mut a_clone = output_audios.clone();
        let mut s_clone = output_subs.clone();
        let key_copy = aes_key_bytes;
        let mut ep_secret_buf = [0u8; 32];
        if dynamic_stealth_v2 {
            getrandom::fill(&mut ep_secret_buf)
                .map_err(|e| format!("CSPRNG dynamic episode secret failed: {e}"))?;
        }
        let gw_secret = settings.gateway_master_secret.clone();
        let (camo_count, v_out, a_out, s_out) =
            tokio::task::spawn_blocking(move || -> Result<_, String> {
                let dyn_opt = if dynamic_stealth_v2 {
                    Some((&ep_secret_buf, gw_secret.as_str()))
                } else {
                    None
                };
                let n = crate::stealth::apply_stealth_camouflage_ex(
                    &out_root_clone,
                    &key_copy,
                    &custom_uri,
                    &mut v_clone,
                    &mut a_clone,
                    &mut s_clone,
                    dyn_opt,
                )?;
                Ok((n, v_clone, a_clone, s_clone))
            })
            .await
            .map_err(|e| format!("Stealth camouflage task failed: {e}"))??;
        output_videos = v_out;
        output_audios = a_out;
        output_subs = s_out;

        let master_m3u8 = generate_master_m3u8(
            &output_videos,
            &output_audios,
            &output_subs,
            probe.video.fps,
            ten_bit,
        );
        let enc_master = if dynamic_stealth_v2 {
            crate::stealth::encrypt_manifest_bnkm2(&master_m3u8, &ep_secret_buf)?
        } else {
            crate::stealth::encrypt_manifest_bnkm1(&master_m3u8)?
        };
        let mp = out_root.join("manifest.bin");
        std::fs::write(&mp, enc_master)
            .map_err(|e| format!("Failed writing manifest.bin: {e}"))?;
        let _ = std::fs::remove_file(out_root.join("master.m3u8"));
        on_log(format!(
            "[stealth] Applied Anti-IDM {} camouflage to {camo_count} files → manifest.bin + key.bin{}",
            if dynamic_stealth_v2 { "v2 (Dynamic Secret)" } else { "v1" },
            if dynamic_stealth_v2 { " + vault.bin" } else { "" }
        ));
        mp
    } else {
        let master_m3u8 = generate_master_m3u8(
            &output_videos,
            &output_audios,
            &output_subs,
            probe.video.fps,
            ten_bit,
        );
        let mp = out_root.join("master.m3u8");
        std::fs::write(&mp, master_m3u8)
            .map_err(|e| format!("Failed writing master.m3u8: {e}"))?;
        mp
    };

    let encoder_used = chosen_tier.label(&config.video_codec, &config.nvenc_preset);
    let meta = HlsMetadataJson {
        title: if config.metadata_override.title.trim().is_empty() {
            probe.title.clone()
        } else {
            config.metadata_override.title.trim().to_string()
        },
        duration: (effective_duration * 1000.0).round() / 1000.0,
        fps: probe.video.fps,
        video_codec: config.video_codec.clone(),
        encoder_used: encoder_used.clone(),
        segment_duration: config.segment_duration,
        resolutions: output_videos.clone(),
        audio_tracks: output_audios.clone(),
        subtitle_tracks: output_subs.clone(),
        chapters: adjusted_chapters,
        skip_intro: if is_clipped {
            config.metadata_override.skip_intro.as_ref().and_then(shift_range)
        } else {
            config.metadata_override.skip_intro.clone()
        },
        skip_outro: if is_clipped {
            config.metadata_override.skip_outro.as_ref().and_then(shift_range)
        } else {
            config.metadata_override.skip_outro.clone()
        },
        thumbnails_vtt,
        fonts: output_fonts,
        encrypted_aes128: effective_aes,
        stealth_mode: config.stealth_mode,
        dynamic_stealth_v2,
        poster: poster_rel,
        logo_overlay: logo_meta,
        forensic_watermark: if config.forensic_watermark.trim().is_empty() {
            None
        } else {
            Some(config.forensic_watermark.trim().to_string())
        },
    };
    let meta_path = out_root.join("metadata.json");
    let meta_json = serde_json::to_string_pretty(&meta)
        .map_err(|e| format!("Failed serializing metadata.json: {e}"))?;
    std::fs::write(&meta_path, meta_json)
        .map_err(|e| format!("Failed writing metadata.json: {e}"))?;

    on_progress(TranscodeProgressEvent {
        status: "complete".to_string(),
        percent: 100.0,
        speed: "Done".to_string(),
        fps: 0.0,
        eta_sec: 0.0,
        current_time_sec: effective_duration,
        total_duration_sec: effective_duration,
        encoder_label: encoder_used.clone(),
        bitrate: String::new(),
    });

    Ok(TranscodeCompleteSummary {
        output_dir: out_root.to_string_lossy().to_string(),
        master_playlist: master_path.to_string_lossy().to_string(),
        metadata_path: meta_path.to_string_lossy().to_string(),
        encoder_used,
        video_count: output_videos.len(),
        audio_count: output_audios.len(),
        subtitle_count: output_subs.len(),
    })
}

#[tauri::command]
pub async fn start_transcode(
    config: TranscodeConfig,
    app: AppHandle,
    settings_state: tauri::State<'_, Arc<RwLock<AppSettings>>>,
    controller: tauri::State<'_, TranscodeController>,
) -> Result<TranscodeCompleteSummary, String> {
    let settings = settings_state.read().await.clone();
    let app_prog = app.clone();
    let app_log = app.clone();
    let app_fb = app.clone();

    let result = execute_transcode_pipeline(
        &settings,
        &config,
        &controller,
        move |evt| {
            let _ = app_prog.emit("transcode-progress", evt);
        },
        move |line| {
            let _ = app_log.emit("transcode-log", line);
        },
        move |reason| {
            let _ = app_fb.emit("transcode-fallback", reason);
        },
    )
    .await;

    match &result {
        Ok(summary) => {
            let _ = app.emit("transcode-complete", summary);
        }
        Err(msg) => {
            if msg == "Cancelled by user" {
                let _ = app.emit("transcode-cancelled", msg);
            }
        }
    }

    result
}

#[tauri::command]
pub async fn pause_transcode(
    app: AppHandle,
    controller: tauri::State<'_, TranscodeController>,
) -> Result<(), String> {
    if !controller.running.load(Ordering::SeqCst) {
        return Ok(());
    }
    controller.paused.store(true, Ordering::SeqCst);
    let pid_opt = *controller.active_pid.lock().await;
    if let Some(pid) = pid_opt {
        let _ = win_suspend::set_process_tree_suspended(pid, true);
    }
    let _ = app.emit("transcode-paused", true);
    Ok(())
}

#[tauri::command]
pub async fn resume_transcode(
    app: AppHandle,
    controller: tauri::State<'_, TranscodeController>,
) -> Result<(), String> {
    controller.paused.store(false, Ordering::SeqCst);
    let pid_opt = *controller.active_pid.lock().await;
    if let Some(pid) = pid_opt {
        let _ = win_suspend::set_process_tree_suspended(pid, false);
    }
    controller.pause_notify.notify_waiters();
    let _ = app.emit("transcode-resumed", false);
    Ok(())
}

#[tauri::command]
pub async fn cancel_transcode(
    controller: tauri::State<'_, TranscodeController>,
) -> Result<(), String> {
    controller.cancel_requested.store(true, Ordering::SeqCst);
    let was_paused = controller.paused.swap(false, Ordering::SeqCst);
    controller.pause_notify.notify_waiters();
    let pid_opt = *controller.active_pid.lock().await;
    if let Some(pid) = pid_opt {
        if was_paused {
            let _ = win_suspend::set_process_tree_suspended(pid, false);
        }
        #[cfg(windows)]
        {
            let _ = no_window_tokio(
                tokio::process::Command::new("taskkill")
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null()),
            )
            .status()
            .await;
        }
        #[cfg(not(windows))]
        {
            let _ = tokio::process::Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .status()
                .await;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn save_metadata_json(output_dir: String, metadata: MetadataInput) -> Result<String, String> {
    let dir = PathBuf::from(output_dir.trim());
    if dir.as_os_str().is_empty() {
        return Err("Output directory path is empty".to_string());
    }
    if !dir.exists() {
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed creating output directory {}: {e}", dir.display()))?;
    }
    let path = dir.join("metadata.json");
    let mut existing: serde_json::Value = if path.exists() {
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| serde_json::json!({}))
    } else {
        serde_json::json!({})
    };

    if let Some(obj) = existing.as_object_mut() {
        obj.insert("title".to_string(), serde_json::json!(metadata.title));
        obj.insert(
            "chapters".to_string(),
            serde_json::to_value(&metadata.chapters).unwrap_or(serde_json::json!([])),
        );
        match &metadata.skip_intro {
            Some(si) => {
                obj.insert(
                    "skip_intro".to_string(),
                    serde_json::to_value(si).unwrap_or(serde_json::Value::Null),
                );
            }
            None => {
                obj.remove("skip_intro");
            }
        }
        match &metadata.skip_outro {
            Some(so) => {
                obj.insert(
                    "skip_outro".to_string(),
                    serde_json::to_value(so).unwrap_or(serde_json::Value::Null),
                );
            }
            None => {
                obj.remove("skip_outro");
            }
        }
    }

    let formatted = serde_json::to_string_pretty(&existing)
        .map_err(|e| format!("Failed formatting metadata.json: {e}"))?;
    std::fs::write(&path, &formatted)
        .map_err(|e| format!("Failed writing metadata.json: {e}"))?;
    Ok(formatted)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HlsFolderSummary {
    pub path: String,
    pub total_files: usize,
    pub total_bytes: u64,
    pub has_master: bool,
    pub has_metadata: bool,
    pub video_streams: Vec<String>,
    pub audio_streams: Vec<String>,
    pub subtitle_dirs: Vec<String>,
}

fn dir_total_bytes(p: &Path) -> u64 {
    let mut sum = 0u64;
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            if let Ok(ft) = e.file_type() {
                if ft.is_dir() {
                    sum = sum.saturating_add(dir_total_bytes(&e.path()));
                } else if ft.is_file() {
                    sum = sum.saturating_add(e.metadata().map(|m| m.len()).unwrap_or(0));
                }
            }
        }
    }
    sum
}

pub fn delete_transcoded_output_dir_permanently(dir: &Path) -> Result<u64, String> {
    if !dir.exists() || !dir.is_dir() {
        return Ok(0);
    }
    if dir.parent().is_none() || dir.components().count() < 3 {
        return Err("Refusing to delete root or top-level drive directory".to_string());
    }
    let has_manifest = dir.join("master.m3u8").is_file() || dir.join("manifest.bin").is_file();
    if !has_manifest {
        return Err(
            "Refusing to delete directory without master.m3u8 or manifest.bin".to_string(),
        );
    }
    // Safety guardrail: refuse if top-level directory contains source video files
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let fname_lower = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            let is_source_video = matches!(
                ext.as_str(),
                "mkv" | "avi" | "m2ts" | "mov" | "wmv" | "flv" | "ts" | "webm"
            ) || (ext == "mp4" && fname_lower != "init.mp4");
            if is_source_video {
                return Err(format!(
                    "Refusing to delete folder because it contains source video file: {fname_lower}"
                ));
            }
        }
    }

    let freed_bytes = dir_total_bytes(dir);
    let mut last_err: Option<std::io::Error> = None;
    for attempt in 0..3 {
        match std::fs::remove_dir_all(dir) {
            Ok(()) => return Ok(freed_bytes),
            Err(e) => {
                last_err = Some(e);
                if attempt < 2 {
                    std::thread::sleep(std::time::Duration::from_millis(150));
                }
            }
        }
    }
    Err(format!(
        "Failed cleaning batch output {}: {}",
        dir.display(),
        last_err.map(|e| e.to_string()).unwrap_or_default()
    ))
}

#[tauri::command]
pub async fn cleanup_batch_output_dir(
    output_dir: String,
    preview_state: tauri::State<'_, crate::preview_server::PreviewServerState>,
) -> Result<u64, String> {
    let dir = PathBuf::from(output_dir.trim());
    if dir.as_os_str().is_empty() {
        return Ok(0);
    }
    let matches_preview = {
        let cur = preview_state.output_dir.read().await;
        cur.as_deref() == Some(dir.as_path())
    };
    if matches_preview {
        *preview_state.output_dir.write().await = None;
    }
    tokio::task::spawn_blocking(move || delete_transcoded_output_dir_permanently(&dir))
        .await
        .map_err(|e| format!("Cleanup task failed: {e}"))?
}

#[tauri::command]
pub async fn inspect_hls_output(output_dir: String) -> Result<HlsFolderSummary, String> {
    tokio::task::spawn_blocking(move || -> Result<HlsFolderSummary, String> {
        let dir = PathBuf::from(output_dir.trim());
        if !dir.exists() || !dir.is_dir() {
            return Err(format!("Output folder does not exist: {}", dir.display()));
        }
        let mut total_files = 0usize;
        let mut total_bytes = 0u64;
        let mut video_streams = Vec::new();
        let mut audio_streams = Vec::new();
        let mut subtitle_dirs = Vec::new();

        fn walk(p: &Path, files: &mut usize, bytes: &mut u64) {
            if let Ok(rd) = std::fs::read_dir(p) {
                for e in rd.flatten() {
                    if let Ok(ft) = e.file_type() {
                        if ft.is_dir() {
                            walk(&e.path(), files, bytes);
                        } else if ft.is_file() {
                            *files += 1;
                            if let Ok(m) = e.metadata() {
                                *bytes += m.len();
                            }
                        }
                    }
                }
            }
        }
        walk(&dir, &mut total_files, &mut total_bytes);

        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                if let Ok(ft) = e.file_type() {
                    if ft.is_dir() {
                        let name = e.file_name().to_string_lossy().to_string();
                        if name.starts_with("stream_a") {
                            audio_streams.push(name);
                        } else if name.starts_with("stream_") {
                            video_streams.push(name);
                        } else if name == "subtitles" {
                            if let Ok(srd) = std::fs::read_dir(e.path()) {
                                for se in srd.flatten() {
                                    if se.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                                        subtitle_dirs.push(se.file_name().to_string_lossy().to_string());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        video_streams.sort();
        audio_streams.sort();
        subtitle_dirs.sort();

        Ok(HlsFolderSummary {
            path: output_dir,
            total_files,
            total_bytes,
            has_master: dir.join("master.m3u8").exists() || dir.join("manifest.bin").exists(),
            has_metadata: dir.join("metadata.json").exists(),
            video_streams,
            audio_streams,
            subtitle_dirs,
        })
    })
    .await
    .map_err(|e| format!("Inspect task failed: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aes128_cbc_pkcs7_roundtrip_and_rfc3602_vector() {
        // RFC 3602 Section 4, Case #2 (single 16-byte block test vector prefix)
        let key = hex::decode("2b7e151628aed2a6abf7158809cf4f3c").unwrap();
        let iv = hex::decode("000102030405060708090a0b0c0d0e0f").unwrap();
        let pt = hex::decode("6bc1bee22e409f96e93d7e117393172a").unwrap();
        let key_arr: [u8; 16] = key.try_into().unwrap();
        let iv_arr: [u8; 16] = iv.try_into().unwrap();

        let ct = aes128_cbc_pkcs7_encrypt(&pt, &key_arr, &iv_arr);
        assert_eq!(ct.len(), 32, "16-byte plaintext gets full 16-byte PKCS#7 padding block");
        assert_eq!(
            hex::encode(&ct[..16]),
            "7649abac8119b246cee98e9b12e9197d",
            "RFC 3602 Case #2 first block ciphertext mismatch"
        );
        let dec = aes128_cbc_pkcs7_decrypt(&ct, &key_arr, &iv_arr).expect("decrypt roundtrip");
        assert_eq!(dec, pt);

        // Non-block-aligned payload round-trip
        let sample = b"BunkaiHLS fMP4 AES-128-CBC test payload!";
        let ct2 = aes128_cbc_pkcs7_encrypt(sample, &key_arr, &iv_arr);
        assert_eq!(ct2.len() % 16, 0);
        let dec2 = aes128_cbc_pkcs7_decrypt(&ct2, &key_arr, &iv_arr).expect("decrypt payload");
        assert_eq!(dec2, sample);
    }

    #[test]
    fn permanent_cleanup_deletes_valid_hls_and_protects_sources() {
        let uniq = format!(
            "bunkaihls_cleanup_test_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        );
        let root = std::env::temp_dir().join(uniq);
        let valid = root.join("ep01_hls");
        std::fs::create_dir_all(valid.join("stream_0")).unwrap();
        std::fs::write(valid.join("manifest.bin"), vec![1u8; 128]).unwrap();
        std::fs::write(valid.join("stream_0").join("chk_000.bin"), vec![2u8; 1024]).unwrap();

        let freed = delete_transcoded_output_dir_permanently(&valid).expect("valid cleanup");
        assert_eq!(freed, 128 + 1024);
        assert!(!valid.exists());

        let with_source = root.join("ep02_mixed");
        std::fs::create_dir_all(&with_source).unwrap();
        std::fs::write(with_source.join("master.m3u8"), b"#EXTM3U").unwrap();
        std::fs::write(with_source.join("episode01.mkv"), b"FAKE_MKV").unwrap();
        let err = delete_transcoded_output_dir_permanently(&with_source).unwrap_err();
        assert!(err.contains("source video file"));
        assert!(with_source.join("episode01.mkv").exists());

        let no_manifest = root.join("empty_folder");
        std::fs::create_dir_all(&no_manifest).unwrap();
        std::fs::write(no_manifest.join("notes.txt"), b"hi").unwrap();
        let err2 = delete_transcoded_output_dir_permanently(&no_manifest).unwrap_err();
        assert!(err2.contains("master.m3u8 or manifest.bin"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn windows_process_tree_suspend_and_resume_succeeds() {
        let mut child = std::process::Command::new("cmd")
            .args(["/C", "ping -n 6 127.0.0.1 >nul"])
            .spawn()
            .expect("spawn dummy cmd process");
        let pid = child.id();
        std::thread::sleep(std::time::Duration::from_millis(80));
        win_suspend::set_process_tree_suspended(pid, true).expect("suspend process tree");
        win_suspend::set_process_tree_suspended(pid, false).expect("resume process tree");
        let _ = child.kill();
        let _ = child.wait();
    }
}
