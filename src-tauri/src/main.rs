#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod batch_tools;
mod explorer;
mod gateway_export;
mod gpu;
mod pgs;
mod preview_server;
mod probe;
mod s3_upload;
mod settings;
mod stealth;
mod subtitles;
mod transcode;
mod updater;

#[cfg(test)]
mod e2e_test;

use preview_server::PreviewServerState;
use serde::{Deserialize, Serialize};
use settings::load_settings;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::RwLock;
use transcode::TranscodeController;

#[derive(Debug, Clone, Serialize)]
struct StartupArgs {
    probe_path: Option<String>,
    preview_dir: Option<String>,
    upload_season_dir: Option<String>,
}

fn default_true_flag() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
struct HeadlessEpisodeJob {
    input_path: String,
    output_dir: String,
    title: Option<String>,
    video_codec: String,
    use_nvenc: bool,
    nvenc_preset: String,
    segment_duration: u32,
    resolutions: Vec<transcode::ResolutionTarget>,
    #[serde(default = "default_true_flag")]
    copy_aac: bool,
    #[serde(default = "default_true_flag")]
    preserve_ass: bool,
    #[serde(default = "default_true_flag")]
    stealth_mode: bool,
    #[serde(default = "default_true_flag")]
    dynamic_stealth_v2: bool,
    #[serde(default = "default_true_flag")]
    generate_thumbnails: bool,
    #[serde(default = "default_true_flag")]
    generate_poster: bool,
}

fn append_log_line(log_path: Option<&Path>, line: &str) {
    if let Some(p) = log_path {
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(p)
        {
            let _ = writeln!(f, "{line}");
        }
    }
    eprintln!("{line}");
}

enum HeadlessMode {
    TranscodeEp {
        job_path: String,
        log_path: Option<String>,
    },
    UploadSeason {
        season_dir: String,
        concurrency: Option<usize>,
        log_path: Option<String>,
    },
}

fn parse_headless_args() -> Option<HeadlessMode> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut job_path: Option<String> = None;
    let mut upload_season_dir: Option<String> = None;
    let mut concurrency: Option<usize> = None;
    let mut log_path: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--headless-ep" if i + 1 < args.len() => {
                job_path = Some(args[i + 1].trim().trim_matches('"').to_string());
                i += 2;
            }
            "--headless-upload-season" if i + 1 < args.len() => {
                upload_season_dir = Some(args[i + 1].trim().trim_matches('"').to_string());
                i += 2;
            }
            "--concurrency" if i + 1 < args.len() => {
                concurrency = args[i + 1].trim().parse::<usize>().ok();
                i += 2;
            }
            "--log" if i + 1 < args.len() => {
                log_path = Some(args[i + 1].trim().trim_matches('"').to_string());
                i += 2;
            }
            _ => {
                i += 1;
            }
        }
    }
    if let Some(j) = job_path {
        Some(HeadlessMode::TranscodeEp {
            job_path: j,
            log_path,
        })
    } else {
        upload_season_dir.map(|s| HeadlessMode::UploadSeason {
            season_dir: s,
            concurrency,
            log_path,
        })
    }
}

