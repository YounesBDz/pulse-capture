#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod autostart;
mod clipboard;
mod components;
mod fps_etw;
mod game_detect;
mod hotkeys;
mod icons;
mod live_preview;
mod player;
mod screens;
mod sound;
mod startup;
mod theme;
mod tray;

use eframe::egui;

use crate::app::PulseNativeApp;

fn load_window_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../../../assets/brand/icon.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RendererBackend {
    Dx12,
    Vulkan,
    OpenGl,
    Software,
}

impl RendererBackend {
    fn label(self) -> &'static str {
        match self {
            Self::Dx12 => "wgpu / DirectX 12",
            Self::Vulkan => "wgpu / Vulkan",
            Self::OpenGl => "glow / OpenGL",
            Self::Software => "wgpu / Software (WARP/CPU)",
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "dx12" | "d3d12" | "directx12" => Some(Self::Dx12),
            "vulkan" | "vk" => Some(Self::Vulkan),
            "opengl" | "gl" | "glow" => Some(Self::OpenGl),
            "software" | "sw" | "warp" | "cpu" => Some(Self::Software),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
struct CliOptions {
    forced_renderer: Option<RendererBackend>,
    disable_hw_encoders: bool,
    allow_multiple: bool,
    start_minimized: bool,
    show_version: bool,
    show_help: bool,
    parse_error: Option<String>,
}

fn parse_cli_args(args: &[String]) -> CliOptions {
    let mut opts = CliOptions::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--version" | "-V" => opts.show_version = true,
            "--help" | "-h" => opts.show_help = true,
            "--dx12" => opts.forced_renderer = Some(RendererBackend::Dx12),
            "--vulkan" => opts.forced_renderer = Some(RendererBackend::Vulkan),
            "--opengl" | "--glow" => opts.forced_renderer = Some(RendererBackend::OpenGl),
            "--software" | "--warp" => opts.forced_renderer = Some(RendererBackend::Software),
            "--no-hw-enc" | "--software-encoder" => opts.disable_hw_encoders = true,
            "--allow-multiple" => opts.allow_multiple = true,
            "--minimized" | "--tray" => opts.start_minimized = true,
            "--renderer" => {
                if let Some(val) = args.get(i + 1) {
                    if let Some(r) = RendererBackend::parse(val) {
                        opts.forced_renderer = Some(r);
                    } else {
                        opts.parse_error = Some(format!(
                            "Unknown renderer '{val}'. Valid options: dx12, vulkan, opengl, software."
                        ));
                    }
                    i += 1;
                } else {
                    opts.parse_error = Some(
                        "--renderer requires a value: dx12, vulkan, opengl, or software.".into(),
                    );
                }
            }
            other if other.starts_with("--renderer=") => {
                let val = &other["--renderer=".len()..];
                if let Some(r) = RendererBackend::parse(val) {
                    opts.forced_renderer = Some(r);
                } else {
                    opts.parse_error = Some(format!(
                        "Unknown renderer '{val}'. Valid options: dx12, vulkan, opengl, software."
                    ));
                }
            }
            _ => {}
        }
        i += 1;
    }
    opts
}

fn build_viewport(start_minimized: bool) -> egui::ViewportBuilder {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Pulse Capture")
        .with_inner_size([1280.0, 760.0])
        .with_min_inner_size([1024.0, 660.0])
        .with_visible(!start_minimized);

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }
    viewport
}

fn build_wgpu_options(
    backends: eframe::egui_wgpu::wgpu::Backends,
    require_software_cpu: bool,
    backend_name: &'static str,
) -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew, wgpu};
    use std::sync::Arc;

    let mut setup = WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = backends;

    setup.device_descriptor = Arc::new(|adapter| {
        let info = adapter.get_info();
        let adapter_limits = adapter.limits();
        let base_limits =
            if info.backend == wgpu::Backend::Gl || info.device_type == wgpu::DeviceType::Cpu {
                wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter_limits.clone())
            } else {
                wgpu::Limits::downlevel_defaults().using_resolution(adapter_limits.clone())
            };
        wgpu::DeviceDescriptor {
            label: Some("pulse-capture egui wgpu device"),
            required_limits: wgpu::Limits {
                max_texture_dimension_2d: adapter_limits.max_texture_dimension_2d.min(8192),
                ..base_limits
            },
            ..Default::default()
        }
    });

    setup.native_adapter_selector = Some(Arc::new(move |adapters, surface| {
        let mut compatible: Vec<&wgpu::Adapter> = adapters
            .iter()
            .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
            .collect();

        if require_software_cpu {
            if let Some(cpu) = compatible
                .iter()
                .find(|a| a.get_info().device_type == wgpu::DeviceType::Cpu)
            {
                return Ok((*cpu).clone());
            }
            return Err(format!(
                "No software/CPU {backend_name} adapter found among {} enumerated adapter(s)",
                adapters.len()
            ));
        }

        compatible.retain(|a| a.get_info().device_type != wgpu::DeviceType::Cpu);
        compatible.sort_by_key(|a| match a.get_info().device_type {
            wgpu::DeviceType::DiscreteGpu => 0,
            wgpu::DeviceType::IntegratedGpu => 1,
            wgpu::DeviceType::VirtualGpu => 2,
            wgpu::DeviceType::Other => 3,
            wgpu::DeviceType::Cpu => 4,
        });

        compatible.first().map(|a| (*a).clone()).ok_or_else(|| {
            format!(
                "No compatible hardware {backend_name} adapter found ({} total enumerated)",
                adapters.len()
            )
        })
    }));

    WgpuConfiguration {
        wgpu_setup: WgpuSetup::CreateNew(setup),
        ..Default::default()
    }
}

