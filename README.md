<div align="center">

<img src="assets/brand/pulse-wordmark.svg" alt="Pulse Capture" width="460" />

<br />

**Native Rust game and screen recorder for Windows and Linux.**
*Native GPU UI (`egui`/`eframe`, no WebView or Electron) · Windows: zero-copy NVENC D3D11 + GPU scaler, AMF/QSV/SW H.264 & HEVC, WGC 120 FPS CFR pacing, crash-safe fMP4, 3-track WASAPI, no DLL injection · Linux: Wayland (XDG Desktop Portal + PipeWire) and X11 (`x11grab`)*

<br />

[![Rust](https://img.shields.io/badge/Rust-100%25%20Pure%20Native-101216?style=for-the-badge&logo=rust&logoColor=EF4444)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/Platforms-Windows%20%7C%20Linux-101216?style=for-the-badge&logoColor=22D3EE)](#download)
[![Architectures](https://img.shields.io/badge/Arch-x86__64%20%7C%20ARM64-101216?style=for-the-badge&logoColor=22C55E)](#download)
[![Zero WebView](https://img.shields.io/badge/GUI-Zero%20WebView%20%2F%20Electron-101216?style=for-the-badge&logoColor=22D3EE)](#speed-ram-and-overhead)
[![GitHub Downloads](https://img.shields.io/github/downloads/YounesBDz/pulse-capture/total?style=for-the-badge&label=Downloads&labelColor=171A21&color=22C55E)](https://github.com/YounesBDz/pulse-capture/releases)
[![License: MIT / Apache-2.0](https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-101216?style=for-the-badge&labelColor=171A21&color=EF4444)](#license)

<br /><br />

[![Windows x64 Installer](https://img.shields.io/badge/⬇%20Windows%20x64%20Installer%20(.exe)-v0.7.1-EF4444?style=for-the-badge&labelColor=171A21)](https://github.com/YounesBDz/pulse-capture/releases/download/v0.7.1/PulseCapture-0.7.1-Windows-x64-Setup.exe)
[![Windows ARM64 Installer](https://img.shields.io/badge/⬇%20Windows%20ARM64%20Installer%20(.exe)-v0.7.1-22D3EE?style=for-the-badge&labelColor=171A21)](https://github.com/YounesBDz/pulse-capture/releases/download/v0.7.1/PulseCapture-0.7.1-Windows-arm64-Setup.exe)
[![Linux Installer](https://img.shields.io/badge/⬇%20Linux%20(.AppImage%20%2F%20.deb)-v0.7.1-F59E0B?style=for-the-badge&labelColor=171A21)](#download)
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

## Competitive comparison

<p align="center">
  <img src="assets/readme/competitive-comparison.png" alt="Pulse Capture v0.7.1 vs OBS Studio, NVIDIA ShadowPlay, Medal.tv, and SteelSeries GG" width="100%" />
</p>

---

## Speed, RAM, and overhead

<p align="center">
  <img src="assets/readme/speed-ram-comparison.png" alt="Speed, RAM and Overhead Comparison" width="100%" />
</p>

> Numbers above come from the native Windows x64 Rust release build on an RTX 4050 laptop (`host_bytes = 0`, `12.5 ms` Pause/Resume A/V delta, live 120 Hz moving-source benchmark with NVENC `Tuning::HighQuality`: `298/299` unique frames = `118.7 unique/s`, `1` duplicated, `0.001 ms` packet jitter, `25.9 ms` A/V delta; `21/21` automated unit tests passing). Competitor numbers are typical observed ranges and vary with plugins, scenes, and replay buffer length. Windows requires zero external binaries; Linux uses system `gst-launch-1.0`/PipeWire (Wayland) or `ffmpeg` (X11/playback).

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
    CAP["Native OS Capture<br/>Windows WGC (1ms + 2-frame buffer)<br/>Linux Wayland (Portal/PipeWire) & X11"] -->|"Owned GPU Ring / Stream"| SCALE["Hardware Scaler<br/>D3D11 VideoProcessor / GStreamer / ffmpeg"]
    SCALE -->|"NVENC Zero-Copy / AMF / QSV / x264"| ENC["H.264 / HEVC Encoder"]
    AUD["Audio Capture<br/>WASAPI (Game+Discord+Mic) / PulseAudio"] --> MIX["Drift-Locked Audio Mixer"]
    MIX --> AAC["48 kHz Stereo AAC-LC"]
    ENC -->|"Exact CFR 90 kHz PTS"| OUT["Async fMP4/MP4 Writer / GOP Replay Ring / Lossless Trimmer"]
    AAC -->|"48 kHz PTS"| OUT
    OUT -.->|"Telemetry & Real Audio Meter"| UI["Native Rust UI (egui/eframe)"]
```

---

## Download

All installers are built on GitHub Actions with [`actions/attest-build-provenance`](https://github.com/YounesBDz/pulse-capture/attestations) and listed in [`SHA256SUMS.txt`](https://github.com/YounesBDz/pulse-capture/releases/download/v0.7.1/SHA256SUMS.txt).

| Platform | Architecture | Installer / Package | Notes |
|---|---|---|---|
| **Windows 10/11** | x86_64 | [PulseCapture-0.7.1-Windows-x64-Setup.exe](https://github.com/YounesBDz/pulse-capture/releases/download/v0.7.1/PulseCapture-0.7.1-Windows-x64-Setup.exe) | NSIS installer. H.264 & HEVC, crash-safe fMP4, 3-track audio (Game + Discord + Mic), `<10 MB` Discord export, clipboard copy, bookmarks, DX12/Vulkan/OpenGL/WARP fallback, static VC++ runtime |
| **Windows 11 on ARM** | ARM64 | [PulseCapture-0.7.1-Windows-arm64-Setup.exe](https://github.com/YounesBDz/pulse-capture/releases/download/v0.7.1/PulseCapture-0.7.1-Windows-arm64-Setup.exe) | NSIS installer. Native ARM64 DX12 / WARP UI, H.264/HEVC Media Foundation, crash-safe fMP4, 3-track WASAPI |
| **Linux (Universal)** | x86_64 (`amd64`) | [PulseCapture-0.7.1-Linux-x86_64.AppImage](https://github.com/YounesBDz/pulse-capture/releases/download/v0.7.1/PulseCapture-0.7.1-Linux-x86_64.AppImage) · [.deb](https://github.com/YounesBDz/pulse-capture/releases/download/v0.7.1/PulseCapture-0.7.1-Linux-x86_64.deb) | Universal `.AppImage` or `.deb`. Wayland capture uses XDG Desktop Portal + PipeWire (`gst-launch-1.0` + `gstreamer1-plugin-pipewire`); X11 capture, replay, and playback use `ffmpeg` |
| **Linux on ARM** | ARM64 (`arm64`) | [PulseCapture-0.7.1-Linux-aarch64.AppImage](https://github.com/YounesBDz/pulse-capture/releases/download/v0.7.1/PulseCapture-0.7.1-Linux-aarch64.AppImage) · [.deb](https://github.com/YounesBDz/pulse-capture/releases/download/v0.7.1/PulseCapture-0.7.1-Linux-aarch64.deb) | Native ARM64 `.AppImage` and `.deb` packages (same Wayland PipeWire / X11 `ffmpeg` runtime requirements) |

- Checksums: [SHA256SUMS.txt](https://github.com/YounesBDz/pulse-capture/releases/download/v0.7.1/SHA256SUMS.txt) · [All Releases](https://github.com/YounesBDz/pulse-capture/releases)

---

## What is new in v0.7.1

- **Smooth 120 FPS capture & playback pipeline (Windows)**: Sets WGC `MinUpdateInterval` to `1 ms` (logging errors if unsupported), copies each WGC frame into an owned GPU texture ring, paces frames by `system_relative_time_hns` with a 2-frame jitter buffer and exact CFR 90 kHz timestamps, encodes locally with NVENC `Tuning::HighQuality` (`P3/P4`), moves MP4/fMP4 disk writes to an async writer thread, boosts GPU/thread priority, unlocks the built-in preview player to 120 FPS with 1 ms timer pacing, and logs real `unique`, `duplicated`, and `dropped` frame counters.
- **1-click Discord `< 10 MB` exporter and clipboard file copy (Windows)**: Compresses any clip natively via Windows Media Foundation to fit under Discord's 10 MB cap (zero `ffmpeg` needed) and copies the file to the Windows clipboard (`CF_HDROP`) so you can press `Ctrl+V` straight into Discord, Telegram, or Explorer.
- **Per-game folders, readable dates, Favorites, and Storage Auto-Cap**: Recordings save as `<GameName>/<GameName>_YYYY-MM-DD_HH-MM-SS_mmm.mp4`, with a Game Filter and `★ Favorite` lock in Gallery. Set a max folder size in *Settings -> Storage* to auto-delete oldest unstarred clips while keeping favorites safe.
- **Highlight bookmarks (`Alt+M`) on the player timeline (Windows)**: Press `Alt+M` mid-game to drop a highlight marker during recording or Instant Replay (saved to `<clip>.markers.json`). Markers appear as clickable pins on the player scrub bar with a **±10s** trim shortcut.
- **3-track audio separation (Windows)**: Auto-detects Discord / Vesktop / TeamSpeak via Windows Process Loopback and writes Game/System (Track 1), Voice Chat (Track 2), and Microphone (Track 3) as independent 48 kHz AAC tracks.
- **Linux Wayland (PipeWire + XDG Desktop Portal) and X11 (`x11grab`) + `.AppImage` builds**: Wayland sessions record via `org.freedesktop.portal.ScreenCast` + PipeWire (`gst-launch-1.0`); X11 sessions continue using `ffmpeg -f x11grab`. Audio metering on Linux reads real `parec` RMS levels or explicitly displays `AUDIO METER UNAVAILABLE` when unavailable. Official `x86_64` and `aarch64` `.AppImage` and `.deb` packages are built on CI.
- **Background-DRM tolerant Instant Replay (Windows)**: Running Spotify, Netflix, or browser tabs in the background does not shut off Instant Replay (OS-protected DRM video windows themselves remain blanked by Windows WGC as required by the OS).
- **Includes v0.4.0 – v0.6.0 upgrades (Windows)**: H.265/HEVC with valid `hvcC`, crash-safe Fragmented MP4 (`fMP4`), Start with Windows (`--minimized`), Game-Only Privacy Mode, audio save chimes, and zero-DLL-injection ETW Game FPS counter.

### Platform feature scope

| Feature | Windows 10/11 | Linux |
|---|---|---|
| Native `egui`/`eframe` GPU UI | Yes | Yes |
| Capture backend | WGC (D3D11 zero-copy, 120 FPS CFR) | Wayland (XDG Portal + PipeWire via `gst-launch-1.0`) & X11 (`ffmpeg x11grab`) |
| Hardware encoding | NVENC (x64), AMD AMF / Intel QSV via Media Foundation, software fallback | `x264` via GStreamer / `ffmpeg` |
| Crash-safe `fMP4` & HEVC | Yes | Standard MP4 (`faststart`) |
| 3-track WASAPI audio & Discord `<10 MB` export & `CF_HDROP` copy | Yes | PulseAudio/PipeWire single-track capture (Windows-only for `<10 MB` MF export & `CF_HDROP`) |
| Real-time audio meter | WASAPI PCM RMS | `parec` PCM RMS (or `AUDIO METER UNAVAILABLE`) |
| External runtime tools required | None (Windows N/KN needs Media Feature Pack) | `gst-launch-1.0` + `gstreamer1-plugin-pipewire` (Wayland), `ffmpeg` (X11/replay/playback), optional `parec` |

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
