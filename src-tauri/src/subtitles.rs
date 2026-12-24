use anyhow::{Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalSubtitlePayload {
    pub file_name: String,
    pub path: String,
    pub detected_format: String,
    pub detected_encoding: String,
    pub language_guess: String,
    pub cue_count: usize,
    pub vtt_content: String,
    pub ass_content: Option<String>,
}

/// Decodes raw bytes into UTF-8 text with automatic BOM detection, UTF-8 validation,
/// Thai Windows-874 / TIS-620 heuristic detection, and Windows-1252 fallback.
pub fn decode_bytes_to_utf8(bytes: &[u8]) -> (String, String) {
    // 1. BOM checks
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let (cow, _, _) = encoding_rs::UTF_8.decode(&bytes[3..]);
        return (cow.into_owned(), "UTF-8 (BOM)".to_string());
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let (cow, _, _) = encoding_rs::UTF_16LE.decode(&bytes[2..]);
        return (cow.into_owned(), "UTF-16LE".to_string());
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let (cow, _, _) = encoding_rs::UTF_16BE.decode(&bytes[2..]);
        return (cow.into_owned(), "UTF-16BE".to_string());
    }

    // 2. Strict UTF-8 check
    if let Ok(s) = std::str::from_utf8(bytes) {
        return (s.to_string(), "UTF-8".to_string());
    }

    // 3. Heuristic for Thai Windows-874 / TIS-620 (bytes in 0xA1..=0xFB excluding 0xDB..=0xDE)
    let high_bytes = bytes.iter().filter(|&&b| b >= 0x80).count();
    if high_bytes > 0 {
        let thai_range = bytes
            .iter()
            .filter(|&&b| (0xA1..=0xDA).contains(&b) || (0xDF..=0xFB).contains(&b))
            .count();
        // Check for common Thai vowel/tone clusters or high density of Thai byte range
        let has_thai_vowels = bytes
            .windows(2)
            .any(|w| (0xA1..=0xCE).contains(&w[0]) && matches!(w[1], 0xD1 | 0xD4..=0xDA | 0xE7..=0xEC));
        let ratio = thai_range as f32 / high_bytes as f32;
        if has_thai_vowels || ratio > 0.72 {
            let (cow, _, _) = encoding_rs::WINDOWS_874.decode(bytes);
            return (cow.into_owned(), "Windows-874 (Thai)".to_string());
        }
    }

    // 4. Fallback Windows-1252
    let (cow, _, _) = encoding_rs::WINDOWS_1252.decode(bytes);
    (cow.into_owned(), "Windows-1252".to_string())
}

pub fn guess_language_from_filename(file_name: &str) -> String {
    let lower = file_name.to_lowercase();
    let stem = Path::new(&lower)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&lower);
    let tokens: Vec<&str> = stem
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();

    if let Some(&last) = tokens.last() {
        match last {
            "th" | "tha" | "thai" => return "tha".to_string(),
            "en" | "eng" | "english" => return "eng".to_string(),
            "ja" | "jp" | "jpn" | "japanese" => return "jpn".to_string(),
            "zh" | "chi" | "zho" | "chs" | "cht" | "chinese" => return "zho".to_string(),
            "ko" | "kor" | "korean" => return "kor".to_string(),
            "es" | "spa" | "spanish" => return "spa".to_string(),
            "fr" | "fre" | "fra" | "french" => return "fra".to_string(),
            "de" | "ger" | "deu" | "german" => return "deu".to_string(),
            "id" | "ind" | "indonesian" => return "ind".to_string(),
            "vi" | "vie" | "vietnamese" => return "vie".to_string(),
            "hi" | "hin" | "hindi" => return "hin".to_string(),
            _ => {}
        }
    }
    for tok in tokens.iter().rev() {
        match *tok {
            "thai" | "tha" => return "tha".to_string(),
            "english" | "eng" => return "eng".to_string(),
            "japanese" | "jpn" => return "jpn".to_string(),
            "chinese" | "zho" | "chi" => return "zho".to_string(),
            "korean" | "kor" => return "kor".to_string(),
            _ => {}
        }
    }
    "und".to_string()
}

pub fn format_vtt_time(ms_total: u64) -> String {
    let hours = ms_total / 3_600_000;
    let minutes = (ms_total % 3_600_000) / 60_000;
    let seconds = (ms_total % 60_000) / 1_000;
    let ms = ms_total % 1_000;
    format!("{hours:02}:{minutes:02}:{seconds:02}.{ms:03}")
}

