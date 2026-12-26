import { useEffect, useState } from "react";
import { Circle, Square, X } from "lucide-react";
import { api, formatDuration } from "../api";
import type { SystemTelemetry } from "../types";

export function OverlayView() {
  const [tel, setTel] = useState<SystemTelemetry | null>(null);
  const [busy, setBusy] = useState(false);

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
    const id = setInterval(poll, 500);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, []);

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

  return (
    <div
      data-tauri-drag-region
      className="h-screen w-screen flex items-center justify-between px-3.5 bg-[#0B0D14] border border-[#2A3148] select-none cursor-move"
    >
      <div className="flex items-center gap-2.5 pointer-events-none">
        <span
          className={`h-3 w-3 rounded-full shrink-0 ${
            tel?.recording
              ? "bg-[#FF4D6A] animate-rec-dot shadow-[0_0_12px_#FF4D6A]"
              : "bg-[#34D399]"
          }`}
        />
        <span className="font-display text-sm font-bold tabular-nums text-[#F4F6FB]">
          {tel?.recording ? formatDuration(tel.elapsedSec) : "READY"}
        </span>
        <span className="text-xs font-medium text-[#9AA3BA] tabular-nums">
          {tel?.recording ? `${tel.liveFps.toFixed(0)} FPS` : "NVENC"}
        </span>
      </div>

      <div className="flex items-center gap-1.5">
        <button
          onClick={toggle}
          disabled={busy}
          className="px-2.5 py-1.5 rounded-lg text-xs font-semibold flex items-center gap-1.5 cursor-pointer transition bg-[#1D2335] hover:bg-[#2A3148] text-[#F4F6FB] disabled:opacity-50"
          aria-label={tel?.recording ? "Stop recording" : "Start recording"}
        >
          {tel?.recording ? (
            <>
              <Square className="w-3 h-3 text-[#FF4D6A] fill-[#FF4D6A]" />
              Stop
            </>
          ) : (
            <>
              <Circle className="w-3 h-3 text-[#22D3EE] fill-[#22D3EE]" />
              Rec
            </>
          )}
        </button>
        <button
          onClick={() => api.closeOverlayWindow()}
          className="p-1.5 rounded-lg text-[#9AA3BA] hover:text-[#F4F6FB] hover:bg-[#1D2335] cursor-pointer transition"
          aria-label="Close overlay"
          title="Close overlay"
        >
          <X className="w-3.5 h-3.5" />
        </button>
      </div>
    </div>
  );
}
