use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use tokio::sync::RwLock;

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn no_window_tokio(cmd: &mut tokio::process::Command) -> &mut tokio::process::Command {
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackPresetProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub audio_langs: Vec<String>,
    #[serde(default)]
    pub audio_keywords: Vec<String>,
    #[serde(default)]
    pub sub_langs: Vec<String>,
    #[serde(default)]
    pub include_image_subs: bool,
    #[serde(default = "default_video_codec")]
    pub video_codec: String,
    #[serde(default = "default_preset_heights")]
    pub heights: Vec<u32>,
    #[serde(default)]
    pub abr_tier: Option<String>,
    #[serde(default)]
    pub custom_bitrates: std::collections::HashMap<u32, u32>,
    #[serde(default)]
    pub stealth_mode: bool,
    #[serde(default)]
    pub normalize_audio: bool,
}

fn default_preset_heights() -> Vec<u32> {
    vec![1080, 720]
}

fn default_gateway_master_secret() -> String {
    "BunkaiHLS_Gateway_Vault_Master_2026".to_string()
}

fn default_allowed_origins() -> String {
    "http://127.0.0.1:4173, http://localhost:4173".to_string()
}

pub fn default_track_presets() -> Vec<TrackPresetProfile> {
    vec![
        TrackPresetProfile {
            id: "anime-stealth-thjaen".to_string(),
            name: "Anime Stealth (TH/JP/EN)".to_string(),
            audio_langs: vec!["tha".into(), "jpn".into(), "eng".into()],
            audio_keywords: vec!["native".into(), "master".into(), "phonoweld".into()],
            sub_langs: vec!["tha".into(), "eng".into(), "jpn".into()],
            include_image_subs: true,
            video_codec: "av1".to_string(),
            heights: vec![2160, 1080, 720, 480],
            abr_tier: Some("balanced".to_string()),
            custom_bitrates: std::collections::HashMap::new(),
            stealth_mode: true,
            normalize_audio: true,
        },
        TrackPresetProfile {
            id: "th-jp-minimal".to_string(),
            name: "Thai + Japanese Minimal".to_string(),
            audio_langs: vec!["tha".into(), "jpn".into()],
            audio_keywords: vec!["native".into(), "master".into()],
            sub_langs: vec!["tha".into(), "eng".into()],
            include_image_subs: false,
            video_codec: "h264".to_string(),
            heights: vec![1080, 720],
            abr_tier: Some("balanced".to_string()),
            custom_bitrates: std::collections::HashMap::new(),
            stealth_mode: false,
            normalize_audio: true,
        },
        TrackPresetProfile {
            id: "full-archive".to_string(),
            name: "Full Archive (All Tracks)".to_string(),
            audio_langs: vec![],
            audio_keywords: vec![],
            sub_langs: vec![],
            include_image_subs: true,
            video_codec: "h264".to_string(),
            heights: vec![2160, 1080, 720, 480],
            abr_tier: Some("high".to_string()),
            custom_bitrates: std::collections::HashMap::new(),
            stealth_mode: false,
            normalize_audio: false,
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub ffmpeg_path: String,
    #[serde(default)]
    pub ffprobe_path: String,
    #[serde(default = "default_video_codec")]
    pub default_video_codec: String,
    #[serde(default = "default_nvenc_preset")]
    pub default_nvenc_preset: String,
    #[serde(default = "default_segment_duration")]
    pub segment_duration_sec: u32,
    #[serde(default = "default_true")]
    pub preserve_original_ass: bool,
    #[serde(default)]
    pub s3_bucket: String,
    #[serde(default)]
    pub s3_prefix: String,
    #[serde(default = "default_s3_region")]
    pub s3_region: String,
    #[serde(default)]
    pub s3_endpoint: String,
    #[serde(default)]
    pub s3_access_key: String,
    #[serde(default)]
    pub s3_secret_key: String,
    #[serde(default = "default_true")]
    pub s3_path_style: bool,
    #[serde(default)]
    pub s3_public_base_url: String,
    #[serde(default)]
    pub s3_vault_bucket: String,
    #[serde(default)]
    pub s3_exclude_secrets_from_public: bool,
    #[serde(default)]
    pub s3_delete_after_upload: bool,
    #[serde(default = "default_s3_upload_concurrency")]
    pub s3_upload_concurrency: usize,
    #[serde(default = "default_true")]
    pub s3_skip_existing: bool,
    #[serde(default = "default_gateway_master_secret")]
    pub gateway_master_secret: String,
    #[serde(default = "default_allowed_origins")]
    pub allowed_origins: String,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub skipped_update_version: Option<String>,
    #[serde(default = "default_track_presets")]
    pub track_presets: Vec<TrackPresetProfile>,
}

fn default_video_codec() -> String {
    "h264".to_string()
}

fn default_nvenc_preset() -> String {
    "p4".to_string()
}

fn default_segment_duration() -> u32 {
    4
}

fn default_true() -> bool {
    true
}

fn default_s3_region() -> String {
    "ap-southeast-1".to_string()
}

fn default_s3_upload_concurrency() -> usize {
    64
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            ffmpeg_path: String::new(),
            ffprobe_path: String::new(),
            default_video_codec: default_video_codec(),
            default_nvenc_preset: default_nvenc_preset(),
            segment_duration_sec: default_segment_duration(),
            preserve_original_ass: true,
            s3_bucket: String::new(),
            s3_prefix: "vod".to_string(),
            s3_region: default_s3_region(),
            s3_endpoint: String::new(),
            s3_access_key: String::new(),
            s3_secret_key: String::new(),
            s3_path_style: true,
            s3_public_base_url: String::new(),
            s3_vault_bucket: String::new(),
            s3_exclude_secrets_from_public: false,
            s3_delete_after_upload: false,
            s3_upload_concurrency: default_s3_upload_concurrency(),
            s3_skip_existing: true,
            gateway_master_secret: default_gateway_master_secret(),
            allowed_origins: default_allowed_origins(),
            auto_check_updates: true,
            skipped_update_version: None,
            track_presets: default_track_presets(),
        }
    }
}

