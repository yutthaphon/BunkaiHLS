use crate::transcode::HlsMetadataJson;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScannedBatchVideo {
    pub input_path: String,
    pub file_name: String,
    pub file_size_bytes: u64,
    pub episode_number: f64,
    pub episode_title: String,
    pub episode_title_en: Option<String>,
    pub s3_prefix: String,
    pub output_dir: String,
    pub catalog_matched: bool,
    #[serde(default)]
    pub already_completed: bool,
}

pub fn is_hls_output_complete(dir: &Path) -> bool {
    dir.join("metadata.json").is_file()
        && (dir.join("manifest.bin").is_file() || dir.join("master.m3u8").is_file())
}

#[tauri::command]
pub fn check_completed_batch_outputs(output_dirs: Vec<String>) -> Vec<bool> {
    output_dirs
        .iter()
        .map(|d| is_hls_output_complete(Path::new(d.trim())))
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscodedHlsEntry {
    pub folder_path: String,
    pub folder_name: String,
    pub episode_number: f64,
    pub title: String,
    pub stream_prefix: String,
    pub stream_mode: String,
    pub is_stealth: bool,
    pub has_vault_v2: bool,
    pub duration_sec: Option<i64>,
    pub resolutions: String,
    pub video_codec: String,
    pub audio_count: usize,
    pub subtitle_count: usize,
    pub total_files: usize,
    pub total_bytes: u64,
    #[serde(default)]
    pub has_poster: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogEpisodeRaw {
    episode: Option<f64>,
    title_th: Option<String>,
    title_en: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogDocRaw {
    series_slug: Option<String>,
    episodes: Option<Vec<CatalogEpisodeRaw>>,
}

struct DiscoveredCatalog {
    series_slug: Option<String>,
    by_ep: HashMap<i64, (Option<String>, Option<String>)>,
}

fn slugify(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out.chars().take(64).collect()
}

fn fmt_ep_num(ep: f64) -> String {
    if (ep - ep.round()).abs() < 1e-6 {
        format!("{}", ep.round() as i64)
    } else {
        let s = format!("{ep:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn fmt_ep_slug_suffix(ep: f64) -> String {
    if (ep - ep.round()).abs() < 1e-6 {
        format!("{:02}", (ep.round() as i64).max(0))
    } else {
        fmt_ep_num(ep).replace('.', "p")
    }
}

pub fn extract_episode_number(stem: &str) -> Option<f64> {
    let re1 = Regex::new(r"(?i)(?:s\d{1,2}\s*e|ep\.?\s*|episode\s*)(\d{1,4}(?:\.\d+)?)").ok()?;
    if let Some(cap) = re1.captures(stem) {
        if let Ok(n) = cap[1].parse::<f64>() {
            if n >= 0.0 {
                return Some(n);
            }
        }
    }

    let re2 = Regex::new(r"(?i)(?:^|[\s_\-\[\(])e(\d{1,3}(?:\.\d+)?)(?:$|[\s_\-\]\)])").ok()?;
    if let Some(cap) = re2.captures(stem) {
        if let Ok(n) = cap[1].parse::<f64>() {
            if n >= 0.0 {
                return Some(n);
            }
        }
    }

    let re3 = Regex::new(r"(?:-\s*|\[\s*)(\d{1,4})(?:\s*[\]\-\(\[.]|$)").ok()?;
    for cap in re3.captures_iter(stem) {
        if let Ok(n) = cap[1].parse::<i64>() {
            if matches!(n, 2160 | 1080 | 720 | 480 | 264 | 265 | 10) || (1990..=2035).contains(&n) {
                continue;
            }
            if n >= 0 {
                return Some(n as f64);
            }
        }
    }

    None
}

fn derive_series_stem(first_file_stem: &str, folder_name: &str) -> String {
    if let Ok(re) = Regex::new(r"(?i)\s*[-–_]?\s*(?:s\d{1,2}\s*e\d+|ep\.?\s*\d+|episode\s*\d+).*$") {
        let stripped = re.replace(first_file_stem, "");
        let cleaned = slugify(stripped.trim());
        if cleaned.len() >= 2 {
            return cleaned;
        }
    }
    let from_folder = slugify(folder_name);
    if from_folder.len() >= 2 {
        from_folder
    } else {
        "series".to_string()
    }
}

fn load_catalog_if_valid(path: &Path) -> Option<DiscoveredCatalog> {
    let raw = std::fs::read_to_string(path).ok()?;
    let doc: CatalogDocRaw = serde_json::from_str(&raw).ok()?;
    let eps = doc.episodes?;
    if eps.is_empty() {
        return None;
    }
    let mut by_ep = HashMap::new();
    for e in eps {
        if let Some(num) = e.episode {
            let key = num.round() as i64;
            by_ep.insert(
                key,
                (
                    e.title_th.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                    e.title_en.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                ),
            );
        }
    }
    if by_ep.is_empty() {
        return None;
    }
    Some(DiscoveredCatalog {
        series_slug: doc
            .series_slug
            .map(|s| slugify(&s))
            .filter(|s| !s.is_empty()),
        by_ep,
    })
}

fn try_discover_catalog_in_dir(meta_dir: &Path, match_hint: &str) -> Option<DiscoveredCatalog> {
    let rd = std::fs::read_dir(meta_dir).ok()?;
    let hint_lower = match_hint.to_ascii_lowercase();
    let mut fallback: Option<PathBuf> = None;

    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let fname = p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !fname.ends_with(".json") {
            continue;
        }
        if fname.contains("catalog") {
            if !hint_lower.is_empty() && fname.contains(&hint_lower) {
                if let Some(cat) = load_catalog_if_valid(&p) {
                    return Some(cat);
                }
            }
            if fallback.is_none() {
                fallback = Some(p);
            }
        }
    }
    fallback.and_then(|p| load_catalog_if_valid(&p))
}

fn discover_catalog(folder: &Path, folder_hint: &str) -> Option<DiscoveredCatalog> {
    let hint_token = slugify(folder_hint)
        .split('-')
        .next()
        .unwrap_or("")
        .to_string();

    // 1. <folder>/_Metadata/*.json
    if let Some(cat) = try_discover_catalog_in_dir(&folder.join("_Metadata"), &hint_token) {
        return Some(cat);
    }
    // 2. <folder>/*.json (direct catalog inside source folder)
    if let Some(cat) = try_discover_catalog_in_dir(folder, &hint_token) {
        return Some(cat);
    }
    // 3. <parent>/_Metadata/*.json
    if let Some(parent) = folder.parent() {
        if let Some(cat) = try_discover_catalog_in_dir(&parent.join("_Metadata"), &hint_token) {
            return Some(cat);
        }
    }
    None
}

fn is_video_ext(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("mkv" | "mp4" | "mov" | "m2ts" | "ts" | "webm")
    )
}

#[tauri::command]
pub fn scan_video_folder(
    folder_path: String,
    base_output_root: Option<String>,
    series_slug: Option<String>,
) -> Result<Vec<ScannedBatchVideo>, String> {
    let root = Path::new(folder_path.trim());
    if !root.is_dir() {
        return Err(format!("Folder not found: {}", root.display()));
    }

    let mut raw_files: Vec<(PathBuf, String, u64, Option<f64>)> = Vec::new();
    let rd = std::fs::read_dir(root).map_err(|e| format!("Failed reading folder: {e}"))?;
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() || !is_video_ext(&p) {
            continue;
        }
        let file_name = p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&file_name);
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let ep_opt = extract_episode_number(stem);
        raw_files.push((p, file_name, size, ep_opt));
    }

    raw_files.sort_by(|a, b| {
        let ka = a.3.unwrap_or(999_999.0);
        let kb = b.3.unwrap_or(999_999.0);
        ka.partial_cmp(&kb)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });

    if raw_files.is_empty() {
        return Ok(Vec::new());
    }

    let folder_name = root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("series");
    let first_stem = raw_files[0]
        .0
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(folder_name);

    let catalog = discover_catalog(root, folder_name)
        .or_else(|| discover_catalog(root, first_stem));

    let clean_series_slug = series_slug
        .as_deref()
        .map(slugify)
        .filter(|s| !s.is_empty())
        .or_else(|| catalog.as_ref().and_then(|c| c.series_slug.clone()))
        .unwrap_or_else(|| derive_series_stem(first_stem, folder_name));

    let out_base = base_output_root
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("_hls_out"));

    let mut out = Vec::with_capacity(raw_files.len());
    for (idx, (path, file_name, file_size_bytes, ep_opt)) in raw_files.into_iter().enumerate() {
        let ep_num = ep_opt.unwrap_or((idx + 1) as f64);
        let ep_disp = fmt_ep_num(ep_num);
        let s3_prefix = format!("{clean_series_slug}-ep{}", fmt_ep_slug_suffix(ep_num));
        let output_dir = out_base.join(&s3_prefix).to_string_lossy().to_string();

        let (episode_title, episode_title_en, catalog_matched) = match catalog
            .as_ref()
            .and_then(|c| c.by_ep.get(&(ep_num.round() as i64)))
        {
            Some((th_opt, en_opt)) => {
                let title = th_opt
                    .clone()
                    .or_else(|| en_opt.clone())
                    .unwrap_or_else(|| format!("Episode {ep_disp}"));
                (title, en_opt.clone(), true)
            }
            None => (format!("Episode {ep_disp}"), None, false),
        };

        let already_completed = is_hls_output_complete(Path::new(&output_dir));
        out.push(ScannedBatchVideo {
            input_path: path.to_string_lossy().to_string(),
            file_name,
            file_size_bytes,
            episode_number: ep_num,
            episode_title,
            episode_title_en,
            s3_prefix,
            output_dir,
            catalog_matched,
            already_completed,
        });
    }

    Ok(out)
}

