//! Direct3D 11 device creation on the NVIDIA adapter (Optimus-safe) and WinRT interop.

use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL,
    D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
    D3D11_VIDEO_PROCESSOR_CONTENT_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM,
    D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VPIV_DIMENSION_TEXTURE2D,
    D3D11_VPOV_DIMENSION_TEXTURE2D, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
    ID3D11Multithread, ID3D11Texture2D, ID3D11VideoContext, ID3D11VideoDevice,
    ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator, ID3D11VideoProcessorOutputView,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1,
};
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;
use windows_core::Interface;

use crate::error::{CaptureError, Result};

const PCI_VENDOR_NVIDIA: u32 = 0x10DE;
const PCI_VENDOR_AMD: u32 = 0x1002;
const PCI_VENDOR_INTEL: u32 = 0x8086;

/// GPU vendor classification for encoder backend selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    Other,
}

impl GpuVendor {
    pub fn from_pci_id(vendor_id: u32) -> Self {
        match vendor_id {
            PCI_VENDOR_NVIDIA => Self::Nvidia,
            PCI_VENDOR_AMD => Self::Amd,
            PCI_VENDOR_INTEL => Self::Intel,
            _ => Self::Other,
        }
    }
}

/// Information about a DXGI GPU adapter.
#[derive(Debug, Clone)]
pub struct AdapterInfo {
    pub name: String,
    pub vendor_id: u32,
    pub vendor: GpuVendor,
    pub device_id: u32,
    pub dedicated_vram_mb: u64,
}

/// Shared D3D11 device + immediate context + WinRT `IDirect3DDevice` wrapper.
#[derive(Clone)]
pub struct D3d11Context {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub winrt_device: IDirect3DDevice,
    pub adapter_info: AdapterInfo,
}

impl D3d11Context {
    /// Creates a multithread-protected D3D11 device on the best available GPU adapter:
    /// prefers NVIDIA (for zero-copy NVENC), then AMD, then Intel, then any hardware/default GPU.
    pub fn create_best() -> Result<Self> {
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1()? };

