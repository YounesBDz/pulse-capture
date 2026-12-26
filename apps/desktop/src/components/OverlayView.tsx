import { useEffect, useState } from "react";
import { Square, Circle } from "lucide-react";
import { api, formatDuration } from "../api";
import type { SystemTelemetry } from "../types";

export function OverlayView() {
  const [tel, setTel] = useState<SystemTelemetry | null>(null);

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
    if (tel?.recording) {
      await api.stopRecording();
    } else {
      await api.startRecording();
    }
  };

  return (
    <div
      data-tauri-drag-region
      className="h-screen w-screen flex items-center justify-between px-4 bg-[#0B0D14]/95 border border-[#2A3148] rounded-[14px] select-none"
    >
      <div className="flex items-center gap-3 pointer-events-none">
        <span
          className={`h-3 w-3 rounded-full ${
            tel?.recording
              ? "bg-[#FF4D6A] animate-rec-dot shadow-[0_0_12px_#FF4D6A]"
              : "bg-[#34D399]"
          }`}
        />
        <span className="font-display text-sm font-semibold tabular-nums text-[#F4F6FB]">
          {tel?.recording ? formatDuration(tel.elapsedSec) : "READY"}
        </span>
        <span className="text-xs font-medium text-[#9AA3BA] tabular-nums">
          {tel?.recording ? `${tel.liveFps.toFixed(0)} FPS` : "NVENC"}
        </span>
      </div>
      <button
        onClick={toggle}
        className="px-2.5 py-1.5 rounded-lg text-xs font-semibold flex items-center gap-1.5 cursor-pointer transition bg-[#1D2335] hover:bg-[#2A3148] text-[#F4F6FB]"
        aria-label={tel?.recording ? "Stop recording" : "Start recording"}
      >
        {tel?.recording ? (
          <>
            <Square className="w-3.5 h-3.5 text-[#FF4D6A] fill-[#FF4D6A]" />
            Stop
          </>
        ) : (
          <>
            <Circle className="w-3.5 h-3.5 text-[#22D3EE] fill-[#22D3EE]" />
            Rec
          </>
        )}
      </button>
    </div>
  );
}
