use crate::settings::{no_window_tokio, resolve_ffprobe, AppSettings};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use tokio::sync::RwLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoStreamInfo {
    pub stream_index: usize,
    pub video_ordinal: usize,
    pub codec_name: String,
    pub profile: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub pix_fmt: String,
    pub bit_depth: u32,
    pub bitrate_bps: Option<u64>,
    pub hwdecode_compatible: bool,
    #[serde(default)]
    pub color_transfer: String,
    #[serde(default)]
    pub color_primaries: String,
    #[serde(default)]
    pub color_space: String,
    #[serde(default)]
    pub is_hdr: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioTrackInfo {
    pub stream_index: usize,
    pub audio_ordinal: usize,
    pub codec_name: String,
    pub language: String,
    pub title: String,
    pub channels: u32,
    pub channel_layout: String,
    pub sample_rate: u32,
    pub bitrate_bps: Option<u64>,
    pub is_default: bool,
    pub needs_transcode: bool,
    pub recommended_codec: String,
    pub recommended_channels: u32,
    pub recommended_bitrate_kbps: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleTrackInfo {
    pub stream_index: usize,
    pub subtitle_ordinal: usize,
    pub codec_name: String,
    pub language: String,
    pub title: String,
    pub is_default: bool,
    pub is_forced: bool,
    pub kind: String, // "text" or "image"
    pub is_ass: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChapterInfo {
    pub id: i64,
    pub title: String,
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeRange {
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FontAttachmentInfo {
    pub stream_index: usize,
    pub file_name: String,
    pub mime_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeResult {
    pub path: String,
    pub file_name: String,
    pub file_size_bytes: u64,
    pub duration_sec: f64,
    pub container_format: String,
    pub title: String,
    pub video: VideoStreamInfo,
    pub audio_tracks: Vec<AudioTrackInfo>,
    pub subtitle_tracks: Vec<SubtitleTrackInfo>,
    #[serde(default)]
    pub attachments: Vec<FontAttachmentInfo>,
    pub chapters: Vec<ChapterInfo>,
    pub skip_intro: Option<TimeRange>,
    pub skip_outro: Option<TimeRange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalAudioTrackInfo {
    pub path: String,
    pub file_name: String,
    pub codec_name: String,
    pub channels: u32,
    pub sample_rate: u32,
    pub duration_sec: f64,
    pub bitrate_bps: Option<u64>,
    pub browser_native: bool,
    pub language_guess: String,
}

pub fn parse_ratio_fps(s: &str) -> f64 {
    let trimmed = s.trim();
    if let Some((num_s, den_s)) = trimmed.split_once('/') {
        let num = num_s.parse::<f64>().unwrap_or(0.0);
        let den = den_s.parse::<f64>().unwrap_or(1.0);
        if den > 0.0 && num > 0.0 {
            return (num / den * 1000.0).round() / 1000.0;
        }
    }
    trimmed.parse::<f64>().unwrap_or(23.976)
}

pub fn detect_bit_depth(pix_fmt: &str, profile: &str) -> u32 {
    let pf = pix_fmt.to_lowercase();
    let pr = profile.to_lowercase();
    if pf.contains("12le") || pf.contains("12be") {
        12
    } else if pf.contains("10le")
        || pf.contains("10be")
        || pf.contains("p010")
        || pr.contains("10")
    {
        10
    } else {
        8
    }
}

pub fn is_nvdec_compatible(codec_name: &str, bit_depth: u32, pix_fmt: &str) -> bool {
    let codec = codec_name.to_lowercase();
    let pf = pix_fmt.to_lowercase();
    match codec.as_str() {
        "h264" => bit_depth <= 8 && !pf.contains("422") && !pf.contains("444"),
        "hevc" | "av1" | "vp9" | "mpeg2video" => bit_depth <= 10 && !pf.contains("422"),
        _ => false,
    }
}

pub fn is_image_subtitle_codec(codec_name: &str) -> bool {
    let c = codec_name.to_lowercase();
    matches!(
        c.as_str(),
        "hdmv_pgs_subtitle"
            | "pgssub"
            | "dvd_subtitle"
            | "dvdsub"
            | "dvb_subtitle"
            | "dvbsub"
            | "xsub"
            | "vobsub"
    )
}

pub fn is_supported_pgs_codec(codec_name: &str) -> bool {
    let c = codec_name.to_ascii_lowercase();
    matches!(c.as_str(), "hdmv_pgs_subtitle" | "pgssub")
}

pub fn is_browser_native_audio(codec_name: &str, ext: &str) -> bool {
    let c = codec_name.to_lowercase();
    let e = ext.trim_start_matches('.').to_lowercase();
    if matches!(e.as_str(), "mka" | "dts" | "thd" | "ac3" | "eac3" | "ec3" | "wma" | "mkv") {
        return false;
    }
    matches!(
        c.as_str(),
        "aac" | "mp3" | "flac" | "opus" | "vorbis" | "pcm_s16le" | "pcm_s24le" | "pcm_u8" | "pcm_f32le"
    )
}

pub fn needs_hls_audio_transcode(codec_name: &str) -> bool {
    let c = codec_name.to_lowercase();
    !matches!(c.as_str(), "aac" | "mp4a")
}

fn parse_hms_duration(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.trim().split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h = parts[0].parse::<f64>().ok()?;
    let m = parts[1].parse::<f64>().ok()?;
    let sec = parts[2].parse::<f64>().ok()?;
    let total = h * 3600.0 + m * 60.0 + sec;
    if total > 0.0 { Some(total) } else { None }
}

fn parse_stream_duration(st: &Value, tags: Option<&Value>) -> Option<f64> {
    if let Some(d) = st
        .get("duration")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|&x| x > 0.0)
    {
        return Some(d);
    }
    tags.and_then(|t| t.get("DURATION").or_else(|| t.get("duration")))
        .and_then(|v| v.as_str())
        .and_then(parse_hms_duration)
}

pub async fn run_probe_mkv(settings: &AppSettings, path: &str) -> Result<ProbeResult, String> {
    let input_path = Path::new(path);
    if !input_path.exists() {
        return Err(format!("File does not exist: {path}"));
    }
    let ffprobe = resolve_ffprobe(settings);
    let output = no_window_tokio(
        tokio::process::Command::new(&ffprobe)
            .args([
                "-v",
                "quiet",
                "-print_format",
                "json",
                "-show_format",
                "-show_streams",
                "-show_chapters",
                path,
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )
    .output()
    .await
    .map_err(|e| format!("Failed launching ffprobe ({}): {e}", ffprobe.display()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ffprobe failed: {stderr}"));
    }

    let json: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Invalid ffprobe JSON: {e}"))?;

    let format = json.get("format").cloned().unwrap_or(Value::Null);
    let streams = json
        .get("streams")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let raw_chapters = json
        .get("chapters")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut duration_sec = format
        .get("duration")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    let file_size_bytes = format
        .get("size")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<u64>().ok())
        .or_else(|| std::fs::metadata(input_path).ok().map(|m| m.len()))
        .unwrap_or(0);
    let container_format = format
        .get("format_name")
        .and_then(|v| v.as_str())
        .unwrap_or("matroska")
        .to_string();
    let file_name = input_path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string());
    let title = format
        .get("tags")
        .and_then(|t| t.get("title"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| {
            input_path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| file_name.clone())
        });

    let mut video: Option<VideoStreamInfo> = None;
    let mut fallback_image_video: Option<VideoStreamInfo> = None;
    let mut video_ordinal = 0usize;
    let mut audio_tracks = Vec::new();
    let mut audio_ordinal = 0usize;
    let mut subtitle_tracks = Vec::new();
    let mut subtitle_ordinal = 0usize;
    let mut attachments = Vec::new();
    let mut fallback_duration = 0.0f64;

    for st in &streams {
        let codec_type = st.get("codec_type").and_then(|v| v.as_str()).unwrap_or("");
        let stream_index = st.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        let codec_name = st
            .get("codec_name")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();
        let tags = st.get("tags");
        let language = tags
            .and_then(|t| t.get("language").or_else(|| t.get("LANGUAGE")))
            .and_then(|v| v.as_str())
            .unwrap_or("und")
            .to_lowercase();
        let track_title = tags
            .and_then(|t| t.get("title").or_else(|| t.get("TITLE")))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let disp = st.get("disposition");
        let is_default = disp
            .and_then(|d| d.get("default"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
            == 1;
        let is_forced = disp
            .and_then(|d| d.get("forced"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
            == 1;
        let bitrate_bps = st
            .get("bit_rate")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<u64>().ok());

        match codec_type {
            "video" => {
                // Skip attached cover art / thumbnails and prefer real moving-picture codecs
                let is_attached_pic = disp
                    .and_then(|d| d.get("attached_pic"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0)
                    == 1;
                let is_static_image = matches!(
                    codec_name.to_ascii_lowercase().as_str(),
                    "mjpeg" | "png" | "bmp" | "webp" | "gif" | "tiff"
                );
                if !is_attached_pic {
                    let profile = st
                        .get("profile")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let width = st.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    let height = st.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    let fps_str = st
                        .get("avg_frame_rate")
                        .and_then(|v| v.as_str())
                        .filter(|s| *s != "0/0")
                        .or_else(|| st.get("r_frame_rate").and_then(|v| v.as_str()))
                        .unwrap_or("24/1");
                    let fps = parse_ratio_fps(fps_str);
                    let pix_fmt = st
                        .get("pix_fmt")
                        .and_then(|v| v.as_str())
                        .unwrap_or("yuv420p")
                        .to_string();
                    let bit_depth = detect_bit_depth(&pix_fmt, &profile);
                    let hwdecode_compatible = is_nvdec_compatible(&codec_name, bit_depth, &pix_fmt);
                    let color_transfer = st
                        .get("color_transfer")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let color_primaries = st
                        .get("color_primaries")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let color_space = st
                        .get("color_space")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let is_hdr = matches!(color_transfer.as_str(), "smpte2084" | "arib-std-b67")
                        || (bit_depth >= 10 && color_primaries == "bt2020");
                    let candidate = VideoStreamInfo {
                        stream_index,
                        video_ordinal,
                        codec_name: codec_name.clone(),
                        profile,
                        width,
                        height,
                        fps,
                        pix_fmt,
                        bit_depth,
                        bitrate_bps,
                        hwdecode_compatible,
                        color_transfer,
                        color_primaries,
                        color_space,
                        is_hdr,
                    };
                    if let Some(d) = parse_stream_duration(st, tags) {
                        if d > fallback_duration {
                            fallback_duration = d;
                        }
                    }
                    if !is_static_image && video.is_none() {
                        video = Some(candidate);
                    } else if fallback_image_video.is_none() {
                        fallback_image_video = Some(candidate);
                    }
                }
                video_ordinal += 1;
            }
            "audio" => {
                let channels = st.get("channels").and_then(|v| v.as_u64()).unwrap_or(2) as u32;
                let channel_layout = st
                    .get("channel_layout")
                    .and_then(|v| v.as_str())
                    .unwrap_or(if channels >= 6 { "5.1" } else { "stereo" })
                    .to_string();
                let sample_rate = st
                    .get("sample_rate")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(48_000);
                let needs_transcode = needs_hls_audio_transcode(&codec_name);
                let recommended_channels = if channels >= 6 { 6 } else { 2 };
                let recommended_bitrate_kbps = if recommended_channels >= 6 { 384 } else { 192 };
                let title_display = if track_title.is_empty() {
                    format!("Audio {} ({})", audio_ordinal + 1, language.to_uppercase())
                } else {
                    track_title
                };
                audio_tracks.push(AudioTrackInfo {
                    stream_index,
                    audio_ordinal,
                    codec_name,
                    language,
                    title: title_display,
                    channels,
                    channel_layout,
                    sample_rate,
                    bitrate_bps,
                    is_default,
                    needs_transcode,
                    recommended_codec: "aac".to_string(),
                    recommended_channels,
                    recommended_bitrate_kbps,
                });
                audio_ordinal += 1;
            }
            "subtitle" => {
                let is_img = is_image_subtitle_codec(&codec_name);
                let is_ass = matches!(codec_name.to_lowercase().as_str(), "ass" | "ssa");
                let title_display = if track_title.is_empty() {
                    format!("Subtitle {} ({})", subtitle_ordinal + 1, language.to_uppercase())
                } else {
                    track_title
                };
                subtitle_tracks.push(SubtitleTrackInfo {
                    stream_index,
                    subtitle_ordinal,
                    codec_name,
                    language,
                    title: title_display,
                    is_default,
                    is_forced,
                    kind: if is_img { "image".to_string() } else { "text".to_string() },
                    is_ass,
                });
                subtitle_ordinal += 1;
            }
            "attachment" | "unknown" => {
                let raw_name = tags
                    .and_then(|t| t.get("filename").or_else(|| t.get("FILENAME")))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let raw_mime = tags
                    .and_then(|t| t.get("mimetype").or_else(|| t.get("MIMETYPE")))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                let lower_name = raw_name.to_ascii_lowercase();
                let lower_codec = codec_name.to_ascii_lowercase();
                let is_font_ext = lower_name.ends_with(".ttf")
                    || lower_name.ends_with(".otf")
                    || lower_name.ends_with(".ttc")
                    || lower_name.ends_with(".woff")
                    || lower_name.ends_with(".woff2");
                let is_font_mime = raw_mime.contains("font")
                    || raw_mime.contains("truetype")
                    || raw_mime.contains("opentype");
                let is_font_codec = matches!(lower_codec.as_str(), "ttf" | "otf");
                if codec_type == "attachment"
                    && (is_font_ext || is_font_mime || is_font_codec)
                    || (codec_type == "unknown" && !raw_name.is_empty() && (is_font_ext || is_font_mime || is_font_codec))
                {
                    let mime_type = if lower_name.ends_with(".woff2") || raw_mime.contains("woff2") {
                        "font/woff2"
                    } else if lower_name.ends_with(".woff") || raw_mime.contains("woff") {
                        "font/woff"
                    } else if lower_name.ends_with(".ttc") || raw_mime.contains("collection") {
                        "font/collection"
                    } else if lower_name.ends_with(".otf")
                        || raw_mime.contains("opentype")
                        || lower_codec == "otf"
                    {
                        "font/otf"
                    } else {
                        "font/ttf"
                    }
                    .to_string();
                    let file_name = if raw_name.is_empty() {
                        format!(
                            "font_{stream_index}.{}",
                            if mime_type == "font/otf" { "otf" } else { "ttf" }
                        )
                    } else {
                        raw_name
                    };
                    attachments.push(FontAttachmentInfo {
                        stream_index,
                        file_name,
                        mime_type,
                    });
                }
            }
            _ => {}
        }
    }

    let video = video
        .or(fallback_image_video)
        .ok_or_else(|| "No video stream found in media file".to_string())?;

    if duration_sec <= 0.0 && fallback_duration > 0.0 {
        duration_sec = fallback_duration;
    }

    let mut chapters = Vec::new();
    let mut skip_intro: Option<TimeRange> = None;
    let mut skip_outro: Option<TimeRange> = None;

    for (idx, ch) in raw_chapters.iter().enumerate() {
        let id = ch.get("id").and_then(|v| v.as_i64()).unwrap_or(idx as i64);
        let start = ch
            .get("start_time")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0);
        let end = ch
            .get("end_time")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(duration_sec);
        let ch_title = ch
            .get("tags")
            .and_then(|t| t.get("title"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let display_title = if ch_title.is_empty() {
            format!("Chapter {}", idx + 1)
        } else {
            ch_title
        };
        let lower = display_title.to_lowercase();
        if skip_outro.is_none()
            && (lower.contains("outro")
                || lower.contains("ending")
                || lower.contains("credits")
                || lower.contains("epilogue")
                || lower.contains("เพลงปิด")
                || lower == "ed"
                || lower.starts_with("ed ")
                || lower.ends_with(" ed"))
        {
            skip_outro = Some(TimeRange {
                start: (start * 100.0).round() / 100.0,
                end: (end * 100.0).round() / 100.0,
            });
        }
        chapters.push(ChapterInfo {
            id,
            title: display_title,
            start: (start * 100.0).round() / 100.0,
            end: (end * 100.0).round() / 100.0,
        });
    }

    // Two-pass skip_intro priority: prefer "Opening" / "OP" song chapter over cold-open "Intro"
    for ch in &chapters {
        let lower = ch.title.to_lowercase();
        if lower.contains("opening")
            || lower.contains("title sequence")
            || lower.contains("theme")
            || lower.contains("เพลงเปิด")
            || lower == "op"
            || lower.starts_with("op ")
            || lower.ends_with(" op")
        {
            skip_intro = Some(TimeRange {
                start: ch.start,
                end: ch.end,
            });
            break;
        }
    }
    if skip_intro.is_none() {
        for ch in &chapters {
            let lower = ch.title.to_lowercase();
            if lower.contains("intro") || lower.contains("prologue") {
                skip_intro = Some(TimeRange {
                    start: ch.start,
                    end: ch.end,
                });
                break;
            }
        }
    }
    // Heuristic anime OP fallback: chapter starting in 0..240s with duration 75..=105s
    if skip_intro.is_none() && chapters.len() >= 4 {
        for ch in &chapters {
            let dur = ch.end - ch.start;
            if ch.start >= 0.0 && ch.start <= 240.0 && (75.0..=105.0).contains(&dur) {
                skip_intro = Some(TimeRange {
                    start: ch.start,
                    end: ch.end,
                });
                break;
            }
        }
    }

    Ok(ProbeResult {
        path: path.to_string(),
        file_name,
        file_size_bytes,
        duration_sec: (duration_sec * 1000.0).round() / 1000.0,
        container_format,
        title,
        video,
        audio_tracks,
        subtitle_tracks,
        attachments,
        chapters,
        skip_intro,
        skip_outro,
    })
}

pub async fn run_probe_external_audio(
    settings: &AppSettings,
    path: &str,
) -> Result<ExternalAudioTrackInfo, String> {
    let p = Path::new(path);
    if !p.exists() {
        return Err(format!("Audio file does not exist: {path}"));
    }
    let ffprobe = resolve_ffprobe(settings);
    let output = no_window_tokio(
        tokio::process::Command::new(&ffprobe)
            .args([
                "-v",
                "quiet",
                "-print_format",
                "json",
                "-show_format",
                "-show_streams",
                "-select_streams",
                "a:0",
                path,
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )
    .output()
    .await
    .map_err(|e| format!("Failed launching ffprobe: {e}"))?;

    if !output.status.success() {
        return Err("ffprobe failed reading external audio file".to_string());
    }

    let json: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Invalid ffprobe JSON: {e}"))?;
    let stream = json
        .get("streams")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| "No audio stream found in file".to_string())?;
    let format = json.get("format").cloned().unwrap_or(Value::Null);

    let codec_name = stream
        .get("codec_name")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let channels = stream.get("channels").and_then(|v| v.as_u64()).unwrap_or(2) as u32;
    let sample_rate = stream
        .get("sample_rate")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(48_000);
    let bitrate_bps = stream
        .get("bit_rate")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<u64>().ok())
        .or_else(|| {
            format
                .get("bit_rate")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<u64>().ok())
        });
    let duration_sec = format
        .get("duration")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| {
            stream
                .get("duration")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<f64>().ok())
        })
        .unwrap_or(0.0);
    let file_name = p
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string());
    let ext = p
        .extension()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let browser_native = is_browser_native_audio(&codec_name, &ext);
    let language_guess = crate::subtitles::guess_language_from_filename(&file_name);

    Ok(ExternalAudioTrackInfo {
        path: path.to_string(),
        file_name,
        codec_name,
        channels,
        sample_rate,
        duration_sec,
        bitrate_bps,
        browser_native,
        language_guess,
    })
}

#[tauri::command]
pub async fn probe_mkv(
    path: String,
    state: tauri::State<'_, Arc<RwLock<AppSettings>>>,
) -> Result<ProbeResult, String> {
    let settings = state.read().await.clone();
    run_probe_mkv(&settings, &path).await
}

#[tauri::command]
pub async fn probe_external_audio(
    path: String,
    state: tauri::State<'_, Arc<RwLock<AppSettings>>>,
) -> Result<ExternalAudioTrackInfo, String> {
    let settings = state.read().await.clone();
    run_probe_external_audio(&settings, &path).await
}