fn parse_hms_ms(s: &str) -> Option<u64> {
    let cleaned = s.trim().replace(',', ".");
    let parts: Vec<&str> = cleaned.split(':').collect();
    match parts.len() {
        3 => {
            let h: u64 = parts[0].parse().ok()?;
            let m: u64 = parts[1].parse().ok()?;
            let (sec, ms) = parse_sec_frac(parts[2])?;
            Some(h * 3_600_000 + m * 60_000 + sec * 1_000 + ms)
        }
        2 => {
            let m: u64 = parts[0].parse().ok()?;
            let (sec, ms) = parse_sec_frac(parts[1])?;
            Some(m * 60_000 + sec * 1_000 + ms)
        }
        _ => None,
    }
}

fn parse_sec_frac(s: &str) -> Option<(u64, u64)> {
    if let Some((sec_s, frac_s)) = s.split_once('.') {
        let sec: u64 = sec_s.parse().ok()?;
        let frac_digits: String = frac_s.chars().take_while(|c| c.is_ascii_digit()).collect();
        let ms = match frac_digits.len() {
            0 => 0,
            1 => frac_digits.parse::<u64>().ok()? * 100,
            2 => frac_digits.parse::<u64>().ok()? * 10,
            _ => frac_digits[..3].parse::<u64>().ok()?,
        };
        Some((sec, ms))
    } else {
        let sec: u64 = s.trim_end_matches(|c: char| !c.is_ascii_digit()).parse().ok()?;
        Some((sec, 0))
    }
}

fn parse_ttml_time(s: &str, fps: f64) -> Option<u64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    if t.contains(':') {
        return parse_hms_ms(t);
    }
    if let Some(v) = t.strip_suffix("ms") {
        return v.trim().parse::<f64>().ok().map(|x| x.max(0.0).round() as u64);
    }
    if let Some(v) = t.strip_suffix('s') {
        return v
            .trim()
            .parse::<f64>()
            .ok()
            .map(|x| (x.max(0.0) * 1000.0).round() as u64);
    }
    if let Some(v) = t.strip_suffix('m') {
        return v
            .trim()
            .parse::<f64>()
            .ok()
            .map(|x| (x.max(0.0) * 60_000.0).round() as u64);
    }
    if let Some(v) = t.strip_suffix('h') {
        return v
            .trim()
            .parse::<f64>()
            .ok()
            .map(|x| (x.max(0.0) * 3_600_000.0).round() as u64);
    }
    if let Some(v) = t.strip_suffix('f') {
        let frames = v.trim().parse::<f64>().ok()?;
        let rate = if fps > 1.0 { fps } else { 23.976 };
        return Some(((frames / rate).max(0.0) * 1000.0).round() as u64);
    }
    if let Some(v) = t.strip_suffix('t') {
        let ticks = v.trim().parse::<f64>().ok()?;
        // Standard TTML tickRate fallback 10_000_000 (100ns units)
        return Some(((ticks / 10_000.0).max(0.0)).round() as u64);
    }
    None
}

fn normalize_newlines(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

pub fn detect_subtitle_format(ext_hint: &str, text: &str) -> &'static str {
    let ext = ext_hint.trim_start_matches('.').to_lowercase();
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    if trimmed.starts_with("WEBVTT") || ext == "vtt" {
        return "webvtt";
    }
    if matches!(ext.as_str(), "ass" | "ssa")
        || trimmed.contains("[Script Info]")
        || trimmed.contains("[V4+ Styles]")
        || trimmed.contains("[V4 Styles]")
    {
        return "ass";
    }
    if matches!(ext.as_str(), "ttml" | "dfxp")
        || (trimmed.contains("<tt") && trimmed.contains("begin="))
    {
        return "ttml";
    }
    if matches!(ext.as_str(), "smi" | "sami")
        || trimmed.to_ascii_uppercase().contains("<SAMI")
        || trimmed.to_ascii_uppercase().contains("<SYNC START=")
    {
        return "sami";
    }
    if ext == "lrc" {
        return "lrc";
    }
    if ext == "sub" && trimmed.starts_with('{') {
        return "microdvd";
    }
    if ext == "srt" {
        return "srt";
    }
    // Content sniff fallbacks
    static MICRODVD_RE: OnceLock<Regex> = OnceLock::new();
    let md_re = MICRODVD_RE.get_or_init(|| Regex::new(r"^\{\d+\}\{\d+\}").unwrap());
    if md_re.is_match(trimmed) {
        return "microdvd";
    }
    static LRC_RE: OnceLock<Regex> = OnceLock::new();
    let lrc_re = LRC_RE.get_or_init(|| Regex::new(r"(?m)^\[\d{1,2}:\d{2}(\.\d{1,3})?\]").unwrap());
    if lrc_re.is_match(trimmed) && !trimmed.contains("-->") {
        return "lrc";
    }
    "srt"
}