fn launch_with_backend(backend: RendererBackend, start_minimized: bool) -> Result<(), String> {
    use eframe::egui_wgpu::wgpu;

    let label = backend.label();
    let options = match backend {
        RendererBackend::Dx12 => eframe::NativeOptions {
            viewport: build_viewport(start_minimized),
            renderer: eframe::Renderer::Wgpu,
            wgpu_options: build_wgpu_options(wgpu::Backends::DX12, false, "DirectX 12"),
            ..Default::default()
        },
        RendererBackend::Vulkan => eframe::NativeOptions {
            viewport: build_viewport(start_minimized),
            renderer: eframe::Renderer::Wgpu,
            wgpu_options: build_wgpu_options(wgpu::Backends::VULKAN, false, "Vulkan"),
            ..Default::default()
        },
        RendererBackend::OpenGl => eframe::NativeOptions {
            viewport: build_viewport(start_minimized),
            renderer: eframe::Renderer::Glow,
            ..Default::default()
        },
        RendererBackend::Software => eframe::NativeOptions {
            viewport: build_viewport(start_minimized),
            renderer: eframe::Renderer::Wgpu,
            wgpu_options: build_wgpu_options(
                wgpu::Backends::DX12 | wgpu::Backends::VULKAN,
                true,
                "Software",
            ),
            ..Default::default()
        },
    };

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        eframe::run_native(
            "Pulse Capture",
            options,
            Box::new(move |cc| Ok(Box::new(PulseNativeApp::new(cc, label, start_minimized)))),
        )
    }));

    match result {
        Ok(Ok(())) => Ok(()),
        Ok(Err(err)) => Err(err.to_string()),
        Err(payload) => {
            if let Some(msg) = startup::take_last_probe_panic() {
                Err(msg)
            } else if let Some(s) = payload.downcast_ref::<&str>() {
                Err(format!("Panic: {s}"))
            } else if let Some(s) = payload.downcast_ref::<String>() {
                Err(format!("Panic: {s}"))
            } else {
                Err("Unexpected panic during graphics initialization".into())
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let cli = parse_cli_args(&raw_args);

    if cli.show_version {
        println!("Pulse Capture {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if cli.show_help {
        println!(
            "Pulse Capture {} - Rust Game and Screen Recorder",
            env!("CARGO_PKG_VERSION")
        );
        println!(
            "Usage: PulseCapture [--renderer dx12|vulkan|opengl|software] [--dx12|--vulkan|--opengl|--software] [--no-hw-enc] [--minimized] [--allow-multiple] [--help] [--version]"
        );
        return Ok(());
    }

    startup::init_startup_logging(&raw_args);
    startup::install_panic_hook();

    if let Some(err) = cli.parse_error {
        startup::log_step(&format!("CLI parse error: {err}"));
        startup::show_fatal_error_dialog(
            "Pulse Capture - Invalid Launch Option",
            &format!(
                "{err}\n\nSupported flags:\n  --renderer dx12|vulkan|opengl|software\n  --dx12 | --vulkan | --opengl | --software\n  --no-hw-enc\n  --allow-multiple\n\nLogs:\n{}",
                startup::log_paths_summary()
            ),
        );
        return Err(eframe::Error::AppCreation(Box::from(err)));
    }

    #[cfg(windows)]
    if cli.disable_hw_encoders {
        pulse_capture_core::encoder::set_disable_hw_encoders(true);
        startup::log_step("Hardware video encoders disabled (--no-hw-enc); Software H.264 forced");
    }

    let _single_instance_guard = match startup::SingleInstanceGuard::acquire(cli.allow_multiple) {
        startup::SingleInstanceOutcome::Acquired(guard) => guard,
        startup::SingleInstanceOutcome::FocusedExisting => {
            return Ok(());
        }
        startup::SingleInstanceOutcome::StuckLock(detail) => {
            let msg = format!(
                "Pulse Capture could not start because another instance appears to be holding the startup lock, but no window could be found.\n\n\
                 Details: {detail}\n\n\
                 To fix this:\n\
                 1. Check Task Manager for a stuck 'pulse-capture-native.exe' process and end it, OR\n\
                 2. Launch with --allow-multiple to bypass the single-instance lock.\n\n\
                 Startup logs saved to:\n{}",
                startup::log_paths_summary()
            );
            startup::show_warning_dialog("Pulse Capture - Instance Already Running", &msg);
            return Ok(());
        }
    };

    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .try_init();

    let candidates: Vec<RendererBackend> = if let Some(forced) = cli.forced_renderer {
        startup::log_step(&format!("Renderer forced via CLI: {}", forced.label()));
        vec![forced]
    } else {
        #[cfg(windows)]
        {
            vec![
                RendererBackend::Dx12,
                RendererBackend::Vulkan,
                RendererBackend::OpenGl,
                RendererBackend::Software,
            ]
        }
        #[cfg(not(windows))]
        {
            vec![
                RendererBackend::OpenGl,
                RendererBackend::Vulkan,
                RendererBackend::Software,
            ]
        }
    };

    let mut failures: Vec<String> = Vec::new();
    let total = candidates.len();

    for (idx, backend) in candidates.iter().copied().enumerate() {
        let has_more_fallbacks = idx + 1 < total;
        startup::log_step(&format!(
            "Attempting renderer {}/{}: {}",
            idx + 1,
            total,
            backend.label()
        ));
        startup::set_renderer_probe_mode(has_more_fallbacks);

        match launch_with_backend(backend, cli.start_minimized) {
            Ok(()) => {
                startup::set_renderer_probe_mode(false);
                startup::log_step(&format!(
                    "Pulse Capture exited cleanly (renderer: {})",
                    backend.label()
                ));
                return Ok(());
            }
            Err(err) => {
                startup::set_renderer_probe_mode(false);
                let line = format!("{}: {err}", backend.label());
                startup::log_step(&format!("Renderer failed -> {line}"));
                tracing::warn!(renderer = backend.label(), error = %err, "Renderer initialization failed");
                failures.push(line);
            }
        }
    }

    let details = failures.join("\n");
    startup::write_crash_record("Graphics Initialization Failed", &details);
    let msg = format!(
        "Pulse Capture could not open a graphics window with any available renderer.\n\n\
         Attempts:\n{details}\n\n\
         Troubleshooting:\n\
         - Try launching with --renderer software\n\
         - Update your GPU driver (or install Windows Media Feature Pack on Windows N)\n\n\
         Startup logs saved to:\n{}",
        startup::log_paths_summary()
    );
    startup::show_fatal_error_dialog("Pulse Capture - Startup Error", &msg);
    Err(eframe::Error::AppCreation(Box::from(details)))
}

#[cfg(test)]
mod startup_tests {
    use super::*;

    #[test]
    fn cli_parses_all_renderer_flags_and_shorthands() {
        let cases = [
            (vec!["--renderer", "dx12"], Some(RendererBackend::Dx12)),
            (vec!["--renderer=vulkan"], Some(RendererBackend::Vulkan)),
            (vec!["--renderer", "opengl"], Some(RendererBackend::OpenGl)),
            (vec!["--renderer=glow"], Some(RendererBackend::OpenGl)),
            (
                vec!["--renderer", "software"],
                Some(RendererBackend::Software),
            ),
            (vec!["--dx12"], Some(RendererBackend::Dx12)),
            (vec!["--vulkan"], Some(RendererBackend::Vulkan)),
            (vec!["--opengl"], Some(RendererBackend::OpenGl)),
            (vec!["--software"], Some(RendererBackend::Software)),
        ];
        for (raw, expected) in cases {
            let args: Vec<String> = raw.into_iter().map(String::from).collect();
            let parsed = parse_cli_args(&args);
            assert!(parsed.parse_error.is_none());
            assert_eq!(parsed.forced_renderer, expected);
        }
    }

    #[test]
    fn cli_rejects_invalid_renderer_and_parses_safety_flags() {
        let bad = parse_cli_args(&["--renderer".into(), "bogus".into()]);
        assert!(bad.parse_error.is_some());

        let flags = parse_cli_args(&[
            "--no-hw-enc".into(),
            "--allow-multiple".into(),
            "--minimized".into(),
        ]);
        assert!(flags.disable_hw_encoders);
        assert!(flags.allow_multiple);
        assert!(flags.start_minimized);
        assert!(flags.parse_error.is_none());
    }
}
