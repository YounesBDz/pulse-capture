<div align="center">

<img src="assets/brand/pulse-wordmark.svg" alt="Pulse Capture" width="460" />

<br />

**A universal, hardware-accelerated game recorder for every Windows 10/11 PC — 100% Pure Rust.**
*Native GPU UI (Zero WebView2 / Zero Electron) • NVIDIA NVENC Zero-Copy • AMD AMF & Intel Quick Sync HW • Built-in Software H.264 Fallback • GOP Instant Replay • QPC Drift-Locked WASAPI AAC • Zero DLL Injection*

<br />

[![Rust](https://img.shields.io/badge/Rust-2024%20Pure%20Native-0B0D14?style=for-the-badge&logo=rust&logoColor=7C5CFF)](https://www.rust-lang.org/)
[![Windows 10/11](https://img.shields.io/badge/Windows-10%20%2F%2011-0B0D14?style=for-the-badge&logo=windows&logoColor=22D3EE)](https://microsoft.com/windows)
[![Universal GPU](https://img.shields.io/badge/GPU-NVENC%20%7C%20AMF%20%7C%20QSV%20%7C%20SW-0B0D14?style=for-the-badge&logo=nvidia&logoColor=34D399)](https://github.com/YounesBDz/pulse-capture/releases)
[![Zero WebView2](https://img.shields.io/badge/GUI-Zero%20WebView2-0B0D14?style=for-the-badge&logoColor=22D3EE)](#speed-ram--overhead-comparison)
[![GitHub Downloads](https://img.shields.io/github/downloads/YounesBDz/pulse-capture/total?style=for-the-badge&label=Downloads&labelColor=141826&color=34D399)](https://github.com/YounesBDz/pulse-capture/releases)
[![License: MIT / Apache-2.0](https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-0B0D14?style=for-the-badge&labelColor=141826&color=7C5CFF)](#license)

<br /><br />

[![Download Windows Installer](https://img.shields.io/badge/⬇%20Download%20Windows%20Installer%20(.exe)-v0.2.0-7C5CFF?style=for-the-badge&labelColor=141826)](https://github.com/YounesBDz/pulse-capture/releases/download/v0.2.0/PulseCapture-0.2.0-Windows-x64-Setup.exe)
[![Download Portable Zip](https://img.shields.io/badge/⬇%20Download%20Portable%20(.zip)-v0.2.0-22D3EE?style=for-the-badge&labelColor=141826)](https://github.com/YounesBDz/pulse-capture/releases/download/v0.2.0/PulseCapture-0.2.0-Windows-x86_64.zip)
[![All Releases](https://img.shields.io/badge/All%20Releases-GitHub-34D399?style=for-the-badge&labelColor=141826)](https://github.com/YounesBDz/pulse-capture/releases)

<br />

[![Listed on Rustyard](https://rustyard.store/badge.svg)](https://rustyard.store/apps/pulse-capture/)

<br /><br />

<img src="assets/readme/ui-real-home.png" alt="Pulse Capture Desktop UI" width="100%" />

<br /><br />

<img src="assets/readme/ui-real-overlay.png" alt="Pulse Capture Floating Overlay, Built-In Player and System Tray" width="100%" />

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

> **Note:** Pulse Capture v0.2.0 numbers reflect the 100% Pure Rust native GUI release build (`~18.6 MB` standalone executable, zero WebView2/Chromium, verified `host_bytes = 0` on RTX 4050). Competitor ranges reflect typical observed Windows 11 footprints and vary with plugins, scenes, and replay buffer duration.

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
  <img src="assets/readme/design-system.png" alt="Pulse Capture Design System" width="100%" />
</p>

---

## Architecture

```mermaid
flowchart LR
    WGC["Windows.Graphics.Capture"] -->|"ID3D11Texture2D"| RING["D3D11 6-Slot GPU Ring"]
    RING -->|"NVENC Zero-Copy / AMF / QSV / SW"| ENC["Universal Video Encoder"]
    LB["WASAPI Loopback"] --> MIX["QPC Drift-Locked Mixer"]
    MIC["WASAPI Mic"] --> MIX
    MIX --> AAC["Media Foundation AAC-LC"]
    ENC -->|"90 kHz PTS"| OUT["MP4 Muxer / GOP Replay Ring"]
    AAC -->|"48 kHz PTS"| OUT
    OUT -.->|"Telemetry & Metadata Only"| UI["Pure Rust Native GPU UI (Zero WebView2)"]
```

---

## Download

Every release is automatically built by GitHub Actions on `windows-latest` with [`actions/attest-build-provenance`](https://github.com/YounesBDz/pulse-capture/attestations) and `SHA256SUMS.txt`.

- **Windows 10/11 Installer (Recommended):** [PulseCapture-0.2.0-Windows-x64-Setup.exe](https://github.com/YounesBDz/pulse-capture/releases/download/v0.2.0/PulseCapture-0.2.0-Windows-x64-Setup.exe)
- **Portable Executable (No Install):** [PulseCapture-0.2.0-Windows-x86_64.zip](https://github.com/YounesBDz/pulse-capture/releases/download/v0.2.0/PulseCapture-0.2.0-Windows-x86_64.zip)
- **Checksums:** [SHA256SUMS.txt](https://github.com/YounesBDz/pulse-capture/releases/download/v0.2.0/SHA256SUMS.txt) · [All Releases](https://github.com/YounesBDz/pulse-capture/releases)

---

## Build From Source

No Node.js, no Electron, no WebView2 SDK required — just Rust stable on Windows 10/11:

```powershell
# 1. Build Pulse Capture (Pure Rust Native GUI)
cargo build --release -p pulse-capture-native

# 2. Launch Pulse Capture
.\target\release\pulse-capture-native.exe
```

### Run Tests & CLI Prototype
```powershell
cargo test --workspace
cargo run --release --bin pulse-proto -- --duration 10 --fps 60 --output clip.mp4
```

---

## License

Dual-licensed under either of:

- [**MIT License**](LICENSE-MIT)
- [**Apache License, Version 2.0**](LICENSE-APACHE)

at your option.
