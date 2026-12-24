use crate::probe::is_browser_native_audio;
use crate::settings::{no_window_tokio, preview_cache_dir, resolve_ffmpeg, resolve_ffprobe, AppSettings};
use axum::{
    body::{Body, Bytes},
    extract::{Path as AxumPath, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use futures_util::stream;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::SeekFrom;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::net::TcpListener;
use tokio::sync::RwLock;
use tower_http::cors::CorsLayer;

#[derive(Clone, Default)]
pub struct PreviewServerState {
    pub port: Arc<RwLock<Option<u16>>>,
    pub output_dir: Arc<RwLock<Option<PathBuf>>>,
    pub ext_audio_map: Arc<RwLock<HashMap<String, PathBuf>>>,
    pub gateway_secret: Arc<RwLock<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewServerInfo {
    pub port: u16,
    pub base_url: String,
    pub master_url: String,
    pub metadata_url: String,
    pub has_master: bool,
    pub has_metadata: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerAudioBridgeResult {
    pub id: String,
    pub url: String,
    pub source_codec: String,
    pub transcoded: bool,
    pub file_name: String,
}

pub fn s3_mime_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("m3u8") => "application/vnd.apple.mpegurl",
        Some("m4s") => "video/iso.segment",
        Some("mp4") => "video/mp4",
        Some("m4a") => "audio/mp4",
        Some("aac") => "audio/aac",
        Some("mp3") => "audio/mpeg",
        Some("flac") => "audio/flac",
        Some("opus") | Some("ogg") | Some("oga") => "audio/ogg",
        Some("wav") => "audio/wav",
        Some("weba") => "audio/webm",
        Some("vtt") => "text/vtt; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("ass") | Some("ssa") | Some("srt") | Some("txt") => "text/plain; charset=utf-8",
        Some("ttml") | Some("dfxp") | Some("xml") => "application/ttml+xml; charset=utf-8",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("ttc") => "font/collection",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("key") | Some("bin") | Some("dat") => "application/octet-stream",
        _ => "application/octet-stream",
    }
}

fn is_safe_relative(rel: &str) -> bool {
    let p = Path::new(rel);
    !p.is_absolute()
        && p.components()
            .all(|c| !matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
}

async fn ensure_server_running(state: &PreviewServerState) -> Result<u16, String> {
    if let Some(p) = *state.port.read().await {
        return Ok(p);
    }

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Failed binding preview HTTP server: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Failed reading local preview port: {e}"))?
        .port();

    let app_state = state.clone();
    let app = Router::new()
        .route("/hls/{*rel}", get(serve_hls_file))
        .route("/ext-audio/{id}", get(serve_ext_audio))
        .route("/__bunkai_session", get(serve_local_session))
        .layer(CorsLayer::permissive())
        .with_state(app_state);

    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    *state.port.write().await = Some(port);

    // Quick readiness check
    let _ = tokio::net::TcpStream::connect(("127.0.0.1", port)).await;
    Ok(port)
}

async fn serve_hls_file(
    State(state): State<PreviewServerState>,
    AxumPath(rel): AxumPath<String>,
    headers: HeaderMap,
) -> Response {
    let decoded = percent_encoding::percent_decode_str(&rel)
        .decode_utf8_lossy()
        .replace('\\', "/");
    let cleaned = decoded.trim_start_matches('/');
    if cleaned.is_empty() || !is_safe_relative(cleaned) {
        return (StatusCode::BAD_REQUEST, "Invalid HLS path").into_response();
    }

    let root_opt = state.output_dir.read().await.clone();
    let Some(root) = root_opt else {
        return (StatusCode::NOT_FOUND, "No HLS output directory selected").into_response();
    };

    let full_path = root.join(cleaned);
    serve_file_with_range(&full_path, &headers).await
}

async fn serve_ext_audio(
    State(state): State<PreviewServerState>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
) -> Response {
    let path_opt = state.ext_audio_map.read().await.get(&id).cloned();
    let Some(full_path) = path_opt else {
        return (StatusCode::NOT_FOUND, "External audio track not registered").into_response();
    };
    serve_file_with_range(&full_path, &headers).await
}

async fn serve_local_session(State(state): State<PreviewServerState>) -> Response {
    let root_opt = state.output_dir.read().await.clone();
    let gw_secret = state.gateway_secret.read().await.clone();
    let mut body = serde_json::json!({ "token": "local" });
    if let Some(root) = root_opt {
        let vault_path = root.join("vault.bin");
        if vault_path.exists() {
            if let Ok(bytes) = tokio::fs::read(&vault_path).await {
                if let Ok(ep_secret) = crate::stealth::unseal_episode_vault(&bytes, &gw_secret) {
                    body["ep_key"] = serde_json::json!(hex::encode(ep_secret));
                }
            }
        }
    }
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(Body::from(body.to_string()))
        .unwrap_or_else(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Session error").into_response())
}

fn parse_range_header(range_val: &str, total_len: u64) -> Option<(u64, u64)> {
    let s = range_val.trim().strip_prefix("bytes=")?;
    let (start_s, end_s) = s.split_once('-')?;
    if total_len == 0 {
        return None;
    }
    if start_s.is_empty() {
        let suffix = end_s.parse::<u64>().ok()?;
        let take = suffix.min(total_len);
        return Some((total_len - take, total_len - 1));
    }
    let start = start_s.parse::<u64>().ok()?;
    if start >= total_len {
        return None;
    }
    let end = if end_s.is_empty() {
        total_len - 1
    } else {
        end_s.parse::<u64>().ok()?.min(total_len - 1)
    };
    if end < start {
        return None;
    }
    Some((start, end))
}

async fn serve_file_with_range(path: &Path, headers: &HeaderMap) -> Response {
    let Ok(mut file) = tokio::fs::File::open(path).await else {
        return (StatusCode::NOT_FOUND, "File not found").into_response();
    };
    let Ok(meta) = file.metadata().await else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Failed stat").into_response();
    };
    if !meta.is_file() {
        return (StatusCode::NOT_FOUND, "Not a file").into_response();
    }
    let total_len = meta.len();
    let mime = s3_mime_type(path);

    let (status, start, end) = if let Some(range_hdr) = headers.get(header::RANGE) {
        if let Ok(range_str) = range_hdr.to_str() {
            if let Some((s, e)) = parse_range_header(range_str, total_len) {
                (StatusCode::PARTIAL_CONTENT, s, e)
            } else {
                let mut res = (StatusCode::RANGE_NOT_SATISFIABLE, "").into_response();
                let cr = format!("bytes */{total_len}");
                if let Ok(hv) = HeaderValue::from_str(&cr) {
                    res.headers_mut().insert(header::CONTENT_RANGE, hv);
                }
                return res;
            }
        } else {
            (StatusCode::OK, 0, total_len.saturating_sub(1))
        }
    } else {
        (StatusCode::OK, 0, total_len.saturating_sub(1))
    };

    let length = if total_len == 0 {
        0
    } else {
        end - start + 1
    };

    if length > 0 && file.seek(SeekFrom::Start(start)).await.is_err() {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Seek failed").into_response();
    }

    let body = if length == 0 {
        Body::empty()
    } else {
        let limited = file.take(length);
        let chunk_stream = stream::unfold(limited, |mut reader| async move {
            let mut chunk = vec![0u8; 64 * 1024];
            match reader.read(&mut chunk).await {
                Ok(0) => None,
                Ok(n) => {
                    chunk.truncate(n);
                    Some((Ok::<Bytes, std::io::Error>(Bytes::from(chunk)), reader))
                }
                Err(e) => Some((Err(e), reader)),
            }
        });
        Body::from_stream(chunk_stream)
    };

    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, length.to_string())
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            "Content-Length, Content-Range, Accept-Ranges",
        );

    if status == StatusCode::PARTIAL_CONTENT {
        builder = builder.header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{end}/{total_len}"),
        );
    }

    builder
        .body(body)
        .unwrap_or_else(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Response error").into_response())
}

pub async fn start_or_switch_preview_server(
    state: &PreviewServerState,
    output_dir: &str,
) -> Result<PreviewServerInfo, String> {
    let dir = PathBuf::from(output_dir.trim());
    if !dir.exists() || !dir.is_dir() {
        return Err(format!("HLS output folder does not exist: {}", dir.display()));
    }
    *state.output_dir.write().await = Some(dir.clone());
    let port = ensure_server_running(state).await?;
    let base_url = format!("http://127.0.0.1:{port}");
    let has_stealth = dir.join("manifest.bin").exists();
    let master_file = if has_stealth { "manifest.bin" } else { "master.m3u8" };
    Ok(PreviewServerInfo {
        port,
        master_url: format!("{base_url}/hls/{master_file}"),
        metadata_url: format!("{base_url}/hls/metadata.json"),
        base_url,
        has_master: has_stealth || dir.join("master.m3u8").exists(),
        has_metadata: dir.join("metadata.json").exists(),
    })
}

pub async fn bridge_audio_for_player(
    preview_state: &PreviewServerState,
    settings: &AppSettings,
    source_path: &str,
) -> Result<PlayerAudioBridgeResult, String> {
    let port = ensure_server_running(preview_state).await?;
    let is_http = source_path.starts_with("http://") || source_path.starts_with("https://");
    let path_obj = Path::new(source_path);
    if !is_http && !path_obj.exists() {
        return Err(format!("Audio source does not exist: {source_path}"));
    }

    let file_name = if is_http {
        source_path
            .rsplit('/')
            .next()
            .unwrap_or("stream_audio")
            .to_string()
    } else {
        path_obj
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "audio".to_string())
    };
    let ext = path_obj
        .extension()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();

    // Probe codec
    let ffprobe = resolve_ffprobe(settings);
    let mut source_codec = "unknown".to_string();
    if let Ok(out) = no_window_tokio(
        tokio::process::Command::new(&ffprobe)
            .args([
                "-v",
                "quiet",
                "-select_streams",
                "a:0",
                "-show_entries",
                "stream=codec_name",
                "-of",
                "default=noprint_wrappers=1:nokey=1",
                source_path,
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null()),
    )
    .output()
    .await
    {
        let c = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !c.is_empty() {
            source_codec = c;
        }
    }

    // Build deterministic cache key
    let mut hasher = Sha256::new();
    hasher.update(source_path.as_bytes());
    if let Ok(meta) = std::fs::metadata(path_obj) {
        hasher.update(meta.len().to_le_bytes());
        if let Ok(mod_t) = meta.modified() {
            if let Ok(dur) = mod_t.duration_since(std::time::UNIX_EPOCH) {
                hasher.update(dur.as_secs().to_le_bytes());
            }
        }
    }
    let id = hex::encode(&hasher.finalize()[..8]);

    let serve_direct = !is_http && is_browser_native_audio(&source_codec, &ext);
    let (served_path, transcoded) = if serve_direct {
        (path_obj.to_path_buf(), false)
    } else {
        let cache_dir = preview_cache_dir();
        std::fs::create_dir_all(&cache_dir)
            .map_err(|e| format!("Failed creating preview cache dir: {e}"))?;
        let cached = cache_dir.join(format!("{id}.m4a"));
        if !cached.exists() {
            let ffmpeg = resolve_ffmpeg(settings);
            let status = no_window_tokio(
                tokio::process::Command::new(&ffmpeg)
                    .args([
                        "-y",
                        "-v",
                        "error",
                        "-i",
                        source_path,
                        "-vn",
                        "-c:a",
                        "aac",
                        "-b:a",
                        "256k",
                        "-ac",
                        "2",
                        "-ar",
                        "48000",
                        "-movflags",
                        "+faststart",
                        &cached.to_string_lossy(),
                    ])
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped()),
            )
            .output()
            .await
            .map_err(|e| format!("Failed launching ffmpeg audio bridge: {e}"))?;
            if !status.status.success() {
                let err = String::from_utf8_lossy(&status.stderr);
                return Err(format!("Audio bridge transcode failed: {err}"));
            }
        }
        (cached, true)
    };

    preview_state
        .ext_audio_map
        .write()
        .await
        .insert(id.clone(), served_path);

    Ok(PlayerAudioBridgeResult {
        id: id.clone(),
        url: format!("http://127.0.0.1:{port}/ext-audio/{id}"),
        source_codec,
        transcoded,
        file_name,
    })
}

#[tauri::command]
pub async fn start_preview_server(
    output_dir: String,
    state: tauri::State<'_, PreviewServerState>,
    settings_state: tauri::State<'_, Arc<RwLock<AppSettings>>>,
) -> Result<PreviewServerInfo, String> {
    let gw = settings_state.read().await.gateway_master_secret.clone();
    *state.gateway_secret.write().await = gw;
    start_or_switch_preview_server(&state, &output_dir).await
}

#[tauri::command]
pub async fn prepare_audio_for_player(
    path: String,
    preview_state: tauri::State<'_, PreviewServerState>,
    settings_state: tauri::State<'_, Arc<RwLock<AppSettings>>>,
) -> Result<PlayerAudioBridgeResult, String> {
    let settings = settings_state.read().await.clone();
    bridge_audio_for_player(&preview_state, &settings, &path).await
}
