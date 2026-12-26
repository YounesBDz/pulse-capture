export interface HotkeySettings {
  toggleRecord: string;
  saveReplay: string;
  screenshot: string;
  toggleOverlay: string;
}

export interface AppSettings {
  resolution: string;
  fps: number;
  codec: string;
  bitrateMbps: number;
  audioLoopback: boolean;
  audioMic: boolean;
  outputDir: string;
  replayEnabled: boolean;
  replaySeconds: number;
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
  replayActive: boolean;
  elapsedSec: number;
  hostBytesZeroCopy: number;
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
