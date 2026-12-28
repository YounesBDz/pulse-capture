//! Live system & recording telemetry (CPU, GPU adapter, disk free space, capture FPS).

use std::path::Path;

use serde::Serialize;
use sysinfo::{Disks, System};

#[cfg(windows)]
use crate::d3d11::D3d11Context;
#[cfg(all(windows, target_arch = "x86_64"))]
use crate::d3d11::GpuVendor;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuStatus {
    pub name: String,
    pub vram_mb: u64,
    pub nvenc_available: bool,
    pub zero_copy_ready: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemTelemetry {
    pub cpu_percent: f32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub gpu_name: String,
    pub gpu_vram_mb: u64,
    pub nvenc_available: bool,
    pub disk_free_gb: f64,
    pub disk_total_gb: f64,
    pub live_fps: f32,
    pub recording: bool,
    pub paused: bool,
    pub replay_active: bool,
    pub replay_buffered_sec: f64,
    pub elapsed_sec: f64,
    pub host_bytes_zero_copy: u64,
}

pub struct TelemetryCollector {
    sys: Option<System>,
    disks: Option<Disks>,
    gpu: GpuStatus,
}

impl TelemetryCollector {
    pub fn new() -> Self {
        let mut sys = System::new_all().ok();
        if let Some(ref mut s) = sys {
            s.refresh_cpu_usage();
        }
        let disks = Disks::new_with_refreshed_list().ok();
        let gpu = detect_gpu();
        Self { sys, disks, gpu }
    }

    /// Instant non-blocking constructor for UI startup: avoids synchronous GPU/NVENC probing so
    /// the window always opens first while hardware detection runs in a background thread.
    pub fn new_fast() -> Self {
        let mut sys = System::new().ok();
        if let Some(ref mut s) = sys {
            s.refresh_cpu_usage();
            s.refresh_memory();
        }
        let disks = Disks::new_with_refreshed_list().ok();
        let gpu = GpuStatus {
            name: "Detecting GPU (Software H.264 Ready)...".into(),
            vram_mb: 0,
            nvenc_available: false,
            zero_copy_ready: false,
        };
        Self { sys, disks, gpu }
    }

    pub fn set_gpu_status(&mut self, gpu: GpuStatus) {
        self.gpu = gpu;
    }

    pub fn gpu_status(&self) -> GpuStatus {
        self.gpu.clone()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sample(
        &mut self,
        output_dir: &str,
        live_fps: f32,
        recording: bool,
        paused: bool,
        replay_active: bool,
        replay_buffered_sec: f64,
        elapsed_sec: f64,
        host_bytes_zero_copy: u64,
    ) -> SystemTelemetry {
        let (cpu_percent, ram_used_gb, ram_total_gb) = if let Some(ref mut sys) = self.sys {
            sys.refresh_cpu_usage();
            sys.refresh_memory();
            (
                sys.global_cpu_usage(),
                sys.used_memory() as f32 / (1024.0 * 1024.0 * 1024.0),
                sys.total_memory() as f32 / (1024.0 * 1024.0 * 1024.0),
            )
        } else {
            (0.0, 0.0, 0.0)
        };

        let (disk_free_gb, disk_total_gb) = if let Some(ref mut disks) = self.disks {
            disks.refresh(true);
            disk_space_for_path(disks, Path::new(output_dir))
        } else {
            (0.0, 0.0)
        };

        SystemTelemetry {
            cpu_percent: (cpu_percent * 10.0).round() / 10.0,
            ram_used_gb: (ram_used_gb * 10.0).round() / 10.0,
            ram_total_gb: (ram_total_gb * 10.0).round() / 10.0,
            gpu_name: self.gpu.name.clone(),
            gpu_vram_mb: self.gpu.vram_mb,
            nvenc_available: self.gpu.nvenc_available,
            disk_free_gb: (disk_free_gb * 10.0).round() / 10.0,
            disk_total_gb: (disk_total_gb * 10.0).round() / 10.0,
            live_fps: (live_fps * 10.0).round() / 10.0,
            recording,
            paused,
            replay_active,
            replay_buffered_sec: (replay_buffered_sec * 10.0).round() / 10.0,
            elapsed_sec,
            host_bytes_zero_copy,
        }
    }
}

impl Default for TelemetryCollector {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(windows)]
pub fn detect_gpu() -> GpuStatus {
    let hw_disabled = crate::encoder::hw_encoders_disabled();
    let probed = std::panic::catch_unwind(|| {
        if hw_disabled {
            return GpuStatus {
                name: "Software H.264 Mode (Hardware Encoders Disabled)".into(),
                vram_mb: 0,
                nvenc_available: false,
                zero_copy_ready: false,
            };
        }
        match D3d11Context::create_best() {
            Ok(ctx) => {
                #[cfg(target_arch = "x86_64")]
                let nvenc_ok = ctx.adapter_info.vendor == GpuVendor::Nvidia
                    && std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        ctx.to_nvenc_device().is_ok()
                    }))
                    .unwrap_or(false);
                #[cfg(not(target_arch = "x86_64"))]
                let nvenc_ok = false;

                GpuStatus {
                    name: ctx.adapter_info.name,
                    vram_mb: ctx.adapter_info.dedicated_vram_mb,
                    nvenc_available: nvenc_ok,
                    zero_copy_ready: nvenc_ok,
                }
            }
            Err(_) => GpuStatus {
                name: "Standard Windows Graphics (Software H.264)".into(),
                vram_mb: 0,
                nvenc_available: false,
                zero_copy_ready: false,
            },
        }
    });

    probed.unwrap_or_else(|_| GpuStatus {
        name: "Standard Windows Graphics (Software H.264 Fallback)".into(),
        vram_mb: 0,
        nvenc_available: false,
        zero_copy_ready: false,
    })
}

