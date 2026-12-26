import { useEffect, useState } from "react";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import {
  Circle,
  GripVertical,
  Maximize2,
  Minimize2,
  Pause,
  Play,
  Square,
  X,
} from "lucide-react";
import { api, formatDuration } from "../api";
import type { SystemTelemetry } from "../types";

export function OverlayView() {
  const [tel, setTel] = useState<SystemTelemetry | null>(null);
  const [busy, setBusy] = useState(false);
  const [compact, setCompact] = useState(false);

  useEffect(() => {
    let active = true;
    const poll = async () => {
      try {
        const next = await api.getTelemetry();
        if (active) setTel(next);
      } catch {
        // ignore transient errors
      }
    };
    poll();
    const id = setInterval(poll, 400);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, []);

  const handleDragStart = async (e: React.MouseEvent) => {
    if (e.button !== 0) return;
    try {
      await getCurrentWebviewWindow().startDragging();
    } catch {
      // fallback to data-tauri-drag-region
    }
  };

  const toggle = async () => {
    if (busy) return;
    setBusy(true);
    try {
      if (tel?.recording) {
        await api.stopRecording();
      } else {
        await api.startRecording();
      }
      const next = await api.getTelemetry();
      setTel(next);
    } finally {
      setBusy(false);
    }
  };

  const togglePause = async () => {
    if (busy || !tel?.recording) return;
    setBusy(true);
    try {
      await api.togglePauseRecording();
      const next = await api.getTelemetry();
      setTel(next);
    } finally {
      setBusy(false);
    }
  };

  const toggleCompact = async () => {
    const next = !compact;
    setCompact(next);
    try {
      await api.setOverlayCompact(next);
    } catch {
      // ignore
    }
  };

  const isRec = tel?.recording ?? false;
  const isPaused = tel?.paused ?? false;

  return (
    <div
      data-tauri-drag-region
      onMouseDown={(e) => {
        if ((e.target as HTMLElement).closest("button")) return;
        handleDragStart(e);
      }}
      className="h-screen w-screen flex items-center justify-between px-2.5 bg-[#0B0D14]/95 border border-[#2A3148] select-none cursor-grab active:cursor-grabbing"
    >
      <div className="flex items-center gap-2 min-w-0">
        <GripVertical className="w-3.5 h-3.5 text-[#9AA3BA]/70 shrink-0" />
        <span
          className={`h-2.5 w-2.5 rounded-full shrink-0 ${
            isRec && !isPaused
              ? "bg-[#FF4D6A] animate-rec-dot shadow-[0_0_12px_#FF4D6A]"
              : isPaused
                ? "bg-[#FBBF24]"
                : "bg-[#34D399]"
          }`}
        />
        <span className="font-display text-xs font-bold tabular-nums text-[#F4F6FB] truncate">
          {isRec ? formatDuration(tel?.elapsedSec ?? 0) : "READY"}
        </span>
        {!compact && (
          <span className="text-[11px] font-medium text-[#9AA3BA] tabular-nums shrink-0">
            {isPaused
              ? "PAUSED"
              : isRec
                ? `${(tel?.liveFps ?? 0).toFixed(0)} FPS`
                : "NVENC"}
          </span>
        )}
      </div>

      <div className="flex items-center gap-1 shrink-0">
        {!compact && isRec && (
          <button
            onClick={togglePause}
            disabled={busy}
            className="p-1.5 rounded-lg bg-[#1D2335] hover:bg-[#2A3148] text-[#F4F6FB] cursor-pointer transition disabled:opacity-50"
            title={isPaused ? "Resume" : "Pause"}
          >
            {isPaused ? (
              <Play className="w-3 h-3 text-[#34D399]" />
            ) : (
              <Pause className="w-3 h-3 text-[#FBBF24]" />
            )}
          </button>
        )}
        {!compact && (
          <button
            onClick={toggle}
            disabled={busy}
            className="px-2 py-1 rounded-lg text-[11px] font-semibold flex items-center gap-1 cursor-pointer transition bg-[#1D2335] hover:bg-[#2A3148] text-[#F4F6FB] disabled:opacity-50"
            aria-label={isRec ? "Stop recording" : "Start recording"}
          >
            {isRec ? (
              <>
                <Square className="w-2.5 h-2.5 text-[#FF4D6A] fill-[#FF4D6A]" />
                Stop
              </>
            ) : (
              <>
                <Circle className="w-2.5 h-2.5 text-[#22D3EE] fill-[#22D3EE]" />
                Rec
              </>
            )}
          </button>
        )}
        <button
          onClick={toggleCompact}
          className="p-1.5 rounded-lg text-[#9AA3BA] hover:text-[#F4F6FB] hover:bg-[#1D2335] cursor-pointer transition"
          title={compact ? "Expand overlay" : "Shrink overlay"}
          aria-label={compact ? "Expand overlay" : "Shrink overlay"}
        >
          {compact ? (
            <Maximize2 className="w-3 h-3" />
          ) : (
            <Minimize2 className="w-3 h-3" />
          )}
        </button>
        <button
          onClick={() => api.closeOverlayWindow()}
          className="p-1.5 rounded-lg text-[#9AA3BA] hover:text-[#F4F6FB] hover:bg-[#1D2335] cursor-pointer transition"
          aria-label="Close overlay"
          title="Close overlay"
        >
          <X className="w-3 h-3" />
        </button>
      </div>
    </div>
  );
}
