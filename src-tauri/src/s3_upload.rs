use crate::settings::app_data_dir;
use chrono::Utc;
use futures_util::stream::{self, StreamExt};
use reqwest::{Client, Method, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::Mutex;
use url::Url;

const CLIENT_POOL_SHARDS: usize = 8;
const DEFAULT_UPLOAD_CONCURRENCY: usize = 64;
const MAX_RETRIES: usize = 8;
const SPEED_WINDOW_SECS: f64 = 4.0;

#[derive(Clone, Default)]
pub struct S3UploadController {
    pub running: Arc<AtomicBool>,
    pub cancel_requested: Arc<AtomicBool>,
    pub paused: Arc<AtomicBool>,
    pub pause_notify: Arc<tokio::sync::Notify>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct S3TargetConfig {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub prefix: String,
    pub access_key: String,
    pub secret_key: String,
    pub path_style: bool,
    pub public_base_url: String,
    #[serde(default)]
    pub vault_bucket: Option<String>,
    #[serde(default)]
    pub exclude_secrets_from_public: bool,
    #[serde(default = "default_true")]
    pub auto_create_bucket: bool,
    #[serde(default = "default_upload_concurrency")]
    pub concurrency: usize,
    #[serde(default = "default_true")]
    pub skip_existing: bool,
    #[serde(default)]
    pub skip_bucket_init: bool,
    #[serde(default)]
    pub allowed_origins: Option<String>,
}

fn default_true() -> bool {
    true
}

fn default_upload_concurrency() -> usize {
    DEFAULT_UPLOAD_CONCURRENCY
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct S3ConnectionTestResult {
    pub ok: bool,
    pub status_code: u16,
    pub bucket_exists: bool,
    pub bucket_created: bool,
    pub cors_applied: bool,
    pub latency_ms: u64,
    pub bucket_url: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct S3UploadProgressEvent {
    pub stage: String,
    pub status: String,
    pub percent: f64,
    pub uploaded_files: usize,
    #[serde(default)]
    pub skipped_files: usize,
    pub total_files: usize,
    pub uploaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_mbps: f64,
    pub eta_sec: f64,
    pub current_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct S3UploadSummary {
    pub uploaded_files: usize,
    #[serde(default)]
    pub skipped_files: usize,
    pub uploaded_bytes: u64,
    pub elapsed_sec: f64,
    pub avg_mbps: f64,
    pub bucket_base_url: String,
    pub master_url: String,
    pub metadata_url: String,
    #[serde(default)]
    pub vault_files_uploaded: usize,
    #[serde(default)]
    pub vault_bucket_used: Option<String>,
}

#[derive(Debug, Clone)]
struct UploadItem {
    local_path: PathBuf,
    key: String,
    size: u64,
    content_type: &'static str,
    cache_control: &'static str,
}

// ============================================================
// RFC 2104 HMAC-SHA256 & AWS Signature Version 4 (SigV4)
// ============================================================

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    const BLOCK_SIZE: usize = 64;
    let mut key_block = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let mut h = Sha256::new();
        h.update(key);
        let digest = h.finalize();
        key_block[..32].copy_from_slice(&digest);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    let outer_hash = outer.finalize();

    let mut out = [0u8; 32];
    out.copy_from_slice(&outer_hash);
    out
}

/// RFC 3986 / AWS SigV4 URI encoding (uppercase hex, keeps unreserved chars; optionally keeps '/').
pub fn sigv4_uri_encode(input: &str, encode_slash: bool) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        let unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if unreserved || (!encode_slash && b == b'/') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push_str(&format!("{b:02X}"));
        }
    }
    out
}

fn host_header_for_url(url: &Url) -> Result<String, String> {
    let host = url.host_str().ok_or_else(|| "URL missing host".to_string())?;
    if let Some(port) = url.port() {
        Ok(format!("{host}:{port}"))
    } else {
        Ok(host.to_string())
    }
}

fn canonical_query_string(query: &[(String, String)]) -> String {
    if query.is_empty() {
        return String::new();
    }
    let mut pairs: Vec<(String, String)> = query
        .iter()
        .map(|(k, v)| (sigv4_uri_encode(k, true), sigv4_uri_encode(v, true)))
        .collect();
    pairs.sort();
    pairs
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn build_sigv4_authorization(
    method: &str,
    canonical_uri: &str,
    canonical_query: &str,
    host_header: &str,
    payload_hash: &str,
    amz_date: &str,
    region: &str,
    access_key: &str,
    secret_key: &str,
) -> (String, String) {
    let date_stamp = &amz_date[..8];
    let canonical_headers = format!(
        "host:{host_header}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n"
    );
    let signed_headers = "host;x-amz-content-sha256;x-amz-date";
    let canonical_request = format!(
        "{method}\n{canonical_uri}\n{canonical_query}\n{canonical_headers}\n{signed_headers}\n{payload_hash}"
    );
    let credential_scope = format!("{date_stamp}/{region}/s3/aws4_request");
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{credential_scope}\n{}",
        sha256_hex(canonical_request.as_bytes())
    );

    let k_secret = format!("AWS4{secret_key}");
    let k_date = hmac_sha256(k_secret.as_bytes(), date_stamp.as_bytes());
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, b"s3");
    let k_signing = hmac_sha256(&k_service, b"aws4_request");
    let signature = hex::encode(hmac_sha256(&k_signing, string_to_sign.as_bytes()));

    let auth = format!(
        "AWS4-HMAC-SHA256 Credential={access_key}/{credential_scope}, SignedHeaders={signed_headers}, Signature={signature}"
    );
    (auth, canonical_request)
}

fn clean_prefix(prefix: &str) -> String {
    prefix
        .trim()
        .replace('\\', "/")
        .trim_matches('/')
        .to_string()
}

fn normalize_region(region: &str) -> String {
    let r = region.trim();
    if r.is_empty() {
        "us-east-1".to_string()
    } else {
        r.to_string()
    }
}

