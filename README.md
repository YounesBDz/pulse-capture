<div align="center">

<img src="assets/brand/pulse-wordmark.svg" alt="Pulse Capture" width="460" />

<br />

**A universal, hardware-accelerated game recorder for every Windows 10/11 PC — built in Rust & Tauri 2.**
*NVIDIA NVENC Zero-Copy • AMD AMF & Intel Quick Sync HW • Built-in Software H.264 Fallback • QPC Drift-Locked WASAPI AAC • Zero DLL Injection*

<br />

[![Rust](https://img.shields.io/badge/Rust-2024%20Stable-0B0D14?style=for-the-badge&logo=rust&logoColor=7C5CFF)](https://www.rust-lang.org/)
[![Windows 10/11](https://img.shields.io/badge/Windows-10%20%2F%2011-0B0D14?style=for-the-badge&logo=windows&logoColor=22D3EE)](https://microsoft.com/windows)
[![NVENC Zero-Copy](https://img.shields.io/badge/NVENC-Zero--Copy%20D3D11-0B0D14?style=for-the-badge&logo=nvidia&logoColor=34D399)](https://developer.nvidia.com/nvidia-video-codec-sdk)
[![Tauri 2](https://img.shields.io/badge/Tauri-2.0%20+%20React-0B0D14?style=for-the-badge&logo=tauri&logoColor=22D3EE)](https://v2.tauri.app/)
[![License](https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-0B0D14?style=for-the-badge&labelColor=141826&color=7C5CFF)](#license)

<br /><br />

<img src="assets/readme/ui-showcase.jpg" alt="Pulse Capture UI/UX Showcase" width="100%" />

</div>

---

## Why Pulse Capture?

<p align="center">
  <img src="assets/readme/why-pulse-capture.png" alt="Why Pulse Capture?" width="100%" />
</p>

---

## Speed, RAM & Overhead Comparison

<p align="center">
  <img src="assets/readme/speed-ram-comparison.png" alt="Speed, RAM and Overhead Comparison" width="100%" />
</p>

> **Note:** Pulse Capture numbers reflect the native Rust + Tauri 2 release build (`11.6 MB` binary, verified `host_bytes = 0` on RTX 4050). Competitor ranges reflect typical observed Windows 11 footprints and vary with plugins, scenes, and replay buffer duration.

### Why Pulse Capture Stays Fast & Light
- **Zero CPU Frame Copies (`host_bytes = 0`)**: Frames move GPU-to-GPU from `Windows.Graphics.Capture` into a fixed 4-slot D3D11 ring straight into NVENC — no `RAM` staging copies and minimal CPU load.
- **No Electron / Bundled Chromium**: Tauri 2 uses Windows' built-in Edge WebView2 only for lightweight UI controls and metadata; raw video never touches JavaScript.
- **Zero Background Bloat**: No login walls, no cloud upload daemons, no ad feeds, and no intrusive game DLL injection.

---

## Global Hotkeys & Controls

Works system-wide via native Win32 `RegisterHotKey` — even when minimized to the **System Tray** or inside a fullscreen game (customizable in **Settings → Hotkeys**):

| Default Shortcut | Action |
| :--- | :--- |
| **`Alt + F9`** | Start / Stop Recording (auto-flashes floating overlay) |
| **`Alt + F10`** | Toggle / Arm Instant Replay |
| **`Alt + F1`** | Capture Lossless PNG Screenshot |
| **`Alt + Z`** | Pin / Hide Floating Overlay (draggable, resizable, compact mode, 4 screen corners) |

### Highlights
- **In-App Video & Screenshot Gallery**: Live video/image thumbnails, built-in HTML5 preview player, rename, delete, and external player launch.
- **Pause & Resume Recording**: Pause and resume live recordings cleanly without breaking A/V sync.
- **Close-to-Tray Background Mode**: Clicking `×` minimizes to the Windows System Tray with **Open**, **Start / Stop**, **Pause / Resume**, **Toggle Overlay**, and **Exit**.
- **Flexible Capture Sources**: Switch between **Full Screen**, specific **Display**, or any open **Window** (`Windows.Graphics.Capture`), plus dedicated native Windows folder pickers for Recordings and Instant Replay.

---

## Verified Hardware Telemetry

Measured on **NVIDIA GeForce RTX 4050 Laptop GPU** (Intel UHD Optimus hybrid laptop, `1920×1080 @ 60 FPS`, release build):

| Metric | Measured Result | Target |
| :--- | :--- | :--- |
| **NVENC CPU→GPU Copy (`host_bytes`)** | **`0 bytes`** | `0` (True Zero-Copy) |
| **D3D11 Texture Registrations** | **`4`** (fixed GPU ring) | Bounded |
| **10 s Live A/V End Delta** | **`20.79 ms`** | `< 40.00 ms` |
| **10-Min Simulated Silence + +2083 ppm Skew** | **`< 22.00 ms`** (auto micro-slip) | `< 40.00 ms` |
| **Output Stream (`ffprobe`)** | `H.264 High` + `AAC-LC 48 kHz Stereo` MP4 | Valid ISO-BMFF |

---

## Architecture

```mermaid
flowchart LR
    WGC["Windows.Graphics.Capture"] -->|"ID3D11Texture2D"| RING["NVIDIA D3D11 4-Slot Ring"]
    RING -->|"Zero-Copy (host_bytes = 0)"| NVENC["NVENC Official API"]
    LB["WASAPI Loopback"] --> MIX["QPC Drift-Locked Mixer"]
    MIC["WASAPI Mic"] --> MIX
    MIX --> AAC["Media Foundation AAC-LC"]
    NVENC -->|"90 kHz VFR PTS"| MP4["MP4 Muxer"]
    AAC -->|"48 kHz PTS"| MP4
    MP4 -.->|"Telemetry & Clip Metadata Only"| UI["Tauri 2 + React Glass UI"]
```

### Repository Structure

```text
pulse-capture/
├── assets/brand/                  # Original SVG icon, wordmark, monochrome & multi-size .ico (16–256)
├── crates/pulse-capture-core/     # Pure-Rust WGC, D3D11, NVENC, WASAPI, MF AAC, A/V sync & MP4 engine
│   └── src/bin/pulse_proto.rs     # Standalone CLI capture & A/V drift verification tool
└── apps/desktop/                  # Tauri 2 + React 19 + TypeScript + Tailwind v4 desktop application
    ├── src/                       # Home, Gallery, Settings, Floating Overlay & First-Run wizard
    └── src-tauri/                 # Native Windows commands, system tray & overlay window manager
```

---

## Design System

Pulse Capture pairs an **NVIDIA App-inspired glass layout** with a crisp dark & light token system:

| Token | Dark Hex | Usage |
| :--- | :--- | :--- |
| Background | `#0B0D14` | Primary canvas |
| Surface / Raised | `#141826` / `#1D2335` | Translucent glass cards & controls (`14 px` radius) |
| Border | `#2A3148` | Subtle 1 px elevation strokes |
| Primary Gradient | `#7C5CFF` → `#22D3EE` | Key actions & rounded-hexagon pulse logo only |
| Recording / Success / Warn | `#FF4D6A` / `#34D399` / `#FBBF24` | Live REC dot, NVENC status, storage alerts |
| Typography | **Sora** + **Inter** | Bundled locally (`@fontsource`), zero external font requests |

---

## Quick Start

### Option A — Download Windows Installer (Recommended)
Grab the latest verified build from [**GitHub Releases**](https://github.com/YounesBDz/pulse-capture/releases):
- **Installer**: `PulseCapture-*-Windows-x64-Setup.exe` (NSIS installer)
- **Portable**: `PulseCapture-*-Windows-x86_64.zip` (unzip & run `pulse-capture.exe`)

### Option B — Build From Source

### Prerequisites
- Windows 10 (1903+) or Windows 11
- Rust stable toolchain (`1.85+`) & Node.js (`20+`)
- Any Windows 10/11 GPU (NVIDIA gets zero-copy NVENC, AMD & Intel get hardware Media Foundation AMF/QSV, older laptops/VMs fall back to built-in Software H.264)

### 1. Run the Desktop App (`pulse-capture.exe`)

```powershell
# Build frontend assets & icons
cd apps\desktop
npm install
npm run gen:icons
npm run build

# Build standalone Windows executable
cd ..\..
cargo build --release -p pulse-capture

# Launch Pulse Capture
.\target\release\pulse-capture.exe
```

### 2. Run the CLI Zero-Copy Prototype & Tests

```powershell
# Run unit tests (clock precision, AVCC parser, 10-minute drift simulation)
cargo test --workspace

# Capture a 10-second 1080p60 clip with system audio (add --mic for microphone)
cargo run --release --bin pulse-proto -- --duration 10 --fps 60 --output clip.mp4
```

---

## Roadmap

- [x] **Milestone 1** — Zero-copy WGC → NVENC D3D11 + WASAPI loopback/mic + Media Foundation AAC + QPC A/V sync (`< 40 ms / 10 min`)
- [x] **Universal Encoder Fallback** — NVIDIA NVENC Zero-Copy → AMD AMF / Intel Quick Sync (Media Foundation HW) → Windows Software H.264 fallback (works on all Windows 10/11 PCs)
- [x] **Desktop UI & Brand** — Recording viewfinder + REC dot SVG/ICO suite, NVIDIA-style Tauri 2 glass UI (Home, Gallery with in-app video preview, Settings, First-Run, Light/Dark themes)
- [x] **Overlay, Tray & Global Hotkeys** — Draggable/resizable/compactable floating overlay with auto-hide on Record/Stop, Win32 `RegisterHotKey` global shortcuts, Pause/Resume, and close-to-tray menu
- [x] **Windows NSIS Installer & CI** — Automated GitHub Actions `.exe` installer, portable `.zip`, `SHA256SUMS.txt`, and `actions/attest-build-provenance`
- [x] **GOP Instant Replay Ring Buffer** — In-memory rolling GOP buffer (30 s – 20 min) for zero-disk-write retroactive clip saving (`Alt+F10`)

---

## License

Dual-licensed under **MIT** or **Apache-2.0**.
