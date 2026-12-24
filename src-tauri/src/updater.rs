use crate::settings::{save_settings, AppSettings};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, State};
use tokio::sync::RwLock;

pub const REPOSITORY_URL: &str = "https://github.com/yutthaphon/BunkaiHLS";
pub const WEBSITE_URL: &str = "https://yutthaphon.github.io/BunkaiHLS/";
pub const RELEASES_URL: &str = "https://github.com/yutthaphon/BunkaiHLS/releases";
pub const AUTHOR_URL: &str = "https://github.com/yutthaphon";
pub const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/yutthaphon/BunkaiHLS/releases/latest";
pub const UPDATE_STATUS_EVENT: &str = "bunkai://update-status";
pub const UPDATE_INSTALL_EVENT: &str = "bunkai://update-install-progress";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInstallProgress {
    pub stage: String,
    pub percent: f64,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub sha256_verified: bool,
    pub message: String,
}

#[derive(Default, Clone)]
pub struct UpdateCacheState(pub Arc<RwLock<Option<UpdateCheckResult>>>);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppAboutInfo {
    pub product_name: String,
    pub version: String,
    pub author: String,
    pub copyright: String,
    pub license: String,
    pub license_text: String,
    pub repository_url: String,
    pub website_url: String,
    pub releases_url: String,
    pub author_url: String,
    pub rust_edition: String,
    pub tauri_version: String,
    pub arch: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: Option<String>,
    pub update_available: bool,
    pub release_name: Option<String>,
    pub release_notes: Option<String>,
    pub release_url: String,
    pub download_url: Option<String>,
    #[serde(default)]
    pub sha256_url: Option<String>,
    pub asset_name: Option<String>,
    pub asset_size_bytes: Option<u64>,
    pub published_at: Option<String>,
    pub checked_at_unix: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
    size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    html_url: Option<String>,
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn normalize_version(raw: &str) -> String {
    let trimmed = raw.trim();
    trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed)
        .trim()
        .to_string()
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = normalize_version(raw);
    let core = clean
        .split(['-', '+'])
        .next()
        .unwrap_or("")
        .trim();
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

fn select_installer_asset(assets: &[GitHubAsset]) -> Option<&GitHubAsset> {
    let lower = |a: &GitHubAsset| a.name.to_ascii_lowercase();
    assets
        .iter()
        .find(|a| lower(a).ends_with("x64-setup.exe"))
        .or_else(|| assets.iter().find(|a| lower(a).ends_with("setup.exe")))
        .or_else(|| assets.iter().find(|a| lower(a).ends_with(".exe")))
        .or_else(|| assets.iter().find(|a| lower(a).ends_with(".msi")))
}

fn select_sha256_asset<'a>(
    assets: &'a [GitHubAsset],
    installer_name: Option<&str>,
) -> Option<&'a GitHubAsset> {
    if let Some(name) = installer_name {
        let exact = format!("{}.sha256", name.to_ascii_lowercase());
        if let Some(found) = assets.iter().find(|a| a.name.to_ascii_lowercase() == exact) {
            return Some(found);
        }
    }
    assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(".sha256"))
}

pub fn is_allowed_release_download_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.starts_with("https://github.com/yutthaphon/BunkaiHLS/releases/download/")
        || trimmed.starts_with("https://objects.githubusercontent.com/")
}

pub fn parse_sha256_text(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_start_matches('\u{feff}');
    let token = trimmed.split_whitespace().next()?;
    if token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(token.to_ascii_lowercase())
    } else {
        None
    }
}

