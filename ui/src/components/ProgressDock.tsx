import {
  ChevronDown,
  ChevronUp,
  CloudUpload,
  FolderOpen,
  Pause,
  Play,
  Square,
  Terminal,
  Tv2,
} from "lucide-react";
import { useState } from "react";
import { formatBytes, formatDuration } from "../lib/format";
import type { GpuStats, S3UploadProgressEvent, TranscodeProgressEvent } from "../types";

interface ProgressDockProps {
  isRunning: boolean;
  isPaused?: boolean;
  canStart: boolean;
  progress: TranscodeProgressEvent | null;
  s3Uploading?: boolean;
  s3Paused?: boolean;
  s3Progress?: S3UploadProgressEvent | null;
  batchUploadBanner?: { currentEp: number; totalEps: number; label: string } | null;
  gpuStats: GpuStats | null;
  logs: string[];
  outputDir: string;
  hasPreviewReady: boolean;
  onStart: () => void;
  onTogglePause?: () => void;
  onCancel: () => void;
  onTogglePauseUpload?: () => void;
  onCancelUpload?: () => void;
  onPreview: () => void;
  onOpenOutput: () => void;
  onClearLogs: () => void;
}

export function ProgressDock({
  isRunning,
  isPaused = false,
  canStart,
  progress,
  s3Uploading = false,
  s3Paused = false,
  s3Progress = null,
  batchUploadBanner = null,
  gpuStats,
  logs,
  outputDir,
  hasPreviewReady,
  onStart,
  onTogglePause,
  onCancel,
  onTogglePauseUpload,
  onCancelUpload,
  onPreview,
  onOpenOutput,
  onClearLogs,
}: ProgressDockProps) {
  const [showLogs, setShowLogs] = useState(false);

  const pct = progress?.percent ?? 0;
  const speed = progress?.speed || "—";
  const eta =
    progress && progress.eta_sec > 0 && isRunning && !isPaused ? formatDuration(progress.eta_sec) : "—";
  const fps = progress && progress.fps > 0 ? progress.fps.toFixed(1) : "—";
  const statusLabel = isRunning
    ? isPaused
      ? `PAUSED · ${progress?.encoder_label || "FFmpeg suspended"}`
      : progress?.encoder_label || "Initializing FFmpeg..."
    : progress?.status === "complete"
    ? `Complete · ${progress.encoder_label}`
    : progress?.status === "cancelled"
    ? "Cancelled"
    : progress?.status === "error"
    ? "Error"
    : "Ready to transcode";

  return (
    <div className="shrink-0 bg-[#0C0E14]/95 backdrop-blur border-t border-white/[0.08]">
      {/* Expandable Log Drawer */}
      {showLogs && (
        <div className="h-44 border-b border-white/[0.07] bg-[#090B10] flex flex-col">
          <div className="px-4 py-1.5 border-b border-white/[0.06] flex items-center justify-between text-[11px] text-slate-400">
            <span className="flex items-center gap-1.5 font-medium">
              <Terminal className="w-3.5 h-3.5 text-cyan-400" />
              FFmpeg Engine Console ({logs.length} lines)
            </span>
            <button
              onClick={onClearLogs}
              className="text-slate-400 hover:text-slate-200 cursor-pointer"
            >
              Clear
            </button>
          </div>
          <div className="flex-1 overflow-y-auto px-4 py-2 font-mono text-[11px] leading-5 text-slate-300 select-text">
            {logs.length === 0 ? (
              <div className="text-slate-500">No logs yet. Start a transcode to view FFmpeg output.</div>
            ) : (
              logs.map((line, i) => (
                <div
                  key={i}
                  className={
                    line.startsWith("[fallback]")
                      ? "text-amber-300"
                      : line.startsWith("[sub]")
                      ? "text-cyan-300"
                      : line.startsWith("[error]")
                      ? "text-rose-400"
                      : line.startsWith("[cmd]")
                      ? "text-slate-500"
                      : "text-slate-300"
                  }
                >
                  {line}
                </div>
              ))
            )}
          </div>
        </div>
      )}

      {/* Live Storage Upload Progress Strip */}
      {s3Uploading && s3Progress && (
        <div
          className={`px-5 py-2 border-b flex items-center gap-4 tabular-nums ${
            s3Paused
              ? "border-amber-400/25 bg-amber-950/25"
              : "border-emerald-400/20 bg-emerald-950/30"
          }`}
        >
          <CloudUpload
            className={`w-4 h-4 shrink-0 ${
              s3Paused ? "text-amber-300" : "text-emerald-300 animate-pulse"
            }`}
          />
          <div className="flex-1 min-w-0 space-y-1">
            <div className="flex items-center justify-between gap-3 text-[11.5px]">
              <span
                className={`font-medium truncate ${
                  s3Paused ? "text-amber-100" : "text-emerald-100"
                }`}
              >
                {s3Paused ? "PAUSED · " : ""}
                {batchUploadBanner && batchUploadBanner.totalEps > 1
                  ? `EP ${batchUploadBanner.currentEp}/${batchUploadBanner.totalEps} (${batchUploadBanner.label}) · `
                  : ""}
                {s3Progress.stage}
              </span>
              <div className="flex items-center gap-3 text-[11px] text-slate-300 shrink-0">
                <span className="text-emerald-200 font-semibold">{s3Progress.percent.toFixed(1)}%</span>
                <span>
                  {s3Progress.uploaded_files}/{s3Progress.total_files} files
                </span>
                <span>
                  {formatBytes(s3Progress.uploaded_bytes)} / {formatBytes(s3Progress.total_bytes)}
                </span>
                <span className="text-cyan-300">
                  {(s3Progress.speed_mbps / 8).toFixed(1)} MB/s ({s3Progress.speed_mbps.toFixed(1)} Mbps)
                </span>
                {s3Progress.eta_sec > 0 && (
                  <span>ETA {formatDuration(s3Progress.eta_sec)}</span>
                )}
              </div>
            </div>
            <div className="h-1.5 w-full bg-white/[0.08] rounded-full overflow-hidden">
              <div
                className="h-full rounded-full bg-gradient-to-r from-emerald-500 to-cyan-400 transition-all duration-150"
                style={{ width: `${Math.max(0, Math.min(100, s3Progress.percent))}%` }}
              />
            </div>
            {s3Progress.current_key && (
              <div className="text-[10px] text-slate-400 font-mono truncate">
                {s3Progress.current_key}
              </div>
            )}
          </div>
          {onTogglePauseUpload && (
            <button
              type="button"
              onClick={onTogglePauseUpload}
              className={`h-7 px-2.5 rounded-lg text-white text-[11px] font-semibold flex items-center gap-1 cursor-pointer shrink-0 ${
                s3Paused
                  ? "bg-emerald-600/90 hover:bg-emerald-500"
                  : "bg-amber-600/85 hover:bg-amber-500"
              }`}
            >
              {s3Paused ? (
                <>
                  <Play className="w-3 h-3 fill-current" />
                  Resume
                </>
              ) : (
                <>
                  <Pause className="w-3 h-3" />
                  Pause
                </>
              )}
            </button>
          )}
          {onCancelUpload && (
            <button
              type="button"
              onClick={onCancelUpload}
              className="h-7 px-2.5 rounded-lg bg-rose-600/85 hover:bg-rose-500 text-white text-[11px] font-semibold flex items-center gap-1 cursor-pointer shrink-0"
            >
              <Square className="w-3 h-3 fill-current" />
              Cancel Upload
            </button>
          )}
        </div>
      )}

      {/* Main Dock Strip */}
      <div className="px-5 py-3 flex items-center gap-5">
        {/* Progress & Status */}
        <div className="flex-1 min-w-0 space-y-1.5">
          <div className="flex items-center justify-between gap-3 text-[12px]">
            <div className="flex items-center gap-2 min-w-0">
              <span
                className={`w-2 h-2 rounded-full shrink-0 ${
                  isRunning
                    ? isPaused
                      ? "bg-amber-400"
                      : "bg-cyan-400 animate-pulse"
                    : progress?.status === "complete"
                    ? "bg-emerald-400"
                    : progress?.status === "error"
                    ? "bg-rose-400"
                    : "bg-slate-600"
                }`}
              />
              <span className="truncate font-medium text-slate-200">{statusLabel}</span>
            </div>
            <div className="flex items-center gap-4 text-[11.5px] text-slate-400 tabular-nums shrink-0">
              <span className="text-slate-100 font-semibold">{pct.toFixed(1)}%</span>
              <span>Speed <strong className="text-cyan-300 font-medium">{speed}</strong></span>
              <span>FPS <strong className="text-slate-200 font-medium">{fps}</strong></span>
              <span>ETA <strong className="text-slate-200 font-medium">{eta}</strong></span>
              {gpuStats?.available && (
                <span className="hidden xl:inline text-slate-400">
                  VRAM{" "}
                  <strong className="text-blue-300 font-medium">
                    {gpuStats.vram_used_mb}/{gpuStats.vram_total_mb} MB
                  </strong>
                </span>
              )}
            </div>
          </div>
          <div className="h-2 w-full bg-white/[0.06] rounded-full overflow-hidden">
            <div
              className={`h-full rounded-full transition-all duration-200 ${
                progress?.status === "error"
                  ? "bg-rose-500"
                  : progress?.status === "complete"
                  ? "bg-gradient-to-r from-emerald-500 to-cyan-400"
                  : "bg-gradient-to-r from-blue-500 via-cyan-400 to-sky-300"
              }`}
              style={{ width: `${Math.max(0, Math.min(100, pct))}%` }}
            />
          </div>
        </div>

        {/* Action Buttons */}
        <div className="flex items-center gap-2 shrink-0">
          <button
            onClick={() => setShowLogs((v) => !v)}
            className="h-9 px-2.5 rounded-lg border border-white/[0.08] bg-white/[0.03] hover:bg-white/[0.07] text-slate-300 flex items-center gap-1 text-[12px] cursor-pointer"
            title="Toggle FFmpeg console"
          >
            <Terminal className="w-3.5 h-3.5" />
            {showLogs ? <ChevronDown className="w-3.5 h-3.5" /> : <ChevronUp className="w-3.5 h-3.5" />}
          </button>

          <button
            onClick={onOpenOutput}
            disabled={!outputDir}
            className="h-9 px-3 rounded-lg border border-white/[0.08] bg-white/[0.03] hover:bg-white/[0.07] disabled:opacity-40 disabled:cursor-not-allowed text-slate-200 flex items-center gap-1.5 text-[12.5px] font-medium cursor-pointer"
          >
            <FolderOpen className="w-3.5 h-3.5 text-slate-300" />
            <span>Open Output</span>
          </button>

          <button
            onClick={onPreview}
            disabled={isRunning || (!outputDir && !hasPreviewReady)}
            className={`h-9 px-3 rounded-lg border flex items-center gap-1.5 text-[12.5px] font-medium transition cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed ${
              hasPreviewReady
                ? "border-cyan-400/35 bg-cyan-500/15 hover:bg-cyan-500/25 text-cyan-200"
                : "border-white/[0.08] bg-white/[0.03] hover:bg-white/[0.07] text-slate-200"
            }`}
          >
            <Tv2 className="w-3.5 h-3.5" />
            <span>Preview Stream</span>
          </button>

          {isRunning ? (
            <div className="flex items-center gap-1.5">
              {onTogglePause && (
                <button
                  type="button"
                  onClick={onTogglePause}
                  className={`h-9 px-3.5 rounded-lg text-white flex items-center gap-1.5 text-[12.5px] font-semibold shadow-lg cursor-pointer ${
                    isPaused
                      ? "bg-emerald-600 hover:bg-emerald-500 shadow-emerald-950/50"
                      : "bg-amber-600 hover:bg-amber-500 shadow-amber-950/50"
                  }`}
                >
                  {isPaused ? (
                    <>
                      <Play className="w-3.5 h-3.5 fill-current" />
                      <span>Resume</span>
                    </>
                  ) : (
                    <>
                      <Pause className="w-3.5 h-3.5" />
                      <span>Pause</span>
                    </>
                  )}
                </button>
              )}
              <button
                type="button"
                onClick={onCancel}
                className="h-9 px-4 rounded-lg bg-rose-600 hover:bg-rose-500 text-white flex items-center gap-1.5 text-[12.5px] font-semibold shadow-lg shadow-rose-950/50 cursor-pointer"
              >
                <Square className="w-3.5 h-3.5 fill-current" />
                <span>Stop</span>
              </button>
            </div>
          ) : (
            <button
              onClick={onStart}
              disabled={!canStart}
              className="h-9 px-4 rounded-lg bg-gradient-to-r from-blue-600 to-cyan-500 hover:from-blue-500 hover:to-cyan-400 disabled:from-slate-700 disabled:to-slate-700 disabled:text-slate-400 disabled:cursor-not-allowed text-white flex items-center gap-1.5 text-[12.5px] font-semibold shadow-lg shadow-blue-950/50 cursor-pointer"
            >
              <Play className="w-3.5 h-3.5 fill-current" />
              <span>Start Transcode</span>
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
