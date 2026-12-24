import { open } from "@tauri-apps/plugin-dialog";
import { CheckCircle2, FolderSearch, Info, RefreshCw, RotateCcw, Save, Sparkles, Trash2, XCircle } from "lucide-react";
import type { AppSettings, ToolchainStatus, TrackPresetProfile, UpdateCheckResult } from "../types";

const DEFAULT_BUILT_IN_PRESETS: TrackPresetProfile[] = [
  {
    id: "anime-stealth-thjaen",
    name: "Anime Stealth (TH/JP/EN)",
    audio_langs: ["tha", "jpn", "eng"],
    audio_keywords: ["native", "master", "phonoweld"],
    sub_langs: ["tha", "eng", "jpn"],
    include_image_subs: true,
    video_codec: "av1",
    heights: [2160, 1080, 720, 480],
    abr_tier: "balanced",
    custom_bitrates: {},
    stealth_mode: true,
    normalize_audio: true,
  },
  {
    id: "th-jp-minimal",
    name: "Thai + Japanese Minimal",
    audio_langs: ["tha", "jpn"],
    audio_keywords: ["native", "master"],
    sub_langs: ["tha", "eng"],
    include_image_subs: false,
    video_codec: "h264",
    heights: [1080, 720],
    abr_tier: "balanced",
    custom_bitrates: {},
    stealth_mode: false,
    normalize_audio: true,
  },
  {
    id: "full-archive",
    name: "Full Archive (All Tracks)",
    audio_langs: [],
    audio_keywords: [],
    sub_langs: [],
    include_image_subs: true,
    video_codec: "h264",
    heights: [2160, 1080, 720, 480],
    abr_tier: "high",
    custom_bitrates: {},
    stealth_mode: false,
    normalize_audio: false,
  },
];

interface SettingsViewProps {
  settings: AppSettings;
  onUpdateSettings: (patch: Partial<AppSettings>) => void;
  onSaveSettings: () => Promise<void>;
  toolchains: ToolchainStatus | null;
  onRefreshToolchains: () => Promise<void>;
  updateStatus?: UpdateCheckResult | null;
  isCheckingUpdate?: boolean;
  onCheckForUpdates?: () => void;
  onToggleAutoCheckUpdates?: (enabled: boolean) => void;
  onOpenAbout?: () => void;
}