        let mut candidates: Vec<(u8, IDXGIAdapter1, AdapterInfo)> = Vec::new();
        let mut idx = 0u32;
        while let Ok(adapter) = unsafe { factory.EnumAdapters1(idx) } {
            idx += 1;
            let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
                continue;
            };
            let is_software = (desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32)) != 0;
            let name_len = desc
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(desc.Description.len());
            let name = String::from_utf16_lossy(&desc.Description[..name_len]);
            let vendor = GpuVendor::from_pci_id(desc.VendorId);
            let priority = match (is_software, vendor) {
                (false, GpuVendor::Nvidia) => 0,
                (false, GpuVendor::Amd) => 1,
                (false, GpuVendor::Intel) => 2,
                (false, GpuVendor::Other) => 3,
                (true, _) => 4,
            };
            let info = AdapterInfo {
                name,
                vendor_id: desc.VendorId,
                vendor,
                device_id: desc.DeviceId,
                dedicated_vram_mb: (desc.DedicatedVideoMemory as u64) / (1024 * 1024),
            };
            candidates.push((priority, adapter, info));
        }

        candidates.sort_by_key(|(prio, _, _)| *prio);

        for (_, adapter, info) in candidates {
            if let Ok(ctx) = Self::from_adapter(Some(&adapter), info) {
                return Ok(ctx);
            }
        }

        // Fallback 1: default D3D11 hardware device.
        let fallback_info = AdapterInfo {
            name: "Default Windows GPU".into(),
            vendor_id: 0,
            vendor: GpuVendor::Other,
            device_id: 0,
            dedicated_vram_mb: 0,
        };
        if let Ok(ctx) = Self::from_adapter(None, fallback_info) {
            return Ok(ctx);
        }

        // Ultimate fallback: Microsoft WARP software rasterizer so VMs / broken drivers never block.
        let warp_info = AdapterInfo {
            name: "Microsoft Basic Render Driver (WARP)".into(),
            vendor_id: 0x1414,
            vendor: GpuVendor::Other,
            device_id: 0x008C,
            dedicated_vram_mb: 0,
        };
        Self::from_adapter_with_driver_type(None, D3D_DRIVER_TYPE_WARP, warp_info)
    }

    /// Creates a multithread-protected D3D11 device specifically on an NVIDIA GPU adapter.
    pub fn create_nvidia() -> Result<Self> {
        let ctx = Self::create_best()?;
        if ctx.adapter_info.vendor == GpuVendor::Nvidia {
            Ok(ctx)
        } else {
            Err(CaptureError::NoNvidiaAdapter)
        }
    }

    fn from_adapter(adapter: Option<&IDXGIAdapter1>, adapter_info: AdapterInfo) -> Result<Self> {
        let driver_type = if adapter.is_some() {
            D3D_DRIVER_TYPE_UNKNOWN
        } else {
            D3D_DRIVER_TYPE_HARDWARE
        };
        Self::from_adapter_with_driver_type(adapter, driver_type, adapter_info)
    }

    fn from_adapter_with_driver_type(
        adapter: Option<&IDXGIAdapter1>,
        driver_type: windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE,
        adapter_info: AdapterInfo,
    ) -> Result<Self> {
        let feature_levels = [
            D3D_FEATURE_LEVEL_11_1,
            D3D_FEATURE_LEVEL_11_0,
            D3D_FEATURE_LEVEL_10_1,
            D3D_FEATURE_LEVEL_10_0,
        ];
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        let mut actual_level = D3D_FEATURE_LEVEL::default();

        // SAFETY: Valid DXGI adapter (or default hardware), BGRA support enabled for WGC.
        unsafe {
            D3D11CreateDevice(
                adapter
                    .map(|a| a.cast::<windows::Win32::Graphics::Dxgi::IDXGIAdapter>())
                    .transpose()?
                    .as_ref(),
                driver_type,
                windows::Win32::Foundation::HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut actual_level),
                Some(&mut context),
            )?;
        }

        let device = device.ok_or_else(|| {
            CaptureError::Pipeline("D3D11CreateDevice succeeded but returned null device".into())
        })?;
        let context = context.ok_or_else(|| {
            CaptureError::Pipeline("D3D11CreateDevice succeeded but returned null context".into())
        })?;

        // Enable multithread protection on the immediate context so WGC + encoder share it safely.
        let multithread: ID3D11Multithread = context.cast()?;
        // SAFETY: Valid `ID3D11Multithread` interface from the immediate context.
        unsafe {
            let _ = multithread.SetMultithreadProtected(true);
        }

        // Wrap `IDXGIDevice` as WinRT `IDirect3DDevice` for `Direct3D11CaptureFramePool`.
        let dxgi_device: IDXGIDevice = device.cast()?;
        // Request highest GPU scheduling priority so 99% GPU games don't starve 120 FPS capture/encode.
        unsafe {
            let _ = dxgi_device.SetGPUThreadPriority(7);
        }
        // SAFETY: Valid `IDXGIDevice` queried from our D3D11 device.
        let inspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)? };
        let winrt_device: IDirect3DDevice = inspectable.cast()?;

        Ok(Self {
            device,
            context,
            winrt_device,
            adapter_info,
        })
    }

    /// Wraps this device for `rusty_nvenc` zero-copy D3D11 encoding (x86_64 Windows only).
    #[cfg(target_arch = "x86_64")]
    pub fn to_nvenc_device(&self) -> Result<rusty_nvenc::D3d11Device> {
        // SAFETY: `self.device.as_raw()` is a live, multithreaded `ID3D11Device` on an NVIDIA GPU.
        // `rusty_nvenc::D3d11Device::from_raw` AddRefs it and releases its own reference on Drop.
        let nv_dev = unsafe { rusty_nvenc::D3d11Device::from_raw(self.device.as_raw())? };
        Ok(nv_dev)
    }
}

