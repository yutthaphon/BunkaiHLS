use crate::settings::no_window_tokio;
use serde::{Deserialize, Serialize};
use std::process::Stdio;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuStats {
    pub available: bool,
    pub name: String,
    pub vram_used_mb: u64,
    pub vram_total_mb: u64,
    pub gpu_util_percent: u32,
    pub enc_util_percent: u32,
    pub temp_c: u32,
    pub driver_version: String,
}

impl GpuStats {
    fn unavailable() -> Self {
        Self {
            available: false,
            name: "No NVIDIA GPU detected".to_string(),
            vram_used_mb: 0,
            vram_total_mb: 0,
            gpu_util_percent: 0,
            enc_util_percent: 0,
            temp_c: 0,
            driver_version: String::new(),
        }
    }
}

fn parse_num_u64(raw: &str) -> u64 {
    raw.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v.round() as u64)
        .unwrap_or(0)
}

fn parse_num_u32(raw: &str) -> u32 {
    parse_num_u64(raw) as u32
}

pub fn parse_nvidia_smi_csv(text: &str) -> Option<GpuStats> {
    let first_line = text.lines().next()?;
    let parts: Vec<&str> = first_line.split(',').map(|s| s.trim()).collect();
    if parts.len() < 7 {
        return None;
    }

    Some(GpuStats {
        available: true,
        name: parts[0].to_string(),
        vram_used_mb: parse_num_u64(parts[1]),
        vram_total_mb: parse_num_u64(parts[2]),
        gpu_util_percent: parse_num_u32(parts[3]),
        enc_util_percent: parse_num_u32(parts[4]),
        temp_c: parse_num_u32(parts[5]),
        driver_version: parts[6].to_string(),
    })
}

pub async fn query_gpu_stats() -> GpuStats {
    let output = no_window_tokio(
        tokio::process::Command::new("nvidia-smi")
            .args([
                "--query-gpu=name,memory.used,memory.total,utilization.gpu,utilization.encoder,temperature.gpu,driver_version",
                "--format=csv,noheader,nounits",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null()),
    )
    .output()
    .await;

    let Ok(out) = output else {
        return GpuStats::unavailable();
    };
    if !out.status.success() {
        return GpuStats::unavailable();
    }

    let text = String::from_utf8_lossy(&out.stdout);
    parse_nvidia_smi_csv(&text).unwrap_or_else(GpuStats::unavailable)
}

#[tauri::command]
pub async fn get_gpu_stats() -> Result<GpuStats, String> {
    Ok(query_gpu_stats().await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_float_temperature_from_nvidia_driver_621() {
        let csv = "NVIDIA GeForce RTX 4050 Laptop GPU, 128.5, 6141, 14, 32, 58.19, 621.47\n";
        let stats = parse_nvidia_smi_csv(csv).expect("should parse csv");
        assert!(stats.available);
        assert_eq!(stats.vram_used_mb, 129);
        assert_eq!(stats.vram_total_mb, 6141);
        assert_eq!(stats.gpu_util_percent, 14);
        assert_eq!(stats.enc_util_percent, 32);
        assert_eq!(stats.temp_c, 58);
        assert_eq!(stats.driver_version, "621.47");
    }
}