pub fn parse_release_payload(
    current_version: &str,
    payload: &serde_json::Value,
    checked_at_unix: u64,
) -> UpdateCheckResult {
    let current = normalize_version(current_version);
    match serde_json::from_value::<GitHubRelease>(payload.clone()) {
        Ok(rel) => {
            let latest = normalize_version(&rel.tag_name);
            let update_available = is_newer_version(&current, &latest);
            let asset = select_installer_asset(&rel.assets);
            let sha_asset = select_sha256_asset(&rel.assets, asset.map(|a| a.name.as_str()));
            let release_url = rel
                .html_url
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| RELEASES_URL.to_string());
            UpdateCheckResult {
                current_version: current,
                latest_version: if latest.is_empty() {
                    None
                } else {
                    Some(latest)
                },
                update_available,
                release_name: rel.name.filter(|s| !s.trim().is_empty()),
                release_notes: rel.body.filter(|s| !s.trim().is_empty()),
                release_url,
                download_url: asset.map(|a| a.browser_download_url.clone()),
                sha256_url: sha_asset.map(|a| a.browser_download_url.clone()),
                asset_name: asset.map(|a| a.name.clone()),
                asset_size_bytes: asset.and_then(|a| a.size),
                published_at: rel.published_at.filter(|s| !s.trim().is_empty()),
                checked_at_unix,
                error: None,
            }
        }
        Err(err) => UpdateCheckResult {
            current_version: current,
            latest_version: None,
            update_available: false,
            release_name: None,
            release_notes: None,
            release_url: RELEASES_URL.to_string(),
            download_url: None,
            sha256_url: None,
            asset_name: None,
            asset_size_bytes: None,
            published_at: None,
            checked_at_unix,
            error: Some(format!("Invalid GitHub release payload: {err}")),
        },
    }
}

pub fn build_app_about_info() -> AppAboutInfo {
    AppAboutInfo {
        product_name: "BunkaiHLS Studio".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        author: "Yutthaphon Inchaiya".to_string(),
        copyright: "Copyright (c) 2026 Yutthaphon Inchaiya".to_string(),
        license: "MIT License".to_string(),
        license_text: include_str!("../../LICENSE").to_string(),
        repository_url: REPOSITORY_URL.to_string(),
        website_url: WEBSITE_URL.to_string(),
        releases_url: RELEASES_URL.to_string(),
        author_url: AUTHOR_URL.to_string(),
        rust_edition: "Rust 2024".to_string(),
        tauri_version: tauri::VERSION.to_string(),
        arch: std::env::consts::ARCH.to_string(),
    }
}

pub async fn fetch_latest_github_release() -> UpdateCheckResult {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let checked_at_unix = unix_now_secs();
    let error_result = |msg: String| UpdateCheckResult {
        current_version: current.clone(),
        latest_version: None,
        update_available: false,
        release_name: None,
        release_notes: None,
        release_url: RELEASES_URL.to_string(),
        download_url: None,
        sha256_url: None,
        asset_name: None,
        asset_size_bytes: None,
        published_at: None,
        checked_at_unix,
        error: Some(msg),
    };

    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .user_agent(format!("BunkaiHLS/{current} (+{REPOSITORY_URL})"))
        .build()
    {
        Ok(c) => c,
        Err(e) => return error_result(format!("HTTP client initialization failed: {e}")),
    };

    let resp = match client
        .get(LATEST_RELEASE_API_URL)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            if e.is_timeout() {
                return error_result("Update check timed out (8s)".to_string());
            }
            return error_result(format!("Could not reach GitHub Releases: {e}"));
        }
    };

    let status = resp.status().as_u16();
    match status {
        200 => match resp.json::<serde_json::Value>().await {
            Ok(json) => parse_release_payload(&current, &json, checked_at_unix),
            Err(e) => error_result(format!("Failed parsing GitHub release JSON: {e}")),
        },
        // Repository does not yet have a published release — treat gracefully as up to date.
        404 => UpdateCheckResult {
            current_version: current.clone(),
            latest_version: Some(current),
            update_available: false,
            release_name: None,
            release_notes: None,
            release_url: RELEASES_URL.to_string(),
            download_url: None,
            sha256_url: None,
            asset_name: None,
            asset_size_bytes: None,
            published_at: None,
            checked_at_unix,
            error: None,
        },
        403 | 429 => {
            error_result("GitHub API rate limit reached — please try again later".to_string())
        }
        code => error_result(format!("GitHub API returned HTTP {code}")),
    }
}

pub fn spawn_startup_update_check(
    app: AppHandle,
    settings: Arc<RwLock<AppSettings>>,
    cache: UpdateCacheState,
) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(3)).await;
        if !settings.read().await.auto_check_updates {
            return;
        }
        let result = fetch_latest_github_release().await;
        *cache.0.write().await = Some(result.clone());
        let _ = app.emit(UPDATE_STATUS_EVENT, result);
    });
}

#[tauri::command]
pub fn get_app_about_info() -> AppAboutInfo {
    build_app_about_info()
}

