//! GPU adapter enumeration and VRAM use, read through DXGI — the same
//! public, documented interface Task Manager's "Dedicated GPU memory"
//! graph uses. This never touches the target process; it is a system-wide
//! query of the memory segment, which is what every lightweight overlay
//! (not instrumenting the renderer itself) reports as "VRAM used".
//!
//! `DXGI_QUERY_VIDEO_MEMORY_INFO::CurrentUsage` is the real committed
//! total for that segment across every process, not just the title, so a
//! heavy background process (a browser, a second game) will show up here
//! too. The dashboard labels the number accordingly.

use anyhow::{Context, Result, bail};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_DESC1, DXGI_ERROR_NOT_FOUND, DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
    DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter3, IDXGIFactory1,
};
use windows::core::Interface;

#[derive(Clone, Debug)]
pub struct AdapterInfo {
    pub index: u32,
    pub name: String,
    /// Not read anywhere yet — would let a future version tell an AMD/
    /// Nvidia/Intel adapter apart without string-matching `name`.
    #[allow(dead_code)]
    pub vendor_id: u32,
    pub dedicated_vram_mb: f64,
    /// Not read anywhere yet — would let a run record match an adapter
    /// across reboots even if its DXGI enumeration index changes.
    #[allow(dead_code)]
    pub luid: (u32, i32),
}

fn adapter_name(desc: &DXGI_ADAPTER_DESC1) -> String {
    let len = desc
        .Description
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(desc.Description.len());
    String::from_utf16_lossy(&desc.Description[..len])
}

/// Every adapter DXGI reports, largest dedicated VRAM first. Software and
/// remote adapters (the "Microsoft Basic Render Driver" kind) are kept in
/// the list but sort last, since dedicated VRAM is reported as ~0 for them.
pub fn list_adapters() -> Result<Vec<AdapterInfo>> {
    // SAFETY: standard DXGI factory creation; the returned factory is a
    // regular COM interface, released (its ref count dropped) when it
    // goes out of scope like any other `windows`-crate interface.
    let factory: IDXGIFactory1 =
        unsafe { CreateDXGIFactory1() }.context("CreateDXGIFactory1 failed")?;
    let mut adapters = Vec::new();
    for index in 0.. {
        let adapter = unsafe { factory.EnumAdapters1(index) };
        let adapter = match adapter {
            Ok(adapter) => adapter,
            Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(e) => return Err(e).context("IDXGIFactory1::EnumAdapters1 failed"),
        };
        let desc = unsafe { adapter.GetDesc1() }.context("IDXGIAdapter1::GetDesc1 failed")?;
        adapters.push(AdapterInfo {
            index,
            name: adapter_name(&desc),
            vendor_id: desc.VendorId,
            dedicated_vram_mb: desc.DedicatedVideoMemory as f64 / (1024.0 * 1024.0),
            luid: (desc.AdapterLuid.LowPart, desc.AdapterLuid.HighPart),
        });
    }
    adapters.sort_by(|a, b| {
        b.dedicated_vram_mb
            .partial_cmp(&a.dedicated_vram_mb)
            .unwrap()
    });
    Ok(adapters)
}

pub struct VramMonitor {
    adapter: IDXGIAdapter3,
    /// Not read back anywhere yet — `hardware::probe` gets the adapter name
    /// from its own separate `list_adapters()` call instead of this one.
    /// Kept so a future "which GPU is this actually watching?" confirmation
    /// doesn't need a second enumeration to answer it.
    #[allow(dead_code)]
    pub info: AdapterInfo,
}

impl VramMonitor {
    /// Opens the adapter at this DXGI index (from [`list_adapters`]) for
    /// repeated, cheap memory queries.
    pub fn open(index: u32) -> Result<Self> {
        let factory: IDXGIFactory1 =
            unsafe { CreateDXGIFactory1() }.context("CreateDXGIFactory1 failed")?;
        let adapter1 =
            unsafe { factory.EnumAdapters1(index) }.context("adapter index not found")?;
        let desc = unsafe { adapter1.GetDesc1() }.context("GetDesc1 failed")?;
        let adapter: IDXGIAdapter3 = adapter1
            .cast()
            .context("this adapter does not support IDXGIAdapter3 (pre-Windows 10 driver?)")?;
        Ok(Self {
            adapter,
            info: AdapterInfo {
                index,
                name: adapter_name(&desc),
                vendor_id: desc.VendorId,
                dedicated_vram_mb: desc.DedicatedVideoMemory as f64 / (1024.0 * 1024.0),
                luid: (desc.AdapterLuid.LowPart, desc.AdapterLuid.HighPart),
            },
        })
    }

    /// Opens whichever adapter has the most dedicated VRAM — a reasonable
    /// default on a single-GPU machine, overridable in App Settings.
    pub fn open_default() -> Result<Self> {
        let adapters = list_adapters()?;
        let Some(best) = adapters.into_iter().next() else {
            bail!("no DXGI adapters found");
        };
        Self::open(best.index)
    }

    /// Current committed usage and the driver's budget for the local
    /// (on-die/dedicated) memory segment, in megabytes.
    pub fn poll(&self) -> Result<VramSample> {
        // SAFETY: `info` is a plain-old-data struct DXGI fills in; zeroing
        // it first is the standard, documented way to prepare an
        // out-parameter like this one before the call.
        let mut info: DXGI_QUERY_VIDEO_MEMORY_INFO = unsafe { std::mem::zeroed() };
        unsafe {
            self.adapter
                .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
        }
        .context("QueryVideoMemoryInfo failed")?;
        Ok(VramSample {
            used_mb: info.CurrentUsage as f64 / (1024.0 * 1024.0),
            budget_mb: info.Budget as f64 / (1024.0 * 1024.0),
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct VramSample {
    pub used_mb: f64,
    /// Not shown anywhere yet — reserved for a future per-card VRAM budget
    /// line in the dashboard; this is exactly the number such a line would
    /// need.
    #[allow(dead_code)]
    pub budget_mb: f64,
}