fn run_headless_upload_season(
    season_dir: &str,
    concurrency_override: Option<usize>,
    log_path: Option<&str>,
) -> i32 {
    let log_file = log_path.map(Path::new);
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            append_log_line(log_file, &format!("ERROR: failed creating runtime: {e}"));
            return 1;
        }
    };

    rt.block_on(async move {
        let settings = load_settings();
        if settings.s3_bucket.trim().is_empty() {
            append_log_line(log_file, "ERROR: s3_bucket is empty in settings.json");
            return 1;
        }
        let entries = match batch_tools::scan_hls_export_folders(season_dir.to_string(), None) {
            Ok(list) => list,
            Err(e) => {
                append_log_line(log_file, &format!("ERROR: scan failed: {e}"));
                return 1;
            }
        };
        let total = entries.len();
        if total == 0 {
            append_log_line(log_file, "ERROR: no transcoded HLS folders found");
            return 1;
        }
        let concurrency = concurrency_override
            .unwrap_or(settings.s3_upload_concurrency)
            .clamp(4, 128);
        append_log_line(
            log_file,
            &format!("SEASON_START: {total} episodes | bucket={} | concurrency={concurrency}", settings.s3_bucket.trim()),
        );

        let cancel = std::sync::atomic::AtomicBool::new(false);
        for (i, ep) in entries.iter().enumerate() {
            let cfg = s3_upload::S3TargetConfig {
                endpoint: settings.s3_endpoint.trim().to_string(),
                region: if settings.s3_region.trim().is_empty() {
                    "us-east-1".to_string()
                } else {
                    settings.s3_region.trim().to_string()
                },
                bucket: settings.s3_bucket.trim().to_string(),
                prefix: ep.stream_prefix.clone(),
                access_key: settings.s3_access_key.trim().to_string(),
                secret_key: settings.s3_secret_key.trim().to_string(),
                path_style: settings.s3_path_style,
                public_base_url: settings.s3_public_base_url.trim().to_string(),
                vault_bucket: Some(settings.s3_vault_bucket.trim().to_string())
                    .filter(|s| !s.is_empty()),
                exclude_secrets_from_public: settings.s3_exclude_secrets_from_public,
                auto_create_bucket: true,
                concurrency,
                skip_existing: true,
                skip_bucket_init: i > 0,
                allowed_origins: Some(settings.allowed_origins.trim().to_string())
                    .filter(|s| !s.is_empty()),
            };
            let log_clone = log_path.map(|s| s.to_string());
            let pfx_clone = ep.stream_prefix.clone();
            let last_pct = std::sync::Arc::new(std::sync::Mutex::new(-10.0f64));
            let res = s3_upload::execute_s3_upload_headless(
                ep.folder_path.clone(),
                cfg,
                &cancel,
                move |evt| {
                    let mut prev = last_pct.lock().unwrap();
                    if evt.percent - *prev >= 10.0 || evt.status == "complete" {
                        *prev = evt.percent;
                        append_log_line(
                            log_clone.as_deref().map(Path::new),
                            &format!(
                                "EP {pfx_clone}: {:.1}% | {}/{} (skip {}) | {:.1} Mbps | {}",
                                evt.percent, evt.uploaded_files, evt.total_files, evt.skipped_files, evt.speed_mbps, evt.stage
                            ),
                        );
                    }
                },
            )
            .await;
            match res {
                Ok(sum) => {
                    append_log_line(
                        log_file,
                        &format!(
                            "EP_DONE {}/{total}: {} | files={} skip={} | {:.1}s | {:.1} Mbps",
                            i + 1,
                            ep.stream_prefix,
                            sum.uploaded_files,
                            sum.skipped_files,
                            sum.elapsed_sec,
                            sum.avg_mbps
                        ),
                    );
                }
                Err(e) => {
                    append_log_line(log_file, &format!("EP_ERROR {}: {e}", ep.stream_prefix));
                    return 1;
                }
            }
        }
        append_log_line(log_file, &format!("SEASON_DONE: {total}/{total}"));
        0
    })
}