#[cfg(target_os = "macos")]
pub fn detect_gpu() -> GpuStatus {
    let name = std::process::Command::new("system_profiler")
        .args(["SPDisplaysDataType"])
        .output()
        .ok()
        .and_then(|out| {
            let txt = String::from_utf8_lossy(&out.stdout);
            txt.lines()
                .find(|l| l.trim_start().starts_with("Chipset Model:"))
                .and_then(|l| l.split(':').nth(1))
                .map(|s| s.trim().to_string())
        })
        .unwrap_or_else(|| "Apple VideoToolbox GPU".into());
    GpuStatus {
        name,
        vram_mb: 0,
        nvenc_available: false,
        zero_copy_ready: true,
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn detect_gpu() -> GpuStatus {
    let name = std::process::Command::new("lspci")
        .output()
        .ok()
        .and_then(|out| {
            let txt = String::from_utf8_lossy(&out.stdout);
            txt.lines()
                .find(|l| {
                    l.contains("VGA compatible controller")
                        || l.contains("3D controller")
                        || l.contains("Display controller")
                })
                .and_then(|l| l.split(':').nth(2))
                .map(|s| s.trim().to_string())
        })
        .unwrap_or_else(|| "Linux Display Graphics".into());
    GpuStatus {
        name,
        vram_mb: 0,
        nvenc_available: false,
        zero_copy_ready: false,
    }
}

fn disk_space_for_path(disks: &Disks, path: &Path) -> (f64, f64) {
    let target = path.to_string_lossy().to_ascii_lowercase();
    let mut best: Option<(usize, u64, u64)> = None;
    for disk in disks.iter() {
        let mount = disk.mount_point().to_string_lossy().to_ascii_lowercase();
        if target.starts_with(&mount) || best.is_none() {
            let score = if target.starts_with(&mount) {
                mount.len()
            } else {
                0
            };
            if best.map(|b| score >= b.0).unwrap_or(true) {
                best = Some((score, disk.available_space(), disk.total_space()));
            }
        }
    }
    match best {
        Some((_, avail, total)) => (
            avail as f64 / (1024.0 * 1024.0 * 1024.0),
            total as f64 / (1024.0 * 1024.0 * 1024.0),
        ),
        None => (0.0, 0.0),
    }
}