fn resolve_endpoint_and_urls(config: &S3TargetConfig, key: Option<&str>) -> Result<(Url, String), String> {
    let bucket = config.bucket.trim();
    if bucket.is_empty() {
        return Err("Bucket name is required".to_string());
    }
    let region = normalize_region(&config.region);
    let raw_ep = config.endpoint.trim().trim_end_matches('/');
    let base_ep = if raw_ep.is_empty() {
        format!("https://s3.{region}.amazonaws.com")
    } else if raw_ep.starts_with("http://") || raw_ep.starts_with("https://") {
        raw_ep.to_string()
    } else {
        format!("https://{raw_ep}")
    };

    let mut ep_url = Url::parse(&base_ep).map_err(|e| format!("Invalid endpoint URL: {e}"))?;
    let encoded_key = key.map(|k| sigv4_uri_encode(k.trim_start_matches('/'), false));

    let canonical_uri = if config.path_style {
        let ep_base_path = ep_url.path().trim_end_matches('/');
        match encoded_key {
            Some(ref ek) if !ek.is_empty() => format!("{ep_base_path}/{bucket}/{ek}"),
            _ => format!("{ep_base_path}/{bucket}"),
        }
    } else {
        let host = ep_url
            .host_str()
            .ok_or_else(|| "Endpoint URL missing host".to_string())?
            .to_string();
        let new_host = if host.starts_with(&format!("{bucket}.")) {
            host
        } else {
            format!("{bucket}.{host}")
        };
        ep_url
            .set_host(Some(&new_host))
            .map_err(|e| format!("Invalid virtual-hosted bucket hostname: {e}"))?;
        let ep_base_path = ep_url.path().trim_end_matches('/');
        match encoded_key {
            Some(ref ek) if !ek.is_empty() => format!("{ep_base_path}/{ek}"),
            _ => {
                if ep_base_path.is_empty() {
                    "/".to_string()
                } else {
                    format!("{ep_base_path}/")
                }
            }
        }
    };

    let mut req_url = ep_url;
    req_url.set_path(&canonical_uri);
    Ok((req_url, canonical_uri))
}

fn compute_public_bucket_url(config: &S3TargetConfig) -> Result<String, String> {
    let custom = config.public_base_url.trim().trim_end_matches('/');
    if !custom.is_empty() {
        return Ok(custom.to_string());
    }
    let (url, _) = resolve_endpoint_and_urls(config, None)?;
    Ok(url.to_string().trim_end_matches('/').to_string())
}

fn build_http_client() -> Result<Client, String> {
    Client::builder()
        .no_proxy()
        .tcp_nodelay(true)
        .tcp_keepalive(Duration::from_secs(20))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(120))
        .pool_idle_timeout(Duration::from_secs(25))
        .pool_max_idle_per_host(16)
        .build()
        .map_err(|e| format!("Failed creating HTTP client: {e}"))
}

fn build_http_client_pool(concurrency: usize) -> Result<Vec<Client>, String> {
    let eff = concurrency.clamp(4, 128);
    let per_shard = (eff / CLIENT_POOL_SHARDS).max(8);
    let mut pool = Vec::with_capacity(CLIENT_POOL_SHARDS);
    for _ in 0..CLIENT_POOL_SHARDS {
        let client = Client::builder()
            .no_proxy()
            .http1_only()
            .tcp_nodelay(true)
            .tcp_keepalive(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(120))
            .pool_idle_timeout(Duration::from_secs(25))
            .pool_max_idle_per_host(per_shard)
            .build()
            .map_err(|e| format!("Failed creating HTTP client shard: {e}"))?;
        pool.push(client);
    }
    Ok(pool)
}

#[derive(Debug, Clone, Serialize)]
struct UploadTelemetrySnapshot {
    running: bool,
    prefix: String,
    stage: String,
    status: String,
    percent: f64,
    uploaded_files: usize,
    skipped_files: usize,
    total_files: usize,
    uploaded_bytes: u64,
    session_uploaded_bytes: u64,
    total_bytes: u64,
    speed_mbps: f64,
    eta_sec: f64,
    current_key: String,
    updated_at: String,
}

fn write_upload_telemetry(running: bool, prefix: &str, evt: &S3UploadProgressEvent, session_uploaded_bytes: u64) {
    let dir = app_data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let snap = UploadTelemetrySnapshot {
        running,
        prefix: prefix.to_string(),
        stage: evt.stage.clone(),
        status: evt.status.clone(),
        percent: evt.percent,
        uploaded_files: evt.uploaded_files,
        skipped_files: evt.skipped_files,
        total_files: evt.total_files,
        uploaded_bytes: evt.uploaded_bytes,
        session_uploaded_bytes,
        total_bytes: evt.total_bytes,
        speed_mbps: evt.speed_mbps,
        eta_sec: evt.eta_sec,
        current_key: evt.current_key.clone(),
        updated_at: Utc::now().to_rfc3339(),
    };
    if let Ok(json) = serde_json::to_string_pretty(&snap) {
        let tmp = dir.join("upload_status.json.tmp");
        let dst = dir.join("upload_status.json");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &dst);
        }
    }
}

struct RollingSpeedTracker {
    samples: VecDeque<(Instant, u64)>,
}

impl RollingSpeedTracker {
    fn new() -> Self {
        Self {
            samples: VecDeque::with_capacity(64),
        }
    }

    fn record_and_rate_bps(&mut self, now: Instant, session_bytes: u64, session_elapsed_sec: f64) -> f64 {
        self.samples.push_back((now, session_bytes));
        while let Some(&(t, _)) = self.samples.front() {
            if now.duration_since(t).as_secs_f64() > SPEED_WINDOW_SECS && self.samples.len() > 2 {
                self.samples.pop_front();
            } else {
                break;
            }
        }
        if let Some(&(oldest_t, oldest_b)) = self.samples.front() {
            let dt = now.duration_since(oldest_t).as_secs_f64();
            if dt >= 0.4 && session_bytes >= oldest_b {
                return (session_bytes - oldest_b) as f64 / dt;
            }
        }
        if session_elapsed_sec > 0.001 {
            session_bytes as f64 / session_elapsed_sec
        } else {
            0.0
        }
    }
}

fn xml_unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn extract_xml_tag<'a>(src: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = src.find(&open)? + open.len();
    let end = src[start..].find(&close)? + start;
    Some(&src[start..end])
}