fn run_headless_job(job_path: &str, log_path: Option<&str>) -> i32 {
    let log_file = log_path.map(Path::new);
    let raw = match std::fs::read_to_string(job_path) {
        Ok(s) => s,
        Err(e) => {
            append_log_line(log_file, &format!("ERROR: failed reading job file: {e}"));
            return 1;
        }
    };
    let job: HeadlessEpisodeJob = match serde_json::from_str(&raw) {
        Ok(j) => j,
        Err(e) => {
            append_log_line(log_file, &format!("ERROR: invalid job JSON: {e}"));
            return 1;
        }
    };

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            append_log_line(log_file, &format!("ERROR: failed creating runtime: {e}"));
            return 1;
        }
    };

    rt.block_on(async move {
        let settings = load_settings();
        append_log_line(
            log_file,
            &format!("START: {} -> {}", job.input_path, job.output_dir),
        );
        let probe = match probe::run_probe_mkv(&settings, &job.input_path).await {
            Ok(p) => p,
            Err(e) => {
                append_log_line(log_file, &format!("ERROR: probe failed: {e}"));
                return 1;
            }
        };

        let audio_tracks: Vec<transcode::AudioSelection> = probe
            .audio_tracks
            .iter()
            .enumerate()
            .map(|(idx, a)| transcode::AudioSelection {
                enabled: true,
                source_type: "embedded".to_string(),
                stream_index: Some(a.stream_index),
                audio_ordinal: Some(a.audio_ordinal),
                source_path: None,
                name: a.title.clone(),
                language: a.language.clone(),
                is_default: a.is_default || idx == 0,
                target_codec: if job.copy_aac && !a.needs_transcode {
                    "copy".to_string()
                } else {
                    "aac".to_string()
                },
                target_channels: a.recommended_channels,
                bitrate_kbps: a.recommended_bitrate_kbps,
            })
            .collect();

        let subtitle_tracks: Vec<transcode::SubtitleSelection> = probe
            .subtitle_tracks
            .iter()
            .map(|s| transcode::SubtitleSelection {
                enabled: s.kind == "text",
                source_type: "embedded".to_string(),
                stream_index: Some(s.stream_index),
                source_path: None,
                name: s.title.clone(),
                language: s.language.clone(),
                is_default: s.is_default,
                is_forced: s.is_forced,
                is_ass: s.is_ass,
                preserve_ass: job.preserve_ass,
                kind: if s.kind == "image" {
                    "image".to_string()
                } else {
                    "text".to_string()
                },
            })
            .collect();

        let cfg = transcode::TranscodeConfig {
            input_path: job.input_path.clone(),
            output_dir: job.output_dir.clone(),
            resolutions: job.resolutions.clone(),
            video_codec: job.video_codec.clone(),
            use_nvenc: job.use_nvenc,
            nvenc_preset: job.nvenc_preset.clone(),
            segment_duration: job.segment_duration,
            audio_tracks,
            subtitle_tracks,
            metadata_override: transcode::MetadataInput {
                title: job
                    .title
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&probe.title)
                    .to_string(),
                chapters: probe.chapters.clone(),
                skip_intro: probe.skip_intro.clone(),
                skip_outro: probe.skip_outro.clone(),
            },
            clip_start_sec: None,
            clip_duration_sec: None,
            generate_thumbnails: job.generate_thumbnails,
            generate_poster: job.generate_poster,
            extract_fonts: true,
            hdr_to_sdr: false,
            normalize_audio: false,
            loudness_target_lufs: -14.0,
            encrypt_aes128: job.stealth_mode,
            aes128_key_url: String::new(),
            stealth_mode: job.stealth_mode,
            dynamic_stealth_secret: job.stealth_mode && job.dynamic_stealth_v2,
            logo_overlay: None,
            forensic_watermark: String::new(),
        };

        let controller = TranscodeController::default();
        let last_pct = std::sync::Mutex::new(-10.0f64);
        let res = transcode::execute_transcode_pipeline(
            &settings,
            &cfg,
            &controller,
            |evt| {
                let mut prev = last_pct.lock().unwrap();
                if evt.percent - *prev >= 2.0 || evt.percent >= 99.9 {
                    *prev = evt.percent;
                    append_log_line(
                        log_file,
                        &format!(
                            "PROGRESS: {:.1}% | {:.1} fps | {} | ETA {:.0}s | {}",
                            evt.percent, evt.fps, evt.speed, evt.eta_sec, evt.encoder_label
                        ),
                    );
                }
            },
            |line| {
                if line.contains("fallback")
                    || line.contains("Fallback")
                    || line.contains("error")
                    || line.contains("Error")
                {
                    append_log_line(log_file, &format!("LOG: {line}"));
                }
            },
            |reason| {
                append_log_line(log_file, &format!("FALLBACK: {reason}"));
            },
        )
        .await;

        match res {
            Ok(summary) => {
                let json = serde_json::to_string(&summary).unwrap_or_default();
                append_log_line(log_file, &format!("DONE: {json}"));
                0
            }
            Err(e) => {
                append_log_line(log_file, &format!("ERROR: {e}"));
                1
            }
        }
    })
}

