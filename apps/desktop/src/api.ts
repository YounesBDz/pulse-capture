import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import type {
  AppSettings,
  CaptureSources,
  ClipItem,
  GpuStatus,
  RecordingFinishInfo,
  ReplaySaveInfo,
  SystemTelemetry,
} from "./types";

export const api = {
  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) =>
    invoke<AppSettings>("save_settings", { settings }),
  getGpuStatus: () => invoke<GpuStatus>("get_gpu_status"),
  getTelemetry: () => invoke<SystemTelemetry>("get_telemetry"),
  listCaptureSources: () => invoke<CaptureSources>("list_capture_sources"),
  pickFolder: (title?: string) => invoke<string | null>("pick_folder", { title }),
  startRecording: () => invoke<string>("start_recording"),
  stopRecording: () => invoke<RecordingFinishInfo>("stop_recording"),
  togglePauseRecording: () => invoke<boolean>("toggle_pause_recording"),
  runTestRecording: () => invoke<RecordingFinishInfo>("run_test_recording"),
  setReplayEnabled: (enabled: boolean) =>
    invoke<boolean>("set_replay_enabled", { enabled }),
  saveReplay: () => invoke<ReplaySaveInfo>("save_replay"),
  takeScreenshot: () => invoke<string>("take_screenshot"),
  listClips: () => invoke<ClipItem[]>("list_clips"),
  renameClip: (oldPath: string, newStem: string) =>
    invoke<string>("rename_clip", { oldPath, newStem }),
  deleteClip: (path: string) => invoke<void>("delete_clip", { path }),
  openOutputFolder: () => invoke<void>("open_output_folder"),
  openReplayFolder: () => invoke<void>("open_replay_folder"),
  openClipExternal: (path: string) =>
    invoke<void>("open_clip_external", { path }),
  toggleOverlayWindow: () => invoke<boolean>("toggle_overlay_window"),
  closeOverlayWindow: () => invoke<void>("close_overlay_window"),
  setOverlayCompact: (compact: boolean) =>
    invoke<void>("set_overlay_compact", { compact }),
  setOverlayPosition: (position: string) =>
    invoke<void>("set_overlay_position", { position }),
};

export function clipMediaUrl(filePath: string): string {
  try {
    return convertFileSrc(filePath);
  } catch {
    return filePath;
  }
}

export function formatDuration(sec: number): string {
  const s = Math.max(0, Math.floor(sec));
  const hrs = Math.floor(s / 3600);
  const mins = Math.floor((s % 3600) / 60);
  const rem = s % 60;
  if (hrs > 0) {
    return `${String(hrs).padStart(2, "0")}:${String(mins).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
  }
  return `${String(mins).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(1)} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb.toFixed(1)} MB`;
  return `${(mb / 1024).toFixed(2)} GB`;
}