fn parse_list_objects_v2_xml(xml: &str) -> (Vec<(String, u64)>, bool, Option<String>) {
    let mut items = Vec::new();
    let mut cursor = xml;
    while let Some(s) = cursor.find("<Contents>") {
        let after_open = &cursor[s + "<Contents>".len()..];
        let Some(e) = after_open.find("</Contents>") else {
            break;
        };
        let block = &after_open[..e];
        if let (Some(raw_key), Some(raw_size)) = (
            extract_xml_tag(block, "Key"),
            extract_xml_tag(block, "Size"),
        ) {
            if let Ok(sz) = raw_size.trim().parse::<u64>() {
                items.push((xml_unescape(raw_key.trim()), sz));
            }
        }
        cursor = &after_open[e + "</Contents>".len()..];
    }
    let truncated = extract_xml_tag(xml, "IsTruncated")
        .map(|v| v.trim().eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let next_token = extract_xml_tag(xml, "NextContinuationToken")
        .map(|v| xml_unescape(v.trim()))
        .filter(|s| !s.is_empty());
    (items, truncated, next_token)
}

async fn list_existing_objects_map(
    client: &Client,
    config: &S3TargetConfig,
    prefix: &str,
    cancel: &AtomicBool,
) -> HashMap<String, u64> {
    let mut out = HashMap::new();
    let mut token: Option<String> = None;
    let list_prefix = if prefix.is_empty() {
        None
    } else {
        Some(format!("{}/", prefix.trim_end_matches('/')))
    };

    loop {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let mut query = vec![
            ("list-type".to_string(), "2".to_string()),
            ("max-keys".to_string(), "1000".to_string()),
        ];
        if let Some(ref p) = list_prefix {
            query.push(("prefix".to_string(), p.clone()));
        }
        if let Some(ref tok) = token {
            query.push(("continuation-token".to_string(), tok.clone()));
        }

        let resp = match send_signed_s3(client, config, Method::GET, None, &query, vec![], None, None).await {
            Ok(r) if r.status().is_success() => r,
            _ => return HashMap::new(),
        };
        let xml = match resp.text().await {
            Ok(t) => t,
            Err(_) => return HashMap::new(),
        };
        let (entries, truncated, next_tok) = parse_list_objects_v2_xml(&xml);
        for (k, sz) in entries {
            out.insert(k, sz);
        }
        if truncated {
            if next_tok.is_some() {
                token = next_tok;
            } else {
                break;
            }
        } else {
            break;
        }
    }
    out
}

fn interleave_media_by_size(mut items: Vec<UploadItem>) -> Vec<UploadItem> {
    if items.len() <= 2 {
        return items;
    }
    items.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.key.cmp(&b.key)));
    let mut dq = VecDeque::from(items);
    let mut out = Vec::with_capacity(dq.len());
    while !dq.is_empty() {
        if let Some(big) = dq.pop_front() {
            out.push(big);
        }
        for _ in 0..2 {
            if let Some(small) = dq.pop_back() {
                out.push(small);
            }
        }
    }
    out
}

async fn send_signed_s3(
    client: &Client,
    config: &S3TargetConfig,
    method: Method,
    key: Option<&str>,
    query: &[(String, String)],
    body: Vec<u8>,
    content_type: Option<&str>,
    cache_control: Option<&str>,
) -> Result<reqwest::Response, String> {
    let (mut url, canonical_uri) = resolve_endpoint_and_urls(config, key)?;
    let canon_query = canonical_query_string(query);
    if !canon_query.is_empty() {
        url.set_query(Some(&canon_query));
    }

    let host_header = host_header_for_url(&url)?;
    let region = normalize_region(&config.region);
    let payload_hash = sha256_hex(&body);
    let amz_date = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();

    let mut req = client
        .request(method.clone(), url.as_str())
        .header("x-amz-content-sha256", &payload_hash)
        .header("x-amz-date", &amz_date);

    if !config.access_key.trim().is_empty() && !config.secret_key.trim().is_empty() {
        let (auth, _) = build_sigv4_authorization(
            method.as_str(),
            &canonical_uri,
            &canon_query,
            &host_header,
            &payload_hash,
            &amz_date,
            &region,
            config.access_key.trim(),
            config.secret_key.trim(),
        );
        req = req.header("Authorization", auth);
    }

    if let Some(ct) = content_type {
        req = req.header("Content-Type", ct);
    }
    if let Some(cc) = cache_control {
        req = req.header("Cache-Control", cc);
    }
    if !body.is_empty() || method == Method::PUT {
        req = req.body(body);
    }

    req.send()
        .await
        .map_err(|e| format!("HTTP request failed ({}): {e}", url.as_str()))
}

fn s3_headers_for_file(path: &Path) -> (&'static str, &'static str) {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("m4s") => ("video/iso.segment", "public, max-age=31536000, immutable"),
        Some("mp4") => ("video/mp4", "public, max-age=31536000, immutable"),
        Some("vtt") => ("text/vtt; charset=utf-8", "public, max-age=3600"),
        Some("ass") | Some("ssa") | Some("srt") => ("text/plain; charset=utf-8", "public, max-age=3600"),
        Some("m3u8") => ("application/vnd.apple.mpegurl", "public, max-age=60"),
        Some("json") => ("application/json; charset=utf-8", "public, max-age=300"),
        Some("html") => ("text/html; charset=utf-8", "no-cache"),
        Some("jpg") | Some("jpeg") => ("image/jpeg", "public, max-age=31536000, immutable"),
        Some("png") => ("image/png", "public, max-age=31536000, immutable"),
        Some("webp") => ("image/webp", "public, max-age=31536000, immutable"),
        Some("svg") => ("image/svg+xml", "public, max-age=86400"),
        Some("ttf") => ("font/ttf", "public, max-age=31536000, immutable"),
        Some("otf") => ("font/otf", "public, max-age=31536000, immutable"),
        Some("ttc") => ("font/collection", "public, max-age=31536000, immutable"),
        Some("woff") => ("font/woff", "public, max-age=31536000, immutable"),
        Some("woff2") => ("font/woff2", "public, max-age=31536000, immutable"),
        Some("key") => ("application/octet-stream", "no-store"),
        Some("bin") | Some("dat") => {
            let fname = path
                .file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if fname == "key.bin" || fname == "vault.bin" {
                ("application/octet-stream", "no-store")
            } else if fname == "manifest.bin" || fname == "index.bin" {
                ("application/octet-stream", "public, max-age=60")
            } else {
                ("application/octet-stream", "public, max-age=31536000, immutable")
            }
        }
        _ => ("application/octet-stream", "public, max-age=3600"),
    }
}

fn resolve_cors_origins_xml(config: &S3TargetConfig) -> Option<String> {
    let is_remote = !config.endpoint.trim().starts_with("http://127.0.0.1")
        && !config.endpoint.trim().starts_with("http://localhost");
    let raw = config.allowed_origins.as_deref().unwrap_or("");
    let origins: Vec<String> = raw
        .split(',')
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| {
            !s.is_empty()
                && s != "*"
                && (!is_remote || (!s.contains("127.0.0.1") && !s.contains("localhost")))
        })
        .collect();
    if origins.is_empty() {
        return None;
    }
    let tags: String = origins
        .iter()
        .map(|o| format!("<AllowedOrigin>{o}</AllowedOrigin>"))
        .collect();
    Some(format!(
        "<CORSConfiguration><CORSRule>{tags}<AllowedMethod>GET</AllowedMethod><AllowedMethod>HEAD</AllowedMethod><AllowedHeader>Range</AllowedHeader><AllowedHeader>If-None-Match</AllowedHeader><AllowedHeader>If-Modified-Since</AllowedHeader><AllowedHeader>Content-Type</AllowedHeader><ExposeHeader>Content-Length</ExposeHeader><ExposeHeader>Content-Range</ExposeHeader><ExposeHeader>ETag</ExposeHeader><MaxAgeSeconds>3600</MaxAgeSeconds></CORSRule></CORSConfiguration>"
    ))
}