pub fn normalize_vtt(text: &str) -> (String, usize) {
    let norm = normalize_newlines(text.trim_start_matches('\u{feff}'));
    let mut out = String::from("WEBVTT\n\n");
    let mut cues = 0usize;

    static TIMING_RE: OnceLock<Regex> = OnceLock::new();
    let re = TIMING_RE.get_or_init(|| {
        Regex::new(r"(?m)^(\d{1,2}:\d{2}(?::\d{2})?[.,]\d{1,3})\s*-->\s*(\d{1,2}:\d{2}(?::\d{2})?[.,]\d{1,3})(.*)$").unwrap()
    });

    let mut skip_header = true;
    let lines: Vec<&str> = norm.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim_end();
        if skip_header {
            if line.starts_with("WEBVTT") || line.starts_with("NOTE") || line.trim().is_empty() {
                if line.starts_with("NOTE") {
                    while i < lines.len() && !lines[i].trim().is_empty() {
                        i += 1;
                    }
                }
                i += 1;
                continue;
            }
            skip_header = false;
        }

        if let Some(cap) = re.captures(line) {
            let start = parse_hms_ms(&cap[1]).map(format_vtt_time);
            let end = parse_hms_ms(&cap[2]).map(format_vtt_time);
            let rest = cap[3].trim();
            if let (Some(s), Some(e)) = (start, end) {
                if rest.is_empty() {
                    out.push_str(&format!("{s} --> {e}\n"));
                } else {
                    out.push_str(&format!("{s} --> {e} {rest}\n"));
                }
                i += 1;
                while i < lines.len() && !lines[i].trim().is_empty() {
                    out.push_str(lines[i].trim_end());
                    out.push('\n');
                    i += 1;
                }
                out.push('\n');
                cues += 1;
                continue;
            }
        }
        i += 1;
    }

    (out, cues)
}

pub fn srt_to_vtt(text: &str) -> (String, usize) {
    let norm = normalize_newlines(text.trim_start_matches('\u{feff}'));
    let mut out = String::from("WEBVTT\n\n");
    let mut cues = 0usize;

    static TIMING_RE: OnceLock<Regex> = OnceLock::new();
    let re = TIMING_RE.get_or_init(|| {
        Regex::new(r"^(\d{1,2}:\d{2}:\d{2}[.,]\d{1,3})\s*-->\s*(\d{1,2}:\d{2}:\d{2}[.,]\d{1,3})(.*)$").unwrap()
    });
    static ASS_TAG_RE: OnceLock<Regex> = OnceLock::new();
    let ass_tag = ASS_TAG_RE.get_or_init(|| Regex::new(r"\{\\[^}]*\}").unwrap());

    let lines: Vec<&str> = norm.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim();
        if let Some(cap) = re.captures(line) {
            let start = parse_hms_ms(&cap[1]).map(format_vtt_time);
            let end = parse_hms_ms(&cap[2]).map(format_vtt_time);
            let rest = cap[3].trim();
            if let (Some(s), Some(e)) = (start, end) {
                if rest.is_empty() {
                    out.push_str(&format!("{s} --> {e}\n"));
                } else {
                    out.push_str(&format!("{s} --> {e} {rest}\n"));
                }
                i += 1;
                let mut body_lines = Vec::new();
                while i < lines.len() && !lines[i].trim().is_empty() {
                    let cleaned = ass_tag.replace_all(lines[i].trim_end(), "");
                    body_lines.push(cleaned.into_owned());
                    i += 1;
                }
                if !body_lines.is_empty() {
                    out.push_str(&body_lines.join("\n"));
                    out.push_str("\n\n");
                    cues += 1;
                }
                continue;
            }
        }
        i += 1;
    }

    (out, cues)
}