/// Computes even target dimensions from capture size and user resolution preset (`Native`, `1080p`, `720p`).
pub fn resolve_target_dimensions(src_w: u32, src_h: u32, preset: &str) -> (u32, u32) {
    let max_h = match preset {
        "1080p" => Some(1080u32),
        "720p" => Some(720u32),
        _ => None,
    };
    let (w, h) = match max_h {
        Some(target_h) if src_h > target_h && src_h > 0 => {
            let scaled_w = ((src_w as f64 * target_h as f64) / src_h as f64).round() as u32;
            (scaled_w, target_h)
        }
        _ => (src_w, src_h),
    };
    // H.264 requires even width/height >= 64.
    (((w / 2) * 2).max(64), ((h / 2) * 2).max(64))
}

/// Zero-copy D3D11 GPU hardware texture scaler (`ID3D11VideoProcessor`).
pub struct GpuTextureScaler {
    video_device: ID3D11VideoDevice,
    video_context: ID3D11VideoContext,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    output_tex: ID3D11Texture2D,
    output_view: ID3D11VideoProcessorOutputView,
}

impl GpuTextureScaler {
    /// Creates a GPU-only video processor scaling `src_w×src_h` BGRA textures to `dst_w×dst_h` BGRA.
    pub fn new(
        d3d: &D3d11Context,
        src_w: u32,
        src_h: u32,
        dst_w: u32,
        dst_h: u32,
        fps: u32,
    ) -> Result<Self> {
        let video_device: ID3D11VideoDevice = d3d.device.cast()?;
        let video_context: ID3D11VideoContext = d3d.context.cast()?;

        let content_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: DXGI_RATIONAL {
                Numerator: fps.max(1),
                Denominator: 1,
            },
            InputWidth: src_w,
            InputHeight: src_h,
            OutputFrameRate: DXGI_RATIONAL {
                Numerator: fps.max(1),
                Denominator: 1,
            },
            OutputWidth: dst_w,
            OutputHeight: dst_h,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };

        let enumerator = unsafe { video_device.CreateVideoProcessorEnumerator(&content_desc)? };
        let processor = unsafe { video_device.CreateVideoProcessor(&enumerator, 0)? };

        let tex_desc = D3D11_TEXTURE2D_DESC {
            Width: dst_w,
            Height: dst_h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut output_tex: Option<ID3D11Texture2D> = None;
        unsafe {
            d3d.device
                .CreateTexture2D(&tex_desc, None, Some(&mut output_tex))?;
        }
        let output_tex = output_tex.ok_or_else(|| {
            CaptureError::Pipeline("CreateTexture2D for GPU scaler returned null".into())
        })?;

        let out_view_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                Texture2D: windows::Win32::Graphics::Direct3D11::D3D11_TEX2D_VPOV { MipSlice: 0 },
            },
        };
        let mut output_view: Option<ID3D11VideoProcessorOutputView> = None;
        unsafe {
            video_device.CreateVideoProcessorOutputView(
                &output_tex,
                &enumerator,
                &out_view_desc,
                Some(&mut output_view),
            )?;
        }
        let output_view = output_view.ok_or_else(|| {
            CaptureError::Pipeline("CreateVideoProcessorOutputView returned null".into())
        })?;

        Ok(Self {
            video_device,
            video_context,
            enumerator,
            processor,
            output_tex,
            output_view,
        })
    }

    /// Scales `src` into the internal GPU target texture and returns a reference to it (zero CPU bytes).
    pub fn scale(&self, src: &ID3D11Texture2D) -> Result<&ID3D11Texture2D> {
        let in_view_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: windows::Win32::Graphics::Direct3D11::D3D11_TEX2D_VPIV {
                    MipSlice: 0,
                    ArraySlice: 0,
                },
            },
        };
        let mut in_view = None;
        unsafe {
            self.video_device.CreateVideoProcessorInputView(
                src,
                &self.enumerator,
                &in_view_desc,
                Some(&mut in_view),
            )?;
        }
        let mut streams = [D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: true.into(),
            pInputSurface: std::mem::ManuallyDrop::new(in_view),
            ..Default::default()
        }];
        let res = unsafe {
            self.video_context
                .VideoProcessorBlt(&self.processor, &self.output_view, 0, &streams)
        };
        // SAFETY: Always release the temporary `ID3D11VideoProcessorInputView` COM ref after Blt.
        unsafe {
            std::mem::ManuallyDrop::drop(&mut streams[0].pInputSurface);
        }
        res?;
        Ok(&self.output_tex)
    }
}