async fn apply_cors_best_effort(client: &Client, config: &S3TargetConfig) -> bool {
    let Some(cors_xml) = resolve_cors_origins_xml(config) else {
        return false;
    };
    let query = vec![("cors".to_string(), String::new())];
    match send_signed_s3(
        client,
        config,
        Method::PUT,
        None,
        &query,
        cors_xml.as_bytes().to_vec(),
        Some("application/xml"),
        None,
    )
    .await
    {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}

fn is_secret_file(rel_str: &str) -> bool {
    let fname = Path::new(rel_str)
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(fname.as_str(), "key.bin" | "vault.bin" | "enc.key")
}

fn collect_upload_stages(
    root: &Path,
    prefix: &str,
    route_secrets_to_vault: bool,
    drop_secrets: bool,
) -> Result<(Vec<UploadItem>, Vec<UploadItem>, Vec<UploadItem>, u64), String> {
    fn walk(base: &Path, cur: &Path, out: &mut Vec<(PathBuf, String, u64)>) {
        if let Ok(rd) = std::fs::read_dir(cur) {
            for e in rd.flatten() {
                if let Ok(ft) = e.file_type() {
                    let p = e.path();
                    if ft.is_dir() {
                        walk(base, &p, out);
                    } else if ft.is_file() {
                        if let Ok(rel) = p.strip_prefix(base) {
                            let rel_str = rel.to_string_lossy().replace('\\', "/");
                            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                            out.push((p, rel_str, size));
                        }
                    }
                }
            }
        }
    }

    let mut raw = Vec::new();
    walk(root, root, &mut raw);
    raw.sort_by(|a, b| a.1.cmp(&b.1));

    let mut stage_media = Vec::new();
    let mut stage_secrets = Vec::new();
    let mut stage_sub_playlists = Vec::new();
    let mut stage_meta = Vec::new();
    let mut stage_master = Vec::new();
    let mut total_bytes = 0u64;

    for (local_path, rel_str, size) in raw {
        if rel_str.to_ascii_lowercase().ends_with(".keyinfo") {
            continue;
        }
        let secret = is_secret_file(&rel_str);
        if secret && !route_secrets_to_vault && drop_secrets {
            continue;
        }
        let key = if prefix.is_empty() {
            rel_str.clone()
        } else {
            format!("{prefix}/{rel_str}")
        };
        let (content_type, cache_control) = s3_headers_for_file(&local_path);
        let item = UploadItem {
            local_path,
            key,
            size,
            content_type,
            cache_control,
        };
        total_bytes += size;

        if secret && route_secrets_to_vault {
            stage_secrets.push(item);
        } else if rel_str == "master.m3u8" || rel_str == "manifest.bin" {
            stage_master.push(item);
        } else if rel_str == "metadata.json" {
            stage_meta.push(item);
        } else if rel_str.ends_with(".m3u8") || rel_str.ends_with("/index.bin") {
            stage_sub_playlists.push(item);
        } else {
            stage_media.push(item);
        }
    }

    let stage_media = interleave_media_by_size(stage_media);
    let mut stage_manifests = stage_sub_playlists;
    stage_manifests.extend(stage_meta);
    stage_manifests.extend(stage_master);
    Ok((stage_media, stage_secrets, stage_manifests, total_bytes))
}

async fn upload_bytes_with_retry(
    clients: &[Client],
    base_idx: usize,
    config: &S3TargetConfig,
    key: &str,
    body: Vec<u8>,
    content_type: &str,
    cache_control: &str,
    cancel: &AtomicBool,
) -> Result<(), String> {
    const BACKOFF_MS: [u64; 7] = [400, 800, 1600, 3000, 5000, 8000, 12000];
    let mut last_err = String::new();
    for attempt in 0..MAX_RETRIES {
        if cancel.load(Ordering::SeqCst) {
            return Err("Upload cancelled by user".to_string());
        }
        let client = &clients[(base_idx + attempt) % clients.len()];
        match send_signed_s3(
            client,
            config,
            Method::PUT,
            Some(key),
            &[],
            body.clone(),
            Some(content_type),
            Some(cache_control),
        )
        .await
        {
            Ok(resp) if resp.status().is_success() => return Ok(()),
            Ok(resp) => {
                let code = resp.status();
                let txt = resp.text().await.unwrap_or_default();
                last_err = format!("HTTP {code} for {key}: {}", txt.chars().take(180).collect::<String>());
                if !code.is_server_error()
                    && code != StatusCode::TOO_MANY_REQUESTS
                    && code != StatusCode::REQUEST_TIMEOUT
                {
                    return Err(last_err);
                }
            }
            Err(e) => {
                last_err = e;
            }
        }
        if attempt + 1 < MAX_RETRIES {
            let mut remaining = BACKOFF_MS[attempt.min(BACKOFF_MS.len() - 1)];
            while remaining > 0 {
                if cancel.load(Ordering::SeqCst) {
                    return Err("Upload cancelled by user".to_string());
                }
                let step = remaining.min(250);
                tokio::time::sleep(Duration::from_millis(step)).await;
                remaining -= step;
            }
        }
    }
    Err(last_err)
}

#[tauri::command]
pub async fn test_s3_connection(config: S3TargetConfig) -> Result<S3ConnectionTestResult, String> {
    let client = build_http_client()?;
    let bucket_url = compute_public_bucket_url(&config)?;
    let t0 = Instant::now();

    let resp = send_signed_s3(&client, &config, Method::HEAD, None, &[], vec![], None, None).await?;
    let mut status = resp.status();
    let mut bucket_exists = status.is_success();
    let mut bucket_created = false;
    let mut cors_applied = false;

    if status == StatusCode::NOT_FOUND && config.auto_create_bucket {
        let create_resp =
            send_signed_s3(&client, &config, Method::PUT, None, &[], vec![], None, None).await?;
        status = create_resp.status();
        if status.is_success() {
            bucket_exists = true;
            bucket_created = true;
            cors_applied = apply_cors_best_effort(&client, &config).await;
        } else {
            let body = create_resp.text().await.unwrap_or_default();
            return Ok(S3ConnectionTestResult {
                ok: false,
                status_code: status.as_u16(),
                bucket_exists: false,
                bucket_created: false,
                cors_applied: false,
                latency_ms: t0.elapsed().as_millis() as u64,
                bucket_url,
                message: format!("Bucket creation failed (HTTP {status}): {}", body.chars().take(160).collect::<String>()),
            });
        }
    } else if bucket_exists {
        cors_applied = apply_cors_best_effort(&client, &config).await;
    }

    let latency_ms = t0.elapsed().as_millis() as u64;
    let ok = bucket_exists;
    let message = if bucket_created {
        format!(
            "Created bucket '{}' ({latency_ms} ms){}",
            config.bucket.trim(),
            if cors_applied { " + CORS applied" } else { "" }
        )
    } else if bucket_exists {
        format!(
            "Connected to bucket '{}' ({latency_ms} ms){}",
            config.bucket.trim(),
            if cors_applied { " + CORS applied" } else { "" }
        )
    } else if status == StatusCode::FORBIDDEN {
        "Access Denied (HTTP 403) — check Access Key / Secret Key / Bucket policy".to_string()
    } else if status == StatusCode::NOT_FOUND {
        format!("Bucket '{}' does not exist (HTTP 404)", config.bucket.trim())
    } else {
        format!("Unexpected HTTP status: {status}")
    };

    Ok(S3ConnectionTestResult {
        ok,
        status_code: status.as_u16(),
        bucket_exists,
        bucket_created,
        cors_applied,
        latency_ms,
        bucket_url,
        message,
    })
}

async fn upload_stage_concurrent<F>(
    items: Vec<UploadItem>,
    stage_name: &'static str,
    clients: &[Client],
    concurrency: usize,
    config: &S3TargetConfig,
    cancel: &AtomicBool,
    paused: &Arc<AtomicBool>,
    pause_notify: &Arc<tokio::sync::Notify>,
    uploaded_files: &Arc<AtomicUsize>,
    skipped_files: usize,
    uploaded_bytes: &Arc<AtomicU64>,
    session_uploaded_bytes: &Arc<AtomicU64>,
    total_files: usize,
    total_bytes: u64,
    upload_started_at: Instant,
    speed_tracker: &Arc<Mutex<RollingSpeedTracker>>,
    last_emit: &Arc<Mutex<Instant>>,
    last_telemetry: &Arc<Mutex<Instant>>,
    prefix: &str,
    on_progress: &Arc<F>,
) -> Result<(), String>
where
    F: Fn(S3UploadProgressEvent) + Send + Sync + 'static,
{
    let eff_concurrency = concurrency.clamp(4, 128);
    let mut futs = stream::iter(items.into_iter().enumerate().map(move |(idx, item)| {
        let config = config.clone();
        let p_flag = paused.clone();
        let p_notify = pause_notify.clone();
        let uf = uploaded_files.clone();
        let ub = uploaded_bytes.clone();
        let sub = session_uploaded_bytes.clone();
        let st = speed_tracker.clone();
        let le = last_emit.clone();
        let lt = last_telemetry.clone();
        let cb = on_progress.clone();
        let pfx = prefix.to_string();
        async move {
            while p_flag.load(Ordering::SeqCst) {
                if cancel.load(Ordering::SeqCst) {
                    return Err("Upload cancelled by user".to_string());
                }
                p_notify.notified().await;
            }
            if cancel.load(Ordering::SeqCst) {
                return Err("Upload cancelled by user".to_string());
            }
            let bytes = tokio::fs::read(&item.local_path)
                .await
                .map_err(|e| format!("Failed reading {}: {e}", item.local_path.display()))?;
            upload_bytes_with_retry(
                clients,
                idx,
                &config,
                &item.key,
                bytes,
                item.content_type,
                item.cache_control,
                cancel,
            )
            .await?;

            let done_f = uf.fetch_add(1, Ordering::SeqCst) + 1;
            let done_b = ub.fetch_add(item.size, Ordering::SeqCst) + item.size;
            let sess_b = sub.fetch_add(item.size, Ordering::SeqCst) + item.size;
            let now = Instant::now();
            let mut guard = le.lock().await;
            if done_f == total_files || guard.elapsed() >= Duration::from_millis(120) {
                *guard = now;
                drop(guard);
                let session_elapsed = upload_started_at.elapsed().as_secs_f64().max(0.001);
                let bps = {
                    let mut tracker = st.lock().await;
                    tracker.record_and_rate_bps(now, sess_b, session_elapsed)
                };
                let speed_mbps = bps * 8.0 / 1_000_000.0;
                let eta_sec = if bps > 1.0 && total_bytes > done_b {
                    (total_bytes - done_b) as f64 / bps
                } else {
                    0.0
                };
                let pct = if total_bytes > 0 {
                    (done_b as f64 / total_bytes as f64 * 100.0).clamp(0.0, 99.9)
                } else {
                    (done_f as f64 / total_files.max(1) as f64 * 100.0).clamp(0.0, 99.9)
                };
                let evt = S3UploadProgressEvent {
                    stage: stage_name.to_string(),
                    status: "uploading".to_string(),
                    percent: pct,
                    uploaded_files: done_f,
                    skipped_files,
                    total_files,
                    uploaded_bytes: done_b,
                    total_bytes,
                    speed_mbps,
                    eta_sec,
                    current_key: item.key,
                };
                cb(evt.clone());
                let mut tguard = lt.lock().await;
                if done_f == total_files || tguard.elapsed() >= Duration::from_millis(500) {
                    *tguard = now;
                    drop(tguard);
                    write_upload_telemetry(true, &pfx, &evt, sess_b);
                }
            }
            Ok(())
        }
    }))
    .buffer_unordered(eff_concurrency);

    while let Some(res) = futs.next().await {
        res?;
    }
    Ok(())
}

#[tauri::command]
pub async fn start_s3_upload(
    output_dir: String,
    config: S3TargetConfig,
    app: AppHandle,
    controller: tauri::State<'_, S3UploadController>,
) -> Result<S3UploadSummary, String> {
    if controller
        .running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("An S3 upload is already running.".to_string());
    }
    controller.cancel_requested.store(false, Ordering::SeqCst);
    controller.paused.store(false, Ordering::SeqCst);

    let app_clone = app.clone();
    let res = execute_s3_upload_with_pause(
        output_dir,
        config,
        &controller.cancel_requested,
        &controller.paused,
        &controller.pause_notify,
        move |evt| {
            let _ = app_clone.emit("s3-upload-progress", evt);
        },
    )
    .await;
    controller.paused.store(false, Ordering::SeqCst);
    controller.running.store(false, Ordering::SeqCst);

    match &res {
        Ok(summary) => {
            let _ = app.emit("s3-upload-complete", summary);
        }
        Err(msg) if msg.contains("cancelled") => {
            let _ = app.emit("s3-upload-cancelled", msg);
        }
        _ => {}
    }
    res
}

