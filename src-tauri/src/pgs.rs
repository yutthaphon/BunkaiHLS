use crate::settings::no_window_tokio;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PgsCueMeta {
    pub start: f64,
    pub end: f64,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PgsManifest {
    pub format: String,
    pub canvas_width: u32,
    pub canvas_height: u32,
    pub cues: Vec<PgsCueMeta>,
}

#[derive(Clone)]
struct PgsObjectBuf {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

struct PgsObjPlacement {
    obj_id: u16,
    x: u32,
    y: u32,
}

struct ActivePgsCue {
    start: f64,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    palette: [[u8; 4]; 256],
    pixels: Vec<u8>,
}

pub struct DecodedPgsCue {
    pub start: f64,
    pub end: f64,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub palette: [[u8; 4]; 256],
    pub pixels: Vec<u8>,
}

fn read_be_u16(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_be_bytes([s[0], s[1]]))
}

fn read_be_u24(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 3)?;
    Some(((s[0] as u32) << 16) | ((s[1] as u32) << 8) | (s[2] as u32))
}

fn read_be_u32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

/// BT.709 YCbCr (limited range) -> RGBA conversion for Blu-ray PGS palettes.
fn ycrcb_to_rgba(y: u8, cr: u8, cb: u8, alpha: u8) -> [u8; 4] {
    let yf = y as f64 - 16.0;
    let crf = cr as f64 - 128.0;
    let cbf = cb as f64 - 128.0;
    let r = (1.164383 * yf + 1.792741 * crf).round().clamp(0.0, 255.0) as u8;
    let g = (1.164383 * yf - 0.213249 * cbf - 0.532909 * crf)
        .round()
        .clamp(0.0, 255.0) as u8;
    let b = (1.164383 * yf + 2.112402 * cbf).round().clamp(0.0, 255.0) as u8;
    [r, g, b, alpha]
}

fn decode_pgs_rle(rle: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(width.saturating_mul(height));
    let mut i = 0usize;
    let mut col = 0usize;
    let mut row = 0usize;
    let max_pixels = width.saturating_mul(height);

    while i < rle.len() && row < height {
        let b = rle[i];
        i += 1;
        if b != 0 {
            if out.len() < max_pixels {
                out.push(b);
            }
            col += 1;
        } else {
            if i >= rle.len() {
                break;
            }
            let flags = rle[i];
            i += 1;
            if flags == 0 {
                // End of line: pad remainder of row with transparent index 0
                while col < width && out.len() < max_pixels {
                    out.push(0);
                    col += 1;
                }
                col = 0;
                row += 1;
            } else {
                let is_long = (flags & 0x40) != 0;
                let has_color = (flags & 0x80) != 0;
                let run_len = if is_long {
                    if i >= rle.len() {
                        break;
                    }
                    let lo = rle[i] as usize;
                    i += 1;
                    (((flags & 0x3f) as usize) << 8) | lo
                } else {
                    (flags & 0x3f) as usize
                };
                let color = if has_color {
                    if i >= rle.len() {
                        break;
                    }
                    let c = rle[i];
                    i += 1;
                    c
                } else {
                    0u8
                };
                for _ in 0..run_len {
                    if out.len() >= max_pixels {
                        break;
                    }
                    out.push(color);
                    col += 1;
                }
            }
        }
    }
    out.resize(max_pixels, 0);
    out
}