fn ass_text_to_vtt(raw: &str) -> String {
    let mut s = raw
        .replace("\\N", "\n")
        .replace("\\n", "\n")
        .replace("\\h", " ");

    // Convert basic ASS emphasis tags to HTML/WebVTT tags before stripping remaining overrides
    s = s
        .replace("{\\i1}", "<i>")
        .replace("{\\i0}", "</i>")
        .replace("{\\b1}", "<b>")
        .replace("{\\b0}", "</b>")
        .replace("{\\u1}", "<u>")
        .replace("{\\u0}", "</u>");

    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let tag_re = TAG_RE.get_or_init(|| Regex::new(r"\{[^}]*\}").unwrap());
    let cleaned = tag_re.replace_all(&s, "");
    cleaned.trim().to_string()
}

pub fn ass_to_vtt(text: &str) -> (String, usize) {
    let norm = normalize_newlines(text.trim_start_matches('\u{feff}'));
    let mut in_events = false;
    let mut format_fields: Vec<String> = Vec::new();
    let mut cues: Vec<(u64, u64, String)> = Vec::new();

    for line in norm.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_events = trimmed.eq_ignore_ascii_case("[Events]");
            continue;
        }
        if !in_events {
            continue;
        }
        if let Some(fmt) = trimmed.strip_prefix("Format:") {
            format_fields = fmt
                .split(',')
                .map(|f| f.trim().to_ascii_lowercase())
                .collect();
            continue;
        }
        if let Some(payload) = trimmed.strip_prefix("Dialogue:") {
            let num_fields = if format_fields.is_empty() {
                10
            } else {
                format_fields.len()
            };
            let parts: Vec<&str> = payload.splitn(num_fields, ',').collect();
            if parts.len() < 3 {
                continue;
            }
            let start_idx = format_fields
                .iter()
                .position(|f| f == "start")
                .unwrap_or(1);
            let end_idx = format_fields
                .iter()
                .position(|f| f == "end")
                .unwrap_or(2);
            let text_idx = format_fields
                .iter()
                .position(|f| f == "text")
                .unwrap_or(parts.len().saturating_sub(1));

            let Some(start_raw) = parts.get(start_idx) else {
                continue;
            };
            let Some(end_raw) = parts.get(end_idx) else {
                continue;
            };
            let Some(text_raw) = parts.get(text_idx) else {
                continue;
            };

            if let (Some(st), Some(et)) = (parse_hms_ms(start_raw), parse_hms_ms(end_raw)) {
                if et > st {
                    let body = ass_text_to_vtt(text_raw);
                    if !body.is_empty() && !body.starts_with("m ") {
                        cues.push((st, et, body));
                    }
                }
            }
        }
    }

    cues.sort_by_key(|c| (c.0, c.1));
    let mut out = String::from("WEBVTT\n\n");
    for (st, et, body) in &cues {
        out.push_str(&format!(
            "{} --> {}\n{}\n\n",
            format_vtt_time(*st),
            format_vtt_time(*et),
            body
        ));
    }
    (out, cues.len())
}