#[tauri::command]
pub async fn get_update_status(
    cache: State<'_, UpdateCacheState>,
) -> Result<Option<UpdateCheckResult>, String> {
    Ok(cache.0.read().await.clone())
}

#[tauri::command]
pub async fn check_for_updates(
    app: AppHandle,
    cache: State<'_, UpdateCacheState>,
) -> Result<UpdateCheckResult, String> {
    let result = fetch_latest_github_release().await;
    *cache.0.write().await = Some(result.clone());
    let _ = app.emit(UPDATE_STATUS_EVENT, result.clone());
    Ok(result)
}

#[tauri::command]
pub async fn set_update_preferences(
    auto_check: Option<bool>,
    skipped_version: Option<String>,
    state: State<'_, Arc<RwLock<AppSettings>>>,
) -> Result<AppSettings, String> {
    let mut updated = state.read().await.clone();
    if let Some(enabled) = auto_check {
        updated.auto_check_updates = enabled;
    }
    if let Some(ver) = skipped_version {
        let trimmed = ver.trim();
        updated.skipped_update_version = if trimmed.is_empty() {
            None
        } else {
            Some(normalize_version(trimmed))
        };
    }
    save_settings(&updated).map_err(|e| e.to_string())?;
    *state.write().await = updated.clone();
    Ok(updated)
}

