export interface HotkeySettings {
  toggleRecord: string;
  saveReplay: string;
  screenshot: string;
  toggleOverlay: string;
}

export interface MonitorInfo {
  index: number;
  hmonitor: number;
  width: number;
  height: number;
  isPrimary: boolean;
}

export interface WindowInfo {
  hwnd: number;
  title: string;
  width: number;
  height: number;
}

export interface CaptureSources {
  monitors: MonitorInfo[];
  windows: WindowInfo[];
}

export interface AppSettings {
  resolution: string;
  fps: number;
  codec: string;
  bitrateMbps: number;
  audioLoopback: boolean;
  audioMic: boolean;
  outputDir: string;
  captureMode: "fullscreen" | "display" | "window";
  monitorIndex: number;
  windowHwnd?: number | null;
  windowTitle?: string | null;
  replayEnabled: boolean;
  replaySeconds: number;
  replayOutputDir: string;
  overlayEnabled: boolean;
  overlayPosition: string;
  theme: "dark" | "light";
  firstRunComplete: boolean;
  hotkeys: HotkeySettings;
}

export interface GpuStatus {
  name: string;
  vramMb: number;
  nvencAvailable: boolean;
  zeroCopyReady: boolean;
}

export interface SystemTelemetry {
  cpuPercent: number;
  ramUsedGb: number;
  ramTotalGb: number;
  gpuName: string;
  gpuVramMb: number;
  nvencAvailable: boolean;
  diskFreeGb: number;
  diskTotalGb: number;
  liveFps: number;
  recording: boolean;
  paused: boolean;
  replayActive: boolean;
  replayBufferedSec: number;
  elapsedSec: number;
  hostBytesZeroCopy: number;
}

export interface ReplaySaveInfo {
  outputPath: string;
  durationSec: number;
}

export interface RecordingFinishInfo {
  outputPath: string;
  durationSec: number;
  videoFrames: number;
  audioFrames: number;
  avEndDeltaMs: number;
  nvencHostBytes: number;
}

export interface ClipItem {
  id: string;
  name: string;
  path: string;
  kind: "video" | "screenshot";
  sizeBytes: number;
  createdMs: number;
  durationSec?: number | null;
  width?: number | null;
  height?: number | null;
}

export interface ToastMessage {
  id: number;
  kind: "success" | "error" | "info";
  title: string;
  detail?: string;
}
