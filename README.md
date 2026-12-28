<div align="center">

<img src="assets/brand/pulse-wordmark.svg" alt="Pulse Capture" width="460" />

<br />

**Pure Rust game and screen recorder for Windows and Linux.**
*Native GPU UI (egui/eframe, no WebView or Electron) · Zero-copy NVENC D3D11 + GPU scaler · AMD AMF, Intel QSV, and software H.264 fallback · Linux x64/ARM64 · GOP Instant Replay · Lossless MP4 trimmer · No DLL injection*

<br />

[![Rust](https://img.shields.io/badge/Rust-100%25%20Pure%20Native-101216?style=for-the-badge&logo=rust&logoColor=EF4444)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/Platforms-Windows%20%7C%20Linux-101216?style=for-the-badge&logoColor=22D3EE)](#download)
[![Architectures](https://img.shields.io/badge/Arch-x86__64%20%7C%20ARM64-101216?style=for-the-badge&logoColor=22C55E)](#download)
[![Zero WebView](https://img.shields.io/badge/GUI-Zero%20WebView%20%2F%20Electron-101216?style=for-the-badge&logoColor=22D3EE)](#speed-ram-and-overhead)
[![GitHub Downloads](https://img.shields.io/github/downloads/YounesBDz/pulse-capture/total?style=for-the-badge&label=Downloads&labelColor=171A21&color=22C55E)](https://github.com/YounesBDz/pulse-capture/releases)
[![License: MIT / Apache-2.0](https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-101216?style=for-the-badge&labelColor=171A21&color=EF4444)](#license)

<br /><br />

[![Windows x64 Installer](https://img.shields.io/badge/⬇%20Windows%20x64%20Installer%20(.exe)-v0.6.0-EF4444?style=for-the-badge&labelColor=171A21)](https://github.com/YounesBDz/pulse-capture/releases/download/v0.6.0/PulseCapture-0.6.0-Windows-x64-Setup.exe)
[![Windows ARM64 Installer](https://img.shields.io/badge/⬇%20Windows%20ARM64%20Installer%20(.exe)-v0.6.0-22D3EE?style=for-the-badge&labelColor=171A21)](https://github.com/YounesBDz/pulse-capture/releases/download/v0.6.0/PulseCapture-0.6.0-Windows-arm64-Setup.exe)
[![Linux Installer](https://img.shields.io/badge/⬇%20Linux%20Installer%20(.deb)-v0.6.0-F59E0B?style=for-the-badge&labelColor=171A21)](#download)
[![All Releases](https://img.shields.io/badge/All%20Releases-GitHub-22C55E?style=for-the-badge&labelColor=171A21)](https://github.com/YounesBDz/pulse-capture/releases)

<br />

[![Listed on Rustyard](https://rustyard.store/badge.svg)](https://rustyard.store/apps/pulse-capture/)

<br /><br />

<a href="https://github.com/YounesBDz/pulse-capture/releases/download/v0.3.1/PulseCapture_Promo_1080p.mp4" title="Watch full 45s 1080p promo video with audio">
  <img src="assets/readme/pulse-capture-promo.gif" alt="Pulse Capture 45-second promo video preview" width="100%" />
</a>

<br />

[![Watch Full 1080p Promo Video](https://img.shields.io/badge/%E2%96%B6%20Watch%20Full%2045s%20Promo%20Video%20(1080p%20%2B%20Audio)-MP4-EF4444?style=for-the-badge&labelColor=171A21)](https://github.com/YounesBDz/pulse-capture/releases/download/v0.3.1/PulseCapture_Promo_1080p.mp4)

<br /><br />

<img src="assets/readme/ui-real-home.png" alt="Pulse Capture home screen" width="100%" />

<br /><br />

<img src="assets/readme/ui-real-overlay.png" alt="Pulse Capture floating overlay, video player, lossless trimmer, and system tray" width="100%" />

</div>

---

## Why Pulse Capture

<p align="center">
  <img src="assets/readme/why-pulse-capture.png" alt="Why Pulse Capture?" width="100%" />
</p>

---

## Speed, RAM, and overhead

<p align="center">
  <img src="assets/readme/speed-ram-comparison.png" alt="Speed, RAM and Overhead Comparison" width="100%" />
</p>

> Numbers above come from the native Rust GPU release build on an RTX 4050 laptop (`host_bytes = 0`, `12.5 ms` Pause/Resume A/V delta, `17/17` automated tests passing). Competitor numbers are typical observed ranges and change depending on plugins, scenes, and replay buffer length.

---

## Hotkeys and controls

<p align="center">
  <img src="assets/readme/hotkeys-controls.png" alt="Global Hotkeys and Controls" width="100%" />
</p>

---

## Hardware telemetry

<p align="center">
  <img src="assets/readme/verified-telemetry.png" alt="Verified Hardware Telemetry" width="100%" />
</p>

---

## Design system

<p align="center">
  <img src="assets/readme/design-system.png" alt="Pulse Capture Design System" width="100%" />
</p>

---

## Architecture

```mermaid
flowchart LR
    CAP["Native OS Capture<br/>Windows WGC / Linux X11"] -->|"GPU Surface / Frames"| SCALE["Hardware Scaler<br/>D3D11 VideoProcessor / x264"]
    SCALE -->|"NVENC Zero-Copy / AMF / QSV / SW"| ENC["Universal H.264 Encoder"]
    AUD["Audio Capture<br/>WASAPI Loopback+Mic / PulseAudio"] --> MIX["Drift-Locked Audio Mixer"]
    MIX --> AAC["48 kHz Stereo AAC-LC"]
    ENC -->|"90 kHz PTS"| OUT["MP4 Muxer / GOP Replay Ring / Lossless Trimmer"]
    AAC -->|"48 kHz PTS"| OUT
    OUT -.->|"Telemetry & Audio Meter Only"| UI["Pure Rust Native UI (egui/eframe)"]
```

---

## Download

All installers are built on GitHub Actions with [`actions/attest-build-provenance`](https://github.com/YounesBDz/pulse-capture/attestations) and listed in [`SHA256SUMS.txt`](https://github.com/YounesBDz/pulse-capture/releases/download/v0.6.0/SHA256SUMS.txt).

| Platform | Architecture | Installer | Notes |
|---|---|---|---|
| **Windows 10/11** | x86_64 | [PulseCapture-0.6.0-Windows-x64-Setup.exe](https://github.com/YounesBDz/pulse-capture/releases/download/v0.6.0/PulseCapture-0.6.0-Windows-x64-Setup.exe) | NSIS installer. H.264 & HEVC (H.265), crash-safe fragmented MP4, per-app Game-Only Audio, separate Game & Mic tracks, DX12/Vulkan/OpenGL/WARP fallback, static VC++ runtime |
| **Windows 11 on ARM** | ARM64 | [PulseCapture-0.6.0-Windows-arm64-Setup.exe](https://github.com/YounesBDz/pulse-capture/releases/download/v0.6.0/PulseCapture-0.6.0-Windows-arm64-Setup.exe) | NSIS installer. Native ARM64 DX12 / WARP UI, H.264/HEVC Media Foundation, crash-safe fMP4, per-app WASAPI |
| **Linux** | x86_64 (`amd64`) | [PulseCapture-0.6.0-Linux-x86_64.deb](https://github.com/YounesBDz/pulse-capture/releases/download/v0.6.0/PulseCapture-0.6.0-Linux-x86_64.deb) | Debian/Ubuntu package (`sudo apt install ./PulseCapture-0.6.0-Linux-x86_64.deb`) |
| **Linux on ARM** | ARM64 (`arm64`) | [PulseCapture-0.6.0-Linux-aarch64.deb](https://github.com/YounesBDz/pulse-capture/releases/download/v0.6.0/PulseCapture-0.6.0-Linux-aarch64.deb) | Native ARM64 `.deb` package with desktop launcher and icon |

- Checksums: [SHA256SUMS.txt](https://github.com/YounesBDz/pulse-capture/releases/download/v0.6.0/SHA256SUMS.txt) · [All Releases](https://github.com/YounesBDz/pulse-capture/releases)

---

## What is new in v0.6.0

- **H.265 / HEVC hardware encoding with automatic H.264 fallback**: Choose **H.264** or **H.265 / HEVC** in *Settings -> Video*. Uses zero-copy NVIDIA NVENC HEVC or Media Foundation hardware HEVC (AMF/QSV/ARM) with a spec-compliant `hvcC` MP4 box (VPS/SPS/PPS), falling back to H.264 automatically on GPUs without HEVC support.
- **Crash-safe Fragmented MP4 recording (`fMP4`)**: Enabled by default in *Settings -> Video*. Flushes self-contained `moof` + `mdat` fragments to disk on every 2-second GOP so a power loss or crash never corrupts your recording — and the output is still a standard `.mp4` file with zero remuxing.
- **Per-app Game-Only Audio isolation**: Toggle **Game-Only Audio Isolation** in *Settings -> Audio* to capture only the targeted game process's audio via Windows 10 2004+ / 11 WASAPI Process Loopback — keeping Discord, Spotify, and browser tabs out of your clips (falls back to system loopback automatically when capturing the desktop).
- **Includes all v0.4.0 – v0.5.0 upgrades**: Separate Game + Mic audio tracks, System/Mic gain sliders + RMS noise gate, GPU-accelerated BGRA-to-NV12 for AMD/Intel, Start with Windows (`--minimized` to tray), auto-start Instant Replay, Game-Only Privacy Mode (Desktop Capture toggle), audio save chimes, and live Capture / zero-DLL-injection ETW Game FPS counter.

---

## Troubleshooting and launch flags

On Windows, Pulse Capture tries DirectX 12, then Vulkan, then OpenGL, and finally Microsoft WARP software rendering. GPU and encoder detection runs in the background so older drivers or missing hardware encoders never block the window from opening.

If you need to force a backend or debug startup on another machine:

```powershell
# Force a specific renderer
pulse-capture-native.exe --renderer dx12
pulse-capture-native.exe --renderer vulkan
pulse-capture-native.exe --renderer opengl
pulse-capture-native.exe --renderer software

# Disable hardware encoders, start minimized to tray, or bypass single-instance lock
pulse-capture-native.exe --no-hw-enc
pulse-capture-native.exe --minimized
pulse-capture-native.exe --allow-multiple
```

- **Startup logs**: written to `pulse-capture-startup.log` next to the `.exe` (when writable) and `%LOCALAPPDATA%\PulseCapture\startup.log`. Each log records the app version, Windows build, GPU/driver versions, chosen renderer, and every startup step.
- **Windows 10/11 N / KN editions**: Pulse Capture uses Windows Media Foundation (`mfplat.dll`). On Windows N/KN, install the **Media Feature Pack** from *Settings -> System -> Optional features*.

---

## Build from source

Requires Rust stable.

```bash
# 1. Build Pulse Capture
cargo build --release -p pulse-capture-native

# 2. Launch Pulse Capture
./target/release/pulse-capture-native
```

### Linux build dependencies (Ubuntu / Debian)
```bash
sudo apt install pkg-config libxkbcommon-dev libwayland-dev libxcb-shape0-dev libxcb-xfixes0-dev libgl1-mesa-dev libegl1-mesa-dev
```

### Run tests
```bash
cargo test --workspace -- --test-threads=1
```

---

## License

Dual-licensed under either:

- [MIT License](LICENSE-MIT)
- [Apache License, Version 2.0](LICENSE-APACHE)

at your option.
