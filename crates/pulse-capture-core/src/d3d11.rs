//! Direct3D 11 device creation on the NVIDIA adapter (Optimus-safe) and WinRT interop.

use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, ID3D11Device,
    ID3D11DeviceContext, ID3D11Multithread,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1,
};
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;
use windows_core::Interface;

use crate::error::{CaptureError, Result};

const PCI_VENDOR_NVIDIA: u32 = 0x10DE;

/// Information about a DXGI GPU adapter.
#[derive(Debug, Clone)]
pub struct AdapterInfo {
    pub name: String,
    pub vendor_id: u32,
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
    /// Creates a multithread-protected D3D11 device on the first NVIDIA GPU adapter.
    ///
    /// On hybrid Optimus laptops (e.g., Intel iGPU + NVIDIA dGPU), explicitly selecting the
    /// NVIDIA DXGI adapter ensures NVENC zero-copy works while Windows.Graphics.Capture
    /// transparently captures monitors attached to either GPU.
    pub fn create_nvidia() -> Result<Self> {
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1()? };

        let mut selected: Option<(IDXGIAdapter1, AdapterInfo)> = None;
        let mut idx = 0u32;
        while let Ok(adapter) = unsafe { factory.EnumAdapters1(idx) } {
            idx += 1;
            let desc = unsafe { adapter.GetDesc1()? };
            let name_len = desc
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(desc.Description.len());
            let name = String::from_utf16_lossy(&desc.Description[..name_len]);
            if desc.VendorId == PCI_VENDOR_NVIDIA {
                let info = AdapterInfo {
                    name,
                    vendor_id: desc.VendorId,
                    device_id: desc.DeviceId,
                    dedicated_vram_mb: (desc.DedicatedVideoMemory as u64) / (1024 * 1024),
                };
                selected = Some((adapter, info));
                break;
            }
        }

        let (adapter, adapter_info) = selected.ok_or(CaptureError::NoNvidiaAdapter)?;

        let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        let mut actual_level = D3D_FEATURE_LEVEL::default();

        // SAFETY: Valid DXGI adapter, BGRA support enabled for WGC, multithreaded by default.
        unsafe {
            D3D11CreateDevice(
                &adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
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

        // Enable multithread protection on the immediate context so WGC + NVENC share it safely.
        let multithread: ID3D11Multithread = context.cast()?;
        // SAFETY: Valid `ID3D11Multithread` interface from the immediate context.
        unsafe {
            let _ = multithread.SetMultithreadProtected(true);
        }

        // Wrap `IDXGIDevice` as WinRT `IDirect3DDevice` for `Direct3D11CaptureFramePool`.
        let dxgi_device: IDXGIDevice = device.cast()?;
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

    /// Wraps this device for `rusty_nvenc` zero-copy D3D11 encoding.
    pub fn to_nvenc_device(&self) -> Result<rusty_nvenc::D3d11Device> {
        // SAFETY: `self.device.as_raw()` is a live, multithreaded `ID3D11Device` on an NVIDIA GPU.
        // `rusty_nvenc::D3d11Device::from_raw` AddRefs it and releases its own reference on Drop.
        let nv_dev = unsafe { rusty_nvenc::D3d11Device::from_raw(self.device.as_raw())? };
        Ok(nv_dev)
    }
}