pub fn app_data_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("BunkaiHLS")
}

pub fn preview_cache_dir() -> PathBuf {
    app_data_dir().join("preview_cache")
}

fn settings_file_path() -> PathBuf {
    app_data_dir().join("settings.json")
}

pub fn load_settings() -> AppSettings {
    let path = settings_file_path();
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(mut parsed) = serde_json::from_str::<AppSettings>(&raw) {
            if parsed.track_presets.is_empty() {
                parsed.track_presets = default_track_presets();
            }
            if parsed.gateway_master_secret.trim().is_empty() {
                parsed.gateway_master_secret = default_gateway_master_secret();
            }
            if parsed.allowed_origins.trim().is_empty() {
                parsed.allowed_origins = default_allowed_origins();
            }
            if parsed.s3_upload_concurrency == 0 {
                parsed.s3_upload_concurrency = default_s3_upload_concurrency();
            } else {
                parsed.s3_upload_concurrency = parsed.s3_upload_concurrency.clamp(4, 128);
            }
            return parsed;
        }
    }
    AppSettings::default()
}

pub fn save_settings(settings: &AppSettings) -> Result<()> {
    let path = settings_file_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Failed creating settings dir: {}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(settings)?;
    std::fs::write(&path, json)
        .with_context(|| format!("Failed writing settings file: {}", path.display()))?;
    Ok(())
}

/// Resolves an external binary path in priority order:
/// 1. Explicit user-configured path (if non-empty and exists)
/// 2. Sibling file alongside the BunkaiHLS executable
/// 3. Bare executable name resolved via system `PATH`
pub fn resolve_binary(custom: &str, exe_name: &str) -> PathBuf {
    let trimmed = custom.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.exists() {
            return p;
        }
    }

    if let Ok(cur_exe) = std::env::current_exe() {
        if let Some(dir) = cur_exe.parent() {
            let sibling = dir.join(exe_name);
            if sibling.exists() {
                return sibling;
            }
            #[cfg(windows)]
            if !exe_name.ends_with(".exe") {
                let sibling_exe = dir.join(format!("{exe_name}.exe"));
                if sibling_exe.exists() {
                    return sibling_exe;
                }
            }
        }
    }

    PathBuf::from(exe_name)
}

pub fn resolve_ffmpeg(settings: &AppSettings) -> PathBuf {
    #[cfg(windows)]
    let name = "ffmpeg.exe";
    #[cfg(not(windows))]
    let name = "ffmpeg";
    resolve_binary(&settings.ffmpeg_path, name)
}

pub fn resolve_ffprobe(settings: &AppSettings) -> PathBuf {
    #[cfg(windows)]
    let name = "ffprobe.exe";
    #[cfg(not(windows))]
    let name = "ffprobe";
    resolve_binary(&settings.ffprobe_path, name)
}

