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

    // DXGI enumeration is best-effort (a headless/RDP session can lack it),
    // but "unknown GPU" on every record is a silent gap — log why, so the
    // export can tell a missing GPU from a genuinely unknown one.
    let (gpu_name, gpu_vram_total_mb) = match dxgi_vram::list_adapters() {
        Ok(adapters) => {
            let count = adapters.len();
            match adapters.into_iter().find(|a| a.index == adapter_index) {
                Some(a) => (a.name, a.dedicated_vram_mb),
                None => {
                    crate::error_log::record(
                        crate::error_log::LogLevel::Warn,
                        "hardware",
                        format!(
                            "adapter index {adapter_index} isn't among the {count} DXGI adapters — recording \"unknown GPU\""
                        ),
                    );
                    ("unknown GPU".into(), 0.0)
                }
            }
        }
        Err(e) => {
            crate::error_log::record(
                crate::error_log::LogLevel::Warn,
                "hardware",
                format!("GPU adapter enumeration failed ({e:#}) — recording \"unknown GPU\""),
            );
            ("unknown GPU".into(), 0.0)
        }
    };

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

#[cfg(test)]
mod tests {
    use super::probe;

    /// A GPU that can't be identified must say so in the error log, not just
    /// stamp "unknown GPU" on every record with no explanation. Index 999 is
    /// never a real adapter, so the record happens whether DXGI enumeration
    /// works (the index isn't among the adapters) or fails (enumeration
    /// failed) — both branches log, and both name the fallback.
    #[test]
    fn probing_an_unknown_adapter_logs_why() {
        let dir = tempfile::tempdir().expect("tempdir");
        let _guard = crate::error_log::isolate_for_test(&dir);

        let info = probe(999);
        assert_eq!(info.gpu_name, "unknown GPU");

        let log = std::fs::read_to_string(dir.path().join("vicebench-error-log.txt"))
            .expect("the record must have landed");
        assert!(log.contains("unknown GPU"), "unexpected log: {log}");
    }
}
