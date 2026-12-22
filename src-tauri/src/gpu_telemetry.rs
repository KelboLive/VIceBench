//! NVIDIA-only GPU telemetry beyond VRAM: utilization, power draw, core/
//! memory clock speeds and temperature, read through NVML (`nvml-wrapper`,
//! which dynamically loads `nvml.dll` at runtime — the library every
//! NVIDIA driver ships, no separate SDK download). AMD (ADLX) and Intel
//! (IGCL) are an explicit follow-up, not covered here; [`GpuTelemetry`]'s
//! field names are deliberately vendor-neutral (`util_percent`, not
//! `nvidia_util_percent`) so those backends can fill the same shape later.
//!
//! **Needs real-hardware validation.** There is no NVIDIA GPU available to
//! test this module against; it's only verified to compile, pass clippy,
//! and degrade every field to `None` when NVML isn't present, the adapter
//! isn't NVIDIA, or a query fails — never to produce correct numbers on
//! real hardware. Same degrade-to-unavailable contract as
//! [`crate::dxgi_vram::VramMonitor`]'s `valid` flag and
//! [`crate::presentmon`]'s graceful-unavailable handling.

use nvml_wrapper::{
    Device, Nvml,
    enum_wrappers::device::{Clock, TemperatureSensor},
};
use serde::{Deserialize, Serialize};

/// One poll's worth of NVIDIA GPU telemetry. Every field degrades to `None`
/// independently (see [`GpuTelemetryMonitor::poll`]) — a card that doesn't
/// expose power draw, say, still reports its utilization and temperature.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GpuTelemetry {
    pub util_percent: Option<f32>,
    pub power_watts: Option<f32>,
    pub core_clock_mhz: Option<u32>,
    pub mem_clock_mhz: Option<u32>,
    pub temp_c: Option<f32>,
}

/// Reads every field off one [`Device`], each independently degrading to
/// `None` on its own query failure rather than one failure blanking the rest.
fn sample(device: &Device<'_>) -> GpuTelemetry {
    GpuTelemetry {
        util_percent: device.utilization_rates().ok().map(|u| u.gpu as f32),
        // NVML reports power in milliwatts.
        power_watts: device.power_usage().ok().map(|mw| mw as f32 / 1000.0),
        core_clock_mhz: device.clock_info(Clock::Graphics).ok(),
        mem_clock_mhz: device.clock_info(Clock::Memory).ok(),
        temp_c: device
            .temperature(TemperatureSensor::Gpu)
            .ok()
            .map(|t| t as f32),
    }
}

/// Lazily-opened, cached NVML handle plus the device index to poll. NVML is
/// a process-wide driver session underneath (not a per-call init), so this
/// mirrors [`crate::dxgi_vram::VramMonitor`]'s open-once-reuse-every-tick
/// shape rather than reinitializing on every poll.
///
/// Note: `index` is NVML's own device enumeration, which is NOT guaranteed
/// to match DXGI's adapter index (the one the VRAM monitor and App Settings'
/// adapter picker use) on a multi-GPU machine. Only index 0 — the common
/// single-GPU case — is wired up today; per-adapter selection for NVML is
/// out of scope for this change.
pub struct GpuTelemetryMonitor {
    nvml: Nvml,
    index: u32,
}

impl GpuTelemetryMonitor {
    /// Opens NVML and confirms `index` resolves to a device. `None` on any
    /// non-NVIDIA machine, a machine with no NVIDIA driver/NVML present, or
    /// an index NVML doesn't recognize — the caller then reports every GPU
    /// telemetry field as unavailable instead of failing the run.
    pub fn open(index: u32) -> Option<Self> {
        let nvml = Nvml::init().ok()?;
        // Confirmed once at open, not just assumed: an index DXGI enumerated
        // that NVML can't see should degrade to "unavailable" here, not panic
        // on the first poll.
        nvml.device_by_index(index).ok()?;
        Some(Self { nvml, index })
    }

    /// The default (single-GPU) open: NVML device 0. See the `index` note on
    /// [`Self`] for why this doesn't thread through the DXGI adapter index.
    pub fn open_default() -> Option<Self> {
        Self::open(0)
    }

    /// This tick's NVIDIA telemetry, or every field `None` if the device
    /// can no longer be resolved (driver unload, GPU reset) — a transient
    /// failure here never panics or kills the monitor.
    pub fn poll(&self) -> GpuTelemetry {
        match self.nvml.device_by_index(self.index) {
            Ok(device) => sample(&device),
            Err(_) => GpuTelemetry::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GpuTelemetry, GpuTelemetryMonitor};

    /// A default/degraded reading reports every field unavailable, never a
    /// plausible-looking zero.
    #[test]
    fn default_telemetry_is_fully_unavailable() {
        let t = GpuTelemetry::default();
        assert_eq!(t.util_percent, None);
        assert_eq!(t.power_watts, None);
        assert_eq!(t.core_clock_mhz, None);
        assert_eq!(t.mem_clock_mhz, None);
        assert_eq!(t.temp_c, None);
    }

    /// Real NVML can't be forced to exist in CI/dev sandboxes without an
    /// NVIDIA GPU, so this only asserts the graceful-degradation contract:
    /// opening never panics, and either comes back with a monitor whose
    /// polls are well-formed, or `None` on a machine with no NVIDIA driver.
    #[test]
    fn open_default_degrades_gracefully_without_nvidia_hardware() {
        match GpuTelemetryMonitor::open_default() {
            Some(monitor) => {
                let _ = monitor.poll();
            }
            None => eprintln!("skipping: no NVML/NVIDIA device on this machine"),
        }
    }
}
