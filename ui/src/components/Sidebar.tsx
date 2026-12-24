import {
  AudioLines,
  CloudUpload,
  Cpu,
  Film,
  Info,
  Layers,
  ListChecks,
  ListVideo,
  PlayCircle,
  Settings,
} from "lucide-react";
import type { GpuStats, NavTab, ToolchainStatus } from "../types";

interface SidebarProps {
  activeTab: NavTab;
  onTabChange: (tab: NavTab) => void;
  gpuStats: GpuStats | null;
  toolchains: ToolchainStatus | null;
  useNvenc: boolean;
  batchCount: number;
  audioCount: number;
  subCount: number;
  chapterCount: number;
  hasPreviewReady: boolean;
  appVersion?: string;
  latestVersion?: string | null;
  hasUpdateAvailable?: boolean;
}

export function Sidebar({
  activeTab,
  onTabChange,
  gpuStats,
  toolchains,
  useNvenc,
  batchCount,
  audioCount,
  subCount,
  chapterCount,
  hasPreviewReady,
  appVersion = "1.3.0",
  latestVersion = null,
  hasUpdateAvailable = false,
}: SidebarProps) {
  const navItems: {
    id: NavTab;
    label: string;
    icon: React.ComponentType<{ className?: string }>;
    badge?: string;
    dot?: boolean;
  }[] = [
    { id: "transcode", label: "Transcode", icon: Film },
    {
      id: "batch",
      label: "Batch Queue",
      icon: ListChecks,
      badge: batchCount > 0 ? `${batchCount}` : undefined,
    },
    {
      id: "audio-subs",
      label: "Audio & Subs",
      icon: AudioLines,
      badge: audioCount + subCount > 0 ? `${audioCount + subCount}` : undefined,
    },
    {
      id: "metadata",
      label: "Metadata & Chapters",
      icon: ListVideo,
      badge: chapterCount > 0 ? `${chapterCount}` : undefined,
    },
    {
      id: "preview",
      label: "Live Preview",
      icon: PlayCircle,
      dot: hasPreviewReady,
    },
    { id: "s3", label: "S3 Upload", icon: CloudUpload },
    { id: "settings", label: "Settings", icon: Settings },
    {
      id: "about",
      label: "About & License",
      icon: Info,
      badge: hasUpdateAvailable ? "NEW" : undefined,
    },
  ];

  const nvencReady =
    Boolean(gpuStats?.available) &&
    Boolean(toolchains?.has_h264_nvenc || toolchains?.has_hevc_nvenc);
  const nvencActive = nvencReady && useNvenc;
  const vramPct =
    gpuStats && gpuStats.vram_total_mb > 0
      ? Math.min(100, Math.round((gpuStats.vram_used_mb / gpuStats.vram_total_mb) * 100))
      : 0;

  return (
    <aside className="w-[228px] shrink-0 bg-[#0C0E14] border-r border-white/[0.07] flex flex-col select-none">
      {/* Brand Header */}
      <div className="px-4 py-4 border-b border-white/[0.06] flex items-center gap-3">
        <div className="w-9 h-9 rounded-xl bg-gradient-to-br from-blue-500/25 via-cyan-500/20 to-indigo-500/25 border border-blue-400/30 flex items-center justify-center shadow-inner">
          <Layers className="w-5 h-5 text-cyan-300" />
        </div>
        <div className="min-w-0 flex-1">
          <div className="text-[15px] font-semibold tracking-tight text-white flex items-center gap-1.5 flex-wrap">
            <span>
              Bunkai<span className="text-cyan-400">HLS</span>
            </span>
            <span className="text-[10px] font-mono font-medium px-1.5 py-0.5 rounded bg-white/[0.06] text-slate-300 leading-none">
              v{appVersion}
            </span>
          </div>
          <div className="flex items-center gap-1.5 mt-0.5 flex-wrap">
            <span className="text-[10px] text-slate-400 tracking-wide uppercase truncate">
              fMP4 · Studio
            </span>
            {hasUpdateAvailable && latestVersion && (
              <button
                type="button"
                onClick={() => onTabChange("about")}
                className="text-[9.5px] font-mono font-semibold px-1.5 py-0.5 rounded-full bg-emerald-500/20 border border-emerald-400/45 text-emerald-200 hover:bg-emerald-500/30 shadow-[0_0_10px_-2px_rgba(52,211,153,0.75)] leading-none cursor-pointer"
                title={`Update available: v${latestVersion}`}
              >
                v{latestVersion} ↑
              </button>
            )}
          </div>
        </div>
      </div>

      {/* Navigation */}
      <nav className="flex-1 px-2.5 py-3 space-y-1 overflow-y-auto">
        {navItems.map((item) => {
          const Icon = item.icon;
          const active = activeTab === item.id;
          return (
            <button
              key={item.id}
              onClick={() => onTabChange(item.id)}
              className={`w-full flex items-center gap-2.5 px-3 py-2.5 rounded-lg text-[13px] font-medium transition-all cursor-pointer ${
                active
                  ? "bg-blue-500/15 text-blue-100 border border-blue-400/25 shadow-[0_0_20px_-8px_rgba(59,130,246,0.6)]"
                  : "text-slate-400 hover:text-slate-200 hover:bg-white/[0.04] border border-transparent"
              }`}
            >
              <Icon className={`w-4 h-4 shrink-0 ${active ? "text-cyan-400" : "text-slate-400"}`} />
              <span className="truncate flex-1 text-left">{item.label}</span>
              {item.dot && (
                <span className="w-2 h-2 rounded-full bg-emerald-400 shadow-[0_0_8px_#34d399]" />
              )}
              {item.badge && (
                <span
                  className={`text-[10px] px-1.5 py-0.5 rounded font-medium tabular-nums ${
                    item.badge === "NEW"
                      ? "bg-emerald-500/20 text-emerald-200 border border-emerald-400/45 shadow-[0_0_10px_-2px_rgba(52,211,153,0.8)] font-semibold"
                      : active
                      ? "bg-cyan-500/20 text-cyan-200"
                      : "bg-white/[0.06] text-slate-300"
                  }`}
                >
                  {item.badge}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      {/* GPU Status Card */}
      <div className="p-3 border-t border-white/[0.06]">
        <div className="rounded-xl bg-[#131620] border border-white/[0.07] p-3 space-y-2.5">
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-1.5">
              <Cpu className={`w-3.5 h-3.5 ${nvencActive ? "text-emerald-400" : "text-amber-400"}`} />
              <span
                className={`text-[11px] font-semibold tracking-wide ${
                  nvencActive ? "text-emerald-300" : "text-amber-300"
                }`}
              >
                {nvencActive ? "NVENC Active" : nvencReady ? "CPU Mode" : "CPU Fallback"}
              </span>
            </div>
            <span
              className={`w-2 h-2 rounded-full ${
                nvencActive
                  ? "bg-emerald-400 shadow-[0_0_8px_#34d399]"
                  : "bg-amber-400"
              }`}
            />
          </div>

          <div className="text-[11px] text-slate-300 truncate font-medium" title={gpuStats?.name}>
            {gpuStats?.available
              ? gpuStats.name.replace("NVIDIA GeForce ", "")
              : "No NVIDIA GPU"}
          </div>

          {gpuStats?.available && (
            <>
              <div className="space-y-1">
                <div className="flex items-center justify-between text-[10.5px] text-slate-400 tabular-nums">
                  <span>VRAM</span>
                  <span>
                    {gpuStats.vram_used_mb} / {gpuStats.vram_total_mb} MB
                  </span>
                </div>
                <div className="h-1.5 w-full bg-white/[0.06] rounded-full overflow-hidden">
                  <div
                    className="h-full bg-gradient-to-r from-blue-500 to-cyan-400 rounded-full transition-all duration-300"
                    style={{ width: `${vramPct}%` }}
                  />
                </div>
              </div>
              <div className="flex items-center justify-between text-[10px] text-slate-500 tabular-nums pt-0.5">
                <span>ENC {gpuStats.enc_util_percent}%</span>
                <span>{toolchains?.has_av1_nvenc ? "AV1 ✓" : `GPU ${gpuStats.gpu_util_percent}%`}</span>
                <span>{gpuStats.temp_c}°C</span>
              </div>
            </>
          )}
        </div>
      </div>
    </aside>
  );
}