pub fn ttml_to_vtt(text: &str, fps: f64) -> (String, usize) {
    let norm = normalize_newlines(text.trim_start_matches('\u{feff}'));
    static P_RE: OnceLock<Regex> = OnceLock::new();
    let p_re = P_RE.get_or_init(|| {
        Regex::new(r#"(?is)<p\b([^>]*)>(.*?)</p>"#).unwrap()
    });
    static BEGIN_RE: OnceLock<Regex> = OnceLock::new();
    let begin_re = BEGIN_RE.get_or_init(|| Regex::new(r#"(?i)begin\s*=\s*["']([^"']+)["']"#).unwrap());
    static END_RE: OnceLock<Regex> = OnceLock::new();
    let end_re = END_RE.get_or_init(|| Regex::new(r#"(?i)end\s*=\s*["']([^"']+)["']"#).unwrap());
    static DUR_RE: OnceLock<Regex> = OnceLock::new();
    let dur_re = DUR_RE.get_or_init(|| Regex::new(r#"(?i)dur\s*=\s*["']([^"']+)["']"#).unwrap());
    static BR_RE: OnceLock<Regex> = OnceLock::new();
    let br_re = BR_RE.get_or_init(|| Regex::new(r"(?i)<br\s*/?>").unwrap());
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let tag_re = TAG_RE.get_or_init(|| Regex::new(r"<[^>]+>").unwrap());

    let mut cues = Vec::new();
    for cap in p_re.captures_iter(&norm) {
        let attrs = &cap[1];
        let raw_body = &cap[2];
        let Some(begin_cap) = begin_re.captures(attrs) else {
            continue;
        };
        let Some(start) = parse_ttml_time(&begin_cap[1], fps) else {
            continue;
        };
        let end = if let Some(ec) = end_re.captures(attrs) {
            parse_ttml_time(&ec[1], fps)
        } else if let Some(dc) = dur_re.captures(attrs) {
            parse_ttml_time(&dc[1], fps).map(|d| start + d)
        } else {
            None
        };
        let Some(end_ms) = end else { continue };
        if end_ms <= start {
            continue;
        }
        let with_nl = br_re.replace_all(raw_body, "\n");
        let stripped = tag_re.replace_all(&with_nl, "");
        let unescaped = decode_xml_entities(&stripped);
        let body = unescaped.trim().to_string();
        if !body.is_empty() {
            cues.push((start, end_ms, body));
        }
    }

    cues.sort_by_key(|c| (c.0, c.1));
    let mut out = String::from("WEBVTT\n\n");
    for (st, et, body) in &cues {
        out.push_str(&format!(
            "{} --> {}\n{}\n\n",
            format_vtt_time(*st),
            format_vtt_time(*et),
            body
        ));
    }
    (out, cues.len())
}

pub fn sami_to_vtt(text: &str) -> (String, usize) {
    let norm = normalize_newlines(text.trim_start_matches('\u{feff}'));
    static SYNC_RE: OnceLock<Regex> = OnceLock::new();
    let sync_re = SYNC_RE.get_or_init(|| {
        Regex::new(r"(?is)<SYNC\s+Start\s*=\s*(\d+)\s*[^>]*>(.*?)(?:<SYNC\s+Start\s*=|</BODY|</SAMI|$)").unwrap()
    });
    static SYNC_POS_RE: OnceLock<Regex> = OnceLock::new();
    let pos_re = SYNC_POS_RE.get_or_init(|| {
        Regex::new(r"(?i)<SYNC\s+Start\s*=\s*(\d+)[^>]*>").unwrap()
    });
    static BR_RE: OnceLock<Regex> = OnceLock::new();
    let br_re = BR_RE.get_or_init(|| Regex::new(r"(?i)<br\s*/?>").unwrap());
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let tag_re = TAG_RE.get_or_init(|| Regex::new(r"<[^>]+>").unwrap());
    let _ = sync_re;

    let matches: Vec<(usize, usize, u64)> = pos_re
        .captures_iter(&norm)
        .filter_map(|c| {
            let m = c.get(0)?;
            let ms = c[1].parse::<u64>().ok()?;
            Some((m.start(), m.end(), ms))
        })
        .collect();

    let mut events: Vec<(u64, String)> = Vec::new();
    for (idx, &(_, content_start, ms)) in matches.iter().enumerate() {
        let content_end = matches
            .get(idx + 1)
            .map(|m| m.0)
            .unwrap_or(norm.len());
        let chunk = &norm[content_start..content_end];
        let with_nl = br_re.replace_all(chunk, "\n");
        let stripped = tag_re.replace_all(&with_nl, "");
        let decoded = decode_xml_entities(&stripped)
            .replace("&nbsp;", " ")
            .replace("&NBSP;", " ");
        let body = decoded
            .lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        events.push((ms, body));
    }

    let mut cues = Vec::new();
    for i in 0..events.len() {
        let (st, ref body) = events[i];
        if body.is_empty() {
            continue;
        }
        let et = events
            .get(i + 1)
            .map(|e| e.0)
            .filter(|&e| e > st)
            .unwrap_or(st + 3000);
        cues.push((st, et, body.clone()));
    }

    let mut out = String::from("WEBVTT\n\n");
    for (st, et, body) in &cues {
        out.push_str(&format!(
            "{} --> {}\n{}\n\n",
            format_vtt_time(*st),
            format_vtt_time(*et),
            body
        ));
    }
    (out, cues.len())
}

pub fn lrc_to_vtt(text: &str) -> (String, usize) {
    let norm = normalize_newlines(text.trim_start_matches('\u{feff}'));
    static TS_RE: OnceLock<Regex> = OnceLock::new();
    let ts_re = TS_RE.get_or_init(|| Regex::new(r"\[(\d{1,2}):(\d{2})(?:[.:](\d{1,3}))?\]").unwrap());

    let mut rows: Vec<(u64, String)> = Vec::new();
    for line in norm.lines() {
        let mut timestamps = Vec::new();
        let mut last_end = 0usize;
        for cap in ts_re.captures_iter(line) {
            let m = cap.get(0).unwrap();
            let mins = cap[1].parse::<u64>().unwrap_or(0);
            let secs = cap[2].parse::<u64>().unwrap_or(0);
            let frac_ms = cap
                .get(3)
                .map(|f| {
                    let s = f.as_str();
                    match s.len() {
                        1 => s.parse::<u64>().unwrap_or(0) * 100,
                        2 => s.parse::<u64>().unwrap_or(0) * 10,
                        _ => s[..3].parse::<u64>().unwrap_or(0),
                    }
                })
                .unwrap_or(0);
            timestamps.push(mins * 60_000 + secs * 1_000 + frac_ms);
            last_end = m.end();
        }
        if !timestamps.is_empty() {
            let lyric = line[last_end..].trim().to_string();
            for ts in timestamps {
                rows.push((ts, lyric.clone()));
            }
        }
    }

    rows.sort_by_key(|r| r.0);
    let mut cues = Vec::new();
    for i in 0..rows.len() {
        let (st, ref body) = rows[i];
        if body.is_empty() {
            continue;
        }
        let et = rows
            .get(i + 1)
            .map(|r| r.0)
            .filter(|&e| e > st)
            .unwrap_or(st + 3500);
        cues.push((st, et, body.clone()));
    }

    let mut out = String::from("WEBVTT\n\n");
    for (st, et, body) in &cues {
        out.push_str(&format!(
            "{} --> {}\n{}\n\n",
            format_vtt_time(*st),
            format_vtt_time(*et),
            body
        ));
    }
    (out, cues.len())
}

pub fn microdvd_to_vtt(text: &str, fps: f64) -> (String, usize) {
    let norm = normalize_newlines(text.trim_start_matches('\u{feff}'));
    let rate = if fps > 1.0 { fps } else { 23.976 };
    static MD_RE: OnceLock<Regex> = OnceLock::new();
    let re = MD_RE.get_or_init(|| Regex::new(r"^\{(\d+)\}\{(\d+)\}(.+)$").unwrap());
    static CTRL_RE: OnceLock<Regex> = OnceLock::new();
    let ctrl_re = CTRL_RE.get_or_init(|| Regex::new(r"\{[^}]*\}").unwrap());

    let mut cues = Vec::new();
    for line in norm.lines() {
        let trimmed = line.trim();
        if let Some(cap) = re.captures(trimmed) {
            let f_start = cap[1].parse::<f64>().unwrap_or(0.0);
            let f_end = cap[2].parse::<f64>().unwrap_or(0.0);
            if f_end <= f_start {
                continue;
            }
            let st = ((f_start / rate) * 1000.0).round() as u64;
            let et = ((f_end / rate) * 1000.0).round() as u64;
            let body = ctrl_re
                .replace_all(&cap[3], "")
                .replace('|', "\n")
                .trim()
                .to_string();
            if !body.is_empty() {
                cues.push((st, et, body));
            }
        }
    }

    let mut out = String::from("WEBVTT\n\n");
    for (st, et, body) in &cues {
        out.push_str(&format!(
            "{} --> {}\n{}\n\n",
            format_vtt_time(*st),
            format_vtt_time(*et),
            body
        ));
    }
    (out, cues.len())
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
}

pub fn convert_bytes_to_vtt(bytes: &[u8], ext_hint: &str, fps: f64) -> (String, String, String, usize, Option<String>) {
    let (decoded, enc) = decode_bytes_to_utf8(bytes);
    let fmt = detect_subtitle_format(ext_hint, &decoded);
    let ass_content = if fmt == "ass" {
        Some(decoded.clone())
    } else {
        None
    };

    let (vtt, cue_count) = match fmt {
        "webvtt" => normalize_vtt(&decoded),
        "ass" => ass_to_vtt(&decoded),
        "ttml" => ttml_to_vtt(&decoded, fps),
        "sami" => sami_to_vtt(&decoded),
        "lrc" => lrc_to_vtt(&decoded),
        "microdvd" => microdvd_to_vtt(&decoded, fps),
        _ => srt_to_vtt(&decoded),
    };

    (vtt, fmt.to_string(), enc, cue_count, ass_content)
}

pub fn convert_file_to_vtt(path: &Path, fps: f64) -> Result<ExternalSubtitlePayload> {
    let bytes = std::fs::read(path)
        .with_context(|| format!("Failed reading subtitle file: {}", path.display()))?;
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "subtitle.srt".to_string());
    let ext = path
        .extension()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let (vtt_content, detected_format, detected_encoding, cue_count, ass_content) =
        convert_bytes_to_vtt(&bytes, &ext, fps);
    let language_guess = guess_language_from_filename(&file_name);

    Ok(ExternalSubtitlePayload {
        file_name,
        path: path.to_string_lossy().to_string(),
        detected_format,
        detected_encoding,
        language_guess,
        cue_count,
        vtt_content,
        ass_content,
    })
}

pub fn build_subtitle_playlist(duration_sec: f64) -> String {
    let dur = duration_sec.max(1.0);
    let target = dur.ceil() as u64;
    format!(
        "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:{target}\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXTINF:{dur:.3},\nsub.vtt\n#EXT-X-ENDLIST\n"
    )
}

fn format_ass_time(ms_total: u64) -> String {
    let hours = ms_total / 3_600_000;
    let minutes = (ms_total % 3_600_000) / 60_000;
    let seconds = (ms_total % 60_000) / 1_000;
    let cs = (ms_total % 1_000) / 10;
    format!("{hours}:{minutes:02}:{seconds:02}.{cs:02}")
}

/// Shifts and clamps an ASS document to `[0, clip_duration_sec]` relative to `clip_start_sec`.
pub fn shift_and_clip_ass(raw: &str, clip_start_sec: f64, clip_duration_sec: f64) -> String {
    if clip_start_sec <= 0.001 && clip_duration_sec <= 0.0 {
        return raw.to_string();
    }
    let start_ms = (clip_start_sec.max(0.0) * 1000.0).round() as i64;
    let end_ms = if clip_duration_sec > 0.0 {
        start_ms + (clip_duration_sec * 1000.0).round() as i64
    } else {
        i64::MAX / 2
    };

    let norm = normalize_newlines(raw.trim_start_matches('\u{feff}'));
    let mut in_events = false;
    let mut format_fields: Vec<String> = Vec::new();
    let mut out_lines: Vec<String> = Vec::new();

    for line in norm.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_events = trimmed.eq_ignore_ascii_case("[Events]");
            out_lines.push(line.to_string());
            continue;
        }
        if !in_events {
            out_lines.push(line.to_string());
            continue;
        }
        if let Some(fmt) = trimmed.strip_prefix("Format:") {
            format_fields = fmt
                .split(',')
                .map(|f| f.trim().to_ascii_lowercase())
                .collect();
            out_lines.push(line.to_string());
            continue;
        }
        if let Some(payload) = trimmed.strip_prefix("Dialogue:") {
            let num_fields = if format_fields.is_empty() { 10 } else { format_fields.len() };
            let mut parts: Vec<String> = payload
                .splitn(num_fields, ',')
                .map(|s| s.to_string())
                .collect();
            let start_idx = format_fields.iter().position(|f| f == "start").unwrap_or(1);
            let end_idx = format_fields.iter().position(|f| f == "end").unwrap_or(2);
            if let (Some(st_s), Some(et_s)) = (parts.get(start_idx), parts.get(end_idx)) {
                if let (Some(st), Some(et)) = (parse_hms_ms(st_s), parse_hms_ms(et_s)) {
                    let st_i = st as i64;
                    let et_i = et as i64;
                    if et_i <= start_ms || st_i >= end_ms {
                        continue;
                    }
                    let ns = (st_i - start_ms).max(0) as u64;
                    let ne = ((et_i.min(end_ms)) - start_ms).max(0) as u64;
                    if ne > ns {
                        parts[start_idx] = format_ass_time(ns);
                        parts[end_idx] = format_ass_time(ne);
                        out_lines.push(format!("Dialogue:{}", parts.join(",")));
                    }
                    continue;
                }
            }
        }
        out_lines.push(line.to_string());
    }
    out_lines.join("\n") + "\n"
}

/// Shifts and clamps a WebVTT document to `[0, clip_duration_sec]` relative to `clip_start_sec`.
pub fn shift_and_clip_vtt(raw: &str, clip_start_sec: f64, clip_duration_sec: f64) -> (String, usize) {
    let (norm, _) = normalize_vtt(raw);
    if clip_start_sec <= 0.001 && clip_duration_sec <= 0.0 {
        return normalize_vtt(&norm);
    }
    let start_ms = (clip_start_sec.max(0.0) * 1000.0).round() as i64;
    let end_ms = if clip_duration_sec > 0.0 {
        start_ms + (clip_duration_sec * 1000.0).round() as i64
    } else {
        i64::MAX / 2
    };

    static TIMING_RE: OnceLock<Regex> = OnceLock::new();
    let re = TIMING_RE.get_or_init(|| {
        Regex::new(r"^(\d{1,2}:\d{2}(?::\d{2})?[.,]\d{1,3})\s*-->\s*(\d{1,2}:\d{2}(?::\d{2})?[.,]\d{1,3})(.*)$").unwrap()
    });

    let mut out = String::from("WEBVTT\n\n");
    let mut count = 0usize;
    let lines: Vec<&str> = norm.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        if let Some(cap) = re.captures(lines[i].trim()) {
            let rest = cap[3].trim();
            if let (Some(st), Some(et)) = (parse_hms_ms(&cap[1]), parse_hms_ms(&cap[2])) {
                let mut body = Vec::new();
                i += 1;
                while i < lines.len() && !lines[i].trim().is_empty() {
                    body.push(lines[i]);
                    i += 1;
                }
                let st_i = st as i64;
                let et_i = et as i64;
                if et_i > start_ms && st_i < end_ms && !body.is_empty() {
                    let ns = (st_i - start_ms).max(0) as u64;
                    let ne = ((et_i.min(end_ms)) - start_ms).max(0) as u64;
                    if ne > ns {
                        if rest.is_empty() {
                            out.push_str(&format!("{} --> {}\n", format_vtt_time(ns), format_vtt_time(ne)));
                        } else {
                            out.push_str(&format!("{} --> {} {rest}\n", format_vtt_time(ns), format_vtt_time(ne)));
                        }
                        out.push_str(&body.join("\n"));
                        out.push_str("\n\n");
                        count += 1;
                    }
                }
                continue;
            }
        }
        i += 1;
    }
    (out, count)
}

#[tauri::command]
pub fn load_external_subtitle(path: String, fps: Option<f64>) -> Result<ExternalSubtitlePayload, String> {
    convert_file_to_vtt(Path::new(&path), fps.unwrap_or(23.976)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_srt_to_vtt() {
        let srt = "1\r\n00:00:01,250 --> 00:00:03,500\r\nHello <i>world</i>!\r\n";
        let (vtt, count) = srt_to_vtt(srt);
        assert_eq!(count, 1);
        assert!(vtt.starts_with("WEBVTT\n\n"));
        assert!(vtt.contains("00:00:01.250 --> 00:00:03.500"));
        assert!(vtt.contains("Hello <i>world</i>!"));
    }

    #[test]
    fn converts_ass_to_vtt_and_preserves_newlines() {
        let ass = "[Script Info]\nTitle: Test\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.50,0:00:04.25,Default,,0,0,0,,{\\pos(100,200)}{\\i1}Line 1{\\i0}\\NLine 2\n";
        let (vtt, count) = ass_to_vtt(ass);
        assert_eq!(count, 1);
        assert!(vtt.contains("00:00:01.500 --> 00:00:04.250"));
        assert!(vtt.contains("<i>Line 1</i>\nLine 2"));
        assert!(!vtt.contains("\\pos"));
    }

    #[test]
    fn converts_ttml_sami_lrc() {
        let ttml = r#"<tt><body><div><p begin="1.5s" end="4s">First<br/>Second</p></div></body></tt>"#;
        let (vtt, c) = ttml_to_vtt(ttml, 24.0);
        assert_eq!(c, 1);
        assert!(vtt.contains("00:00:01.500 --> 00:00:04.000"));
        assert!(vtt.contains("First\nSecond"));

        let sami = "<SAMI><BODY><SYNC Start=1000><P Class=EN>Hello<br>SAMI</P></SYNC><SYNC Start=3500><P>&nbsp;</P></SYNC></BODY></SAMI>";
        let (svtt, sc) = sami_to_vtt(sami);
        assert_eq!(sc, 1);
        assert!(svtt.contains("00:00:01.000 --> 00:00:03.500"));
        assert!(svtt.contains("Hello\nSAMI"));

        let lrc = "[00:01.20]First lyric\n[00:04.50]Second lyric\n";
        let (lvtt, lc) = lrc_to_vtt(lrc);
        assert_eq!(lc, 2);
        assert!(lvtt.contains("00:00:01.200 --> 00:00:04.500"));
    }

    #[test]
    fn decodes_windows_874_thai_bytes() {
        let thai_text = "สวัสดีครับ ทดสอบซับไตเติ้ล";
        let (encoded, _, had_errors) = encoding_rs::WINDOWS_874.encode(thai_text);
        assert!(!had_errors);
        let (decoded, label) = decode_bytes_to_utf8(&encoded);
        assert!(label.contains("874"));
        assert_eq!(decoded, thai_text);
    }
}