export function SettingsView({
  settings,
  onUpdateSettings,
  onSaveSettings,
  toolchains,
  onRefreshToolchains,
  updateStatus = null,
  isCheckingUpdate = false,
  onCheckForUpdates,
  onToggleAutoCheckUpdates,
  onOpenAbout,
}: SettingsViewProps) {
  const pickExe = async (field: "ffmpeg_path" | "ffprobe_path", title: string) => {
    const picked = await open({
      multiple: false,
      title,
      filters: [{ name: "Executable", extensions: ["exe"] }],
    });
    if (picked && typeof picked === "string") {
      onUpdateSettings({ [field]: picked });
    }
  };

  return (
    <div className="h-full overflow-y-auto px-6 py-5 space-y-5">
      <div className="flex items-end justify-between gap-4 flex-wrap">
        <div>
          <h1 className="text-[20px] font-semibold tracking-tight text-white">Settings</h1>
          <p className="text-[12.5px] text-slate-400 mt-0.5">
            Configure external <code className="text-cyan-300">ffmpeg.exe</code> /{" "}
            <code className="text-cyan-300">ffprobe.exe</code> paths, defaults, and verify NVIDIA NVENC capabilities.
          </p>
        </div>
        <button
          onClick={onSaveSettings}
          className="h-9 px-4 rounded-lg bg-blue-600 hover:bg-blue-500 text-white text-[12.5px] font-medium flex items-center gap-1.5 cursor-pointer"
        >
          <Save className="w-3.5 h-3.5" />
          Save Settings
        </button>
      </div>

      {/* Binary Paths */}
      <div className="pro-card p-5 space-y-4">
        <div className="flex items-center justify-between">
          <h2 className="text-[14px] font-semibold text-white">External Binaries</h2>
          <button
            onClick={onRefreshToolchains}
            className="h-8 px-3 rounded-lg bg-white/[0.05] hover:bg-white/[0.09] border border-white/[0.08] text-slate-200 text-[12px] flex items-center gap-1.5 cursor-pointer"
          >
            <RefreshCw className="w-3.5 h-3.5" />
            Re-Detect & Verify NVENC
          </button>
        </div>
        <p className="text-[11.5px] text-slate-400">
          Leave blank to auto-detect alongside <code className="text-slate-300">BunkaiHLS.exe</code> or in system <code className="text-slate-300">PATH</code>.
        </p>

        <div className="space-y-3">
          <div className="space-y-1">
            <label className="text-[12px] text-slate-300 font-medium">ffmpeg.exe Path</label>
            <div className="flex gap-2">
              <input
                type="text"
                value={settings.ffmpeg_path}
                onChange={(e) => onUpdateSettings({ ffmpeg_path: e.target.value })}
                placeholder="Auto-detect (sibling exe or PATH)"
                className="pro-input flex-1 h-9 px-3 text-[12.5px] font-mono"
              />
              <button
                onClick={() => pickExe("ffmpeg_path", "Select ffmpeg.exe")}
                className="h-9 px-3 rounded-lg bg-white/[0.05] hover:bg-white/[0.09] border border-white/[0.08] text-slate-200 text-[12px] flex items-center gap-1.5 cursor-pointer"
              >
                <FolderSearch className="w-3.5 h-3.5" />
                Browse
              </button>
            </div>
          </div>

          <div className="space-y-1">
            <label className="text-[12px] text-slate-300 font-medium">ffprobe.exe Path</label>
            <div className="flex gap-2">
              <input
                type="text"
                value={settings.ffprobe_path}
                onChange={(e) => onUpdateSettings({ ffprobe_path: e.target.value })}
                placeholder="Auto-detect (sibling exe or PATH)"
                className="pro-input flex-1 h-9 px-3 text-[12.5px] font-mono"
              />
              <button
                onClick={() => pickExe("ffprobe_path", "Select ffprobe.exe")}
                className="h-9 px-3 rounded-lg bg-white/[0.05] hover:bg-white/[0.09] border border-white/[0.08] text-slate-200 text-[12px] flex items-center gap-1.5 cursor-pointer"
              >
                <FolderSearch className="w-3.5 h-3.5" />
                Browse
              </button>
            </div>
          </div>
        </div>
      </div>

      {/* Toolchain Verification Matrix */}
      {toolchains && (
        <div className="pro-card p-5 space-y-4">
          <h2 className="text-[14px] font-semibold text-white">Detected Capabilities</h2>
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3 text-[12px]">
            <div className="p-3 rounded-lg bg-[#0D1018] border border-white/[0.06] space-y-1">
              <div className="flex items-center justify-between">
                <span className="font-semibold text-white">FFmpeg</span>
                <BadgeOk ok={toolchains.ffmpeg_ok} />
              </div>
              <div className="font-mono text-[11px] text-cyan-300 truncate">{toolchains.ffmpeg_resolved}</div>
              <div className="text-[10.5px] text-slate-400 truncate">{toolchains.ffmpeg_version}</div>
            </div>
            <div className="p-3 rounded-lg bg-[#0D1018] border border-white/[0.06] space-y-1">
              <div className="flex items-center justify-between">
                <span className="font-semibold text-white">FFprobe</span>
                <BadgeOk ok={toolchains.ffprobe_ok} />
              </div>
              <div className="font-mono text-[11px] text-cyan-300 truncate">{toolchains.ffprobe_resolved}</div>
              <div className="text-[10.5px] text-slate-400 truncate">{toolchains.ffprobe_version}</div>
            </div>
          </div>

          <div className="flex flex-wrap gap-2">
            <CapabilityChip label="h264_nvenc" ok={toolchains.has_h264_nvenc} />
            <CapabilityChip label="hevc_nvenc" ok={toolchains.has_hevc_nvenc} />
            <CapabilityChip label="av1_nvenc" ok={toolchains.has_av1_nvenc} />
            <CapabilityChip label="scale_cuda" ok={toolchains.has_scale_cuda} />
            <CapabilityChip label="libx264" ok={toolchains.has_libx264} />
            <CapabilityChip label="libx265" ok={toolchains.has_libx265} />
            <CapabilityChip label="libsvtav1" ok={Boolean(toolchains.has_libsvtav1)} />
            <CapabilityChip label="libwebp" ok={Boolean(toolchains.has_webp)} />
            <CapabilityChip label="zscale" ok={Boolean(toolchains.has_zscale)} />
            <CapabilityChip label="tonemap" ok={Boolean(toolchains.has_tonemap)} />
            <CapabilityChip label="loudnorm" ok={Boolean(toolchains.has_loudnorm)} />
          </div>
        </div>
      )}

      {/* Defaults */}
      <div className="pro-card p-5 space-y-4">
        <h2 className="text-[14px] font-semibold text-white">Encoding Defaults</h2>
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
          <div className="space-y-1">
            <label className="text-[11.5px] text-slate-400">Default Video Codec</label>
            <select
              value={settings.default_video_codec}
              onChange={(e) => onUpdateSettings({ default_video_codec: e.target.value })}
              className="pro-input w-full h-9 px-2.5 text-[12.5px]"
            >
              <option value="h264">H.264 (Maximum Compatibility)</option>
              <option value="hevc">HEVC / H.265 (Smaller Files)</option>
              <option value="av1">AV1 (High Efficiency · RTX 40+ NVENC / SVT-AV1)</option>
            </select>
          </div>
          <div className="space-y-1">
            <label className="text-[11.5px] text-slate-400">Default NVENC Preset</label>
            <select
              value={settings.default_nvenc_preset}
              onChange={(e) => onUpdateSettings({ default_nvenc_preset: e.target.value })}
              className="pro-input w-full h-9 px-2.5 text-[12.5px]"
            >
              {["p1", "p2", "p3", "p4", "p5", "p6", "p7"].map((p) => (
                <option key={p} value={p}>
                  {p}
                </option>
              ))}
            </select>
          </div>
          <div className="space-y-1">
            <label className="text-[11.5px] text-slate-400">Default Segment Duration (sec)</label>
            <input
              type="number"
              min={2}
              max={15}
              step={1}
              value={settings.segment_duration_sec || 4}
              onChange={(e) => {
                const n = Math.max(2, Math.min(15, Math.round(Number(e.target.value) || 4)));
                onUpdateSettings({ segment_duration_sec: n });
              }}
              className="pro-input w-full h-9 px-2.5 text-[12.5px] font-mono tabular-nums"
            />
          </div>
          <div className="space-y-1">
            <label className="text-[11.5px] text-slate-400">ASS Sidecar Preservation</label>
            <label className="h-9 px-3 rounded-lg bg-[#0D1018] border border-white/[0.07] flex items-center gap-2 text-[12.5px] text-slate-200 cursor-pointer">
              <input
                type="checkbox"
                checked={settings.preserve_original_ass}
                onChange={(e) => onUpdateSettings({ preserve_original_ass: e.target.checked })}
                className="accent-cyan-400"
              />
              Preserve .ass alongside .vtt
            </label>
          </div>
        </div>
      </div>

      {/* Saved Track & ABR Presets Manager */}
      <div className="pro-card p-5 space-y-3.5">
        <div className="flex items-center justify-between gap-3 flex-wrap">
          <div>
            <h2 className="text-[14px] font-semibold text-white">
              Saved Track &amp; ABR Presets ({settings.track_presets.length})
            </h2>
            <p className="text-[11.5px] text-slate-400 mt-0.5">
              Rename or remove saved profiles. Click <strong className="text-slate-200">Save Settings</strong> to persist changes to disk.
            </p>
          </div>
          <button
            type="button"
            onClick={() =>
              onUpdateSettings({
                track_presets: DEFAULT_BUILT_IN_PRESETS.map((p) => ({
                  ...p,
                  audio_langs: [...p.audio_langs],
                  audio_keywords: [...p.audio_keywords],
                  sub_langs: [...p.sub_langs],
                  heights: [...p.heights],
                  custom_bitrates: { ...(p.custom_bitrates ?? {}) },
                })),
              })
            }
            className="h-8 px-3 rounded-lg bg-white/[0.05] hover:bg-white/[0.09] border border-white/[0.08] text-slate-200 text-[12px] flex items-center gap-1.5 cursor-pointer"
          >
            <RotateCcw className="w-3.5 h-3.5" />
            Reset Default Presets
          </button>
        </div>

        {settings.track_presets.length === 0 ? (
          <div className="py-6 text-center text-[12px] text-slate-500 border border-dashed border-white/[0.08] rounded-xl">
            No saved presets. Create presets in Transcode / Batch Queue or click Reset Default Presets.
          </div>
        ) : (
          <div className="space-y-2">
            {settings.track_presets.map((preset) => (
              <div
                key={preset.id}
                className="p-3 rounded-lg bg-[#0D1018] border border-white/[0.06] flex items-center gap-3 flex-wrap"
              >
                <input
                  type="text"
                  value={preset.name}
                  onChange={(e) =>
                    onUpdateSettings({
                      track_presets: settings.track_presets.map((p) =>
                        p.id === preset.id ? { ...p, name: e.target.value } : p
                      ),
                    })
                  }
                  className="pro-input h-8 px-2.5 text-[12.5px] font-medium flex-1 min-w-[200px]"
                  aria-label={`Preset name for ${preset.id}`}
                />
                <div className="flex items-center gap-1.5 flex-wrap text-[10.5px] font-mono">
                  <span className="px-2 py-0.5 rounded bg-blue-500/15 border border-blue-400/25 text-blue-200">
                    {preset.video_codec.toUpperCase()}
                  </span>
                  <span className="px-2 py-0.5 rounded bg-white/[0.06] border border-white/[0.08] text-slate-300">
                    {preset.heights.map((h) => `${h}p`).join("/")}
                  </span>
                  <span className="px-2 py-0.5 rounded bg-cyan-500/15 border border-cyan-400/25 text-cyan-200">
                    {preset.abr_tier || "balanced"}
                  </span>
                  <span
                    className={`px-2 py-0.5 rounded border ${
                      preset.stealth_mode
                        ? "bg-emerald-500/15 border-emerald-400/30 text-emerald-200"
                        : "bg-slate-800 border-white/[0.08] text-slate-400"
                    }`}
                  >
                    {preset.stealth_mode ? "Stealth v2" : "Standard"}
                  </span>
                </div>
                <button
                  type="button"
                  onClick={() =>
                    onUpdateSettings({
                      track_presets: settings.track_presets.filter((p) => p.id !== preset.id),
                    })
                  }
                  className="h-8 w-8 rounded-lg bg-white/[0.03] hover:bg-rose-500/20 border border-white/[0.08] hover:border-rose-400/35 text-slate-400 hover:text-rose-200 flex items-center justify-center cursor-pointer"
                  title="Delete preset"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Software Updates */}
      <div className="pro-card p-5 space-y-3.5">
        <div className="flex items-center justify-between gap-3 flex-wrap">
          <div className="flex items-center gap-2">
            <Sparkles className="w-4 h-4 text-emerald-400" />
            <h2 className="text-[14px] font-semibold text-white">
              Software Updates (GitHub Releases)
            </h2>
          </div>
          <div className="flex items-center gap-2 flex-wrap">
            {onOpenAbout && (
              <button
                type="button"
                onClick={onOpenAbout}
                className="h-8 px-3 rounded-lg bg-white/[0.05] hover:bg-white/[0.09] border border-white/[0.08] text-slate-200 text-[12px] flex items-center gap-1.5 cursor-pointer"
              >
                <Info className="w-3.5 h-3.5" />
                About &amp; License
              </button>
            )}
            <button
              type="button"
              disabled={isCheckingUpdate}
              onClick={() => onCheckForUpdates?.()}
              className="h-8 px-3 rounded-lg bg-blue-600 hover:bg-blue-500 disabled:opacity-60 text-white text-[12px] font-medium flex items-center gap-1.5 cursor-pointer"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${isCheckingUpdate ? "animate-spin" : ""}`} />
              {isCheckingUpdate ? "Checking..." : "Check Now"}
            </button>
          </div>
        </div>

        <div className="flex items-center justify-between gap-3 flex-wrap text-[12.5px]">
          <label className="inline-flex items-center gap-2 text-slate-200 cursor-pointer select-none">
            <input
              type="checkbox"
              checked={settings.auto_check_updates ?? true}
              onChange={(e) => {
                if (onToggleAutoCheckUpdates) {
                  onToggleAutoCheckUpdates(e.target.checked);
                } else {
                  onUpdateSettings({ auto_check_updates: e.target.checked });
                }
              }}
              className="accent-cyan-400"
            />
            Auto-check for new releases on startup
          </label>

          <span className="text-[11.5px] font-mono text-slate-400">
            {isCheckingUpdate
              ? "Checking GitHub Releases..."
              : updateStatus?.error
              ? updateStatus.error
              : updateStatus?.update_available && updateStatus.latest_version
              ? `Update available: v${updateStatus.latest_version}`
              : updateStatus
              ? `Up to date (v${updateStatus.current_version})`
              : "Not checked yet"}
          </span>
        </div>
      </div>
    </div>
  );
}

function BadgeOk({ ok }: { ok: boolean }) {
  return ok ? (
    <span className="text-[10.5px] text-emerald-300 flex items-center gap-1">
      <CheckCircle2 className="w-3.5 h-3.5" /> Ready
    </span>
  ) : (
    <span className="text-[10.5px] text-rose-300 flex items-center gap-1">
      <XCircle className="w-3.5 h-3.5" /> Missing
    </span>
  );
}

function CapabilityChip({ label, ok }: { label: string; ok: boolean }) {
  return (
    <span
      className={`text-[11px] font-mono px-2.5 py-1 rounded-lg border ${
        ok
          ? "bg-emerald-500/15 border-emerald-400/30 text-emerald-200"
          : "bg-slate-800/60 border-white/[0.06] text-slate-500"
      }`}
    >
      {ok ? "✓" : "×"} {label}
    </span>
  );
}
