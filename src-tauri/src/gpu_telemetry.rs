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
//!
//! On a multi-GPU machine, NVML's own device enumeration order isn't
//! guaranteed to match DXGI's adapter order (the one
//! [`crate::dxgi_vram::VramMonitor`] and App Settings' adapter picker use),
//! so [`GpuTelemetryMonitor::open_reconciled`] cross-references the two by
//! PCI vendor/device ID rather than assuming index 0 is "the same card" —
//! see its doc comment for the one case (two visually identical cards) this
//! can't disambiguate.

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
/// adapter picker use) on a multi-GPU machine — see [`Self::open_reconciled`],
/// which resolves this by PCI identity instead of assuming the indices line up.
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

    /// The bare single-GPU open: NVML device 0, with no attempt to
    /// reconcile against a DXGI adapter. Kept for callers (and tests) with
    /// no [`crate::dxgi_vram::AdapterInfo`] on hand; [`Self::open_reconciled`]
    /// is what `Monitor` actually calls.
    pub fn open_default() -> Option<Self> {
        Self::open(0)
    }

    /// Opens whichever NVML device's PCI vendor/device ID matches the
    /// DXGI-selected adapter's (`dxgi_vendor_id`/`dxgi_device_id`, from
    /// [`crate::dxgi_vram::AdapterInfo`]) — so GPU utilization/power/clock/
    /// temp telemetry comes from the same physical card VRAM monitoring and
    /// App Settings' adapter picker are using, not just "whatever NVML
    /// happens to enumerate first". Falls back to index 0 when no NVML
    /// device matches (non-NVIDIA primary adapter) or the match is
    /// ambiguous — see [`reconciled_nvml_index`]'s doc for when that
    /// happens — same as [`Self::open_default`] otherwise.
    pub fn open_reconciled(dxgi_vendor_id: u32, dxgi_device_id: u32) -> Option<Self> {
        let nvml = Nvml::init().ok()?;
        let index = reconciled_nvml_index(&nvml, dxgi_vendor_id, dxgi_device_id).unwrap_or(0);
        nvml.device_by_index(index).ok()?;
        Some(Self { nvml, index })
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

/// Does a DXGI adapter's PCI vendor+device ID match an NVML device's?
/// NVML's `pci_info().pci_device_id` packs vendor and device ID the same way
/// DXGI's `DXGI_ADAPTER_DESC1::VendorId`/`DeviceId` pair does — vendor in the
/// low 16 bits, device in the high 16 bits (NVIDIA's documented
/// `nvmlPciInfo_t::pciDeviceId` layout) — so repacking DXGI's pair the same
/// way and comparing is a real PCI chip-identity check, not a guess.
fn pci_ids_match(dxgi_vendor_id: u32, dxgi_device_id: u32, nvml_pci_device_id: u32) -> bool {
    let dxgi_packed = ((dxgi_device_id & 0xffff) << 16) | (dxgi_vendor_id & 0xffff);
    dxgi_packed == nvml_pci_device_id
}

/// The NVML device index whose PCI vendor/device ID matches the DXGI-selected
/// adapter's. `None` when no NVML device matches (the primary adapter isn't
/// NVIDIA, or PCI info is unavailable) or when more than one does.
///
/// The ambiguous case is real: `DXGI_ADAPTER_DESC1` exposes only vendor ID,
/// device ID, subsystem ID and revision — no PCI bus/device/domain location
/// — so on a machine with two identical NVIDIA cards, both NVML devices
/// match the same vendor/device ID and there is no honest way to tell which
/// one DXGI picked. Returning `None` there (so the caller falls back to
/// index 0) is preferred over silently guessing wrong.
fn reconciled_nvml_index(nvml: &Nvml, dxgi_vendor_id: u32, dxgi_device_id: u32) -> Option<u32> {
    let count = nvml.device_count().ok()?;
    let mut matches = (0..count).filter(|&i| {
        nvml.device_by_index(i)
            .and_then(|d| d.pci_info())
            .map(|pci| pci_ids_match(dxgi_vendor_id, dxgi_device_id, pci.pci_device_id))
            .unwrap_or(false)
    });
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

#[cfg(test)]
mod tests {
    use super::{GpuTelemetry, GpuTelemetryMonitor, pci_ids_match};

    /// A DXGI vendor/device pair and the NVML `pci_device_id` built from the
    /// documented layout (device in the high 16 bits, vendor in the low 16)
    /// must match.
    #[test]
    fn pci_ids_match_on_matching_vendor_and_device() {
        let dxgi_vendor_id = 0x10de; // NVIDIA
        let dxgi_device_id = 0x2684;
        let nvml_pci_device_id = (dxgi_device_id << 16) | dxgi_vendor_id;
        assert!(pci_ids_match(
            dxgi_vendor_id,
            dxgi_device_id,
            nvml_pci_device_id
        ));
    }

    /// A mismatched device ID (same vendor, different card model) must not
    /// match, even though the vendor half agrees.
    #[test]
    fn pci_ids_match_rejects_mismatched_device_id() {
        let dxgi_vendor_id = 0x10de;
        let dxgi_device_id = 0x2684;
        let other_device_id = 0x2704;
        let nvml_pci_device_id = (other_device_id << 16) | dxgi_vendor_id;
        assert!(!pci_ids_match(
            dxgi_vendor_id,
            dxgi_device_id,
            nvml_pci_device_id
        ));
    }

    /// A mismatched vendor ID (e.g. DXGI's selected adapter is actually
    /// AMD/Intel) must not match an NVML device that happens to share a
    /// device ID number space.
    #[test]
    fn pci_ids_match_rejects_mismatched_vendor_id() {
        let dxgi_vendor_id = 0x1002; // AMD
        let dxgi_device_id = 0x2684;
        let nvml_pci_device_id = (dxgi_device_id << 16) | 0x10de_u32;
        assert!(!pci_ids_match(
            dxgi_vendor_id,
            dxgi_device_id,
            nvml_pci_device_id
        ));
    }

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

    /// Same contract as `open_default_degrades_gracefully_without_nvidia_hardware`,
    /// for the reconciled open path: never panics, and comes back with a
    /// working monitor or `None` regardless of what (bogus, on this sandbox)
    /// PCI IDs are passed in.
    #[test]
    fn open_reconciled_degrades_gracefully_without_nvidia_hardware() {
        match GpuTelemetryMonitor::open_reconciled(0x10de, 0x2684) {
            Some(monitor) => {
                let _ = monitor.poll();
            }
            None => eprintln!("skipping: no NVML/NVIDIA device on this machine"),
        }
    }
}