#[tauri::command]
fn get_startup_args() -> StartupArgs {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut probe_path = None;
    let mut preview_dir = None;
    let mut upload_season_dir = None;

    if let Some(first) = args.first() {
        if first.trim() == "--preview" {
            let rest = &args[1..];
            if let Some(single) = rest.first().map(|s| s.trim().trim_matches('"')) {
                if Path::new(single).is_dir() {
                    preview_dir = Some(single.to_string());
                }
            }
            if preview_dir.is_none() && !rest.is_empty() {
                let joined = rest.join(" ").trim().trim_matches('"').to_string();
                if Path::new(&joined).is_dir() {
                    preview_dir = Some(joined);
                }
            }
            return StartupArgs {
                probe_path,
                preview_dir,
                upload_season_dir,
            };
        }
        if first.trim() == "--upload-season" {
            let rest = &args[1..];
            if let Some(single) = rest.first().map(|s| s.trim().trim_matches('"')) {
                if Path::new(single).is_dir() {
                    upload_season_dir = Some(single.to_string());
                }
            }
            if upload_season_dir.is_none() && !rest.is_empty() {
                let joined = rest.join(" ").trim().trim_matches('"').to_string();
                if Path::new(&joined).is_dir() {
                    upload_season_dir = Some(joined);
                }
            }
            return StartupArgs {
                probe_path,
                preview_dir,
                upload_season_dir,
            };
        }
    }

    for a in &args {
        let cleaned = a.trim().trim_matches('"');
        if !cleaned.starts_with('-') && Path::new(cleaned).is_file() {
            probe_path = Some(cleaned.to_string());
            break;
        }
    }
    if probe_path.is_none() && !args.is_empty() {
        let positional: Vec<&str> = args
            .iter()
            .map(|s| s.as_str())
            .filter(|s| !s.trim().starts_with('-'))
            .collect();
        if !positional.is_empty() {
            let joined = positional.join(" ").trim().trim_matches('"').to_string();
            if Path::new(&joined).is_file() {
                probe_path = Some(joined);
            }
        }
    }

    StartupArgs {
        probe_path,
        preview_dir,
        upload_season_dir,
    }
}

fn main() {
    if let Some(mode) = parse_headless_args() {
        let code = match mode {
            HeadlessMode::TranscodeEp { job_path, log_path } => {
                run_headless_job(&job_path, log_path.as_deref())
            }
            HeadlessMode::UploadSeason {
                season_dir,
                concurrency,
                log_path,
            } => run_headless_upload_season(&season_dir, concurrency, log_path.as_deref()),
        };
        std::process::exit(code);
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let app_settings = Arc::new(RwLock::new(load_settings()));
    let preview_state = PreviewServerState::default();
    let transcode_ctrl = TranscodeController::default();
    let s3_ctrl = s3_upload::S3UploadController::default();
    let update_cache = updater::UpdateCacheState::default();

    let startup_settings = app_settings.clone();
    let startup_cache = update_cache.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(app_settings)
        .manage(preview_state)
        .manage(transcode_ctrl)
        .manage(s3_ctrl)
        .manage(update_cache)
        .setup(move |app| {
            updater::spawn_startup_update_check(
                app.handle().clone(),
                startup_settings.clone(),
                startup_cache.clone(),
            );
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_startup_args,
            probe::probe_mkv,
            probe::probe_external_audio,
            transcode::start_transcode,
            transcode::pause_transcode,
            transcode::resume_transcode,
            transcode::cancel_transcode,
            transcode::save_metadata_json,
            transcode::inspect_hls_output,
            transcode::cleanup_batch_output_dir,
            gpu::get_gpu_stats,
            preview_server::start_preview_server,
            preview_server::prepare_audio_for_player,
            subtitles::load_external_subtitle,
            explorer::open_folder,
            explorer::open_url,
            s3_upload::test_s3_connection,
            s3_upload::start_s3_upload,
            s3_upload::pause_s3_upload,
            s3_upload::resume_s3_upload,
            s3_upload::cancel_s3_upload,
            gateway_export::generate_key_gateway_bundle,
            gateway_export::export_key_gateway_files,
            batch_tools::scan_video_folder,
            batch_tools::check_completed_batch_outputs,
            batch_tools::scan_hls_export_folders,
            batch_tools::save_text_file,
            settings::get_settings,
            settings::update_settings,
            settings::check_toolchains,
            updater::get_app_about_info,
            updater::get_update_status,
            updater::check_for_updates,
            updater::set_update_preferences,
            updater::install_update,
        ])
        .run(tauri::generate_context!())
        .expect("Failed to run BunkaiHLS application");
}
