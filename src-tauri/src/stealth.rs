use crate::transcode::{OutputAudioMeta, OutputSubtitleMeta, OutputVideoMeta};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;

pub const STEALTH_MASTER_KEY: &[u8; 32] = b"BunkaiHLS_Stealth_Shield_2026_v1";
const KEY_MAGIC: &[u8; 8] = b"BNKK1\x01\x00\x00";
const KEY_MAGIC_V2: &[u8; 8] = b"BNKK1\x02\x00\x00";
const SEG_MAGIC: &[u8; 6] = b"BNKS1\x01";
const SEG_MAGIC_V2: &[u8; 6] = b"BNKS1\x02";
const VAULT_MAGIC: &[u8; 8] = b"BNKV2\x01\x00\x00";

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(B64_TABLE[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            B64_TABLE[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64_TABLE[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
pub fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let mut val = 0u32;
    let mut bits = 0i32;
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            break;
        }
        let digit = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            _ => return Err(format!("Invalid base64 character: {}", b as char)),
        };
        val = (val << 6) | digit;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((val >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}

fn manifest_keystream_block_k(master_key: &[u8; 32], nonce8: &[u8; 8], counter: u32) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(master_key);
    h.update(b"MANIFEST");
    h.update(nonce8);
    h.update(counter.to_le_bytes());
    let d = h.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&d);
    out
}

fn xor_manifest_ctr_k(master_key: &[u8; 32], data: &[u8], nonce8: &[u8; 8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for (idx, chunk) in data.chunks(32).enumerate() {
        let block = manifest_keystream_block_k(master_key, nonce8, idx as u32);
        for (i, &b) in chunk.iter().enumerate() {
            out.push(b ^ block[i]);
        }
    }
    out
}

fn manifest_mac8_k(master_key: &[u8; 32], nonce8: &[u8; 8], ciphertext: &[u8]) -> [u8; 8] {
    let mut h = Sha256::new();
    h.update(master_key);
    h.update(b"MMAC");
    h.update(nonce8);
    h.update(ciphertext);
    let d = h.finalize();
    let mut out = [0u8; 8];
    out.copy_from_slice(&d[..8]);
    out
}

/// Encrypts HLS playlist text into opaque `BNKM1.<hex_nonce8>.<hex_mac8>.<b64>` (zero `#EXTM3U` on network).
pub fn encrypt_manifest_bnkm1(plaintext: &str) -> Result<String, String> {
    encrypt_manifest_with_key(plaintext, "BNKM1", STEALTH_MASTER_KEY)
}

/// Per-episode dynamic-secret manifest encryption (`BNKM2.<hex_nonce8>.<hex_mac8>.<b64>`).
pub fn encrypt_manifest_bnkm2(plaintext: &str, ep_secret: &[u8; 32]) -> Result<String, String> {
    encrypt_manifest_with_key(plaintext, "BNKM2", ep_secret)
}

fn encrypt_manifest_with_key(plaintext: &str, header: &str, master_key: &[u8; 32]) -> Result<String, String> {
    let mut nonce8 = [0u8; 8];
    getrandom::fill(&mut nonce8).map_err(|e| format!("CSPRNG failed: {e}"))?;
    let ct = xor_manifest_ctr_k(master_key, plaintext.as_bytes(), &nonce8);
    let mac = manifest_mac8_k(master_key, &nonce8, &ct);
    Ok(format!(
        "{header}.{}.{}.{}",
        hex::encode(nonce8),
        hex::encode(mac),
        base64_encode(&ct)
    ))
}

#[cfg(test)]
pub fn decrypt_manifest_bnkm1(wire: &str) -> Result<String, String> {
    decrypt_manifest_with_key(wire, "BNKM1", STEALTH_MASTER_KEY)
}

#[cfg(test)]
pub fn decrypt_manifest_bnkm2(wire: &str, ep_secret: &[u8; 32]) -> Result<String, String> {
    decrypt_manifest_with_key(wire, "BNKM2", ep_secret)
}

#[cfg(test)]
fn decrypt_manifest_with_key(wire: &str, expected_header: &str, master_key: &[u8; 32]) -> Result<String, String> {
    let trimmed = wire.trim();
    let mut parts = trimmed.splitn(4, '.');
    let prefix = parts.next().ok_or("Missing BNKM header")?;
    if prefix != expected_header {
        return Err(format!("Expected {expected_header} encrypted manifest, got {prefix}"));
    }
    let nonce_hex = parts.next().ok_or("Missing nonce")?;
    let mac_hex = parts.next().ok_or("Missing mac")?;
    let b64 = parts.next().ok_or("Missing ciphertext")?;

    let nonce_vec = hex::decode(nonce_hex).map_err(|e| format!("Invalid nonce hex: {e}"))?;
    if nonce_vec.len() != 8 {
        return Err("Nonce must be 8 bytes".to_string());
    }
    let mut nonce8 = [0u8; 8];
    nonce8.copy_from_slice(&nonce_vec);

    let ct = base64_decode(b64)?;
    let expected_mac = manifest_mac8_k(master_key, &nonce8, &ct);
    let got_mac = hex::decode(mac_hex).map_err(|e| format!("Invalid mac hex: {e}"))?;
    if got_mac.len() != 8 || got_mac.as_slice() != expected_mac {
        return Err(format!("{expected_header} manifest integrity check failed"));
    }

    let plain = xor_manifest_ctr_k(master_key, &ct, &nonce8);
    String::from_utf8(plain).map_err(|e| format!("Decrypted manifest is not UTF-8: {e}"))
}

fn key_mask16_k(master_key: &[u8; 32], salt16: &[u8; 16]) -> [u8; 16] {
    let mut h = Sha256::new();
    h.update(master_key);
    h.update(b"KEYWRAP");
    h.update(salt16);
    let d = h.finalize();
    let mut out = [0u8; 16];
    out.copy_from_slice(&d[..16]);
    out
}

fn key_tag8_k(master_key: &[u8; 32], salt16: &[u8; 16], real_key16: &[u8; 16]) -> [u8; 8] {
    let mut h = Sha256::new();
    h.update(master_key);
    h.update(b"KEYMAC");
    h.update(salt16);
    h.update(real_key16);
    let d = h.finalize();
    let mut out = [0u8; 8];
    out.copy_from_slice(&d[..8]);
    out
}

/// Wraps a 16-byte AES-128 content key into a 48-byte `BNKK1` v1 envelope.
pub fn wrap_key_bnkk1(real_cek: &[u8; 16]) -> Result<[u8; 48], String> {
    wrap_key_with_secret(real_cek, KEY_MAGIC, STEALTH_MASTER_KEY)
}

/// Wraps a 16-byte AES-128 content key using a per-episode dynamic secret (`BNKK1\x02`).
pub fn wrap_key_bnkk2(real_cek: &[u8; 16], ep_secret: &[u8; 32]) -> Result<[u8; 48], String> {
    wrap_key_with_secret(real_cek, KEY_MAGIC_V2, ep_secret)
}

fn wrap_key_with_secret(real_cek: &[u8; 16], magic: &[u8; 8], master_key: &[u8; 32]) -> Result<[u8; 48], String> {
    let mut salt16 = [0u8; 16];
    getrandom::fill(&mut salt16).map_err(|e| format!("CSPRNG failed: {e}"))?;
    let mask = key_mask16_k(master_key, &salt16);
    let tag = key_tag8_k(master_key, &salt16, real_cek);
    let mut out = [0u8; 48];
    out[0..8].copy_from_slice(magic);
    out[8..24].copy_from_slice(&salt16);
    for i in 0..16 {
        out[24 + i] = real_cek[i] ^ mask[i];
    }
    out[40..48].copy_from_slice(&tag);
    Ok(out)
}

#[cfg(test)]
pub fn unwrap_key_bnkk1(buf: &[u8]) -> Result<[u8; 16], String> {
    unwrap_key_with_secret(buf, KEY_MAGIC, STEALTH_MASTER_KEY)
}

#[cfg(test)]
pub fn unwrap_key_bnkk2(buf: &[u8], ep_secret: &[u8; 32]) -> Result<[u8; 16], String> {
    unwrap_key_with_secret(buf, KEY_MAGIC_V2, ep_secret)
}

#[cfg(test)]
fn unwrap_key_with_secret(buf: &[u8], magic: &[u8; 8], master_key: &[u8; 32]) -> Result<[u8; 16], String> {
    if buf.len() != 48 || &buf[0..8] != magic {
        return Err("Invalid BNKK1 key envelope".to_string());
    }
    let mut salt16 = [0u8; 16];
    salt16.copy_from_slice(&buf[8..24]);
    let mask = key_mask16_k(master_key, &salt16);
    let mut cek = [0u8; 16];
    for i in 0..16 {
        cek[i] = buf[24 + i] ^ mask[i];
    }
    let expected = key_tag8_k(master_key, &salt16, &cek);
    if &buf[40..48] != expected {
        return Err("BNKK1 key tag verification failed".to_string());
    }
    Ok(cek)
}

fn seg_mask64_k(master_key: &[u8; 32], nonce6: &[u8; 6]) -> [u8; 64] {
    let mut h0 = Sha256::new();
    h0.update(master_key);
    h0.update(b"SEG0");
    h0.update(nonce6);
    let d0 = h0.finalize();

    let mut h1 = Sha256::new();
    h1.update(master_key);
    h1.update(b"SEG1");
    h1.update(nonce6);
    let d1 = h1.finalize();

    let mut out = [0u8; 64];
    out[0..32].copy_from_slice(&d0);
    out[32..64].copy_from_slice(&d1);
    out
}

/// Scrambles the first 64 bytes of an init/media segment and prepends a 12-byte `BNKS1` header.
pub fn scramble_segment_bnks1(payload: &[u8]) -> Result<Vec<u8>, String> {
    scramble_segment_with_secret(payload, SEG_MAGIC, STEALTH_MASTER_KEY)
}

/// Per-episode dynamic-secret segment header scramble (`BNKS1\x02`).
pub fn scramble_segment_bnks2(payload: &[u8], ep_secret: &[u8; 32]) -> Result<Vec<u8>, String> {
    scramble_segment_with_secret(payload, SEG_MAGIC_V2, ep_secret)
}

fn scramble_segment_with_secret(payload: &[u8], magic: &[u8; 6], master_key: &[u8; 32]) -> Result<Vec<u8>, String> {
    let mut nonce6 = [0u8; 6];
    getrandom::fill(&mut nonce6).map_err(|e| format!("CSPRNG failed: {e}"))?;
    let mask = seg_mask64_k(master_key, &nonce6);
    let mut out = Vec::with_capacity(payload.len() + 12);
    out.extend_from_slice(magic);
    out.extend_from_slice(&nonce6);
    out.extend_from_slice(payload);
    let n = payload.len().min(64);
    for i in 0..n {
        out[12 + i] ^= mask[i];
    }
    Ok(out)
}

#[cfg(test)]
pub fn unscramble_segment_bnks1(envelope: &[u8]) -> Result<Vec<u8>, String> {
    unscramble_segment_with_secret(envelope, SEG_MAGIC, STEALTH_MASTER_KEY)
}

#[cfg(test)]
pub fn unscramble_segment_bnks2(envelope: &[u8], ep_secret: &[u8; 32]) -> Result<Vec<u8>, String> {
    unscramble_segment_with_secret(envelope, SEG_MAGIC_V2, ep_secret)
}

#[cfg(test)]
fn unscramble_segment_with_secret(envelope: &[u8], magic: &[u8; 6], master_key: &[u8; 32]) -> Result<Vec<u8>, String> {
    if envelope.len() < 12 || &envelope[0..6] != magic {
        return Err("Invalid BNKS1 segment envelope".to_string());
    }
    let mut nonce6 = [0u8; 6];
    nonce6.copy_from_slice(&envelope[6..12]);
    let mask = seg_mask64_k(master_key, &nonce6);
    let mut out = envelope[12..].to_vec();
    let n = out.len().min(64);
    for i in 0..n {
        out[i] ^= mask[i];
    }
    Ok(out)
}

fn vault_mask32(gateway_secret: &str, salt16: &[u8; 16]) -> [u8; 32] {
    let gw_hash = Sha256::digest(gateway_secret.as_bytes());
    let mut h = Sha256::new();
    h.update(&gw_hash);
    h.update(b"VAULTWRAP");
    h.update(salt16);
    let d = h.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&d);
    out
}

fn vault_mac8(gateway_secret: &str, salt16: &[u8; 16], ep_secret: &[u8; 32]) -> [u8; 8] {
    let gw_hash = Sha256::digest(gateway_secret.as_bytes());
    let mut h = Sha256::new();
    h.update(&gw_hash);
    h.update(b"VAULTMAC");
    h.update(salt16);
    h.update(ep_secret);
    let d = h.finalize();
    let mut out = [0u8; 8];
    out.copy_from_slice(&d[..8]);
    out
}

/// Seals a per-episode 32-byte dynamic secret into a 64-byte `vault.bin` envelope readable only by the Key Gateway.
pub fn seal_episode_vault(ep_secret: &[u8; 32], gateway_secret: &str) -> Result<[u8; 64], String> {
    let mut salt16 = [0u8; 16];
    getrandom::fill(&mut salt16).map_err(|e| format!("CSPRNG failed: {e}"))?;
    let mask = vault_mask32(gateway_secret, &salt16);
    let mac = vault_mac8(gateway_secret, &salt16, ep_secret);
    let mut out = [0u8; 64];
    out[0..8].copy_from_slice(VAULT_MAGIC);
    out[8..24].copy_from_slice(&salt16);
    for i in 0..32 {
        out[24 + i] = ep_secret[i] ^ mask[i];
    }
    out[56..64].copy_from_slice(&mac);
    Ok(out)
}

pub fn unseal_episode_vault(vault_bytes: &[u8], gateway_secret: &str) -> Result<[u8; 32], String> {
    if vault_bytes.len() != 64 || &vault_bytes[0..8] != VAULT_MAGIC {
        return Err("Invalid BNKV2 vault envelope".to_string());
    }
    let mut salt16 = [0u8; 16];
    salt16.copy_from_slice(&vault_bytes[8..24]);
    let mask = vault_mask32(gateway_secret, &salt16);
    let mut ep = [0u8; 32];
    for i in 0..32 {
        ep[i] = vault_bytes[24 + i] ^ mask[i];
    }
    let expected = vault_mac8(gateway_secret, &salt16, &ep);
    if &vault_bytes[56..64] != expected {
        return Err("BNKV2 vault MAC mismatch".to_string());
    }
    Ok(ep)
}

fn camouflage_stream_dir(
    stream_dir: &Path,
    key_uri: &str,
    ep_secret: Option<&[u8; 32]>,
) -> Result<usize, String> {
    let mut rand4 = [0u8; 4];
    getrandom::fill(&mut rand4).map_err(|e| format!("CSPRNG failed: {e}"))?;
    let shash = hex::encode(rand4);
    let mut count = 0usize;

    // 1. init.mp4 -> hdr.bin (BNKS1/v2 scrambled so no ftyp header leaks)
    let init_path = stream_dir.join("init.mp4");
    if init_path.exists() {
        let raw = std::fs::read(&init_path)
            .map_err(|e| format!("Failed reading {}: {e}", init_path.display()))?;
        let env = match ep_secret {
            Some(sec) => scramble_segment_bnks2(&raw, sec)?,
            None => scramble_segment_bnks1(&raw)?,
        };
        let dst = stream_dir.join("hdr.bin");
        std::fs::write(&dst, env)
            .map_err(|e| format!("Failed writing {}: {e}", dst.display()))?;
        let _ = std::fs::remove_file(&init_path);
        count += 1;
    }

    // 2. seg_XXX.m4s -> chk_<shash>_XXX.bin
    let mut seg_files = Vec::new();
    for entry in std::fs::read_dir(stream_dir)
        .map_err(|e| format!("Failed reading {}: {e}", stream_dir.display()))?
        .flatten()
    {
        let p = entry.path();
        if p.is_file()
            && p.extension()
                .and_then(|e| e.to_str())
                .map(|s| s.eq_ignore_ascii_case("m4s"))
                .unwrap_or(false)
        {
            seg_files.push(p);
        }
    }
    seg_files.sort();

    let mut rename_map = HashMap::with_capacity(seg_files.len());
    for seg_path in &seg_files {
        let orig = seg_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let stem = seg_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("000");
        let suffix = stem.strip_prefix("seg_").unwrap_or(stem);
        let new_name = format!("chk_{shash}_{suffix}.bin");
        let raw = std::fs::read(seg_path)
            .map_err(|e| format!("Failed reading {}: {e}", seg_path.display()))?;
        let env = match ep_secret {
            Some(sec) => scramble_segment_bnks2(&raw, sec)?,
            None => scramble_segment_bnks1(&raw)?,
        };
        let dst = stream_dir.join(&new_name);
        std::fs::write(&dst, env)
            .map_err(|e| format!("Failed writing {}: {e}", dst.display()))?;
        let _ = std::fs::remove_file(seg_path);
        rename_map.insert(orig, new_name);
        count += 1;
    }

    // 3. playlist.m3u8 -> encrypted index.bin
    let pl_path = stream_dir.join("playlist.m3u8");
    if pl_path.exists() {
        let orig_txt = std::fs::read_to_string(&pl_path)
            .map_err(|e| format!("Failed reading {}: {e}", pl_path.display()))?;
        let mut rewritten = Vec::new();
        for line in orig_txt.lines() {
            if line.starts_with("#EXT-X-MAP:") {
                rewritten.push("#EXT-X-MAP:URI=\"hdr.bin\"".to_string());
            } else if line.starts_with("#EXT-X-KEY:") {
                let mut fixed = line.to_string();
                if let Some(u_start) = fixed.find("URI=\"") {
                    let after = &fixed[u_start + 5..];
                    if let Some(u_end) = after.find('"') {
                        let tail = &after[u_end + 1..];
                        fixed = format!("{}URI=\"{key_uri}\"{tail}", &fixed[..u_start]);
                    }
                }
                rewritten.push(fixed);
            } else if !line.starts_with('#') {
                let trimmed = line.trim();
                if let Some(mapped) = rename_map.get(trimmed) {
                    rewritten.push(mapped.clone());
                } else {
                    rewritten.push(trimmed.to_string());
                }
            } else {
                rewritten.push(line.to_string());
            }
        }
        let mut pl_body = rewritten.join("\n");
        pl_body.push('\n');
        let enc = match ep_secret {
            Some(sec) => encrypt_manifest_bnkm2(&pl_body, sec)?,
            None => encrypt_manifest_bnkm1(&pl_body)?,
        };
        let idx_path = stream_dir.join("index.bin");
        std::fs::write(&idx_path, enc)
            .map_err(|e| format!("Failed writing {}: {e}", idx_path.display()))?;
        let _ = std::fs::remove_file(&pl_path);
        count += 1;
    }

    Ok(count)
}

/// Converts an encrypted fMP4 HLS directory into full Stealth Anti-IDM layout (zero `.m3u8`/`.mp4`/`.m4s`/`.key`).
#[cfg(test)]
#[allow(dead_code)]
pub fn apply_stealth_camouflage(
    out_root: &Path,
    real_key: &[u8; 16],
    custom_key_url: &str,
    videos: &mut [OutputVideoMeta],
    audios: &mut [OutputAudioMeta],
    subs: &mut [OutputSubtitleMeta],
) -> Result<usize, String> {
    apply_stealth_camouflage_ex(out_root, real_key, custom_key_url, videos, audios, subs, None)
}

pub fn apply_stealth_camouflage_ex(
    out_root: &Path,
    real_key: &[u8; 16],
    custom_key_url: &str,
    videos: &mut [OutputVideoMeta],
    audios: &mut [OutputAudioMeta],
    subs: &mut [OutputSubtitleMeta],
    dynamic_secret: Option<(&[u8; 32], &str)>,
) -> Result<usize, String> {
    let mut total = 0usize;
    let ep_secret_opt = dynamic_secret.map(|(s, _)| s);

    // Wrap AES-128 content key into 48-byte key.bin and remove plaintext enc.key
    let wrapped = match ep_secret_opt {
        Some(sec) => wrap_key_bnkk2(real_key, sec)?,
        None => wrap_key_bnkk1(real_key)?,
    };
    let key_bin_path = out_root.join("key.bin");
    std::fs::write(&key_bin_path, wrapped)
        .map_err(|e| format!("Failed writing key.bin: {e}"))?;
    let _ = std::fs::remove_file(out_root.join("enc.key"));
    total += 1;

    // Optional BNKV2 vault.bin sealing the per-episode secret for the Key Gateway
    if let Some((ep_sec, gw_secret)) = dynamic_secret {
        let vault = seal_episode_vault(ep_sec, gw_secret)?;
        let vp = out_root.join("vault.bin");
        std::fs::write(&vp, vault).map_err(|e| format!("Failed writing vault.bin: {e}"))?;
        total += 1;
    }

    let key_uri = if custom_key_url.trim().is_empty() {
        "../key.bin"
    } else {
        custom_key_url.trim()
    };

    for v in videos.iter_mut() {
        let dir = out_root.join(&v.id);
        total += camouflage_stream_dir(&dir, key_uri, ep_secret_opt)?;
        v.playlist = format!("{}/index.bin", v.id);
    }

    for a in audios.iter_mut() {
        let dir = out_root.join(&a.id);
        total += camouflage_stream_dir(&dir, key_uri, ep_secret_opt)?;
        a.playlist = format!("{}/index.bin", a.id);
    }

    for s in subs.iter_mut() {
        let pl_path = out_root.join(&s.playlist);
        if pl_path.exists() {
            let txt = std::fs::read_to_string(&pl_path)
                .map_err(|e| format!("Failed reading {}: {e}", pl_path.display()))?;
            let enc = match ep_secret_opt {
                Some(sec) => encrypt_manifest_bnkm2(&txt, sec)?,
                None => encrypt_manifest_bnkm1(&txt)?,
            };
            let idx_path = out_root.join("subtitles").join(&s.id).join("index.bin");
            std::fs::write(&idx_path, enc)
                .map_err(|e| format!("Failed writing {}: {e}", idx_path.display()))?;
            let _ = std::fs::remove_file(&pl_path);
            s.playlist = format!("subtitles/{}/index.bin", s.id);
            total += 1;
        }
    }

    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bnkm1_manifest_roundtrip_and_tamper_reject() {
        let pl = "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-MAP:URI=\"hdr.bin\"\nchk_a1b2c3d4_000.bin\n";
        let wire = encrypt_manifest_bnkm1(pl).expect("encrypt");
        assert!(wire.starts_with("BNKM1."));
        assert!(!wire.contains("#EXTM3U"));
        let dec = decrypt_manifest_bnkm1(&wire).expect("decrypt");
        assert_eq!(dec, pl);

        let mut chars: Vec<char> = wire.chars().collect();
        let last = chars.len() - 1;
        chars[last] = if chars[last] == 'A' { 'B' } else { 'A' };
        let tampered: String = chars.into_iter().collect();
        assert!(decrypt_manifest_bnkm1(&tampered).is_err());
    }

    #[test]
    fn bnkk1_key_wrap_roundtrip_and_tamper_reject() {
        let cek = [0x10u8, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x01];
        let wrapped = wrap_key_bnkk1(&cek).expect("wrap");
        assert_eq!(wrapped.len(), 48);
        assert_eq!(&wrapped[..5], b"BNKK1");
        let unwrapped = unwrap_key_bnkk1(&wrapped).expect("unwrap");
        assert_eq!(unwrapped, cek);

        let mut bad = wrapped;
        bad[30] ^= 0xff;
        assert!(unwrap_key_bnkk1(&bad).is_err());
    }

    #[test]
    fn bnks1_segment_scramble_roundtrip() {
        let mut payload = vec![0u8; 128];
        payload[4..8].copy_from_slice(b"ftyp");
        for i in 8..128 {
            payload[i] = (i & 0xff) as u8;
        }
        let env = scramble_segment_bnks1(&payload).expect("scramble");
        assert_eq!(env.len(), payload.len() + 12);
        assert_eq!(&env[..5], b"BNKS1");
        assert_ne!(&env[16..20], b"ftyp");
        let plain = unscramble_segment_bnks1(&env).expect("unscramble");
        assert_eq!(plain, payload);
    }

    #[test]
    fn bnkv2_vault_and_bnkm2_dynamic_secret_roundtrip() {
        let mut ep_secret = [0u8; 32];
        for i in 0..32 {
            ep_secret[i] = (i * 7 + 3) as u8;
        }
        let gw_secret = "Test_Gateway_Master_Secret_XYZ";
        let vault = seal_episode_vault(&ep_secret, gw_secret).expect("seal");
        assert_eq!(vault.len(), 64);
        assert_eq!(&vault[..6], b"BNKV2\x01");
        let opened = unseal_episode_vault(&vault, gw_secret).expect("unseal");
        assert_eq!(opened, ep_secret);
        assert!(unseal_episode_vault(&vault, "wrong-secret").is_err());

        let m = "#EXTM3U\n#EXT-X-VERSION:7\nstream_0/index.bin\n";
        let wire = encrypt_manifest_bnkm2(m, &ep_secret).expect("bnkm2 enc");
        assert!(wire.starts_with("BNKM2."));
        assert_eq!(decrypt_manifest_bnkm2(&wire, &ep_secret).expect("bnkm2 dec"), m);
        assert!(decrypt_manifest_bnkm1(&wire).is_err());

        let cek = [0x42u8; 16];
        let wk = wrap_key_bnkk2(&cek, &ep_secret).expect("wrap v2");
        assert_eq!(&wk[..6], b"BNKK1\x02");
        assert_eq!(unwrap_key_bnkk2(&wk, &ep_secret).expect("unwrap v2"), cek);
        assert!(unwrap_key_bnkk1(&wk).is_err());

        let seg = b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom";
        let env = scramble_segment_bnks2(seg, &ep_secret).expect("scr v2");
        assert_eq!(&env[..6], b"BNKS1\x02");
        assert_eq!(unscramble_segment_bnks2(&env, &ep_secret).expect("unscr v2"), seg);
    }
}
