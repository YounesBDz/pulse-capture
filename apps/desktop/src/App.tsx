import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Activity,
  AppWindow,
  Camera,
  CheckCircle2,
  Cpu,
  ExternalLink,
  Film,
  FolderOpen,
  HardDrive,
  Home,
  Image as ImageIcon,
  Keyboard,
  Layers,
  Maximize2,
  Mic,
  Monitor,
  Moon,
  Pause,
  Pencil,
  Play,
  Radio,
  RefreshCw,
  RotateCcw,
  Search,
  Settings,
  Sliders,
  Square,
  Sun,
  Trash2,
  Volume2,
  X,
} from "lucide-react";
import { api, clipMediaUrl, formatBytes, formatDuration } from "./api";
import { FirstRunModal } from "./components/FirstRunModal";
import { PulseLogo } from "./components/Logo";
import type {
  AppSettings,
  CaptureSources,
  ClipItem,
  GpuStatus,
  SystemTelemetry,
  ToastMessage,
} from "./types";

type NavTab = "home" | "gallery" | "settings" | "overlay";
type SettingsTab = "video" | "audio" | "hotkeys" | "storage" | "overlay";

export default function App() {
  const [nav, setNav] = useState<NavTab>("home");
  const [settingsTab, setSettingsTab] = useState<SettingsTab>("video");
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [gpu, setGpu] = useState<GpuStatus | null>(null);
  const [telemetry, setTelemetry] = useState<SystemTelemetry | null>(null);
  const [sources, setSources] = useState<CaptureSources>({
    monitors: [],
    windows: [],
  });
  const [clips, setClips] = useState<ClipItem[]>([]);
  const [loadingClips, setLoadingClips] = useState(false);
  const [busyRecord, setBusyRecord] = useState(false);
  const [busyReplaySave, setBusyReplaySave] = useState(false);
  const [overlayOpen, setOverlayOpen] = useState(false);

  // Gallery state
  const [search, setSearch] = useState("");
  const [filter, setFilter] = useState<"all" | "video" | "screenshot">("all");
  const [previewClip, setPreviewClip] = useState<ClipItem | null>(null);
  const [renaming, setRenaming] = useState<ClipItem | null>(null);
  const [renameText, setRenameText] = useState("");

  // Toasts
  const [toasts, setToasts] = useState<ToastMessage[]>([]);

  const pushToast = useCallback(
    (kind: ToastMessage["kind"], title: string, detail?: string) => {
      const id = Date.now() + Math.random();
      setToasts((prev) => [...prev.slice(-3), { id, kind, title, detail }]);
      setTimeout(() => {
        setToasts((prev) => prev.filter((t) => t.id !== id));
      }, 4200);
    },
    []
  );

  const refreshClips = useCallback(async () => {
    setLoadingClips(true);
    try {
      const items = await api.listClips();
      setClips(items);
    } catch (e) {
      pushToast("error", "Could not scan gallery", String(e));
    } finally {
      setLoadingClips(false);
    }
  }, [pushToast]);

  const refreshSources = useCallback(async () => {
    try {
      const next = await api.listCaptureSources();
      setSources(next);
    } catch (e) {
      pushToast("error", "Could not list displays/windows", String(e));
    }
  }, [pushToast]);

  // Initial load
  useEffect(() => {
    (async () => {
      try {
        const [s, g, t, src] = await Promise.all([
          api.getSettings(),
          api.getGpuStatus(),
          api.getTelemetry(),
          api.listCaptureSources(),
        ]);
        setSettings(s);
        setGpu(g);
        setTelemetry(t);
        setSources(src);
        document.documentElement.setAttribute("data-theme", s.theme || "dark");
        await refreshClips();
      } catch (e) {
        pushToast("error", "Initialization error", String(e));
      }
    })();
  }, [pushToast, refreshClips]);

  // Live telemetry poller (750 ms)
  useEffect(() => {
    const id = setInterval(async () => {
      try {
        const t = await api.getTelemetry();
        setTelemetry(t);
      } catch {
        // ignore transient poll failures
      }
    }, 750);
    return () => clearInterval(id);
  }, []);

  const updateSettings = async (patch: Partial<AppSettings>) => {
    if (!settings) return;
    const next = { ...settings, ...patch };
    setSettings(next);
    if (patch.theme) {
      document.documentElement.setAttribute("data-theme", patch.theme);
    }
    try {
      await api.saveSettings(next);
    } catch (e) {
      pushToast("error", "Failed to save settings", String(e));
    }
  };

  const toggleRecording = async () => {
    if (busyRecord) return;
    setBusyRecord(true);
    try {
      if (telemetry?.recording) {
        const info = await api.stopRecording();
        pushToast(
          "success",
          "Recording saved",
          `${info.videoFrames} frames • A/V delta ${info.avEndDeltaMs.toFixed(1)} ms • Zero-Copy`
        );
        await refreshClips();
      } else {
        await api.startRecording();
        pushToast("info", "Recording started", "NVENC D3D11 zero-copy active");
      }
      const t = await api.getTelemetry();
      setTelemetry(t);
    } catch (e) {
      pushToast("error", "Recording action failed", String(e));
    } finally {
      setBusyRecord(false);
    }
  };

  const toggleReplay = async () => {
    if (!settings) return;
    const next = !settings.replayEnabled;
    try {
      await api.setReplayEnabled(next);
      setSettings({ ...settings, replayEnabled: next });
      pushToast(
        "info",
        next ? "Instant Replay armed" : "Instant Replay paused",
        next ? `Rolling ${settings.replaySeconds}s buffer ready` : undefined
      );
    } catch (e) {
      pushToast("error", "Replay toggle failed", String(e));
    }
  };

  const handleSaveReplay = async () => {
    if (busyReplaySave) return;
    setBusyReplaySave(true);
    try {
      const info = await api.saveReplay();
      pushToast(
        "success",
        "Instant Replay saved!",
        `${info.durationSec.toFixed(1)}s clip • ${info.outputPath.split(/[\\/]/).pop()}`
      );
      await refreshClips();
    } catch (e) {
      pushToast("error", "Could not save replay", String(e));
    } finally {
      setBusyReplaySave(false);
    }
  };

  const handleScreenshot = async () => {
    try {
      const path = await api.takeScreenshot();
      pushToast("success", "Screenshot captured", path.split(/[\\/]/).pop());
      await refreshClips();
    } catch (e) {
      pushToast("error", "Screenshot failed", String(e));
    }
  };

  const handleToggleOverlay = async () => {
    try {
      const open = await api.toggleOverlayWindow();
      setOverlayOpen(open);
      pushToast(
        "info",
        open ? "Floating overlay opened" : "Floating overlay closed"
      );
    } catch (e) {
      pushToast("error", "Overlay toggle failed", String(e));
    }
  };

  const handleRenameSubmit = async () => {
    if (!renaming || !renameText.trim()) return;
    try {
      await api.renameClip(renaming.path, renameText.trim());
      pushToast("success", "Clip renamed");
      setRenaming(null);
      await refreshClips();
    } catch (e) {
      pushToast("error", "Rename failed", String(e));
    }
  };

  const handleDelete = async (clip: ClipItem) => {
    try {
      await api.deleteClip(clip.path);
      pushToast("info", "Clip deleted", clip.name);
      await refreshClips();
    } catch (e) {
      pushToast("error", "Delete failed", String(e));
    }
  };

  const filteredClips = useMemo(() => {
    return clips.filter((c) => {
      if (filter !== "all" && c.kind !== filter) return false;
      if (search.trim()) {
        return c.name.toLowerCase().includes(search.trim().toLowerCase());
      }
      return true;
    });
  }, [clips, filter, search]);

  const isRecording = telemetry?.recording ?? false;
  const isPaused = telemetry?.paused ?? false;
  const theme = settings?.theme ?? "dark";

  const togglePause = async () => {
    try {
      const next = await api.togglePauseRecording();
      pushToast("info", next ? "Recording paused" : "Recording resumed");
      const t = await api.getTelemetry();
      setTelemetry(t);
    } catch (e) {
      pushToast("error", "Pause failed", String(e));
    }
  };

  return (
    <div className="h-screen w-screen flex overflow-hidden bg-[var(--bg)] text-[var(--text)]">
      {/* First-Run Onboarding Modal */}
      {settings && !settings.firstRunComplete && (
        <FirstRunModal
          gpu={gpu}
          settings={settings}
          onComplete={(updated) => {
            setSettings(updated);
            refreshClips();
            pushToast("success", "Setup complete", "Pulse Capture is ready.");
          }}
        />
      )}

      {/* Left NVIDIA App-inspired Navigation Rail */}
      <aside className="w-60 shrink-0 border-r border-[var(--border)] bg-[var(--surface)]/90 backdrop-blur-xl flex flex-col justify-between p-4">
        <div className="flex flex-col gap-6">
          <div className="px-2 pt-1">
            <PulseLogo size={34} showWordmark />
          </div>

          <nav className="flex flex-col gap-1.5" aria-label="Main navigation">
            {[
              { id: "home" as const, label: "Home", icon: Home },
              {
                id: "gallery" as const,
                label: "Gallery",
                icon: Film,
                badge: clips.length > 0 ? String(clips.length) : undefined,
              },
              { id: "settings" as const, label: "Settings", icon: Settings },
              { id: "overlay" as const, label: "Overlay", icon: Layers },
            ].map((item) => {
              const Icon = item.icon;
              const active = nav === item.id;
              return (
                <button
                  key={item.id}
                  onClick={() => setNav(item.id)}
                  className={`w-full flex items-center justify-between px-3.5 py-2.5 rounded-xl text-sm font-medium cursor-pointer transition ${
                    active
                      ? "bg-[var(--raised)] text-[var(--text)] border border-[var(--border)] shadow-sm"
                      : "text-[var(--muted)] hover:text-[var(--text)] hover:bg-[var(--raised)]/60 border border-transparent"
                  }`}
                >
                  <span className="flex items-center gap-3">
                    <Icon
                      className={`w-4 h-4 ${
                        active ? "text-[var(--accent)]" : ""
                      }`}
                    />
                    {item.label}
                  </span>
                  {item.badge && (
                    <span className="text-[11px] font-semibold px-2 py-0.5 rounded-full bg-[var(--surface)] text-[var(--muted)] border border-[var(--border)]">
                      {item.badge}
                    </span>
                  )}
                </button>
              );
            })}
          </nav>
        </div>

        {/* Bottom Hardware Pill */}
        <div className="p-3.5 rounded-xl bg-[var(--raised)] border border-[var(--border)] flex flex-col gap-2">
          <div className="flex items-center justify-between text-xs">
            <span className="text-[var(--muted)] font-medium">GPU Engine</span>
            <span className="inline-flex items-center gap-1 text-[#34D399] font-semibold">
              <span className="w-1.5 h-1.5 rounded-full bg-[#34D399]" />
              {gpu?.nvencAvailable ? "NVENC" : "Ready"}
            </span>
          </div>
          <div className="text-xs font-semibold truncate" title={gpu?.name}>
            {gpu?.name ?? "Detecting GPU..."}
          </div>
          <div className="text-[11px] text-[var(--muted)] flex items-center justify-between">
            <span>Zero-Copy D3D11</span>
            <span className="tabular-nums">
              {gpu?.vramMb ? `${(gpu.vramMb / 1024).toFixed(1)} GB` : "--"}
            </span>
          </div>
        </div>
      </aside>

      {/* Main Content Area */}
      <div className="flex-1 flex flex-col min-w-0 overflow-hidden">
        {/* Top Action Bar */}
        <header className="h-16 shrink-0 border-b border-[var(--border)] bg-[var(--surface)]/70 backdrop-blur-xl px-6 flex items-center justify-between">
          <div className="flex items-center gap-3">
            <h1 className="font-display text-lg font-bold capitalize">{nav}</h1>
            {isRecording && (
              <span className="inline-flex items-center gap-2 px-3 py-1 rounded-full bg-[#FF4D6A]/15 border border-[#FF4D6A]/40 text-[#FF4D6A] text-xs font-semibold tabular-nums">
                <span className="w-2 h-2 rounded-full bg-[#FF4D6A] animate-rec-dot" />
                REC {formatDuration(telemetry?.elapsedSec ?? 0)}
              </span>
            )}
          </div>

          <div className="flex items-center gap-2.5">
            <button
              onClick={handleScreenshot}
              className="px-3.5 py-2 rounded-xl text-xs font-semibold bg-[var(--raised)] hover:bg-[var(--border)] border border-[var(--border)] flex items-center gap-2 cursor-pointer transition"
              title="Capture PNG Screenshot (Alt+F1)"
            >
              <Camera className="w-3.5 h-3.5 text-[var(--accent)]" />
              Screenshot
            </button>
            <button
              onClick={handleToggleOverlay}
              className={`px-3.5 py-2 rounded-xl text-xs font-semibold border flex items-center gap-2 cursor-pointer transition ${
                overlayOpen
                  ? "bg-[var(--primary)]/20 border-[var(--primary)] text-[var(--text)]"
                  : "bg-[var(--raised)] hover:bg-[var(--border)] border-[var(--border)]"
              }`}
              title="Toggle Floating Overlay (Alt+Z)"
            >
              <Layers className="w-3.5 h-3.5 text-[var(--primary)]" />
              Overlay
            </button>
            <button
              onClick={() =>
                updateSettings({ theme: theme === "dark" ? "light" : "dark" })
              }
              className="p-2 rounded-xl bg-[var(--raised)] hover:bg-[var(--border)] border border-[var(--border)] cursor-pointer transition"
              aria-label="Toggle light or dark theme"
              title="Switch Theme"
            >
              {theme === "dark" ? (
                <Sun className="w-4 h-4 text-[#FBBF24]" />
              ) : (
                <Moon className="w-4 h-4 text-[var(--primary)]" />
              )}
            </button>
          </div>
        </header>

        {/* Scrollable Screen Body */}
        <main className="flex-1 overflow-y-auto p-6">
          {/* SCREEN 1: HOME */}
          {nav === "home" && (
            <div className="max-w-6xl mx-auto flex flex-col gap-6">
              {/* Hero Control Banner (NVIDIA App-style) */}
              <section className="pulse-card p-6 relative overflow-hidden">
                <div
                  className="pointer-events-none absolute -top-24 -right-24 w-72 h-72 rounded-full opacity-20 blur-3xl"
                  style={{
                    background:
                      "radial-gradient(circle, #7C5CFF 0%, #22D3EE 60%, transparent 100%)",
                  }}
                />
                <div className="relative flex flex-col lg:flex-row lg:items-center justify-between gap-6">
                  <div className="flex flex-col gap-2">
                    <div className="inline-flex items-center gap-2 text-xs font-semibold text-[var(--accent)]">
                      <Radio className="w-3.5 h-3.5" />
                      {settings?.codec ?? "H.264 (NVENC)"} •{" "}
                      {settings?.fps ?? 60} FPS • {settings?.bitrateMbps ?? 16}{" "}
                      Mbps
                    </div>
                    <h2 className="font-display text-2xl font-bold tracking-tight">
                      {isRecording
                        ? "Capturing Gameplay in Zero-Copy Mode"
                        : "Ready to Capture"}
                    </h2>
                    <p className="text-sm text-[var(--muted)] max-w-xl">
                      Windows.Graphics.Capture directly into NVIDIA NVENC D3D11
                      textures with QPC drift-locked WASAPI AAC audio. Zero DLL
                      injection.
                    </p>
                  </div>

                  <div className="flex flex-wrap items-center gap-3">
                    <button
                      onClick={toggleRecording}
                      disabled={busyRecord}
                      className={`px-7 py-4 rounded-2xl font-display text-sm font-bold flex items-center gap-3 cursor-pointer disabled:opacity-60 ${
                        isRecording
                          ? "bg-[#FF4D6A] hover:bg-[#ff3557] text-white shadow-[0_8px_24px_-6px_rgba(255,77,106,0.65)] transition"
                          : "pulse-grad-btn"
                      }`}
                    >
                      {isRecording ? (
                        <>
                          <Square className="w-4 h-4 fill-white" />
                          Stop Recording ({formatDuration(telemetry?.elapsedSec ?? 0)})
                        </>
                      ) : (
                        <>
                          <span className="w-3 h-3 rounded-full bg-white" />
                          Start Recording
                        </>
                      )}
                    </button>

                    {isRecording && (
                      <button
                        onClick={togglePause}
                        className="px-4 py-4 rounded-2xl border border-[var(--border)] bg-[var(--raised)] hover:bg-[var(--border)] text-sm font-semibold flex items-center gap-2 cursor-pointer transition"
                      >
                        {isPaused ? (
                          <>
                            <Play className="w-4 h-4 text-[#34D399]" />
                            Resume
                          </>
                        ) : (
                          <>
                            <Pause className="w-4 h-4 text-[#FBBF24]" />
                            Pause
                          </>
                        )}
                      </button>
                    )}

                    {/* Instant Replay Switch + Save Replay Button */}
                    <button
                      onClick={toggleReplay}
                      className={`px-4 py-4 rounded-2xl border text-left flex items-center gap-3 cursor-pointer transition ${
                        telemetry?.replayActive
                          ? "bg-[var(--raised)] border-[var(--accent)]"
                          : "bg-[var(--raised)]/60 border-[var(--border)] hover:border-[var(--primary)]/50"
                      }`}
                    >
                      <RotateCcw
                        className={`w-5 h-5 ${
                          telemetry?.replayActive
                            ? "text-[var(--accent)]"
                            : "text-[var(--muted)]"
                        }`}
                      />
                      <div>
                        <div className="text-xs font-semibold">
                          Instant Replay
                        </div>
                        <div className="text-[11px] text-[var(--muted)] tabular-nums">
                          {telemetry?.replayActive
                            ? `Armed • ${Math.floor(telemetry.replayBufferedSec)}s / ${settings?.replaySeconds ?? 120}s`
                            : "Off"}
                        </div>
                      </div>
                    </button>

                    {telemetry?.replayActive && (
                      <button
                        onClick={handleSaveReplay}
                        disabled={busyReplaySave}
                        className="px-4 py-4 rounded-2xl border border-[#34D399]/50 bg-[#34D399]/15 hover:bg-[#34D399]/25 text-[#34D399] text-xs font-bold flex items-center gap-2 cursor-pointer transition disabled:opacity-50"
                        title={`Save last ${settings?.replaySeconds ?? 120}s (${settings?.hotkeys.saveReplay ?? "Alt+F10"})`}
                      >
                        {busyReplaySave ? "Saving..." : "Save Replay"}
                      </button>
                    )}
                  </div>
                </div>
              </section>

              {/* Capture Source Selector + Instant Replay Quick Bar */}
              {settings && (
                <section className="grid grid-cols-1 lg:grid-cols-2 gap-4">
                  {/* Capture Target Card */}
                  <div className="pulse-card p-5 flex flex-col gap-3.5">
                    <div className="flex items-center justify-between">
                      <span className="font-display text-sm font-semibold">
                        Capture Source
                      </span>
                      <button
                        onClick={refreshSources}
                        className="text-xs text-[var(--muted)] hover:text-[var(--text)] flex items-center gap-1.5 cursor-pointer"
                        title="Refresh open windows and displays"
                      >
                        <RefreshCw className="w-3.5 h-3.5" />
                        Refresh
                      </button>
                    </div>

                    <div className="grid grid-cols-3 gap-2">
                      {(
                        [
                          {
                            id: "fullscreen" as const,
                            label: "Full Screen",
                            icon: Maximize2,
                          },
                          {
                            id: "display" as const,
                            label: "Display",
                            icon: Monitor,
                          },
                          {
                            id: "window" as const,
                            label: "Window",
                            icon: AppWindow,
                          },
                        ] as const
                      ).map((m) => {
                        const Icon = m.icon;
                        const active = settings.captureMode === m.id;
                        return (
                          <button
                            key={m.id}
                            onClick={() => {
                              if (m.id === "window") {
                                refreshSources();
                                const firstWin = sources.windows[0];
                                updateSettings({
                                  captureMode: "window",
                                  windowHwnd:
                                    settings.windowHwnd ?? firstWin?.hwnd ?? null,
                                  windowTitle:
                                    settings.windowTitle ?? firstWin?.title ?? null,
                                });
                              } else {
                                updateSettings({ captureMode: m.id });
                              }
                            }}
                            className={`px-3 py-2.5 rounded-xl text-xs font-semibold flex items-center justify-center gap-2 border cursor-pointer transition ${
                              active
                                ? "bg-[var(--raised)] border-[var(--primary)] text-[var(--text)]"
                                : "bg-[var(--surface)] border-[var(--border)] text-[var(--muted)] hover:text-[var(--text)]"
                            }`}
                          >
                            <Icon
                              className={`w-3.5 h-3.5 ${
                                active ? "text-[var(--accent)]" : ""
                              }`}
                            />
                            {m.label}
                          </button>
                        );
                      })}
                    </div>

                    {settings.captureMode === "display" && (
                      <select
                        value={settings.monitorIndex}
                        onChange={(e) =>
                          updateSettings({
                            monitorIndex: Number(e.target.value),
                          })
                        }
                        className="w-full px-3.5 py-2.5 rounded-xl bg-[var(--raised)] border border-[var(--border)] text-sm text-[var(--text)]"
                      >
                        {sources.monitors.map((mon) => (
                          <option key={mon.index} value={mon.index}>
                            Display {mon.index + 1}
                            {mon.isPrimary ? " (Primary)" : ""} — {mon.width}×
                            {mon.height}
                          </option>
                        ))}
                      </select>
                    )}

                    {settings.captureMode === "window" && (
                      <select
                        value={settings.windowHwnd ?? ""}
                        onChange={(e) => {
                          const hwnd = Number(e.target.value);
                          const win = sources.windows.find(
                            (w) => w.hwnd === hwnd
                          );
                          updateSettings({
                            windowHwnd: hwnd || null,
                            windowTitle: win?.title ?? null,
                          });
                        }}
                        className="w-full px-3.5 py-2.5 rounded-xl bg-[var(--raised)] border border-[var(--border)] text-sm text-[var(--text)]"
                      >
                        <option value="">Select an open window...</option>
                        {sources.windows.map((w) => (
                          <option key={w.hwnd} value={w.hwnd}>
                            {w.title} ({w.width}×{w.height})
                          </option>
                        ))}
                      </select>
                    )}

                    {settings.captureMode === "fullscreen" && (
                      <div className="text-xs text-[var(--muted)] px-1">
                        Capturing primary display at native resolution via
                        Windows.Graphics.Capture.
                      </div>
                    )}
                  </div>

                  {/* Instant Replay Folder & Buffer Card */}
                  <div className="pulse-card p-5 flex flex-col gap-3.5">
                    <div className="flex items-center justify-between">
                      <span className="font-display text-sm font-semibold">
                        Instant Replay Output
                      </span>
                      <button
                        onClick={() => api.openReplayFolder()}
                        className="text-xs text-[var(--accent)] hover:underline flex items-center gap-1.5 cursor-pointer"
                      >
                        <FolderOpen className="w-3.5 h-3.5" />
                        Open Replay Folder
                      </button>
                    </div>

                    <div className="flex gap-2">
                      <input
                        type="text"
                        value={settings.replayOutputDir}
                        onChange={(e) =>
                          updateSettings({ replayOutputDir: e.target.value })
                        }
                        className="flex-1 min-w-0 px-3 py-2 rounded-xl bg-[var(--raised)] border border-[var(--border)] text-xs text-[var(--text)]"
                        placeholder="Instant Replay output folder..."
                      />
                      <button
                        onClick={async () => {
                          const picked = await api.pickFolder(
                            "Select Instant Replay Output Folder"
                          );
                          if (picked) {
                            updateSettings({ replayOutputDir: picked });
                            pushToast("success", "Replay folder updated", picked);
                          }
                        }}
                        className="px-3.5 py-2 rounded-xl text-xs font-semibold bg-[var(--raised)] hover:bg-[var(--border)] border border-[var(--border)] cursor-pointer shrink-0"
                      >
                        Browse...
                      </button>
                    </div>

                    <div className="flex items-center justify-between gap-4 text-xs">
                      <span className="text-[var(--muted)] shrink-0">
                        Buffer:{" "}
                        <strong className="text-[var(--text)]">
                          {settings.replaySeconds >= 60
                            ? `${Math.floor(settings.replaySeconds / 60)}m ${
                                settings.replaySeconds % 60
                                  ? `${settings.replaySeconds % 60}s`
                                  : ""
                              }`
                            : `${settings.replaySeconds}s`}
                        </strong>
                      </span>
                      <input
                        type="range"
                        min={30}
                        max={1200}
                        step={30}
                        value={settings.replaySeconds}
                        onChange={(e) =>
                          updateSettings({
                            replaySeconds: Number(e.target.value),
                          })
                        }
                        className="flex-1 accent-[#22D3EE]"
                      />
                    </div>
                  </div>
                </section>
              )}

              {/* Live Telemetry Grid */}
              <section
                className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4"
                aria-label="Live performance telemetry"
              >
                <div className="pulse-card p-5 flex flex-col gap-2">
                  <div className="flex items-center justify-between text-xs text-[var(--muted)]">
                    <span>Capture FPS</span>
                    <Activity className="w-4 h-4 text-[var(--accent)]" />
                  </div>
                  <div className="font-display text-2xl font-bold tabular-nums">
                    {isRecording
                      ? `${(telemetry?.liveFps ?? 0).toFixed(1)}`
                      : `${settings?.fps ?? 60}`}
                    <span className="text-xs font-normal text-[var(--muted)] ml-1.5">
                      {isRecording ? "live" : "target"}
                    </span>
                  </div>
                  <div className="text-[11px] text-[#34D399]">
                    host_bytes = {telemetry?.hostBytesZeroCopy ?? 0} (Zero-Copy)
                  </div>
                </div>

                <div className="pulse-card p-5 flex flex-col gap-2">
                  <div className="flex items-center justify-between text-xs text-[var(--muted)]">
                    <span>CPU Usage</span>
                    <Cpu className="w-4 h-4 text-[var(--primary)]" />
                  </div>
                  <div className="font-display text-2xl font-bold tabular-nums">
                    {(telemetry?.cpuPercent ?? 0).toFixed(1)}%
                  </div>
                  <div className="text-[11px] text-[var(--muted)] tabular-nums">
                    RAM {(telemetry?.ramUsedGb ?? 0).toFixed(1)} /{" "}
                    {(telemetry?.ramTotalGb ?? 0).toFixed(1)} GB
                  </div>
                </div>

                <div className="pulse-card p-5 flex flex-col gap-2">
                  <div className="flex items-center justify-between text-xs text-[var(--muted)]">
                    <span>GPU Encoder</span>
                    <Monitor className="w-4 h-4 text-[#34D399]" />
                  </div>
                  <div className="font-display text-base font-bold truncate mt-1">
                    {telemetry?.gpuName ?? gpu?.name ?? "NVIDIA NVENC"}
                  </div>
                  <div className="text-[11px] text-[#34D399]">
                    {telemetry?.nvencAvailable
                      ? "Hardware NVENC Active"
                      : "Fallback"}
                  </div>
                </div>

                <div className="pulse-card p-5 flex flex-col gap-2">
                  <div className="flex items-center justify-between text-xs text-[var(--muted)]">
                    <span>Disk Space</span>
                    <HardDrive className="w-4 h-4 text-[#FBBF24]" />
                  </div>
                  <div className="font-display text-2xl font-bold tabular-nums">
                    {(telemetry?.diskFreeGb ?? 0).toFixed(1)}
                    <span className="text-xs font-normal text-[var(--muted)] ml-1">
                      GB free
                    </span>
                  </div>
                  <div className="text-[11px] text-[var(--muted)] tabular-nums">
                    of {(telemetry?.diskTotalGb ?? 0).toFixed(0)} GB total
                  </div>
                </div>
              </section>

              {/* Recent Clips */}
              <section className="flex flex-col gap-3">
                <div className="flex items-center justify-between">
                  <h3 className="font-display text-base font-semibold">
                    Recent Captures
                  </h3>
                  <div className="flex items-center gap-2">
                    <button
                      onClick={() => api.openOutputFolder()}
                      className="text-xs font-medium text-[var(--muted)] hover:text-[var(--text)] flex items-center gap-1.5 cursor-pointer"
                    >
                      <FolderOpen className="w-3.5 h-3.5" />
                      Open Folder
                    </button>
                    <button
                      onClick={() => setNav("gallery")}
                      className="text-xs font-semibold text-[var(--accent)] hover:underline cursor-pointer"
                    >
                      View All
                    </button>
                  </div>
                </div>

                {clips.length === 0 ? (
                  <div className="pulse-card p-10 text-center flex flex-col items-center gap-2">
                    <Film className="w-8 h-8 text-[var(--muted)]" />
                    <div className="font-display text-sm font-semibold">
                      No clips yet
                    </div>
                    <p className="text-xs text-[var(--muted)] max-w-sm">
                      Click Start Recording above or press{" "}
                      <kbd className="px-1.5 py-0.5 rounded bg-[var(--raised)] border border-[var(--border)]">
                        {settings?.hotkeys.toggleRecord ?? "Alt+F9"}
                      </kbd>{" "}
                      to capture your first zero-copy clip.
                    </p>
                  </div>
                ) : (
                  <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
                    {clips.slice(0, 6).map((clip) => (
                      <div
                        key={clip.id}
                        className="pulse-card p-4 flex flex-col gap-3"
                      >
                        <button
                          type="button"
                          onClick={() => setPreviewClip(clip)}
                          className="h-32 w-full rounded-xl bg-[var(--raised)] border border-[var(--border)] flex items-center justify-center relative overflow-hidden cursor-pointer group"
                          title="Click to preview"
                        >
                          {clip.kind === "video" ? (
                            <video
                              src={clipMediaUrl(clip.path)}
                              muted
                              preload="metadata"
                              className="w-full h-full object-cover"
                            />
                          ) : (
                            <img
                              src={clipMediaUrl(clip.path)}
                              alt={clip.name}
                              className="w-full h-full object-cover"
                            />
                          )}
                          <div className="absolute inset-0 bg-black/25 opacity-0 group-hover:opacity-100 transition flex items-center justify-center">
                            <span className="p-2.5 rounded-full bg-black/70 text-white">
                              <Play className="w-4 h-4 fill-white" />
                            </span>
                          </div>
                          <span className="absolute top-2.5 right-2.5 text-[10px] font-semibold uppercase px-2 py-0.5 rounded-md bg-black/65 text-white tabular-nums">
                            {clip.kind === "video" && clip.durationSec
                              ? formatDuration(clip.durationSec)
                              : clip.kind}
                          </span>
                        </button>
                        <div className="flex items-center justify-between gap-2">
                          <div className="min-w-0">
                            <div
                              className="text-sm font-semibold truncate"
                              title={clip.name}
                            >
                              {clip.name}
                            </div>
                            <div className="text-[11px] text-[var(--muted)]">
                              {formatBytes(clip.sizeBytes)}
                              {clip.width && clip.height
                                ? ` • ${clip.width}×${clip.height}`
                                : ""}
                            </div>
                          </div>
                          <button
                            onClick={() => setPreviewClip(clip)}
                            className="p-2 rounded-lg bg-[var(--raised)] hover:bg-[var(--border)] cursor-pointer"
                            title="Preview in app"
                          >
                            <Play className="w-3.5 h-3.5 text-[var(--accent)]" />
                          </button>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </section>
            </div>
          )}

          {/* SCREEN 2: GALLERY */}
          {nav === "gallery" && (
            <div className="max-w-6xl mx-auto flex flex-col gap-5">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="relative flex-1 min-w-60 max-w-md">
                  <Search className="w-4 h-4 text-[var(--muted)] absolute left-3.5 top-1/2 -translate-y-1/2" />
                  <input
                    type="text"
                    value={search}
                    onChange={(e) => setSearch(e.target.value)}
                    placeholder="Search recordings and screenshots..."
                    className="w-full pl-10 pr-4 py-2.5 rounded-xl bg-[var(--surface)] border border-[var(--border)] text-sm"
                  />
                </div>

                <div className="flex items-center gap-2">
                  {(["all", "video", "screenshot"] as const).map((f) => (
                    <button
                      key={f}
                      onClick={() => setFilter(f)}
                      className={`px-3.5 py-2 rounded-xl text-xs font-semibold capitalize cursor-pointer border transition ${
                        filter === f
                          ? "bg-[var(--raised)] border-[var(--primary)] text-[var(--text)]"
                          : "bg-[var(--surface)] border-[var(--border)] text-[var(--muted)]"
                      }`}
                    >
                      {f === "all" ? "All" : `${f}s`}
                    </button>
                  ))}
                  <button
                    onClick={() => api.openOutputFolder()}
                    className="px-3.5 py-2 rounded-xl text-xs font-semibold bg-[var(--raised)] border border-[var(--border)] flex items-center gap-1.5 cursor-pointer"
                  >
                    <FolderOpen className="w-3.5 h-3.5" />
                    Folder
                  </button>
                </div>
              </div>

              {loadingClips ? (
                <div className="pulse-card p-12 text-center text-sm text-[var(--muted)]">
                  Loading clips...
                </div>
              ) : filteredClips.length === 0 ? (
                <div className="pulse-card p-12 text-center flex flex-col items-center gap-2">
                  <Film className="w-8 h-8 text-[var(--muted)]" />
                  <div className="font-display text-sm font-semibold">
                    No matching clips
                  </div>
                  <p className="text-xs text-[var(--muted)]">
                    Try clearing the filter or capture a new clip from Home.
                  </p>
                </div>
              ) : (
                <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
                  {filteredClips.map((clip) => (
                    <div
                      key={clip.id}
                      className="pulse-card p-4 flex flex-col gap-3"
                    >
                      <button
                        type="button"
                        onClick={() => setPreviewClip(clip)}
                        className="h-40 w-full rounded-xl bg-[var(--raised)] border border-[var(--border)] flex items-center justify-center relative overflow-hidden cursor-pointer group"
                        title="Click to preview"
                      >
                        {clip.kind === "video" ? (
                          <video
                            src={clipMediaUrl(clip.path)}
                            muted
                            preload="metadata"
                            className="w-full h-full object-cover"
                          />
                        ) : (
                          <img
                            src={clipMediaUrl(clip.path)}
                            alt={clip.name}
                            className="w-full h-full object-cover"
                          />
                        )}
                        <div className="absolute inset-0 bg-black/25 opacity-0 group-hover:opacity-100 transition flex items-center justify-center">
                          <span className="p-3 rounded-full bg-black/70 text-white">
                            <Play className="w-5 h-5 fill-white" />
                          </span>
                        </div>
                        <span className="absolute bottom-2.5 right-2.5 text-[11px] font-semibold px-2 py-0.5 rounded-md bg-black/65 text-white tabular-nums">
                          {clip.kind === "video" && clip.durationSec
                            ? formatDuration(clip.durationSec)
                            : "PNG"}
                        </span>
                      </button>

                      <div className="min-w-0">
                        <div
                          className="text-sm font-semibold truncate"
                          title={clip.name}
                        >
                          {clip.name}
                        </div>
                        <div className="text-xs text-[var(--muted)] mt-0.5">
                          {formatBytes(clip.sizeBytes)}
                          {clip.width && clip.height
                            ? ` • ${clip.width}×${clip.height}`
                            : ""}
                        </div>
                      </div>

                      <div className="flex items-center justify-between pt-1 border-t border-[var(--border)]">
                        <button
                          onClick={() => setPreviewClip(clip)}
                          className="text-xs font-semibold text-[var(--accent)] hover:underline flex items-center gap-1.5 cursor-pointer"
                        >
                          <Play className="w-3.5 h-3.5" />
                          Preview
                        </button>
                        <div className="flex items-center gap-1">
                          <button
                            onClick={() => {
                              setRenaming(clip);
                              setRenameText(clip.name.replace(/\.[^.]+$/, ""));
                            }}
                            className="p-1.5 rounded-lg hover:bg-[var(--raised)] text-[var(--muted)] hover:text-[var(--text)] cursor-pointer"
                            title="Rename"
                          >
                            <Pencil className="w-3.5 h-3.5" />
                          </button>
                          <button
                            onClick={() => handleDelete(clip)}
                            className="p-1.5 rounded-lg hover:bg-[#FF4D6A]/15 text-[var(--muted)] hover:text-[#FF4D6A] cursor-pointer"
                            title="Delete"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                          </button>
                        </div>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}

          {/* SCREEN 3: SETTINGS */}
          {nav === "settings" && settings && (
            <div className="max-w-4xl mx-auto flex flex-col gap-5">
              <div className="flex flex-wrap gap-2">
                {[
                  { id: "video" as const, label: "Video", icon: Sliders },
                  { id: "audio" as const, label: "Audio", icon: Volume2 },
                  { id: "hotkeys" as const, label: "Hotkeys", icon: Keyboard },
                  { id: "storage" as const, label: "Storage", icon: HardDrive },
                  { id: "overlay" as const, label: "Overlay", icon: Layers },
                ].map((t) => {
                  const Icon = t.icon;
                  const active = settingsTab === t.id;
                  return (
                    <button
                      key={t.id}
                      onClick={() => setSettingsTab(t.id)}
                      className={`px-4 py-2 rounded-xl text-xs font-semibold flex items-center gap-2 border cursor-pointer transition ${
                        active
                          ? "bg-[var(--raised)] border-[var(--primary)] text-[var(--text)]"
                          : "bg-[var(--surface)] border-[var(--border)] text-[var(--muted)]"
                      }`}
                    >
                      <Icon className="w-3.5 h-3.5" />
                      {t.label}
                    </button>
                  );
                })}
              </div>

              <div className="pulse-card p-6 flex flex-col gap-5">
                {settingsTab === "video" && (
                  <>
                    <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                      <label className="flex flex-col gap-1.5 text-xs font-semibold text-[var(--muted)]">
                        Resolution
                        <select
                          value={settings.resolution}
                          onChange={(e) =>
                            updateSettings({ resolution: e.target.value })
                          }
                          className="px-3.5 py-2.5 rounded-xl bg-[var(--raised)] border border-[var(--border)] text-sm text-[var(--text)]"
                        >
                          <option value="Native">Native Monitor</option>
                          <option value="1920x1080">1080p (1920×1080)</option>
                          <option value="2560x1440">1440p (2560×1440)</option>
                          <option value="3840x2160">4K (3840×2160)</option>
                        </select>
                      </label>

                      <label className="flex flex-col gap-1.5 text-xs font-semibold text-[var(--muted)]">
                        Frame Rate
                        <select
                          value={settings.fps}
                          onChange={(e) =>
                            updateSettings({ fps: Number(e.target.value) })
                          }
                          className="px-3.5 py-2.5 rounded-xl bg-[var(--raised)] border border-[var(--border)] text-sm text-[var(--text)]"
                        >
                          <option value={30}>30 FPS</option>
                          <option value={60}>60 FPS</option>
                          <option value={120}>120 FPS</option>
                        </select>
                      </label>

                      <label className="flex flex-col gap-1.5 text-xs font-semibold text-[var(--muted)]">
                        Hardware Codec
                        <select
                          value={settings.codec}
                          onChange={(e) =>
                            updateSettings({ codec: e.target.value })
                          }
                          className="px-3.5 py-2.5 rounded-xl bg-[var(--raised)] border border-[var(--border)] text-sm text-[var(--text)]"
                        >
                          <option value="H.264 (NVENC)">
                            H.264 (NVENC Zero-Copy)
                          </option>
                          <option value="HEVC (NVENC)">
                            HEVC / H.265 (NVENC)
                          </option>
                          <option value="AV1 (NVENC)">
                            AV1 (RTX 40 Series)
                          </option>
                        </select>
                      </label>

                      <label className="flex flex-col gap-1.5 text-xs font-semibold text-[var(--muted)]">
                        Bitrate ({settings.bitrateMbps} Mbps)
                        <input
                          type="range"
                          min={4}
                          max={60}
                          step={2}
                          value={settings.bitrateMbps}
                          onChange={(e) =>
                            updateSettings({
                              bitrateMbps: Number(e.target.value),
                            })
                          }
                          className="accent-[#7C5CFF] mt-2"
                        />
                      </label>
                    </div>
                  </>
                )}

                {settingsTab === "audio" && (
                  <div className="flex flex-col gap-4">
                    <div className="flex items-center justify-between p-4 rounded-xl bg-[var(--raised)] border border-[var(--border)]">
                      <div className="flex items-center gap-3">
                        <Volume2 className="w-5 h-5 text-[var(--accent)]" />
                        <div>
                          <div className="text-sm font-semibold">
                            System Audio (WASAPI Loopback)
                          </div>
                          <div className="text-xs text-[var(--muted)]">
                            48 kHz stereo AAC-LC, drift-locked to QPC
                          </div>
                        </div>
                      </div>
                      <input
                        type="checkbox"
                        checked={settings.audioLoopback}
                        onChange={(e) =>
                          updateSettings({ audioLoopback: e.target.checked })
                        }
                        className="w-4 h-4 accent-[#7C5CFF]"
                      />
                    </div>

                    <div className="flex items-center justify-between p-4 rounded-xl bg-[var(--raised)] border border-[var(--border)]">
                      <div className="flex items-center gap-3">
                        <Mic className="w-5 h-5 text-[var(--primary)]" />
                        <div>
                          <div className="text-sm font-semibold">
                            Microphone Input
                          </div>
                          <div className="text-xs text-[var(--muted)]">
                            Mix default capture device with desktop audio
                          </div>
                        </div>
                      </div>
                      <input
                        type="checkbox"
                        checked={settings.audioMic}
                        onChange={(e) =>
                          updateSettings({ audioMic: e.target.checked })
                        }
                        className="w-4 h-4 accent-[#7C5CFF]"
                      />
                    </div>
                  </div>
                )}

                {settingsTab === "hotkeys" && (
                  <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                    {(
                      [
                        ["toggleRecord", "Start / Stop Recording"],
                        ["saveReplay", "Save Instant Replay"],
                        ["screenshot", "Take Screenshot"],
                        ["toggleOverlay", "Toggle Overlay"],
                      ] as const
                    ).map(([key, label]) => (
                      <label
                        key={key}
                        className="flex flex-col gap-1.5 text-xs font-semibold text-[var(--muted)]"
                      >
                        {label}
                        <input
                          type="text"
                          value={settings.hotkeys[key]}
                          onChange={(e) =>
                            updateSettings({
                              hotkeys: {
                                ...settings.hotkeys,
                                [key]: e.target.value,
                              },
                            })
                          }
                          className="px-3.5 py-2.5 rounded-xl bg-[var(--raised)] border border-[var(--border)] text-sm text-[var(--text)] font-mono"
                        />
                      </label>
                    ))}
                  </div>
                )}

                {settingsTab === "storage" && (
                  <div className="flex flex-col gap-5">
                    <div className="flex flex-col gap-1.5">
                      <label className="text-xs font-semibold text-[var(--muted)]">
                        Recordings & Screenshots Output Folder
                      </label>
                      <div className="flex gap-2">
                        <input
                          type="text"
                          value={settings.outputDir}
                          onChange={(e) =>
                            updateSettings({ outputDir: e.target.value })
                          }
                          className="flex-1 px-3.5 py-2.5 rounded-xl bg-[var(--raised)] border border-[var(--border)] text-sm text-[var(--text)]"
                        />
                        <button
                          onClick={async () => {
                            const picked = await api.pickFolder(
                              "Select Recordings Output Folder"
                            );
                            if (picked) {
                              updateSettings({ outputDir: picked });
                              refreshClips();
                              pushToast("success", "Output folder updated", picked);
                            }
                          }}
                          className="px-4 py-2.5 rounded-xl text-xs font-semibold bg-[var(--raised)] hover:bg-[var(--border)] border border-[var(--border)] cursor-pointer shrink-0"
                        >
                          Browse...
                        </button>
                        <button
                          onClick={() => api.openOutputFolder()}
                          className="px-3.5 py-2.5 rounded-xl text-xs font-semibold bg-[var(--raised)] hover:bg-[var(--border)] border border-[var(--border)] cursor-pointer shrink-0"
                          title="Open in Explorer"
                        >
                          <FolderOpen className="w-4 h-4" />
                        </button>
                      </div>
                    </div>

                    <div className="flex flex-col gap-1.5">
                      <label className="text-xs font-semibold text-[var(--muted)]">
                        Instant Replay Output Folder
                      </label>
                      <div className="flex gap-2">
                        <input
                          type="text"
                          value={settings.replayOutputDir}
                          onChange={(e) =>
                            updateSettings({ replayOutputDir: e.target.value })
                          }
                          className="flex-1 px-3.5 py-2.5 rounded-xl bg-[var(--raised)] border border-[var(--border)] text-sm text-[var(--text)]"
                        />
                        <button
                          onClick={async () => {
                            const picked = await api.pickFolder(
                              "Select Instant Replay Output Folder"
                            );
                            if (picked) {
                              updateSettings({ replayOutputDir: picked });
                              pushToast("success", "Replay folder updated", picked);
                            }
                          }}
                          className="px-4 py-2.5 rounded-xl text-xs font-semibold bg-[var(--raised)] hover:bg-[var(--border)] border border-[var(--border)] cursor-pointer shrink-0"
                        >
                          Browse...
                        </button>
                        <button
                          onClick={() => api.openReplayFolder()}
                          className="px-3.5 py-2.5 rounded-xl text-xs font-semibold bg-[var(--raised)] hover:bg-[var(--border)] border border-[var(--border)] cursor-pointer shrink-0"
                          title="Open in Explorer"
                        >
                          <FolderOpen className="w-4 h-4" />
                        </button>
                      </div>
                    </div>

                    <label className="flex flex-col gap-1.5 text-xs font-semibold text-[var(--muted)]">
                      Instant Replay Buffer Duration ({settings.replaySeconds}s)
                      <input
                        type="range"
                        min={30}
                        max={1200}
                        step={30}
                        value={settings.replaySeconds}
                        onChange={(e) =>
                          updateSettings({
                            replaySeconds: Number(e.target.value),
                          })
                        }
                        className="accent-[#22D3EE]"
                      />
                      <span className="text-[11px] font-normal text-[var(--muted)]">
                        Range: 30 seconds to 20 minutes
                      </span>
                    </label>
                  </div>
                )}

                {settingsTab === "overlay" && (
                  <div className="flex flex-col gap-5">
                    <div className="flex items-center justify-between p-4 rounded-xl bg-[var(--raised)] border border-[var(--border)]">
                      <div>
                        <div className="text-sm font-semibold">
                          Compact Floating Status Pill
                        </div>
                        <div className="text-xs text-[var(--muted)]">
                          Draggable, resizable, always-on-top indicator with
                          shrink mode and auto-hide on Record/Stop
                        </div>
                      </div>
                      <button
                        onClick={handleToggleOverlay}
                        className="pulse-grad-btn px-4 py-2 rounded-xl text-xs font-semibold cursor-pointer"
                      >
                        {overlayOpen ? "Close Overlay" : "Launch Overlay"}
                      </button>
                    </div>

                    <div className="flex flex-col gap-2">
                      <span className="text-xs font-semibold text-[var(--muted)]">
                        Overlay Screen Corner
                      </span>
                      <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
                        {(
                          [
                            ["top-right", "Top Right"],
                            ["top-left", "Top Left"],
                            ["bottom-right", "Bottom Right"],
                            ["bottom-left", "Bottom Left"],
                          ] as const
                        ).map(([pos, label]) => {
                          const active = settings.overlayPosition === pos;
                          return (
                            <button
                              key={pos}
                              onClick={async () => {
                                await api.setOverlayPosition(pos);
                                setSettings({ ...settings, overlayPosition: pos });
                                pushToast("info", `Overlay moved to ${label}`);
                              }}
                              className={`px-3 py-2.5 rounded-xl text-xs font-semibold border cursor-pointer transition ${
                                active
                                  ? "bg-[var(--raised)] border-[var(--primary)] text-[var(--text)]"
                                  : "bg-[var(--surface)] border-[var(--border)] text-[var(--muted)]"
                              }`}
                            >
                              {label}
                            </button>
                          );
                        })}
                      </div>
                    </div>
                  </div>
                )}
              </div>
            </div>
          )}

          {/* SCREEN 4: OVERLAY PREVIEW */}
          {nav === "overlay" && (
            <div className="max-w-3xl mx-auto flex flex-col gap-6">
              <div className="pulse-card p-8 flex flex-col items-center gap-6 text-center">
                <h2 className="font-display text-xl font-bold">
                  Floating Game Overlay
                </h2>
                <p className="text-sm text-[var(--muted)] max-w-md">
                  Zero DLL injection. Launches a compact, draggable,
                  always-on-top Tauri window showing live recording state,
                  timer, and capture FPS.
                </p>

                {/* Live Preview Pill */}
                <div className="px-5 py-3 rounded-[14px] bg-[#0B0D14] border border-[#2A3148] shadow-2xl inline-flex items-center gap-4">
                  <span className="w-3 h-3 rounded-full bg-[#FF4D6A] animate-rec-dot shadow-[0_0_12px_#FF4D6A]" />
                  <span className="font-display text-sm font-bold text-[#F4F6FB] tabular-nums">
                    {isRecording
                      ? formatDuration(telemetry?.elapsedSec ?? 0)
                      : "00:42"}
                  </span>
                  <span className="text-xs text-[#9AA3BA] tabular-nums">
                    {isRecording
                      ? `${(telemetry?.liveFps ?? 60).toFixed(0)} FPS`
                      : "60 FPS • NVENC"}
                  </span>
                </div>

                <div className="flex flex-wrap justify-center gap-2">
                  {(
                    [
                      ["top-right", "Top Right"],
                      ["top-left", "Top Left"],
                      ["bottom-right", "Bottom Right"],
                      ["bottom-left", "Bottom Left"],
                    ] as const
                  ).map(([pos, label]) => {
                    const active = (settings?.overlayPosition ?? "top-right") === pos;
                    return (
                      <button
                        key={pos}
                        onClick={async () => {
                          await api.setOverlayPosition(pos);
                          if (settings) {
                            setSettings({ ...settings, overlayPosition: pos });
                          }
                          pushToast("info", `Overlay positioned at ${label}`);
                        }}
                        className={`px-3.5 py-2 rounded-xl text-xs font-semibold border cursor-pointer transition ${
                          active
                            ? "bg-[var(--raised)] border-[var(--primary)] text-[var(--text)]"
                            : "bg-[var(--surface)] border-[var(--border)] text-[var(--muted)]"
                        }`}
                      >
                        {label}
                      </button>
                    );
                  })}
                </div>

                <button
                  onClick={handleToggleOverlay}
                  className="pulse-grad-btn px-6 py-3 rounded-xl text-sm font-semibold cursor-pointer"
                >
                  {overlayOpen
                    ? "Close Floating Overlay Window"
                    : "Open Floating Overlay Window"}
                </button>
              </div>
            </div>
          )}
        </main>
      </div>

      {/* In-App Video & Screenshot Preview Modal */}
      {previewClip && (
        <div
          className="fixed inset-0 z-50 bg-black/80 backdrop-blur-md flex items-center justify-center p-6"
          role="dialog"
          aria-modal="true"
          onClick={() => setPreviewClip(null)}
        >
          <div
            className="pulse-card w-full max-w-4xl p-5 flex flex-col gap-4"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between gap-4">
              <div className="min-w-0">
                <h3 className="font-display text-base font-bold truncate">
                  {previewClip.name}
                </h3>
                <div className="text-xs text-[var(--muted)] mt-0.5">
                  {formatBytes(previewClip.sizeBytes)}
                  {previewClip.width && previewClip.height
                    ? ` • ${previewClip.width}×${previewClip.height}`
                    : ""}
                  {previewClip.durationSec
                    ? ` • ${formatDuration(previewClip.durationSec)}`
                    : ""}
                </div>
              </div>
              <div className="flex items-center gap-2 shrink-0">
                <button
                  onClick={() => api.openClipExternal(previewClip.path)}
                  className="px-3 py-1.5 rounded-lg text-xs font-semibold bg-[var(--raised)] hover:bg-[var(--border)] border border-[var(--border)] flex items-center gap-1.5 cursor-pointer"
                >
                  <ExternalLink className="w-3.5 h-3.5" />
                  External Player
                </button>
                <button
                  onClick={() => setPreviewClip(null)}
                  className="p-1.5 rounded-lg hover:bg-[var(--raised)] cursor-pointer"
                  aria-label="Close preview"
                >
                  <X className="w-4 h-4" />
                </button>
              </div>
            </div>

            <div className="rounded-xl overflow-hidden bg-black border border-[var(--border)] max-h-[68vh] flex items-center justify-center">
              {previewClip.kind === "video" ? (
                <video
                  key={previewClip.path}
                  src={clipMediaUrl(previewClip.path)}
                  controls
                  autoPlay
                  className="w-full max-h-[68vh]"
                />
              ) : (
                <img
                  src={clipMediaUrl(previewClip.path)}
                  alt={previewClip.name}
                  className="max-w-full max-h-[68vh] object-contain"
                />
              )}
            </div>
          </div>
        </div>
      )}

      {/* Rename Dialog */}
      {renaming && (
        <div
          className="fixed inset-0 z-50 bg-black/65 backdrop-blur-sm flex items-center justify-center p-4"
          role="dialog"
          aria-modal="true"
        >
          <div className="pulse-card w-full max-w-md p-6 flex flex-col gap-4">
            <div className="flex items-center justify-between">
              <h3 className="font-display text-base font-bold">Rename Clip</h3>
              <button
                onClick={() => setRenaming(null)}
                className="p-1 rounded-lg hover:bg-[var(--raised)] cursor-pointer"
              >
                <X className="w-4 h-4" />
              </button>
            </div>
            <input
              type="text"
              value={renameText}
              onChange={(e) => setRenameText(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && handleRenameSubmit()}
              className="px-3.5 py-2.5 rounded-xl bg-[var(--raised)] border border-[var(--border)] text-sm"
              autoFocus
            />
            <div className="flex justify-end gap-2">
              <button
                onClick={() => setRenaming(null)}
                className="px-4 py-2 rounded-xl text-xs font-semibold bg-[var(--raised)] border border-[var(--border)] cursor-pointer"
              >
                Cancel
              </button>
              <button
                onClick={handleRenameSubmit}
                className="pulse-grad-btn px-4 py-2 rounded-xl text-xs font-semibold cursor-pointer"
              >
                Save Name
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Toast Stack */}
      <div
        className="fixed bottom-5 right-5 z-50 flex flex-col gap-2 max-w-sm"
        aria-live="polite"
      >
        {toasts.map((t) => (
          <div
            key={t.id}
            className="pulse-card px-4 py-3 flex items-start gap-3 border-l-4"
            style={{
              borderLeftColor:
                t.kind === "success"
                  ? "#34D399"
                  : t.kind === "error"
                    ? "#FF4D6A"
                    : "#22D3EE",
            }}
          >
            <CheckCircle2
              className="w-4 h-4 shrink-0 mt-0.5"
              style={{
                color:
                  t.kind === "success"
                    ? "#34D399"
                    : t.kind === "error"
                      ? "#FF4D6A"
                      : "#22D3EE",
              }}
            />
            <div className="min-w-0">
              <div className="text-xs font-semibold">{t.title}</div>
              {t.detail && (
                <div className="text-[11px] text-[var(--muted)] truncate mt-0.5">
                  {t.detail}
                </div>
              )}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