/// GPU-accelerated BGRA -> NV12 color converter using Direct3D 11 `ID3D11VideoProcessor`.
///
/// Eliminates 100% of CPU RGB->YUV pixel math on AMD AMF / Intel QSV / Media Foundation paths
/// and cuts staging readback bandwidth by 62.5% (1.5 bytes/px NV12 vs 4 bytes/px BGRA).
pub struct GpuNv12Converter {
    video_device: ID3D11VideoDevice,
    video_context: ID3D11VideoContext,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    output_tex: ID3D11Texture2D,
    output_view: ID3D11VideoProcessorOutputView,
}

impl GpuNv12Converter {
    pub fn new(d3d: &D3d11Context, width: u32, height: u32, fps: u32) -> Result<Self> {
        let video_device: ID3D11VideoDevice = d3d.device.cast()?;
        let video_context: ID3D11VideoContext = d3d.context.cast()?;

        let content_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: DXGI_RATIONAL {
                Numerator: fps.max(1),
                Denominator: 1,
            },
            InputWidth: width,
            InputHeight: height,
            OutputFrameRate: DXGI_RATIONAL {
                Numerator: fps.max(1),
                Denominator: 1,
            },
            OutputWidth: width,
            OutputHeight: height,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };

        let enumerator = unsafe { video_device.CreateVideoProcessorEnumerator(&content_desc)? };
        let processor = unsafe { video_device.CreateVideoProcessor(&enumerator, 0)? };

        let tex_desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut output_tex: Option<ID3D11Texture2D> = None;
        unsafe {
            d3d.device
                .CreateTexture2D(&tex_desc, None, Some(&mut output_tex))?;
        }
        let output_tex = output_tex.ok_or_else(|| {
            CaptureError::Pipeline("CreateTexture2D for GPU NV12 converter returned null".into())
        })?;

        let out_view_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                Texture2D: windows::Win32::Graphics::Direct3D11::D3D11_TEX2D_VPOV { MipSlice: 0 },
            },
        };
        let mut output_view: Option<ID3D11VideoProcessorOutputView> = None;
        unsafe {
            video_device.CreateVideoProcessorOutputView(
                &output_tex,
                &enumerator,
                &out_view_desc,
                Some(&mut output_view),
            )?;
        }
        let output_view = output_view.ok_or_else(|| {
            CaptureError::Pipeline("CreateVideoProcessorOutputView (NV12) returned null".into())
        })?;

        Ok(Self {
            video_device,
            video_context,
            enumerator,
            processor,
            output_tex,
            output_view,
        })
    }

    /// Converts a BGRA GPU texture to an NV12 GPU texture completely on GPU.
    pub fn convert(&self, src_bgra: &ID3D11Texture2D) -> Result<&ID3D11Texture2D> {
        let in_view_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: windows::Win32::Graphics::Direct3D11::D3D11_TEX2D_VPIV {
                    MipSlice: 0,
                    ArraySlice: 0,
                },
            },
        };
        let mut in_view = None;
        unsafe {
            self.video_device.CreateVideoProcessorInputView(
                src_bgra,
                &self.enumerator,
                &in_view_desc,
                Some(&mut in_view),
            )?;
        }
        let mut streams = [D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: true.into(),
            pInputSurface: std::mem::ManuallyDrop::new(in_view),
            ..Default::default()
        }];
        let res = unsafe {
            self.video_context
                .VideoProcessorBlt(&self.processor, &self.output_view, 0, &streams)
        };
        // SAFETY: Always release temporary COM ref after Blt.
        unsafe {
            std::mem::ManuallyDrop::drop(&mut streams[0].pInputSurface);
        }
        res?;
        Ok(&self.output_tex)
    }
}