pub async fn execute_s3_upload_headless<F>(
    output_dir: String,
    config: S3TargetConfig,
    cancel: &AtomicBool,
    on_progress: F,
) -> Result<S3UploadSummary, String>
where
    F: Fn(S3UploadProgressEvent) + Send + Sync + 'static,
{
    let paused = Arc::new(AtomicBool::new(false));
    let pause_notify = Arc::new(tokio::sync::Notify::new());
    execute_s3_upload_with_pause(output_dir, config, cancel, &paused, &pause_notify, on_progress)
        .await
}

pub async fn execute_s3_upload_with_pause<F>(
    output_dir: String,
    config: S3TargetConfig,
    cancel: &AtomicBool,
    paused: &Arc<AtomicBool>,
    pause_notify: &Arc<tokio::sync::Notify>,
    on_progress: F,
) -> Result<S3UploadSummary, String>
where
    F: Fn(S3UploadProgressEvent) + Send + Sync + 'static,
{
    let on_progress = Arc::new(on_progress);
    let root = PathBuf::from(output_dir.trim());
    let is_stealth = root.join("manifest.bin").exists();
    if !is_stealth && !root.join("master.m3u8").exists() {
        return Err(format!("No master.m3u8 or manifest.bin found in {}", root.display()));
    }

    let prefix = clean_prefix(&config.prefix);
    let concurrency = config.concurrency.clamp(4, 128);
    let clients = build_http_client_pool(concurrency)?;
    let control_client = &clients[0];

    // Ensure bucket exists + best-effort CORS (skipped for episodes 2..N in a season batch)
    if !config.skip_bucket_init {
        let head_resp = send_signed_s3(control_client, &config, Method::HEAD, None, &[], vec![], None, None).await?;
        if head_resp.status() == StatusCode::NOT_FOUND {
            if config.auto_create_bucket {
                let cr = send_signed_s3(control_client, &config, Method::PUT, None, &[], vec![], None, None).await?;
                if !cr.status().is_success() {
                    let code = cr.status();
                    let txt = cr.text().await.unwrap_or_default();
                    return Err(format!("Failed creating bucket '{}' (HTTP {code}): {txt}", config.bucket));
                }
            } else {
                return Err(format!("Bucket '{}' does not exist (HTTP 404)", config.bucket));
            }
        } else if !head_resp.status().is_success() {
            return Err(format!("Bucket check failed (HTTP {}): verify credentials/endpoint", head_resp.status()));
        }
        let _ = apply_cors_best_effort(control_client, &config).await;
    }

    let vault_bucket_clean = config
        .vault_bucket
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != config.bucket.trim())
        .map(str::to_string);
    let route_secrets_to_vault = vault_bucket_clean.is_some();
    let drop_secrets = !route_secrets_to_vault && config.exclude_secrets_from_public;

    let vault_cfg_opt = vault_bucket_clean.as_ref().map(|vb| S3TargetConfig {
        bucket: vb.clone(),
        allowed_origins: None,
        ..config.clone()
    });

    if let Some(ref vault_cfg) = vault_cfg_opt {
        if !config.skip_bucket_init {
            let vhead = send_signed_s3(control_client, vault_cfg, Method::HEAD, None, &[], vec![], None, None).await?;
            if vhead.status() == StatusCode::NOT_FOUND {
                if vault_cfg.auto_create_bucket {
                    let cr = send_signed_s3(control_client, vault_cfg, Method::PUT, None, &[], vec![], None, None).await?;
                    if !cr.status().is_success() {
                        let code = cr.status();
                        let txt = cr.text().await.unwrap_or_default();
                        return Err(format!("Failed creating private vault bucket '{}' (HTTP {code}): {txt}", vault_cfg.bucket));
                    }
                } else {
                    return Err(format!("Private vault bucket '{}' does not exist (HTTP 404)", vault_cfg.bucket));
                }
            } else if !vhead.status().is_success() {
                return Err(format!("Private vault bucket check failed (HTTP {}): verify credentials/endpoint", vhead.status()));
            }
        }
    }

    let prefix_clone = prefix.clone();
    let root_clone = root.clone();
    let (stage_media, stage_secrets, stage_manifests, total_bytes) =
        tokio::task::spawn_blocking(move || {
            collect_upload_stages(&root_clone, &prefix_clone, route_secrets_to_vault, drop_secrets)
        })
        .await
        .map_err(|e| format!("Failed scanning HLS folder: {e}"))??;

    let vault_files_total = stage_secrets.len();
    let total_files = stage_media.len() + stage_secrets.len() + stage_manifests.len();

    let bucket_base_url = compute_public_bucket_url(&config)?;
    let master_file = if is_stealth { "manifest.bin" } else { "master.m3u8" };
    let master_key = if prefix.is_empty() {
        master_file.to_string()
    } else {
        format!("{prefix}/{master_file}")
    };
    let metadata_key = if prefix.is_empty() {
        "metadata.json".to_string()
    } else {
        format!("{prefix}/metadata.json")
    };

    let mut pending_media = stage_media;
    let mut pending_secrets = stage_secrets;
    let mut skipped_files = 0usize;
    let mut skipped_bytes = 0u64;

    if config.skip_existing {
        let check_evt = S3UploadProgressEvent {
            stage: "Checking existing objects on storage...".to_string(),
            status: "uploading".to_string(),
            percent: 0.0,
            uploaded_files: 0,
            skipped_files: 0,
            total_files,
            uploaded_bytes: 0,
            total_bytes,
            speed_mbps: 0.0,
            eta_sec: 0.0,
            current_key: prefix.clone(),
        };
        on_progress(check_evt.clone());
        write_upload_telemetry(true, &prefix, &check_evt, 0);

        let existing = list_existing_objects_map(control_client, &config, &prefix, cancel).await;
        if !existing.is_empty() {
            let mut filtered = Vec::with_capacity(pending_media.len());
            for item in pending_media {
                if existing.get(&item.key) == Some(&item.size) {
                    skipped_files += 1;
                    skipped_bytes += item.size;
                } else {
                    filtered.push(item);
                }
            }
            pending_media = filtered;
        }

        if let Some(ref vault_cfg) = vault_cfg_opt {
            if !pending_secrets.is_empty() {
                let v_existing = list_existing_objects_map(control_client, vault_cfg, &prefix, cancel).await;
                if !v_existing.is_empty() {
                    let mut v_filtered = Vec::with_capacity(pending_secrets.len());
                    for item in pending_secrets {
                        if v_existing.get(&item.key) == Some(&item.size) {
                            skipped_files += 1;
                            skipped_bytes += item.size;
                        } else {
                            v_filtered.push(item);
                        }
                    }
                    pending_secrets = v_filtered;
                }
            }
        }

        let all_manifests_exist = !stage_manifests.is_empty()
            && !existing.is_empty()
            && stage_manifests
                .iter()
                .all(|m| existing.get(&m.key) == Some(&m.size));

        if pending_media.is_empty() && pending_secrets.is_empty() && all_manifests_exist {
            let all_manifest_bytes: u64 = stage_manifests.iter().map(|m| m.size).sum();
            skipped_files += stage_manifests.len();
            skipped_bytes += all_manifest_bytes;
            let done_evt = S3UploadProgressEvent {
                stage: "Already uploaded (skipped)".to_string(),
                status: "complete".to_string(),
                percent: 100.0,
                uploaded_files: skipped_files,
                skipped_files,
                total_files,
                uploaded_bytes: skipped_bytes,
                total_bytes: skipped_bytes.max(total_bytes),
                speed_mbps: 0.0,
                eta_sec: 0.0,
                current_key: master_key.clone(),
            };
            on_progress(done_evt.clone());
            write_upload_telemetry(false, &prefix, &done_evt, 0);
            return Ok(S3UploadSummary {
                uploaded_files: skipped_files,
                skipped_files,
                uploaded_bytes: skipped_bytes,
                elapsed_sec: 0.0,
                avg_mbps: 0.0,
                bucket_base_url: bucket_base_url.clone(),
                master_url: format!("{bucket_base_url}/{master_key}"),
                metadata_url: format!("{bucket_base_url}/{metadata_key}"),
                vault_files_uploaded: vault_files_total,
                vault_bucket_used: vault_bucket_clean.clone(),
            });
        }
    }

    let uploaded_files = Arc::new(AtomicUsize::new(skipped_files));
    let uploaded_bytes = Arc::new(AtomicU64::new(skipped_bytes));
    let session_uploaded_bytes = Arc::new(AtomicU64::new(0));
    let upload_started_at = Instant::now();
    let speed_tracker = Arc::new(Mutex::new(RollingSpeedTracker::new()));
    let last_emit = Arc::new(Mutex::new(Instant::now() - Duration::from_secs(1)));
    let last_telemetry = Arc::new(Mutex::new(Instant::now() - Duration::from_secs(1)));

    // Stage 1: Segments & Subtitles (size-interleaved across sharded TCP pool)
    let stage1_res = upload_stage_concurrent(
        pending_media,
        "Uploading segments & subtitles",
        &clients,
        concurrency,
        &config,
        cancel,
        paused,
        pause_notify,
        &uploaded_files,
        skipped_files,
        &uploaded_bytes,
        &session_uploaded_bytes,
        total_files,
        total_bytes,
        upload_started_at,
        &speed_tracker,
        &last_emit,
        &last_telemetry,
        &prefix,
        &on_progress,
    )
    .await;
    if let Err(err) = stage1_res {
        let fail_evt = S3UploadProgressEvent {
            stage: err.clone(),
            status: "error".to_string(),
            percent: 0.0,
            uploaded_files: uploaded_files.load(Ordering::SeqCst),
            skipped_files,
            total_files,
            uploaded_bytes: uploaded_bytes.load(Ordering::SeqCst),
            total_bytes,
            speed_mbps: 0.0,
            eta_sec: 0.0,
            current_key: prefix.clone(),
        };
        write_upload_telemetry(false, &prefix, &fail_evt, session_uploaded_bytes.load(Ordering::SeqCst));
        return Err(err);
    }

    // Stage 1b: Upload key.bin / vault.bin strictly to Private Vault Bucket (before manifests go live!)
    if let Some(ref vault_cfg) = vault_cfg_opt {
        if !pending_secrets.is_empty() {
            let vault_res = upload_stage_concurrent(
                pending_secrets,
                "Uploading key & vault to private bucket",
                &clients,
                concurrency.min(8),
                vault_cfg,
                cancel,
                paused,
                pause_notify,
                &uploaded_files,
                skipped_files,
                &uploaded_bytes,
                &session_uploaded_bytes,
                total_files,
                total_bytes,
                upload_started_at,
                &speed_tracker,
                &last_emit,
                &last_telemetry,
                &prefix,
                &on_progress,
            )
            .await;
            if let Err(err) = vault_res {
                let fail_evt = S3UploadProgressEvent {
                    stage: err.clone(),
                    status: "error".to_string(),
                    percent: 0.0,
                    uploaded_files: uploaded_files.load(Ordering::SeqCst),
                    skipped_files,
                    total_files,
                    uploaded_bytes: uploaded_bytes.load(Ordering::SeqCst),
                    total_bytes,
                    speed_mbps: 0.0,
                    eta_sec: 0.0,
                    current_key: prefix.clone(),
                };
                write_upload_telemetry(false, &prefix, &fail_evt, session_uploaded_bytes.load(Ordering::SeqCst));
                return Err(err);
            }
        }
    }

    // Stage 2: Playlists, metadata.json, master.m3u8 / manifest.bin (always committed last!)
    let stage2_res = upload_stage_concurrent(
        stage_manifests,
        "Publishing playlists & metadata",
        &clients,
        concurrency,
        &config,
        cancel,
        paused,
        pause_notify,
        &uploaded_files,
        skipped_files,
        &uploaded_bytes,
        &session_uploaded_bytes,
        total_files,
        total_bytes,
        upload_started_at,
        &speed_tracker,
        &last_emit,
        &last_telemetry,
        &prefix,
        &on_progress,
    )
    .await;
    if let Err(err) = stage2_res {
        let fail_evt = S3UploadProgressEvent {
            stage: err.clone(),
            status: "error".to_string(),
            percent: 0.0,
            uploaded_files: uploaded_files.load(Ordering::SeqCst),
            skipped_files,
            total_files,
            uploaded_bytes: uploaded_bytes.load(Ordering::SeqCst),
            total_bytes,
            speed_mbps: 0.0,
            eta_sec: 0.0,
            current_key: prefix.clone(),
        };
        write_upload_telemetry(false, &prefix, &fail_evt, session_uploaded_bytes.load(Ordering::SeqCst));
        return Err(err);
    }

    let elapsed_sec = upload_started_at.elapsed().as_secs_f64().max(0.001);
    let done_files = uploaded_files.load(Ordering::SeqCst);
    let done_bytes = uploaded_bytes.load(Ordering::SeqCst);
    let sess_bytes = session_uploaded_bytes.load(Ordering::SeqCst);
    let avg_mbps = (sess_bytes as f64 * 8.0 / 1_000_000.0) / elapsed_sec;

    let complete_evt = S3UploadProgressEvent {
        stage: "Upload complete".to_string(),
        status: "complete".to_string(),
        percent: 100.0,
        uploaded_files: done_files,
        skipped_files,
        total_files,
        uploaded_bytes: done_bytes,
        total_bytes: done_bytes.max(total_bytes),
        speed_mbps: avg_mbps,
        eta_sec: 0.0,
        current_key: master_key.clone(),
    };
    on_progress(complete_evt.clone());
    write_upload_telemetry(false, &prefix, &complete_evt, sess_bytes);

    Ok(S3UploadSummary {
        uploaded_files: done_files,
        skipped_files,
        uploaded_bytes: done_bytes,
        elapsed_sec,
        avg_mbps,
        bucket_base_url: bucket_base_url.clone(),
        master_url: format!("{bucket_base_url}/{master_key}"),
        metadata_url: format!("{bucket_base_url}/{metadata_key}"),
        vault_files_uploaded: vault_files_total,
        vault_bucket_used: vault_bucket_clean,
    })
}