pub fn normalize_slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolchainStatus {
    pub ffmpeg_resolved: String,
    pub ffmpeg_ok: bool,
    pub ffmpeg_version: String,
    pub ffprobe_resolved: String,
    pub ffprobe_ok: bool,
    pub ffprobe_version: String,
    pub has_h264_nvenc: bool,
    pub has_hevc_nvenc: bool,
    pub has_av1_nvenc: bool,
    pub has_libsvtav1: bool,
    pub has_webp: bool,
    pub has_scale_cuda: bool,
    pub has_zscale: bool,
    pub has_tonemap: bool,
    pub has_loudnorm: bool,
    pub has_libx264: bool,
    pub has_libx265: bool,
}

pub async fn probe_toolchains(settings: &AppSettings) -> ToolchainStatus {
    let ffmpeg = resolve_ffmpeg(settings);
    let ffprobe = resolve_ffprobe(settings);

    let (ffmpeg_ok, ffmpeg_version) = run_version_line(&ffmpeg).await;
    let (ffprobe_ok, ffprobe_version) = run_version_line(&ffprobe).await;

    let mut has_h264_nvenc = false;
    let mut has_hevc_nvenc = false;
    let mut has_av1_nvenc = false;
    let mut has_libsvtav1 = false;
    let mut has_webp = false;
    let mut has_libx264 = false;
    let mut has_libx265 = false;
    let mut has_scale_cuda = false;
    let mut has_zscale = false;
    let mut has_tonemap = false;
    let mut has_loudnorm = false;

    if ffmpeg_ok {
        if let Ok(out) = no_window_tokio(
            tokio::process::Command::new(&ffmpeg)
                .args(["-hide_banner", "-encoders"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null()),
        )
        .output()
        .await
        {
            let text = String::from_utf8_lossy(&out.stdout);
            has_h264_nvenc = text.contains("h264_nvenc");
            has_hevc_nvenc = text.contains("hevc_nvenc");
            has_av1_nvenc = text.contains("av1_nvenc");
            has_libsvtav1 = text.contains("libsvtav1");
            has_webp = text.contains("libwebp");
            has_libx264 = text.contains("libx264");
            has_libx265 = text.contains("libx265");
        }

        if let Ok(out) = no_window_tokio(
            tokio::process::Command::new(&ffmpeg)
                .args(["-hide_banner", "-filters"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null()),
        )
        .output()
        .await
        {
            let text = String::from_utf8_lossy(&out.stdout);
            has_scale_cuda = text.contains("scale_cuda");
            has_zscale = text.contains("zscale");
            has_tonemap = text.contains("tonemap");
            has_loudnorm = text.contains("loudnorm");
        }
    }

    ToolchainStatus {
        ffmpeg_resolved: ffmpeg.to_string_lossy().to_string(),
        ffmpeg_ok,
        ffmpeg_version,
        ffprobe_resolved: ffprobe.to_string_lossy().to_string(),
        ffprobe_ok,
        ffprobe_version,
        has_h264_nvenc,
        has_hevc_nvenc,
        has_av1_nvenc,
        has_libsvtav1,
        has_webp,
        has_scale_cuda,
        has_zscale,
        has_tonemap,
        has_loudnorm,
        has_libx264,
        has_libx265,
    }
}

async fn run_version_line(bin: &Path) -> (bool, String) {
    match no_window_tokio(
        tokio::process::Command::new(bin)
            .arg("-version")
            .stdout(Stdio::piped())
            .stderr(Stdio::null()),
    )
    .output()
    .await
    {
        Ok(out) if out.status.success() => {
            let line = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            (true, line)
        }
        _ => (false, "Not found".to_string()),
    }
}

#[tauri::command]
pub async fn get_settings(
    state: tauri::State<'_, Arc<RwLock<AppSettings>>>,
) -> Result<AppSettings, String> {
    Ok(state.read().await.clone())
}

#[tauri::command]
pub async fn update_settings(
    new_settings: AppSettings,
    state: tauri::State<'_, Arc<RwLock<AppSettings>>>,
) -> Result<AppSettings, String> {
    save_settings(&new_settings).map_err(|e| e.to_string())?;
    *state.write().await = new_settings.clone();
    Ok(new_settings)
}

#[tauri::command]
pub async fn check_toolchains(
    state: tauri::State<'_, Arc<RwLock<AppSettings>>>,
) -> Result<ToolchainStatus, String> {
    let settings = state.read().await.clone();
    Ok(probe_toolchains(&settings).await)
}
