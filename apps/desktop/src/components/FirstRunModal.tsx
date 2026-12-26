import { useState } from "react";
import { CheckCircle2, Cpu, Folder, Play, Sparkles } from "lucide-react";
import { api } from "../api";
import type { AppSettings, GpuStatus, RecordingFinishInfo } from "../types";
import { PulseLogo } from "./Logo";

interface FirstRunModalProps {
  gpu: GpuStatus | null;
  settings: AppSettings;
  onComplete: (updated: AppSettings) => void;
}

export function FirstRunModal({
  gpu,
  settings,
  onComplete,
}: FirstRunModalProps) {
  const [folder, setFolder] = useState(settings.outputDir);
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<RecordingFinishInfo | null>(null);
  const [error, setError] = useState<string | null>(null);

  const runTest = async () => {
    setTesting(true);
    setError(null);
    try {
      await api.saveSettings({ ...settings, outputDir: folder });
      const info = await api.runTestRecording();
      setTestResult(info);
    } catch (e) {
      setError(String(e));
    } finally {
      setTesting(false);
    }
  };

  const finish = async () => {
    const next: AppSettings = {
      ...settings,
      outputDir: folder,
      firstRunComplete: true,
    };
    const saved = await api.saveSettings(next);
    onComplete(saved);
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-md p-6"
      role="dialog"
      aria-modal="true"
      aria-labelledby="first-run-title"
    >
      <div className="pulse-card w-full max-w-xl p-8 flex flex-col gap-6">
        <div className="flex items-center justify-between">
          <PulseLogo size={40} showWordmark />
          <span className="inline-flex items-center gap-1.5 text-xs font-semibold px-3 py-1 rounded-full bg-[var(--raised)] text-[var(--accent)] border border-[var(--border)]">
            <Sparkles className="w-3.5 h-3.5" />
            First-Run Setup
          </span>
        </div>

        <div>
          <h2 id="first-run-title" className="font-display text-2xl font-bold">
            Welcome to Pulse Capture
          </h2>
          <p className="text-sm text-[var(--muted)] mt-1">
            Verify your GPU encoder, choose where clips are saved, and run a 3-second zero-copy check.
          </p>
        </div>

        {/* Step 1: GPU Detection */}
        <div className="p-4 rounded-xl bg-[var(--raised)] border border-[var(--border)] flex items-center justify-between gap-4">
          <div className="flex items-center gap-3">
            <div className="p-2.5 rounded-xl bg-[var(--surface)] border border-[var(--border)]">
              <Cpu className="w-5 h-5 text-[var(--accent)]" />
            </div>
            <div>
              <div className="text-xs uppercase tracking-wider text-[var(--muted)] font-semibold">
                Detected GPU Encoder
              </div>
              <div className="font-display text-sm font-semibold mt-0.5">
                {gpu ? gpu.name : "Scanning hardware..."}
              </div>
            </div>
          </div>
          <span
            className={`text-xs font-semibold px-2.5 py-1 rounded-full ${
              gpu?.nvencAvailable
                ? "bg-[#34D399]/15 text-[#34D399]"
                : "bg-[#FBBF24]/15 text-[#FBBF24]"
            }`}
          >
            {gpu?.nvencAvailable ? "NVENC Zero-Copy" : "Software Ready"}
          </span>
        </div>

        {/* Step 2: Output Folder */}
        <div className="flex flex-col gap-2">
          <label
            htmlFor="first-run-folder"
            className="text-xs font-semibold uppercase tracking-wider text-[var(--muted)] flex items-center gap-2"
          >
            <Folder className="w-3.5 h-3.5" />
            Output Folder
          </label>
          <div className="flex gap-2">
            <input
              id="first-run-folder"
              type="text"
              value={folder}
              onChange={(e) => setFolder(e.target.value)}
              className="flex-1 px-3.5 py-2.5 rounded-xl bg-[var(--raised)] border border-[var(--border)] text-sm text-[var(--text)]"
            />
            <button
              type="button"
              onClick={async () => {
                const picked = await api.pickFolder("Choose Recordings Output Folder");
                if (picked) setFolder(picked);
              }}
              className="px-4 py-2.5 rounded-xl text-xs font-semibold bg-[var(--raised)] hover:bg-[var(--border)] border border-[var(--border)] cursor-pointer shrink-0"
            >
              Browse...
            </button>
          </div>
        </div>

        {/* Step 3: Test Recording */}
        <div className="p-4 rounded-xl bg-[var(--raised)] border border-[var(--border)] flex items-center justify-between gap-4">
          <div className="text-sm">
            <div className="font-semibold">3-Second Hardware Verification</div>
            <div className="text-xs text-[var(--muted)] mt-0.5">
              {testResult
                ? `Passed: ${testResult.videoFrames} frames • A/V delta ${testResult.avEndDeltaMs.toFixed(1)} ms • host_bytes=${testResult.nvencHostBytes}`
                : "Confirms WGC capture, NVENC D3D11 zero-copy, and WASAPI AAC sync."}
            </div>
          </div>
          <button
            onClick={runTest}
            disabled={testing}
            className="px-4 py-2 rounded-xl text-xs font-semibold bg-[var(--surface)] hover:bg-[var(--border)] border border-[var(--border)] flex items-center gap-2 cursor-pointer disabled:opacity-50"
          >
            {testResult ? (
              <CheckCircle2 className="w-4 h-4 text-[#34D399]" />
            ) : (
              <Play className="w-4 h-4 text-[var(--accent)]" />
            )}
            {testing ? "Recording 3s..." : testResult ? "Re-test" : "Run Test"}
          </button>
        </div>

        {error && (
          <div className="text-xs text-[#FF4D6A] bg-[#FF4D6A]/10 border border-[#FF4D6A]/30 rounded-xl px-3.5 py-2.5">
            {error}
          </div>
        )}

        <div className="flex justify-end gap-3 pt-2">
          <button
            onClick={finish}
            className="pulse-grad-btn px-6 py-2.5 rounded-xl text-sm font-semibold cursor-pointer"
          >
            Launch Pulse Capture
          </button>
        </div>
      </div>
    </div>
  );
}
