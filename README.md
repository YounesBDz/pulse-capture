<div align="center">

<img src="assets/brand/pulse-wordmark.svg" alt="Pulse Capture" width="460" />

<br />

**A universal, hardware-accelerated game & screen recorder for Windows, macOS, and Linux — 100% Pure Rust.**
*Dark Graphite Studio GPU UI (Zero WebView / Zero Electron) • Zero-Copy NVENC D3D11 + GPU Scaler • AMD AMF & Intel QSV • Apple VideoToolbox • Linux x64/ARM64 • GOP Instant Replay • Lossless MP4 Trimmer • Zero DLL Injection*

<br />

[![Rust](https://img.shields.io/badge/Rust-100%25%20Pure%20Native-101216?style=for-the-badge&logo=rust&logoColor=EF4444)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux-101216?style=for-the-badge&logoColor=22D3EE)](#download)
[![Architectures](https://img.shields.io/badge/Arch-x86__64%20%7C%20ARM64-101216?style=for-the-badge&logoColor=22C55E)](#download)
[![Zero WebView](https://img.shields.io/badge/GUI-Zero%20WebView%20%2F%20Electron-101216?style=for-the-badge&logoColor=22D3EE)](#speed-ram--overhead-comparison)
[![GitHub Downloads](https://img.shields.io/github/downloads/YounesBDz/pulse-capture/total?style=for-the-badge&label=Downloads&labelColor=171A21&color=22C55E)](https://github.com/YounesBDz/pulse-capture/releases)
[![License: MIT / Apache-2.0](https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-101216?style=for-the-badge&labelColor=171A21&color=EF4444)](#license)

<br /><br />

[![Windows Installer](https://img.shields.io/badge/⬇%20Windows%20x64%20Installer%20(.exe)-v0.3.0-EF4444?style=for-the-badge&labelColor=171A21)](https://github.com/YounesBDz/pulse-capture/releases/download/v0.3.0/PulseCapture-0.3.0-Windows-x64-Setup.exe)
[![Windows Portable](https://img.shields.io/badge/⬇%20Windows%20x64%20%2F%20ARM64%20(.zip)-v0.3.0-22D3EE?style=for-the-badge&labelColor=171A21)](#download)
[![macOS Download](https://img.shields.io/badge/⬇%20macOS%20Apple%20Silicon%20%2F%20Intel-v0.3.0-22C55E?style=for-the-badge&labelColor=171A21)](#download)
[![Linux Download](https://img.shields.io/badge/⬇%20Linux%20x64%20%2F%20ARM64-v0.3.0-F59E0B?style=for-the-badge&labelColor=171A21)](#download)

<br />

[![Listed on Rustyard](https://rustyard.store/badge.svg)](https://rustyard.store/apps/pulse-capture/)

<br /><br />

<img src="assets/readme/ui-real-home.png" alt="Pulse Capture v0.3.0 Dark Graphite Studio UI" width="100%" />

<br /><br />

<img src="assets/readme/ui-real-overlay.png" alt="Pulse Capture Floating Overlay, Native Player + Lossless Trimmer, and System Tray" width="100%" />

</div>

---

## Why Pulse Capture?

<p align="center">
  <img src="assets/readme/why-pulse-capture.png" alt="Why Pulse Capture v0.3.0?" width="100%" />
</p>

---

## Speed, RAM & Overhead Comparison

<p align="center">
  <img src="assets/readme/speed-ram-comparison.png" alt="Speed, RAM and Overhead Comparison" width="100%" />
</p>

> **Note:** Pulse Capture v0.3.0 numbers reflect the 100% Pure Rust native GPU release build (zero WebView2/Chromium, zero Electron, verified `host_bytes = 0` on RTX 4050, `12.5 ms` Pause/Resume A/V delta, `17/17` automated tests passing). Competitor ranges reflect typical observed footprints and vary with plugins, scenes, and replay buffer duration.

---

## Global Hotkeys & Controls

<p align="center">
  <img src="assets/readme/hotkeys-controls.png" alt="Global Hotkeys and Controls" width="100%" />
</p>

---

## Verified Hardware Telemetry

<p align="center">
  <img src="assets/readme/verified-telemetry.png" alt="Verified Hardware Telemetry" width="100%" />
</p>

---

## Design System

<p align="center">
  <img src="assets/readme/design-system.png" alt="Pulse Capture Dark Graphite Studio Design System" width="100%" />
</p>

---

## Architecture

```mermaid
flowchart LR
    CAP["Native OS Capture<br/>Windows WGC / macOS AVFoundation / Linux X11"] -->|"GPU Surface / Frames"| SCALE["Hardware Scaler<br/>D3D11 VideoProcessor / VideoToolbox / x264"]
    SCALE -->|"NVENC Zero-Copy / AMF / QSV / VT / SW"| ENC["Universal H.264 Encoder"]
    AUD["Audio Capture<br/>WASAPI Loopback+Mic / CoreAudio / PulseAudio"] --> MIX["Drift-Locked Audio Mixer"]
    MIX --> AAC["48 kHz Stereo AAC-LC"]
    ENC -->|"90 kHz PTS"| OUT["MP4 Muxer / GOP Replay Ring / Lossless Trimmer"]
    AAC -->|"48 kHz PTS"| OUT
    OUT -.->|"Telemetry & Audio Meter Only"| UI["100% Pure Rust Dark Graphite Studio UI (egui/eframe)"]
```

---

## Download (All 6 Platforms)

Every release is built automatically on GitHub Actions with [`actions/attest-build-provenance`](https://github.com/YounesBDz/pulse-capture/attestations) and verified with a unified [`SHA256SUMS.txt`](https://github.com/YounesBDz/pulse-capture/releases/download/v0.3.0/SHA256SUMS.txt).

| Platform | Architecture | Download | Notes |
|---|---|---|---|
| **Windows 10/11** | x86_64 (Installer) | [PulseCapture-0.3.0-Windows-x64-Setup.exe](https://github.com/YounesBDz/pulse-capture/releases/download/v0.3.0/PulseCapture-0.3.0-Windows-x64-Setup.exe) | Recommended — Start Menu + Desktop shortcut, zero external dependencies |
| **Windows 10/11** | x86_64 (Portable) | [PulseCapture-0.3.0-Windows-x86_64.zip](https://github.com/YounesBDz/pulse-capture/releases/download/v0.3.0/PulseCapture-0.3.0-Windows-x86_64.zip) | Standalone `.exe`, zero `ffmpeg`, NVENC / AMF / QSV / SW auto |
| **Windows 11 on ARM** | ARM64 (Portable) | [PulseCapture-0.3.0-Windows-aarch64.zip](https://github.com/YounesBDz/pulse-capture/releases/download/v0.3.0/PulseCapture-0.3.0-Windows-aarch64.zip) | Native ARM64 Media Foundation HW / SW + WASAPI |
| **macOS** | Apple Silicon (ARM64) | [PulseCapture-0.3.0-macOS-aarch64.tar.gz](https://github.com/YounesBDz/pulse-capture/releases/download/v0.3.0/PulseCapture-0.3.0-macOS-aarch64.tar.gz) | VideoToolbox H.264 + `screencapture` (requires `brew install ffmpeg` for recording) |
| **macOS** | Intel (x86_64) | [PulseCapture-0.3.0-macOS-x86_64.tar.gz](https://github.com/YounesBDz/pulse-capture/releases/download/v0.3.0/PulseCapture-0.3.0-macOS-x86_64.tar.gz) | VideoToolbox H.264 + `screencapture` (requires `brew install ffmpeg` for recording) |
| **Linux** | x86_64 | [PulseCapture-0.3.0-Linux-x86_64.tar.gz](https://github.com/YounesBDz/pulse-capture/releases/download/v0.3.0/PulseCapture-0.3.0-Linux-x86_64.tar.gz) | X11/PulseAudio/PipeWire + `grim`/`scrot`/`ffmpeg` |
| **Linux on ARM** | ARM64 | [PulseCapture-0.3.0-Linux-aarch64.tar.gz](https://github.com/YounesBDz/pulse-capture/releases/download/v0.3.0/PulseCapture-0.3.0-Linux-aarch64.tar.gz) | Native aarch64 binary for Raspberry Pi / ARM64 desktops |

- **Checksums:** [SHA256SUMS.txt](https://github.com/YounesBDz/pulse-capture/releases/download/v0.3.0/SHA256SUMS.txt) · [All Releases](https://github.com/YounesBDz/pulse-capture/releases)

---

## Build From Source

No Node.js, no Electron, no WebView2 SDK required — just Rust stable:

```bash
# 1. Build Pulse Capture (100% Pure Rust Native GUI)
cargo build --release -p pulse-capture-native

# 2. Launch Pulse Capture
./target/release/pulse-capture-native
```

### Linux Build Dependencies (Ubuntu / Debian)
```bash
sudo apt install pkg-config libxkbcommon-dev libwayland-dev libxcb-shape0-dev libxcb-xfixes0-dev libgl1-mesa-dev libegl1-mesa-dev
```

### Run Tests
```bash
cargo test --workspace -- --test-threads=1
```

---

## License

Dual-licensed under either of:

- [**MIT License**](LICENSE-MIT)
- [**Apache License, Version 2.0**](LICENSE-APACHE)

at your option.