#[tauri::command]
pub async fn pause_s3_upload(
    app: AppHandle,
    controller: tauri::State<'_, S3UploadController>,
) -> Result<(), String> {
    if !controller.running.load(Ordering::SeqCst) {
        return Ok(());
    }
    controller.paused.store(true, Ordering::SeqCst);
    let _ = app.emit("s3-upload-paused", true);
    Ok(())
}

#[tauri::command]
pub async fn resume_s3_upload(
    app: AppHandle,
    controller: tauri::State<'_, S3UploadController>,
) -> Result<(), String> {
    controller.paused.store(false, Ordering::SeqCst);
    controller.pause_notify.notify_waiters();
    let _ = app.emit("s3-upload-resumed", false);
    Ok(())
}

#[tauri::command]
pub async fn cancel_s3_upload(
    controller: tauri::State<'_, S3UploadController>,
) -> Result<(), String> {
    controller.cancel_requested.store(true, Ordering::SeqCst);
    controller.paused.store(false, Ordering::SeqCst);
    controller.pause_notify.notify_waiters();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc4231_hmac_sha256_case2() {
        let mac = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(
            hex::encode(mac),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn sigv4_encodes_spaces_and_preserves_slashes() {
        assert_eq!(
            sigv4_uri_encode("bakugan s01e11/stream_0/seg_000.m4s", false),
            "bakugan%20s01e11/stream_0/seg_000.m4s"
        );
        assert_eq!(sigv4_uri_encode("a/b c", true), "a%2Fb%20c");
    }

    #[test]
    fn sigv4_signature_is_deterministic_and_includes_port() {
        let (auth, canon) = build_sigv4_authorization(
            "PUT",
            "/bunkai-vod/bakugan/master.m3u8",
            "",
            "127.0.0.1:8333",
            &sha256_hex(b"#EXTM3U\n"),
            "20261221T150000Z",
            "us-east-1",
            "AKIAEXAMPLE",
            "SECRETEXAMPLE",
        );
        assert!(auth.starts_with("AWS4-HMAC-SHA256 Credential=AKIAEXAMPLE/20261221/us-east-1/s3/aws4_request"));
        assert!(auth.contains("SignedHeaders=host;x-amz-content-sha256;x-amz-date"));
        assert!(canon.contains("host:127.0.0.1:8333\n"));
        assert_eq!(
            canonical_query_string(&[("cors".to_string(), "".to_string())]),
            "cors="
        );
    }

    #[test]
    fn resolves_path_style_and_virtual_hosted_urls() {
        let ps = S3TargetConfig {
            endpoint: "http://127.0.0.1:8333".into(),
            region: "us-east-1".into(),
            bucket: "bunkai-vod".into(),
            prefix: "bakugan".into(),
            access_key: "".into(),
            secret_key: "".into(),
            path_style: true,
            public_base_url: "".into(),
            vault_bucket: None,
            exclude_secrets_from_public: false,
            auto_create_bucket: true,
            concurrency: 64,
            skip_existing: true,
            skip_bucket_init: false,
            allowed_origins: None,
        };
        let (u, cu) = resolve_endpoint_and_urls(&ps, Some("bakugan/master.m3u8")).unwrap();
        assert_eq!(u.as_str(), "http://127.0.0.1:8333/bunkai-vod/bakugan/master.m3u8");
        assert_eq!(cu, "/bunkai-vod/bakugan/master.m3u8");

        let mut vh = ps.clone();
        vh.endpoint = "".into();
        vh.region = "ap-southeast-1".into();
        vh.path_style = false;
        let (vu, vcu) = resolve_endpoint_and_urls(&vh, Some("bakugan/master.m3u8")).unwrap();
        assert_eq!(
            vu.as_str(),
            "https://bunkai-vod.s3.ap-southeast-1.amazonaws.com/bakugan/master.m3u8"
        );
        assert_eq!(vcu, "/bakugan/master.m3u8");
    }

    #[test]
    fn parses_list_objects_v2_xml_and_unescapes_keys() {
        let sample = r#"<?xml version="1.0" encoding="UTF-8"?>
<ListBucketResult>
  <IsTruncated>true</IsTruncated>
  <NextContinuationToken>tok&amp;123</NextContinuationToken>
  <Contents>
    <Key>idaten-jump-ep31/stream_0/seg_000.m4s</Key>
    <Size>4123456</Size>
  </Contents>
  <Contents>
    <Key>idaten-jump-ep31/sub/a&amp;b.vtt</Key>
    <Size>9876</Size>
  </Contents>
</ListBucketResult>"#;
        let (entries, truncated, token) = parse_list_objects_v2_xml(sample);
        assert!(truncated);
        assert_eq!(token.as_deref(), Some("tok&123"));
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0], ("idaten-jump-ep31/stream_0/seg_000.m4s".to_string(), 4_123_456));
        assert_eq!(entries[1], ("idaten-jump-ep31/sub/a&b.vtt".to_string(), 9_876));
    }

    #[test]
    fn interleaves_large_and_small_media_items() {
        let mk = |name: &str, sz: u64| UploadItem {
            local_path: PathBuf::from(name),
            key: name.to_string(),
            size: sz,
            content_type: "video/iso.segment",
            cache_control: "public, max-age=31536000, immutable",
        };
        let input = vec![
            mk("a1", 100),
            mk("a2", 120),
            mk("a3", 130),
            mk("a4", 140),
            mk("v1", 4_000),
            mk("v2", 3_000),
        ];
        let out = interleave_media_by_size(input);
        let keys: Vec<&str> = out.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(keys, vec!["v1", "a1", "a2", "v2", "a3", "a4"]);
    }

    #[test]
    fn separates_key_and_vault_from_public_stages() {
        let dir = std::env::temp_dir().join(format!(
            "bunkai_s3_vault_split_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(dir.join("stream_0")).unwrap();
        std::fs::write(dir.join("manifest.bin"), b"BNKM2.x").unwrap();
        std::fs::write(dir.join("metadata.json"), b"{}").unwrap();
        std::fs::write(dir.join("key.bin"), [0u8; 48]).unwrap();
        std::fs::write(dir.join("vault.bin"), [0u8; 64]).unwrap();
        std::fs::write(dir.join("stream_0/seg_000.bin"), b"seg").unwrap();

        let (media, secrets, manifests, _) =
            collect_upload_stages(&dir, "ep01", true, false).unwrap();
        assert_eq!(secrets.len(), 2);
        assert!(secrets.iter().all(|i| i.key.ends_with("key.bin") || i.key.ends_with("vault.bin")));
        assert!(media.iter().all(|i| !i.key.ends_with("key.bin") && !i.key.ends_with("vault.bin")));
        assert!(manifests.iter().all(|i| !i.key.ends_with("key.bin") && !i.key.ends_with("vault.bin")));

        let (media2, secrets2, manifests2, _) =
            collect_upload_stages(&dir, "ep01", false, true).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(secrets2.is_empty());
        assert!(media2.iter().all(|i| !i.key.ends_with("key.bin") && !i.key.ends_with("vault.bin")));
        assert!(manifests2.iter().all(|i| !i.key.ends_with("key.bin") && !i.key.ends_with("vault.bin")));
    }
}