fn dir_stats_excluding_keyinfo(root: &Path) -> (usize, u64) {
    fn walk(cur: &Path, files: &mut usize, bytes: &mut u64) {
        if let Ok(rd) = std::fs::read_dir(cur) {
            for e in rd.flatten() {
                if let Ok(ft) = e.file_type() {
                    let p = e.path();
                    if ft.is_dir() {
                        walk(&p, files, bytes);
                    } else if ft.is_file() {
                        let name = p
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        if name.ends_with(".keyinfo") {
                            continue;
                        }
                        *files += 1;
                        *bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
                    }
                }
            }
        }
    }
    let mut f = 0usize;
    let mut b = 0u64;
    walk(root, &mut f, &mut b);
    (f, b)
}

fn inspect_single_hls_dir(
    dir: &Path,
    series_hint: Option<&str>,
    fallback_ep: usize,
) -> Option<TranscodedHlsEntry> {
    let is_stealth = dir.join("manifest.bin").exists();
    let has_master = dir.join("master.m3u8").exists();
    if !is_stealth && !has_master {
        return None;
    }

    let has_vault_v2 = dir.join("vault.bin").exists();
    let folder_name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("vod")
        .to_string();

    let meta: Option<HlsMetadataJson> = std::fs::read_to_string(dir.join("metadata.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());

    let title = meta
        .as_ref()
        .map(|m| m.title.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| folder_name.clone());

    let ep_num = extract_episode_number(&folder_name)
        .or_else(|| extract_episode_number(&title))
        .unwrap_or(fallback_ep as f64);

    let stripped = folder_name
        .trim_end_matches("_hls")
        .trim_end_matches("-hls");
    let mut stream_prefix = slugify(stripped);
    if let Some(hint) = series_hint {
        let h = slugify(hint);
        if !h.is_empty() && !stream_prefix.starts_with(&h) {
            let is_ep_only = Regex::new(r"^(?:ep|e)?\d{1,4}(?:p\d+)?$")
                .map(|r| r.is_match(&stream_prefix))
                .unwrap_or(false);
            if is_ep_only {
                stream_prefix = format!("{h}-ep{}", fmt_ep_slug_suffix(ep_num));
            }
        }
    }
    if stream_prefix.is_empty() {
        stream_prefix = format!("ep{}", fmt_ep_slug_suffix(ep_num));
    }

    let (total_files, total_bytes) = dir_stats_excluding_keyinfo(dir);
    let has_poster = dir.join("poster.webp").is_file()
        || meta
            .as_ref()
            .and_then(|m| m.poster.as_deref())
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
    let resolutions = meta
        .as_ref()
        .map(|m| {
            m.resolutions
                .iter()
                .map(|v| v.label.clone())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();

    Some(TranscodedHlsEntry {
        folder_path: dir.to_string_lossy().to_string(),
        folder_name,
        episode_number: ep_num,
        title,
        stream_prefix,
        stream_mode: if is_stealth {
            "stealth".to_string()
        } else {
            "standard".to_string()
        },
        is_stealth,
        has_vault_v2,
        duration_sec: meta.as_ref().map(|m| m.duration.round() as i64).filter(|&d| d > 0),
        resolutions,
        video_codec: meta.as_ref().map(|m| m.video_codec.clone()).unwrap_or_default(),
        audio_count: meta.as_ref().map(|m| m.audio_tracks.len()).unwrap_or(0),
        subtitle_count: meta.as_ref().map(|m| m.subtitle_tracks.len()).unwrap_or(0),
        total_files,
        total_bytes,
        has_poster,
    })
}

#[tauri::command]
pub fn scan_hls_export_folders(
    root_dir: String,
    series_prefix_hint: Option<String>,
) -> Result<Vec<TranscodedHlsEntry>, String> {
    let root = Path::new(root_dir.trim());
    if !root.is_dir() {
        return Err(format!("HLS folder not found: {}", root.display()));
    }
    let hint = series_prefix_hint
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(single) = inspect_single_hls_dir(root, hint, 1) {
        return Ok(vec![single]);
    }

    let mut entries = Vec::new();
    let mut dirs = Vec::new();
    let rd = std::fs::read_dir(root).map_err(|e| format!("Failed scanning HLS root: {e}"))?;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            dirs.push(p);
        }
    }
    dirs.sort();

    for (idx, d) in dirs.into_iter().enumerate() {
        if let Some(item) = inspect_single_hls_dir(&d, hint, idx + 1) {
            entries.push(item);
        }
    }

    entries.sort_by(|a, b| {
        a.episode_number
            .partial_cmp(&b.episode_number)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.stream_prefix.cmp(&b.stream_prefix))
    });

    Ok(entries)
}

#[tauri::command]
pub fn save_text_file(path: String, content: String) -> Result<(), String> {
    let p = Path::new(path.trim());
    if let Some(parent) = p.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating parent directory: {e}"))?;
        }
    }
    std::fs::write(p, content.as_bytes()).map_err(|e| format!("Failed saving file: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_episode_number_patterns() {
        assert_eq!(
            extract_episode_number("Idaten Jump - S01E01 [4K HEVC10 Multi-9Dub 8Sub Studio4K]"),
            Some(1.0)
        );
        assert_eq!(
            extract_episode_number("Bakugan Battle Brawlers - S01E11 [4K HEVC10 Multi-26Dub 27Sub Studio4K]"),
            Some(11.0)
        );
        assert_eq!(extract_episode_number("Episode 09 [2160p]"), Some(9.0));
        assert_eq!(
            extract_episode_number("[Studio4K] Anime - 24 [1080p HEVC10]"),
            Some(24.0)
        );
        assert_eq!(extract_episode_number("Movie Title [2026] [2160p]"), None);
    }

    #[test]
    fn test_scan_hls_export_folders() {
        let base = std::env::temp_dir().join(format!(
            "bunkai_batch_tools_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let ep1 = base.join("ep01");
        let ep2 = base.join("ep02");
        std::fs::create_dir_all(&ep1).unwrap();
        std::fs::create_dir_all(&ep2).unwrap();

        std::fs::write(ep1.join("manifest.bin"), b"BNKM2.dummy").unwrap();
        std::fs::write(ep1.join("vault.bin"), [0u8; 64]).unwrap();
        std::fs::write(ep1.join("poster.webp"), b"RIFF....WEBP").unwrap();
        std::fs::write(ep1.join(".enc.keyinfo"), b"ignore").unwrap();
        std::fs::write(
            ep1.join("metadata.json"),
            r#"{
                "title": "ตอนที่ 1: ทดสอบ",
                "duration": 1420.4,
                "fps": 23.976,
                "video_codec": "hevc",
                "encoder_used": "hevc_nvenc",
                "segment_duration": 4,
                "resolutions": [{"id":"stream_0","label":"2160p","width":3840,"height":2160,"bitrate_kbps":12000,"codec":"hevc","playlist":"stream_0/index.bin"}],
                "audio_tracks": [{"id":"stream_a0","name":"Thai","language":"tha","codec":"aac","channels":2,"bitrate_kbps":192,"is_default":true,"playlist":"stream_a0/index.bin"}],
                "subtitle_tracks": [{"id":"tha_0","name":"Thai","language":"tha","format":"ass","is_default":true,"is_forced":false,"uri":"subtitles/tha_0/sub.vtt","playlist":"subtitles/tha_0/index.bin"}],
                "chapters": [],
                "encrypted_aes128": true,
                "stealth_mode": true,
                "dynamic_stealth_v2": true
            }"#,
        )
        .unwrap();

        std::fs::write(ep2.join("master.m3u8"), b"#EXTM3U\n").unwrap();

        let res = scan_hls_export_folders(
            base.to_string_lossy().to_string(),
            Some("idaten-jump".to_string()),
        )
        .unwrap();
        let _ = std::fs::remove_dir_all(&base);

        assert_eq!(res.len(), 2);
        assert_eq!(res[0].episode_number, 1.0);
        assert_eq!(res[0].stream_prefix, "idaten-jump-ep01");
        assert!(res[0].is_stealth);
        assert!(res[0].has_vault_v2);
        assert_eq!(res[0].stream_mode, "stealth");
        assert_eq!(res[0].title, "ตอนที่ 1: ทดสอบ");
        assert_eq!(res[0].duration_sec, Some(1420));
        assert_eq!(res[0].resolutions, "2160p");
        assert_eq!(res[0].audio_count, 1);
        assert_eq!(res[0].subtitle_count, 1);
        assert_eq!(res[0].total_files, 4); // excludes .enc.keyinfo
        assert!(res[0].has_poster);

        assert_eq!(res[1].episode_number, 2.0);
        assert_eq!(res[1].stream_prefix, "idaten-jump-ep02");
        assert!(!res[1].is_stealth);
        assert!(!res[1].has_vault_v2);
        assert_eq!(res[1].stream_mode, "standard");
        assert!(!res[1].has_poster);
    }
}