#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    download_url: String,
    sha256_url: Option<String>,
    asset_name: Option<String>,
    transcode_ctrl: State<'_, crate::transcode::TranscodeController>,
    s3_ctrl: State<'_, crate::s3_upload::S3UploadController>,
) -> Result<(), String> {
    if transcode_ctrl.running.load(Ordering::SeqCst) {
        return Err("Cannot install update while a transcode job is running. Wait or stop it first.".to_string());
    }
    if s3_ctrl.running.load(Ordering::SeqCst) {
        return Err("Cannot install update while an S3/R2 upload is running. Wait or pause/cancel it first.".to_string());
    }

    let dl_url = download_url.trim().to_string();
    if !is_allowed_release_download_url(&dl_url) {
        return Err("Blocked disallowed update download URL (HTTPS GitHub Releases only).".to_string());
    }

    let sha_url_clean = sha256_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(ref su) = sha_url_clean {
        if !is_allowed_release_download_url(su) {
            return Err("Blocked disallowed SHA-256 sidecar URL (HTTPS GitHub Releases only).".to_string());
        }
    }

    let current = env!("CARGO_PKG_VERSION");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent(format!("BunkaiHLS/{current} (+{REPOSITORY_URL})"))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let emit_prog = |stage: &str, percent: f64, dl: u64, total: u64, verified: bool, msg: &str| {
        let _ = app.emit(
            UPDATE_INSTALL_EVENT,
            UpdateInstallProgress {
                stage: stage.to_string(),
                percent,
                downloaded_bytes: dl,
                total_bytes: total,
                sha256_verified: verified,
                message: msg.to_string(),
            },
        );
    };

    let mut expected_sha: Option<String> = None;
    if let Some(ref su) = sha_url_clean {
        emit_prog("checking", 2.0, 0, 0, false, "Fetching SHA-256 checksum…");
        let resp = client
            .get(su)
            .send()
            .await
            .map_err(|e| format!("Failed downloading SHA-256 checksum: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("SHA-256 sidecar returned HTTP {}", resp.status().as_u16()));
        }
        let raw_bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("Failed reading SHA-256 sidecar: {e}"))?;
        if raw_bytes.len() > 8192 {
            return Err("SHA-256 sidecar file is unexpectedly large.".to_string());
        }
        let text = String::from_utf8_lossy(&raw_bytes);
        expected_sha = Some(
            parse_sha256_text(&text)
                .ok_or_else(|| "Invalid SHA-256 checksum format in release sidecar.".to_string())?,
        );
    }

    let raw_name = asset_name
        .as_deref()
        .and_then(|n| std::path::Path::new(n).file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("BunkaiHLS_setup.exe");
    let safe_name: String = raw_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe_file_name = if safe_name.to_ascii_lowercase().ends_with(".exe") {
        safe_name
    } else {
        "BunkaiHLS_setup.exe".to_string()
    };

    let tmp_dir = std::env::temp_dir().join("bunkaihls-update");
    std::fs::create_dir_all(&tmp_dir)
        .map_err(|e| format!("Failed creating temp update directory: {e}"))?;
    let installer_path = tmp_dir.join(&safe_file_name);

    emit_prog("downloading", 5.0, 0, 0, false, "Downloading Setup installer…");
    let resp = client
        .get(&dl_url)
        .send()
        .await
        .map_err(|e| format!("Installer download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Installer download returned HTTP {}", resp.status().as_u16()));
    }
    let total_bytes = resp.content_length().unwrap_or(0);
    let mut file = std::fs::File::create(&installer_path)
        .map_err(|e| format!("Failed creating installer file: {e}"))?;
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut first_two = [0u8; 2];
    let mut first_len = 0usize;
    let mut last_emit = std::time::Instant::now();
    let mut stream = resp.bytes_stream();

    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| {
            let _ = std::fs::remove_file(&installer_path);
            format!("Stream error during installer download: {e}")
        })?;
        if first_len < 2 {
            let take = (2 - first_len).min(chunk.len());
            first_two[first_len..first_len + take].copy_from_slice(&chunk[..take]);
            first_len += take;
        }
        hasher.update(&chunk);
        file.write_all(&chunk).map_err(|e| {
            let _ = std::fs::remove_file(&installer_path);
            format!("Disk write error during installer download: {e}")
        })?;
        downloaded += chunk.len() as u64;
        if last_emit.elapsed() >= Duration::from_millis(120) || (total_bytes > 0 && downloaded >= total_bytes) {
            last_emit = std::time::Instant::now();
            let pct = if total_bytes > 0 {
                5.0 + (downloaded as f64 / total_bytes as f64) * 85.0
            } else {
                50.0
            };
            emit_prog("downloading", pct.min(90.0), downloaded, total_bytes, false, "Downloading Setup installer…");
        }
    }
    file.flush().map_err(|e| format!("Flush failed: {e}"))?;
    drop(file);

    emit_prog("verifying", 93.0, downloaded, total_bytes.max(downloaded), false, "Verifying PE signature & SHA-256…");
    if downloaded < 512 * 1024 || first_two != [b'M', b'Z'] {
        let _ = std::fs::remove_file(&installer_path);
        return Err("Downloaded file is not a valid Windows installer executable.".to_string());
    }

    let actual_sha = hex::encode(hasher.finalize());
    let mut sha_verified = false;
    if let Some(exp) = expected_sha {
        if actual_sha != exp {
            let _ = std::fs::remove_file(&installer_path);
            return Err(format!(
                "SHA-256 checksum mismatch (expected {exp}, got {actual_sha})."
            ));
        }
        sha_verified = true;
    }

    let current_exe = std::env::current_exe()
        .map_err(|e| format!("Failed locating current executable: {e}"))?;
    let pid = std::process::id();
    let esc_ps = |p: &std::path::Path| p.to_string_lossy().replace('\'', "''");
    let script_path = tmp_dir.join("apply_update.ps1");
    let script_body = format!(
        "$ErrorActionPreference = 'SilentlyContinue'\n\
         Wait-Process -Id {pid} -Timeout 15 -ErrorAction SilentlyContinue\n\
         Start-Sleep -Milliseconds 350\n\
         $p = Start-Process -FilePath '{inst}' -ArgumentList '/S' -Wait -PassThru\n\
         Remove-Item -LiteralPath '{inst}' -Force -ErrorAction SilentlyContinue\n\
         if ($p -and $p.ExitCode -eq 0 -and (Test-Path -LiteralPath '{exe}')) {{\n\
           Start-Process -FilePath '{exe}'\n\
         }}\n\
         Remove-Item -LiteralPath '{self_ps}' -Force -ErrorAction SilentlyContinue\n",
        pid = pid,
        inst = esc_ps(&installer_path),
        exe = esc_ps(&current_exe),
        self_ps = esc_ps(&script_path),
    );
    std::fs::write(&script_path, script_body.as_bytes())
        .map_err(|e| format!("Failed writing update helper script: {e}"))?;

    emit_prog(
        "installing",
        100.0,
        downloaded,
        total_bytes.max(downloaded),
        sha_verified,
        if sha_verified {
            "SHA-256 verified! Closing app to install silently…"
        } else {
            "Verified! Closing app to install silently…"
        },
    );

    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        &script_path.to_string_lossy(),
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.spawn()
        .map_err(|e| format!("Failed launching silent updater helper: {e}"))?;

    let app_exit = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(350)).await;
        app_exit.exit(0);
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_semver_variants() {
        assert_eq!(parse_semver("1.1.0"), Some((1, 1, 0)));
        assert_eq!(parse_semver("v2.3.4"), Some((2, 3, 4)));
        assert_eq!(parse_semver("V1.2"), Some((1, 2, 0)));
        assert_eq!(parse_semver("v1.4.2-beta.1+build.9"), Some((1, 4, 2)));
        assert_eq!(parse_semver("invalid"), None);
    }

    #[test]
    fn compares_versions_accurately() {
        assert!(is_newer_version("1.1.0", "v1.1.1"));
        assert!(is_newer_version("1.1.0", "v1.2.0"));
        assert!(is_newer_version("1.9.9", "2.0.0"));
        assert!(!is_newer_version("1.1.0", "v1.1.0"));
        assert!(!is_newer_version("1.2.0", "v1.1.9"));
        assert!(!is_newer_version("1.1.0", "not-a-ver"));
    }

    #[test]
    fn picks_x64_setup_installer_over_other_assets() {
        let payload = json!({
            "tag_name": "v1.2.0",
            "name": "BunkaiHLS v1.2.0",
            "body": "Release notes here",
            "html_url": "https://github.com/yutthaphon/BunkaiHLS/releases/tag/v1.2.0",
            "published_at": "2026-12-25T10:00:00Z",
            "assets": [
                {
                    "name": "BunkaiHLS.exe",
                    "browser_download_url": "https://example.com/BunkaiHLS.exe",
                    "size": 1000
                },
                {
                    "name": "BunkaiHLS_1.2.0_x64-setup.exe.sha256",
                    "browser_download_url": "https://example.com/checksum",
                    "size": 90
                },
                {
                    "name": "BunkaiHLS_1.2.0_x64-setup.exe",
                    "browser_download_url": "https://example.com/BunkaiHLS_1.2.0_x64-setup.exe",
                    "size": 3500000
                }
            ]
        });

        let result = parse_release_payload("1.1.0", &payload, 1700000000);
        assert!(result.update_available);
        assert_eq!(result.latest_version.as_deref(), Some("1.2.0"));
        assert_eq!(result.asset_name.as_deref(), Some("BunkaiHLS_1.2.0_x64-setup.exe"));
        assert_eq!(result.sha256_url.as_deref(), Some("https://example.com/checksum"));
        assert_eq!(result.asset_size_bytes, Some(3500000));
        assert!(result.error.is_none());
    }

    #[test]
    fn parses_sha256_sidecar_formats() {
        let digest = "c3644cc2fec3ca8122b3649ec568d4caf25dab795034ebc7ff30373eac00ca6c";
        assert_eq!(
            parse_sha256_text(&format!("{digest}  BunkaiHLS_1.2.0_x64-setup.exe\n")),
            Some(digest.to_string())
        );
        assert_eq!(
            parse_sha256_text(&format!("\u{feff}{}", digest.to_ascii_uppercase())),
            Some(digest.to_string())
        );
        assert_eq!(parse_sha256_text("not-a-hash"), None);
    }

    #[test]
    fn enforces_github_https_download_allowlist() {
        assert!(is_allowed_release_download_url(
            "https://github.com/yutthaphon/BunkaiHLS/releases/download/v1.3.0/BunkaiHLS_1.3.0_x64-setup.exe"
        ));
        assert!(is_allowed_release_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset/12345"
        ));
        assert!(!is_allowed_release_download_url(
            "http://github.com/yutthaphon/BunkaiHLS/releases/download/v1.3.0/setup.exe"
        ));
        assert!(!is_allowed_release_download_url("https://evil.example.com/setup.exe"));
    }

    #[test]
    fn marks_same_version_as_not_available() {
        let payload = json!({
            "tag_name": "v1.1.0",
            "assets": []
        });
        let result = parse_release_payload("1.1.0", &payload, 1700000000);
        assert!(!result.update_available);
        assert_eq!(result.latest_version.as_deref(), Some("1.1.0"));
        assert!(result.download_url.is_none());
        assert!(result.error.is_none());
    }
}
