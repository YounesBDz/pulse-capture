<div align="center">

<img src="assets/brand/pulse-wordmark.svg" alt="Pulse Capture" width="460" />

<br />

**A zero-copy, hardware-accelerated game recorder for Windows 10/11 built in Rust & Tauri 2.**
*NVIDIA App-inspired glass UI • Windows.Graphics.Capture • Official NVENC D3D11 API • QPC Drift-Locked WASAPI AAC • Zero DLL Injection*

<br />

[![Rust](https://img.shields.io/badge/Rust-2024%20Stable-0B0D14?style=for-the-badge&logo=rust&logoColor=7C5CFF)](https://www.rust-lang.org/)
[![Windows 10/11](https://img.shields.io/badge/Windows-10%20%2F%2011-0B0D14?style=for-the-badge&logo=windows&logoColor=22D3EE)](https://microsoft.com/windows)
[![NVENC Zero-Copy](https://img.shields.io/badge/NVENC-Zero--Copy%20D3D11-0B0D14?style=for-the-badge&logo=nvidia&logoColor=34D399)](https://developer.nvidia.com/nvidia-video-codec-sdk)
[![Tauri 2](https://img.shields.io/badge/Tauri-2.0%20+%20React-0B0D14?style=for-the-badge&logo=tauri&logoColor=22D3EE)](https://v2.tauri.app/)
[![License](https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-0B0D14?style=for-the-badge&labelColor=141826&color=7C5CFF)](#license)

</div>

---

## Why Pulse Capture?

Most screen recorders copy frames through system RAM, hook game processes with intrusive DLL injection, or drift out of audio sync during long sessions. **Pulse Capture** keeps the entire video pipeline on the GPU in pure Rust — never sending raw frames through the web UI and never injecting into games.

| Capability | Pulse Capture |
| :--- | :--- |
| **Capture Pipeline** | `Windows.Graphics.Capture` free-threaded D3D11 frame pool (zero DLL injection, anti-cheat safe) |
| **GPU Encoding** | Official NVIDIA NVENC API (`nvEncodeAPI64.dll`) with **zero-copy D3D11 BGRA → 4:2:0** (`host_bytes = 0`) |
| **Optimus / Hybrid Laptops** | Explicitly binds the NVIDIA DXGI adapter without CUDA takeover — captures iGPU-wired displays cleanly |
| **Audio & Sync** | WASAPI loopback + microphone → Media Foundation AAC-LC (48 kHz / 192 kbps), **QPC drift-locked (< 40 ms / 10 min)** |
| **Desktop Experience** | Tauri 2 + React + Tailwind dark/light glass UI, local Sora/Inter fonts, floating always-on-top overlay, system tray |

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

### Prerequisites
- Windows 10 (1903+) or Windows 11
- Rust stable toolchain (`1.85+`) & Node.js (`20+`)
- NVIDIA GPU with current Game Ready / Studio driver (`nvEncodeAPI64.dll`)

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
- [x] **Desktop UI & Brand** — Original SVG logo suite & `.ico`, NVIDIA-style Tauri 2 glass UI (Home, Gallery, Settings, Floating Overlay, First-Run, Light/Dark themes), runnable `pulse-capture.exe`
- [ ] **Multi-Encoder Fallback** — HEVC/AV1 muxing, AMD AMF, Intel Quick Sync, and software fallback
- [ ] **Instant Replay Engine** — GOP-aligned rolling memory ring buffer (30 s – 20 min) & global hotkeys
- [ ] **Installer & CI** — Signed NSIS installer and automated release pipeline

---

## License

Dual-licensed under **MIT** or **Apache-2.0**.