/// Pure-Rust Blu-ray PGS (.sup) parser. Returns `(canvas_w, canvas_h, cues)`.
pub fn parse_pgs_sup(data: &[u8]) -> (u32, u32, Vec<DecodedPgsCue>) {
    let mut off = 0usize;
    let mut canvas_w = 1920u32;
    let mut canvas_h = 1080u32;
    let mut palettes: HashMap<u8, [[u8; 4]; 256]> = HashMap::new();
    let mut objects: HashMap<u16, PgsObjectBuf> = HashMap::new();
    let mut partial_obj: Option<(u16, Vec<u8>)> = None;

    let mut cur_pts = 0.0f64;
    let mut cur_palette_id = 0u8;
    let mut cur_placements: Vec<PgsObjPlacement> = Vec::new();
    let mut has_pcs = false;
    let mut active_cue: Option<ActivePgsCue> = None;
    let mut cues: Vec<DecodedPgsCue> = Vec::new();

    while off + 13 <= data.len() {
        if data[off] != b'P' || data[off + 1] != b'G' {
            off += 1;
            continue;
        }
        let pts_raw = read_be_u32(data, off + 2).unwrap_or(0);
        let _dts_raw = read_be_u32(data, off + 6).unwrap_or(0);
        let seg_type = data[off + 10];
        let seg_len = read_be_u16(data, off + 11).unwrap_or(0) as usize;
        let payload_start = off + 13;
        let payload_end = payload_start.saturating_add(seg_len);
        if payload_end > data.len() {
            break;
        }
        let seg = &data[payload_start..payload_end];
        let pts_sec = pts_raw as f64 / 90_000.0;
        off = payload_end;

        match seg_type {
            // PDS - Palette Definition Segment
            0x14 if seg.len() >= 2 => {
                let pal_id = seg[0];
                let mut pal = [[0u8; 4]; 256];
                let mut p = 2usize;
                while p + 5 <= seg.len() {
                    let id = seg[p] as usize;
                    let y = seg[p + 1];
                    let cr = seg[p + 2];
                    let cb = seg[p + 3];
                    let a = seg[p + 4];
                    pal[id] = ycrcb_to_rgba(y, cr, cb, a);
                    p += 5;
                }
                palettes.insert(pal_id, pal);
            }
            // ODS - Object Definition Segment
            0x15 if seg.len() >= 4 => {
                let obj_id = read_be_u16(seg, 0).unwrap_or(0);
                let seq_flag = seg[3];
                let is_first = (seq_flag & 0x80) != 0;
                let is_last = (seq_flag & 0x40) != 0;
                if is_first && seg.len() >= 11 {
                    let _data_len = read_be_u24(seg, 4).unwrap_or(0) as usize;
                    let w = read_be_u16(seg, 7).unwrap_or(0) as u32;
                    let h = read_be_u16(seg, 9).unwrap_or(0) as u32;
                    let mut buf = Vec::new();
                    buf.extend_from_slice(&seg[11..]);
                    if is_last {
                        if w > 0 && h > 0 && w <= 4096 && h <= 4096 {
                            let pixels = decode_pgs_rle(&buf, w as usize, h as usize);
                            objects.insert(obj_id, PgsObjectBuf { width: w, height: h, data: pixels });
                        }
                        partial_obj = None;
                    } else {
                        // Store header bytes prefix so we recover w, h when last arrives
                        let mut full = Vec::with_capacity(4 + buf.len());
                        full.extend_from_slice(&seg[7..11]);
                        full.extend_from_slice(&buf);
                        partial_obj = Some((obj_id, full));
                    }
                } else if let Some((pid, mut full)) = partial_obj.take() {
                    if pid == obj_id {
                        full.extend_from_slice(&seg[4..]);
                        if is_last && full.len() >= 4 {
                            let w = read_be_u16(&full, 0).unwrap_or(0) as u32;
                            let h = read_be_u16(&full, 2).unwrap_or(0) as u32;
                            if w > 0 && h > 0 && w <= 4096 && h <= 4096 {
                                let pixels = decode_pgs_rle(&full[4..], w as usize, h as usize);
                                objects.insert(
                                    obj_id,
                                    PgsObjectBuf {
                                        width: w,
                                        height: h,
                                        data: pixels,
                                    },
                                );
                            }
                        } else {
                            partial_obj = Some((pid, full));
                        }
                    }
                }
            }
            // PCS - Presentation Composition Segment
            0x16 if seg.len() >= 11 => {
                let cw = read_be_u16(seg, 0).unwrap_or(1920) as u32;
                let ch = read_be_u16(seg, 2).unwrap_or(1080) as u32;
                if cw > 0 && ch > 0 {
                    canvas_w = cw;
                    canvas_h = ch;
                }
                let comp_state = seg[7];
                if comp_state == 0x80 {
                    // Epoch start resets object/palette state
                    cur_placements.clear();
                } else {
                    cur_placements.clear();
                }
                cur_palette_id = seg[9];
                let num_objs = seg[10] as usize;
                let mut p = 11usize;
                for _ in 0..num_objs {
                    if p + 8 > seg.len() {
                        break;
                    }
                    let obj_id = read_be_u16(seg, p).unwrap_or(0);
                    let _win_id = seg[p + 2];
                    let cropped = seg[p + 3];
                    let x = read_be_u16(seg, p + 4).unwrap_or(0) as u32;
                    let y = read_be_u16(seg, p + 6).unwrap_or(0) as u32;
                    p += 8;
                    if (cropped & 0x80) != 0 {
                        p = p.saturating_add(8);
                    }
                    cur_placements.push(PgsObjPlacement { obj_id, x, y });
                }
                cur_pts = pts_sec;
                has_pcs = true;
            }
            // END - End of Display Set
            0x80 => {
                if !has_pcs {
                    continue;
                }
                has_pcs = false;
                if let Some(prev) = active_cue.take() {
                    if cur_pts > prev.start + 0.02 {
                        cues.push(DecodedPgsCue {
                            start: prev.start,
                            end: cur_pts,
                            x: prev.x,
                            y: prev.y,
                            w: prev.w,
                            h: prev.h,
                            palette: prev.palette,
                            pixels: prev.pixels,
                        });
                    }
                }
                if let Some(first) = cur_placements.first() {
                    if let (Some(obj), Some(pal)) =
                        (objects.get(&first.obj_id), palettes.get(&cur_palette_id))
                    {
                        let has_opaque = obj.data.iter().any(|&idx| pal[idx as usize][3] > 0);
                        if has_opaque && obj.width > 0 && obj.height > 0 {
                            active_cue = Some(ActivePgsCue {
                                start: cur_pts,
                                x: first.x,
                                y: first.y,
                                w: obj.width,
                                h: obj.height,
                                palette: *pal,
                                pixels: obj.data.clone(),
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }

    if let Some(last) = active_cue {
        cues.push(DecodedPgsCue {
            start: last.start,
            end: last.start + 4.0,
            x: last.x,
            y: last.y,
            w: last.w,
            h: last.h,
            palette: last.palette,
            pixels: last.pixels,
        });
    }

    (canvas_w, canvas_h, cues)
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &x in data {
        a = (a + x as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn write_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(tag);
    out.extend_from_slice(body);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn zlib_stored(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len() + (raw.len() / 65535 + 1) * 5 + 6);
    out.extend_from_slice(&[0x78, 0x01]);
    let chunks: Vec<&[u8]> = if raw.is_empty() {
        vec![&[]]
    } else {
        raw.chunks(65535).collect()
    };
    for (idx, chunk) in chunks.iter().enumerate() {
        let is_last = idx + 1 == chunks.len();
        out.push(if is_last { 0x01 } else { 0x00 });
        let len = chunk.len() as u16;
        let nlen = !len;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&nlen.to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out.extend_from_slice(&adler32(raw).to_be_bytes());
    out
}

/// Encodes an 8-bit palette-indexed bitmap with per-entry alpha into a valid PNG (Color Type 3 + PLTE + tRNS).
pub fn encode_indexed_png(w: u32, h: u32, palette: &[[u8; 4]; 256], pixels: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1024 + pixels.len());
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&w.to_be_bytes());
    ihdr[4..8].copy_from_slice(&h.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 3; // indexed color
    ihdr[10] = 0;
    ihdr[11] = 0;
    ihdr[12] = 0;
    write_png_chunk(&mut out, b"IHDR", &ihdr);

    let mut plte = Vec::with_capacity(256 * 3);
    let mut trns = Vec::with_capacity(256);
    for c in palette {
        plte.push(c[0]);
        plte.push(c[1]);
        plte.push(c[2]);
        trns.push(c[3]);
    }
    write_png_chunk(&mut out, b"PLTE", &plte);
    write_png_chunk(&mut out, b"tRNS", &trns);

    let stride = w as usize;
    let mut scanlines = Vec::with_capacity((stride + 1) * h as usize);
    for row in 0..h as usize {
        scanlines.push(0u8); // filter None
        let start = row * stride;
        let end = (start + stride).min(pixels.len());
        if start < pixels.len() {
            scanlines.extend_from_slice(&pixels[start..end]);
        }
        let missing = stride.saturating_sub(end.saturating_sub(start));
        scanlines.resize(scanlines.len() + missing, 0);
    }
    let idat = zlib_stored(&scanlines);
    write_png_chunk(&mut out, b"IDAT", &idat);
    write_png_chunk(&mut out, b"IEND", &[]);
    out
}

pub fn write_pgs_assets(
    sup_bytes: &[u8],
    sub_dir: &Path,
    clip_start: f64,
    effective_duration: f64,
    is_clipped: bool,
) -> Result<(PgsManifest, String), String> {
    let cues_dir = sub_dir.join("cues");
    std::fs::create_dir_all(&cues_dir)
        .map_err(|e| format!("Failed creating {}: {e}", cues_dir.display()))?;

    let (canvas_w, canvas_h, decoded) = parse_pgs_sup(sup_bytes);
    let mut out_cues = Vec::new();
    let mut vtt_lines = vec!["WEBVTT".to_string(), String::new()];

    for cue in decoded.into_iter().take(600) {
        let (s, e) = if is_clipped {
            let ns = (cue.start - clip_start).max(0.0);
            let ne = (cue.end - clip_start).min(effective_duration);
            if ne <= ns + 0.05 || cue.end <= clip_start || cue.start >= clip_start + effective_duration {
                continue;
            }
            (ns, ne)
        } else {
            (cue.start.max(0.0), cue.end.max(cue.start + 0.1))
        };

        let idx = out_cues.len();
        let file_name = format!("cue_{idx:04}.png");
        let png = encode_indexed_png(cue.w, cue.h, &cue.palette, &cue.pixels);
        let p = cues_dir.join(&file_name);
        std::fs::write(&p, png).map_err(|er| format!("Failed writing {}: {er}", p.display()))?;

        vtt_lines.push(format!("{} --> {}", fmt_vtt_ts(s), fmt_vtt_ts(e)));
        vtt_lines.push("[PGS Image Subtitle]".to_string());
        vtt_lines.push(String::new());

        out_cues.push(PgsCueMeta {
            start: (s * 1000.0).round() / 1000.0,
            end: (e * 1000.0).round() / 1000.0,
            x: cue.x,
            y: cue.y,
            w: cue.w,
            h: cue.h,
            uri: format!("cues/{file_name}"),
        });
    }

    let manifest = PgsManifest {
        format: "pgs".to_string(),
        canvas_width: canvas_w,
        canvas_height: canvas_h,
        cues: out_cues,
    };
    let json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| format!("Failed serializing pgs.json: {e}"))?;
    std::fs::write(sub_dir.join("pgs.json"), json)
        .map_err(|e| format!("Failed writing pgs.json: {e}"))?;
    Ok((manifest, vtt_lines.join("\n")))
}

fn fmt_vtt_ts(sec: f64) -> String {
    let ms_total = (sec.max(0.0) * 1000.0).round() as u64;
    let h = ms_total / 3_600_000;
    let m = (ms_total % 3_600_000) / 60_000;
    let s = (ms_total % 60_000) / 1000;
    let ms = ms_total % 1000;
    format!("{h:02}:{m:02}:{s:02}.{ms:03}")
}

/// Extracts an embedded or external Blu-ray PGS (.sup) subtitle into `subtitles/<id>/pgs.json` + PNG cues.
pub async fn extract_image_subtitle_track(
    ffmpeg: &Path,
    input_path: &str,
    stream_index: Option<usize>,
    external_path: Option<&str>,
    sub_dir: &Path,
    clip_start: f64,
    effective_duration: f64,
    is_clipped: bool,
    _canvas_w: u32,
    _canvas_h: u32,
) -> Result<(usize, String), String> {
    if let Some(ext) = external_path {
        if ext.to_ascii_lowercase().ends_with(".sup") {
            let raw = std::fs::read(ext)
                .map_err(|e| format!("Failed reading external .sup {}: {e}", ext))?;
            let (m, vtt) = write_pgs_assets(&raw, sub_dir, clip_start, effective_duration, is_clipped)?;
            return Ok((m.cues.len(), vtt));
        }
        return Err(format!(
            "Unsupported external bitmap subtitle format '{}' (only Blu-ray PGS .sup is supported)",
            ext
        ));
    }

    let Some(st_idx) = stream_index else {
        return Err("Missing stream index for embedded image subtitle".to_string());
    };

    let raw_sup = sub_dir.join("raw.sup");
    let st = no_window_tokio(
        tokio::process::Command::new(ffmpeg)
            .args([
                "-y",
                "-v",
                "error",
                "-i",
                input_path,
                "-map",
                &format!("0:{st_idx}"),
                "-c:s",
                "copy",
                &raw_sup.to_string_lossy(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped()),
    )
    .output()
    .await;

    if let Ok(out) = st {
        if out.status.success() && raw_sup.exists() {
            let sup_bytes = std::fs::read(&raw_sup)
                .map_err(|e| format!("Failed reading extracted raw.sup: {e}"))?;
            let _ = std::fs::remove_file(&raw_sup);
            let (m, vtt) =
                write_pgs_assets(&sup_bytes, sub_dir, clip_start, effective_duration, is_clipped)?;
            return Ok((m.cues.len(), vtt));
        }
    }
    let _ = std::fs::remove_file(&raw_sup);
    let _ = std::fs::remove_dir_all(sub_dir);
    Err("Unsupported bitmap subtitle format (only Blu-ray PGS .sup is supported)".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_pg_seg(out: &mut Vec<u8>, pts_sec: f64, seg_type: u8, payload: &[u8]) {
        let pts = (pts_sec * 90_000.0).round() as u32;
        out.extend_from_slice(b"PG");
        out.extend_from_slice(&pts.to_be_bytes());
        out.extend_from_slice(&0u32.to_be_bytes());
        out.push(seg_type);
        out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        out.extend_from_slice(payload);
    }

    #[test]
    fn synthetic_pgs_sup_decodes_to_png_and_json() {
        let mut sup = Vec::new();

        // Display Set 1 at 1.0s: 4x2 bitmap with palette index 1 (bright opaque white-ish)
        let mut pcs1 = Vec::new();
        pcs1.extend_from_slice(&1920u16.to_be_bytes());
        pcs1.extend_from_slice(&1080u16.to_be_bytes());
        pcs1.push(0x10);
        pcs1.extend_from_slice(&1u16.to_be_bytes());
        pcs1.push(0x80); // epoch start
        pcs1.push(0x00); // palette update flag
        pcs1.push(0x00); // palette id 0
        pcs1.push(0x01); // 1 object
        pcs1.extend_from_slice(&0u16.to_be_bytes()); // obj id
        pcs1.push(0x00); // window id
        pcs1.push(0x00); // uncropped
        pcs1.extend_from_slice(&460u16.to_be_bytes()); // x
        pcs1.extend_from_slice(&920u16.to_be_bytes()); // y
        push_pg_seg(&mut sup, 1.0, 0x16, &pcs1);

        let pds = vec![0x00, 0x00, 0x01, 235, 128, 128, 255];
        push_pg_seg(&mut sup, 1.0, 0x14, &pds);

        let rle = vec![1, 1, 1, 1, 0, 0, 0, 1, 0, 1, 0, 0];
        let mut ods = Vec::new();
        ods.extend_from_slice(&0u16.to_be_bytes()); // obj id
        ods.push(0x00); // version
        ods.push(0xC0); // first & last in sequence
        let data_len = (rle.len() + 4) as u32;
        ods.extend_from_slice(&data_len.to_be_bytes()[1..4]);
        ods.extend_from_slice(&4u16.to_be_bytes()); // width
        ods.extend_from_slice(&2u16.to_be_bytes()); // height
        ods.extend_from_slice(&rle);
        push_pg_seg(&mut sup, 1.0, 0x15, &ods);
        push_pg_seg(&mut sup, 1.0, 0x80, &[]);

        // Display Set 2 at 3.5s: empty PCS clears cue
        let mut pcs2 = Vec::new();
        pcs2.extend_from_slice(&1920u16.to_be_bytes());
        pcs2.extend_from_slice(&1080u16.to_be_bytes());
        pcs2.push(0x10);
        pcs2.extend_from_slice(&2u16.to_be_bytes());
        pcs2.push(0x00);
        pcs2.push(0x00);
        pcs2.push(0x00);
        pcs2.push(0x00);
        push_pg_seg(&mut sup, 3.5, 0x16, &pcs2);
        push_pg_seg(&mut sup, 3.5, 0x80, &[]);

        let tmp = std::env::temp_dir().join("bunkai_pgs_unit_test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let (manifest, vtt) = write_pgs_assets(&sup, &tmp, 0.0, 10.0, false).expect("pgs assets");
        assert_eq!(manifest.canvas_width, 1920);
        assert_eq!(manifest.canvas_height, 1080);
        assert_eq!(manifest.cues.len(), 1);
        assert!((manifest.cues[0].start - 1.0).abs() < 0.01);
        assert!((manifest.cues[0].end - 3.5).abs() < 0.01);
        assert_eq!(manifest.cues[0].x, 460);
        assert_eq!(manifest.cues[0].y, 920);
        assert_eq!(manifest.cues[0].w, 4);
        assert_eq!(manifest.cues[0].h, 2);
        assert!(vtt.contains("WEBVTT"));

        let png = std::fs::read(tmp.join("cues/cue_0000.png")).expect("read png");
        assert_eq!(&png[0..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        assert!(png.windows(4).any(|w| w == b"PLTE"));
        assert!(png.windows(4).any(|w| w == b"tRNS"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
