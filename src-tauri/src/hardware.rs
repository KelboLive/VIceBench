//! A one-shot snapshot of the machine, taken once at startup (and again
//! on request) and stamped onto every run record so a result can always
//! be read back years later without guessing what it ran on.

use serde::{Deserialize, Serialize};
use sysinfo::System;

use crate::dxgi_vram;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HardwareInfo {
    pub cpu_name: String,
    pub logical_cores: usize,
    pub physical_cores: usize,
    pub ram_total_mb: f64,
    pub os: String,
    pub gpu_name: String,
    pub gpu_vram_total_mb: f64,
    pub tool_version: String,
}

pub fn probe(adapter_index: u32) -> HardwareInfo {
    let mut sys = System::new_all();
    sys.refresh_all();
    let cpu_name = sys
        .cpus()
        .first()
        .map(|c| c.brand().trim().to_string())
        .unwrap_or_else(|| "unknown CPU".into());
    let os = format!(
        "{} {}",
        System::name().unwrap_or_else(|| "Windows".into()),
        System::os_version().unwrap_or_default()
    );

    let (gpu_name, gpu_vram_total_mb) = dxgi_vram::list_adapters()
        .ok()
        .and_then(|adapters| adapters.into_iter().find(|a| a.index == adapter_index))
        .map(|a| (a.name, a.dedicated_vram_mb))
        .unwrap_or_else(|| ("unknown GPU".into(), 0.0));

    HardwareInfo {
        cpu_name,
        logical_cores: sys.cpus().len(),
        physical_cores: sys.physical_core_count().unwrap_or(sys.cpus().len()),
        ram_total_mb: sys.total_memory() as f64 / (1024.0 * 1024.0),
        os,
        gpu_name,
        gpu_vram_total_mb,
        tool_version: env!("CARGO_PKG_VERSION").to_string(),
    }
}
