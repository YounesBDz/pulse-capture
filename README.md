<div align="center">

<img src="assets/brand/pulse-wordmark.svg" alt="Pulse Capture" width="460" />

<br />

**Rust game and screen recorder for Windows and Linux.**
*Native `egui`/`eframe` GPU UI (no WebView or Electron) · Windows: zero-copy NVENC D3D11 + GPU scaling, AMF/QSV/SW H.264 & HEVC, 120 FPS CFR pacing, crash-safe fMP4, 3-track WASAPI, no DLL injection · Linux: Wayland (XDG Portal + PipeWire) and X11 (`x11grab`)*

<br />

[![Rust](https://img.shields.io/badge/Rust-Native-101216?style=for-the-badge&logo=rust&logoColor=EF4444)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/Platforms-Windows%20%7C%20Linux-101216?style=for-the-badge&logoColor=22D3EE)](#download)
[![Architectures](https://img.shields.io/badge/Arch-x86__64%20%7C%20ARM64-101216?style=for-the-badge&logoColor=22C55E)](#download)
[![Zero WebView](https://img.shields.io/badge/GUI-No%20WebView%20%2F%20Electron-101216?style=for-the-badge&logoColor=22D3EE)](#speed-ram-and-overhead)
[![GitHub Downloads](https://img.shields.io/github/downloads/YounesBDz/pulse-capture/total?style=for-the-badge&label=Downloads&labelColor=171A21&color=22C55E)](https://github.com/YounesBDz/pulse-capture/releases)
[![License: MIT / Apache-2.0](https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-101216?style=for-the-badge&labelColor=171A21&color=EF4444)](#license)

<br /><br />

[![Windows x64 Installer](https://img.shields.io/badge/⬇%20Windows%20x64%20Installer%20(.exe)-v0.8.0-EF4444?style=for-the-badge&labelColor=171A21)](https://github.com/YounesBDz/pulse-capture/releases/download/v0.8.0/PulseCapture-0.8.0-Windows-x64-Setup.exe)
[![Windows ARM64 Installer](https://img.shields.io/badge/⬇%20Windows%20ARM64%20Installer%20(.exe)-v0.8.0-22D3EE?style=for-the-badge&labelColor=171A21)](https://github.com/YounesBDz/pulse-capture/releases/download/v0.8.0/PulseCapture-0.8.0-Windows-arm64-Setup.exe)
[![Linux Installer](https://img.shields.io/badge/⬇%20Linux%20(.AppImage%20%2F%20.deb)-v0.8.0-F59E0B?style=for-the-badge&labelColor=171A21)](#download)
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

<img src="assets/readme/ui-real-home.png?v=0.8.0-blur" alt="Pulse Capture main window" width="100%" />

<br /><br />

<img src="assets/readme/ui-real-overlay.png" alt="Pulse Capture overlay, video player, lossless trimmer, and system tray" width="100%" />

</div>

---

## Why Pulse Capture

<p align="center">
  <img src="assets/readme/why-pulse-capture.png" alt="Why Pulse Capture?" width="100%" />
</p>

---

## Competitive comparison

<p align="center">
  <img src="assets/readme/competitive-comparison.png" alt="Pulse Capture vs OBS Studio, NVIDIA ShadowPlay, Medal.tv, and SteelSeries GG" width="100%" />
</p>

---

## Speed, RAM, and overhead

<p align="center">
  <img src="assets/readme/speed-ram-comparison.png" alt="Speed, RAM and Overhead Comparison" width="100%" />
</p>

> Measured on a Windows 11 x64 RTX 4050 laptop (144 Hz display, release build): `host_bytes = 0` on NVENC, `119.1` unique FPS at 120 FPS target (`0.001 ms` max packet jitter, `30.0 ms` A/V delta), `38.5 ms` A/V delta after Pause/Resume, and 35/35 automated tests passing plus 4 live hardware tests verified with `ffprobe`. Competitor ranges vary by plugins, scenes, and replay buffer length. Windows needs no external binaries. Linux uses system `gst-launch-1.0`/PipeWire (Wayland) or `ffmpeg` (X11/playback).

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
  <img src="assets/readme/design-system.png?v=0.8.0" alt="Pulse Capture Design System" width="100%" />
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

Installers are built on GitHub Actions with [`actions/attest-build-provenance`](https://github.com/YounesBDz/pulse-capture/attestations) and checksummed in [`SHA256SUMS.txt`](https://github.com/YounesBDz/pulse-capture/releases/download/v0.8.0/SHA256SUMS.txt).

| Platform | Architecture | Installer / Package | Notes |
|---|---|---|---|
| **Windows 10/11** | x86_64 | [PulseCapture-0.8.0-Windows-x64-Setup.exe](https://github.com/YounesBDz/pulse-capture/releases/download/v0.8.0/PulseCapture-0.8.0-Windows-x64-Setup.exe) | NSIS installer. H.264 & HEVC, crash-safe fMP4, 3-track audio (Game + Discord + Mic), `<10 MB` Discord export, clipboard copy, bookmarks, DX12/Vulkan/OpenGL/WARP fallback, static VC++ runtime |
| **Windows 11 on ARM** | ARM64 | [PulseCapture-0.8.0-Windows-arm64-Setup.exe](https://github.com/YounesBDz/pulse-capture/releases/download/v0.8.0/PulseCapture-0.8.0-Windows-arm64-Setup.exe) | NSIS installer. Native ARM64 DX12 / WARP UI, H.264/HEVC Media Foundation, crash-safe fMP4, 3-track WASAPI |
| **Linux (Universal)** | x86_64 (`amd64`) | [PulseCapture-0.8.0-Linux-x86_64.AppImage](https://github.com/YounesBDz/pulse-capture/releases/download/v0.8.0/PulseCapture-0.8.0-Linux-x86_64.AppImage) · [.deb](https://github.com/YounesBDz/pulse-capture/releases/download/v0.8.0/PulseCapture-0.8.0-Linux-x86_64.deb) | Universal `.AppImage` or `.deb`. Wayland uses XDG Desktop Portal + PipeWire (`gst-launch-1.0` + `gstreamer1-plugin-pipewire`); X11 capture, replay, and playback use `ffmpeg` |
| **Linux on ARM** | ARM64 (`arm64`) | [PulseCapture-0.8.0-Linux-aarch64.AppImage](https://github.com/YounesBDz/pulse-capture/releases/download/v0.8.0/PulseCapture-0.8.0-Linux-aarch64.AppImage) · [.deb](https://github.com/YounesBDz/pulse-capture/releases/download/v0.8.0/PulseCapture-0.8.0-Linux-aarch64.deb) | Native ARM64 `.AppImage` and `.deb` packages (same Wayland PipeWire / X11 `ffmpeg` runtime requirements) |

- Checksums: [SHA256SUMS.txt](https://github.com/YounesBDz/pulse-capture/releases/download/v0.8.0/SHA256SUMS.txt) · [All Releases](https://github.com/YounesBDz/pulse-capture/releases)

---

## Recent updates

- **Redesigned 8-screen desktop UI + 5 color themes**: Collapsible sidebar (`Overview`, `Capture Studio`, `Library`, `Clip Editor`, `Audio Mixer`, `Game Profiles`, `Overlay`, `Settings`) with 5 switchable themes (Midnight Indigo, Obsidian Violet, OLED Stealth, Crimson Pro, Crisp Light) and an opt-in Live Preview toggle in Capture Studio.
- **Encoder selector, quality presets, and hardware MFT probe**: Pick `Auto`, `NVENC`, `AMF/QSV`, or `Software` along with `Performance`, `Balanced`, or `Quality` presets, with live Media Foundation hardware encoder detection badges (`NVENC`, `MF H.264`, `MF HEVC`, `MF AV1`).
- **Crash-safe fMP4 trimming, duration reading, and shutdown safety**: Lossless trimming now supports both standard MP4 and crash-safe fragmented MP4 (H.264 and HEVC) with `tfdt` rebasing, gallery duration scanning for fMP4, collision-free filenames (never overwrites existing clips), bounded audio buffers in Instant Replay when video stalls, and clean recording finalization on app exit.
- **120 FPS capture and playback (Windows)**: Uses WGC `1 ms` `MinUpdateInterval`, an owned D3D11 GPU texture ring, `system_relative_time_hns` 2-frame pacing with CFR 90 kHz timestamps, NVENC `Tuning::HighQuality` (`P3/P4`), an async disk writer thread, and a 120 FPS built-in preview player with paused frame-stepping (`-1f` / `+1f`).
- **Discord `< 10 MB` exporter and clipboard copy (Windows)**: Compresses clips via Windows Media Foundation to fit under Discord's 10 MB limit with no `ffmpeg` needed, and copies the file to the clipboard (`CF_HDROP`) so `Ctrl+V` pastes it straight into Discord or Explorer.
- **Per-game folders, bookmarks (`Alt+M`), 3-track audio, and Linux Wayland/X11**: Saves clips under `<GameName>/`, supports highlight pins on the Clip Editor timeline, records Game/System + Discord + Mic as separate 48 kHz AAC tracks on Windows, and runs on Linux via Wayland (XDG Portal + PipeWire) or X11 (`x11grab`).

### Platform support

| Feature | Windows 10/11 | Linux |
|---|---|---|
| Native `egui`/`eframe` GPU UI | Yes | Yes |
| Capture backend | WGC (D3D11 zero-copy, 120 FPS CFR) | Wayland (XDG Portal + PipeWire via `gst-launch-1.0`) & X11 (`ffmpeg x11grab`) |
| Hardware encoding | NVENC (x64), AMD AMF / Intel QSV via Media Foundation, software fallback | `x264` via GStreamer / `ffmpeg` |
| Crash-safe `fMP4` & HEVC | Yes | Standard MP4 (`faststart`) |
| 3-track WASAPI audio, `<10 MB` Discord export, `CF_HDROP` copy | Yes | PulseAudio/PipeWire single-track capture |
| Real-time audio meter | WASAPI PCM RMS | `parec` PCM RMS (or `AUDIO METER UNAVAILABLE`) |
| External runtime tools required | None (Windows N/KN needs Media Feature Pack) | `gst-launch-1.0` + `gstreamer1-plugin-pipewire` (Wayland), `ffmpeg` (X11/replay/playback), optional `parec` |

---

## Troubleshooting and launch flags

On Windows, Pulse Capture tries DirectX 12, then Vulkan, then OpenGL, and finally Microsoft WARP software rendering. GPU and encoder detection run in the background so older drivers or missing hardware encoders do not block the window from opening.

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

- **Startup logs**: written to `pulse-capture-startup.log` next to the `.exe` (when writable) and `%LOCALAPPDATA%\PulseCapture\startup.log`.
- **Windows 10/11 N / KN editions**: Pulse Capture uses Windows Media Foundation (`mfplat.dll`). Install the **Media Feature Pack** from *Settings -> System -> Optional features*.

---

## Build from source

Requires Rust stable.

```bash
# Build
cargo build --release -p pulse-capture-native

# Run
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
