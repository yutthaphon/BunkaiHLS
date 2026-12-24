import {
  AlertTriangle,
  AudioLines,
  Check,
  Cpu,
  Film,
  FolderOpen,
  HardDrive,
  SlidersHorizontal,
  Subtitles,
  Upload,
  Zap,
} from "lucide-react";
import { channelLabel, formatBytes, formatDuration, langBadge } from "../lib/format";
import {
  ABR_TIER_LABELS,
  ENCODER_ABR_META,
  estimateEpisodeSizeMb,
  getEncoderAbrPresets,
  resolveEncoderResolutionTargets,
  type AbrQualityTier,
  type AudioSelection,
  type LogoOverlayConfig,
  type ProbeResult,
  type ResolutionTarget,
  type SubtitleSelection,
  type TrackPresetProfile,
} from "../types";

interface TranscodeViewProps {
  probe: ProbeResult | null;
  probing: boolean;
  isDraggingFile: boolean;
  outputDir: string;
  onPickInput: () => void;
  onPickOutput: () => void;
  onOutputDirChange: (v: string) => void;
  selectedHeights: number[];
  onToggleHeight: (h: number) => void;
  abrTier: AbrQualityTier;
  onAbrTierChange: (tier: AbrQualityTier) => void;
  customBitrates: Record<number, number>;
  onCustomBitrateChange: (h: number, kbps: number) => void;
  onResetCodecBitrates: () => void;
  videoCodec: "h264" | "hevc" | "av1";
  onVideoCodecChange: (c: "h264" | "hevc" | "av1") => void;
  useNvenc: boolean;
  onUseNvencChange: (v: boolean) => void;
  nvencPreset: string;
  onNvencPresetChange: (p: string) => void;
  segmentDuration: number;
  onSegmentDurationChange: (s: number) => void;
  nvencAvailable: boolean;
  audioTracks: AudioSelection[];
  onUpdateAudio: (uid: string, patch: Partial<AudioSelection>) => void;
  subTracks: SubtitleSelection[];
  onUpdateSub: (uid: string, patch: Partial<SubtitleSelection>) => void;
  onOpenAudioSubsTab: () => void;
  onBulkAudioFilter: (mode: "all" | "thjaen" | "none" | "copy_aac" | "encode_aac") => void;
  onBulkSubFilter: (mode: "all" | "thjaen" | "none") => void;
  clipEnabled: boolean;
  onClipEnabledChange: (v: boolean) => void;
  clipStartSec: number;
  onClipStartChange: (v: number) => void;
  clipDurationSec: number;
  onClipDurationChange: (v: number) => void;
  generateThumbnails: boolean;
  onGenerateThumbnailsChange: (v: boolean) => void;
  generatePoster: boolean;
  onGeneratePosterChange: (v: boolean) => void;
  hdrToSdr: boolean;
  onHdrToSdrChange: (v: boolean) => void;
  normalizeAudio: boolean;
  onNormalizeAudioChange: (v: boolean) => void;
  loudnessTargetLufs: number;
  onLoudnessTargetChange: (v: number) => void;
  encryptAes128: boolean;
  onEncryptAes128Change: (v: boolean) => void;
  aes128KeyUrl: string;
  onAes128KeyUrlChange: (v: string) => void;
  stealthMode: boolean;
  onStealthModeChange: (v: boolean) => void;
  logoOverlay: LogoOverlayConfig;
  onLogoOverlayChange: (patch: Partial<LogoOverlayConfig>) => void;
  onPickLogoFile: () => void;
  forensicWatermark: string;
  onForensicWatermarkChange: (v: string) => void;
  presets: TrackPresetProfile[];
  onApplyPreset: (id: string) => void;
  onSavePreset: (name: string) => void;
}

const NVENC_PRESETS = [
  { id: "p1", label: "p1", hint: "Fastest" },
  { id: "p2", label: "p2", hint: "Faster" },
  { id: "p3", label: "p3", hint: "Fast" },
  { id: "p4", label: "p4", hint: "Balanced" },
  { id: "p5", label: "p5", hint: "Good" },
  { id: "p6", label: "p6", hint: "Better" },
  { id: "p7", label: "p7", hint: "Best" },
];

export function TranscodeView({
  probe,
  probing,
  isDraggingFile,
  outputDir,
  onPickInput,
  onPickOutput,
  onOutputDirChange,
  selectedHeights,
  onToggleHeight,
  abrTier,
  onAbrTierChange,
  customBitrates,
  onCustomBitrateChange,
  onResetCodecBitrates,
  videoCodec,
  onVideoCodecChange,
  useNvenc,
  onUseNvencChange,
  nvencPreset,
  onNvencPresetChange,
  segmentDuration,
  onSegmentDurationChange,
  nvencAvailable,
  audioTracks,
  onUpdateAudio,
  subTracks,
  onUpdateSub,
  onOpenAudioSubsTab,
  onBulkAudioFilter,
  onBulkSubFilter,
  clipEnabled,
  onClipEnabledChange,
  clipStartSec,
  onClipStartChange,
  clipDurationSec,
  onClipDurationChange,
  generateThumbnails,
  onGenerateThumbnailsChange,
  generatePoster,
  onGeneratePosterChange,
  hdrToSdr,
  onHdrToSdrChange,
  normalizeAudio,
  onNormalizeAudioChange,
  loudnessTargetLufs,
  onLoudnessTargetChange,
  encryptAes128,
  onEncryptAes128Change,
  aes128KeyUrl,
  onAes128KeyUrlChange,
  stealthMode,
  onStealthModeChange,
  logoOverlay,
  onLogoOverlayChange,
  onPickLogoFile,
  forensicWatermark,
  onForensicWatermarkChange,
  presets,
  onApplyPreset,
  onSavePreset,
}: TranscodeViewProps) {
  const gopFrames = probe ? Math.max(24, Math.round(probe.video.fps) * 2) : 48;
  const abrMeta = ENCODER_ABR_META[videoCodec];
  const abrPresets = getEncoderAbrPresets(videoCodec, abrTier);
  const resolvedTargets = resolveEncoderResolutionTargets(
    videoCodec,
    selectedHeights,
    customBitrates,
    abrTier
  );
  const estSizeMb = estimateEpisodeSizeMb(
    resolvedTargets,
    probe?.duration_sec || 1440,
    audioTracks.filter((a) => a.enabled).length || 1
  );

  return (
    <div className="h-full overflow-y-auto px-6 py-5 space-y-5">
      {/* Header */}
      <div className="flex items-end justify-between gap-4">
        <div>
          <h1 className="text-[20px] font-semibold tracking-tight text-white">
            Demuxed fMP4 HLS Transcode
          </h1>
          <p className="text-[12.5px] text-slate-400 mt-0.5">
            Convert Matroska (.mkv) into S3-ready multi-resolution HLS v7 with aligned GOP keyframes, demuxed audio, and WebVTT/ASS subtitles.
          </p>
        </div>
        <div className="flex items-center gap-2 flex-wrap">
          {presets.length > 0 && (
            <select
              aria-label="Apply Smart Track Preset"
              defaultValue=""
              onChange={(e) => {
                if (e.target.value) onApplyPreset(e.target.value);
                e.target.value = "";
              }}
              className="pro-input h-8 px-2.5 text-[11.5px] text-cyan-200"
            >
              <option value="">Apply Track Preset…</option>
              {presets.map((p) => (
                <option key={p.id} value={p.id}>{p.name}</option>
              ))}
            </select>
          )}
          <button
            type="button"
            onClick={() => {
              const name = window.prompt("Save current track/codec settings as Preset:");
              if (name?.trim()) onSavePreset(name.trim());
            }}
            className="h-8 px-2.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-[11px] text-slate-200 cursor-pointer"
          >
            Save Preset
          </button>
          <div className="flex items-center gap-2 text-[11px] text-slate-400 bg-white/[0.03] border border-white/[0.07] rounded-lg px-3 py-1.5 tabular-nums">
            <span>GOP</span>
            <strong className="text-cyan-300">{gopFrames}f</strong>
            <span className="text-slate-600">|</span>
            <span>SEG</span>
            <strong className="text-slate-200">{segmentDuration}s</strong>
            <span className="text-slate-600">|</span>
            <span>HLS</span>
            <strong className="text-blue-300">v7 fMP4</strong>
          </div>
        </div>
      </div>

      {/* Drag & Drop Source MKV Card */}
      <div
        onClick={onPickInput}
        className={`pro-card p-5 transition-all cursor-pointer relative overflow-hidden ${
          isDraggingFile
            ? "border-cyan-400 bg-cyan-500/10 ring-2 ring-cyan-400/30"
            : probe
            ? "hover:border-blue-400/40"
            : "border-dashed border-white/15 hover:border-blue-400/50"
        }`}
      >
        {!probe ? (
          <div className="py-7 flex flex-col items-center justify-center text-center gap-3">
            <div className="w-12 h-12 rounded-2xl bg-gradient-to-br from-blue-500/20 to-cyan-500/20 border border-blue-400/30 flex items-center justify-center">
              <Upload className="w-6 h-6 text-cyan-300" />
            </div>
            <div>
              <div className="text-[14.5px] font-semibold text-white">
                {probing
                  ? "Probing media streams with ffprobe..."
                  : isDraggingFile
                  ? "Drop .mkv video file to inspect"
                  : "Drop an .mkv file here or click to browse"}
              </div>
              <div className="text-[12px] text-slate-400 mt-1">
                Auto-detects resolution, FPS, 8/10-bit profile, DTS/TrueHD audio tracks, text vs PGS/VobSub subtitles, and chapters
              </div>
            </div>
          </div>
        ) : (
          <div className="flex flex-col lg:flex-row lg:items-center justify-between gap-4">
            <div className="flex items-start gap-3.5 min-w-0">
              <div className="w-11 h-11 rounded-xl bg-blue-500/15 border border-blue-400/30 flex items-center justify-center shrink-0 mt-0.5">
                <Film className="w-5 h-5 text-blue-300" />
              </div>
              <div className="min-w-0">
                <div className="flex items-center gap-2 flex-wrap">
                  <span className="text-[14.5px] font-semibold text-white truncate max-w-[460px]">
                    {probe.file_name}
                  </span>
                  <span className="text-[10.5px] px-2 py-0.5 rounded bg-blue-500/15 text-blue-200 border border-blue-400/25 font-medium uppercase">
                    {probe.video.codec_name} · {probe.video.bit_depth}-bit
                  </span>
                  {probe.video.is_hdr && (
                    <span className="text-[10.5px] px-2 py-0.5 rounded bg-amber-500/20 text-amber-200 border border-amber-400/35 font-semibold">
                      HDR10 / HLG
                    </span>
                  )}
                  <span
                    className={`text-[10.5px] px-2 py-0.5 rounded font-medium border ${
                      probe.video.hwdecode_compatible
                        ? "bg-emerald-500/15 text-emerald-300 border-emerald-400/25"
                        : "bg-amber-500/15 text-amber-300 border-amber-400/25"
                    }`}
                  >
                    {probe.video.hwdecode_compatible
                      ? "Zero-Copy NVDEC Ready"
                      : "SW Decode → CUDA Scale"}
                  </span>
                </div>
                <div className="text-[11.5px] text-slate-400 truncate mt-1 font-mono">
                  {probe.path}
                </div>
              </div>
            </div>

            <div className="flex items-center gap-4 text-[12px] tabular-nums shrink-0 flex-wrap">
              <StatPill label="Resolution" value={`${probe.video.width}×${probe.video.height}`} />
              <StatPill label="FPS" value={`${probe.video.fps.toFixed(3)}`} />
              <StatPill label="Duration" value={formatDuration(probe.duration_sec)} />
              <StatPill label="Size" value={formatBytes(probe.file_size_bytes)} />
              <StatPill label="Streams" value={`${audioTracks.length}A · ${subTracks.length}S`} />
              {(probe.attachments?.length ?? 0) > 0 && (
                <StatPill label="Fonts" value={`${probe.attachments!.length}`} />
              )}
            </div>
          </div>
        )}
      </div>

      {/* Output Folder & Video Engine Grid */}
      <div className="grid grid-cols-1 xl:grid-cols-12 gap-4">
        {/* Output Directory + Resolutions */}
        <div className="xl:col-span-7 pro-card p-4 space-y-4">
          <div className="space-y-1.5">
            <label
              htmlFor="s3-output-dir"
              className="text-[12px] font-medium text-slate-300 flex items-center gap-1.5"
            >
              <HardDrive className="w-3.5 h-3.5 text-cyan-400" />
              S3 Output Folder
            </label>
            <div className="flex items-center gap-2">
              <input
                id="s3-output-dir"
                aria-label="S3 Output Folder"
                type="text"
                value={outputDir}
                onChange={(e) => onOutputDirChange(e.target.value)}
                placeholder="D:\Videos\Movie_hls"
                className="pro-input flex-1 h-9 px-3 text-[12.5px] font-mono"
              />
              <button
                onClick={onPickOutput}
                className="h-9 px-3 rounded-lg bg-white/[0.05] hover:bg-white/[0.09] border border-white/[0.08] text-[12.5px] text-slate-200 flex items-center gap-1.5 cursor-pointer shrink-0"
              >
                <FolderOpen className="w-3.5 h-3.5 text-cyan-300" />
                Browse
              </button>
            </div>
          </div>

          <div className="space-y-2.5">
            <div className="flex items-center justify-between gap-2 flex-wrap">
              <label className="text-[12px] font-medium text-slate-300">
                Target ABR Renditions ({abrMeta.name} · {abrMeta.bitDepth})
              </label>
              <span className="text-[11px] font-mono text-emerald-300 tabular-nums">
                ~{estSizeMb >= 1024 ? `${(estSizeMb / 1024).toFixed(2)} GB` : `${estSizeMb} MB`}
                {probe ? "" : " / 24m"}
              </span>
            </div>

            <div className="flex items-center justify-between gap-2 flex-wrap px-2.5 py-2 rounded-lg bg-[#0D1018] border border-white/[0.06]">
              <span className="text-[11px] text-cyan-200/90">
                {abrMeta.efficiencyHint}
              </span>
              <div className="flex items-center gap-1 flex-wrap">
                {(["balanced", "high", "saver"] as const).map((tier) => (
                  <button
                    key={tier}
                    type="button"
                    onClick={() => onAbrTierChange(tier)}
                    title={ABR_TIER_LABELS[tier].hint}
                    className={`h-6 px-2 rounded text-[10.5px] font-semibold border cursor-pointer transition ${
                      abrTier === tier
                        ? "bg-cyan-500/20 border-cyan-400/50 text-cyan-100"
                        : "bg-white/[0.04] border-white/[0.08] text-slate-400 hover:text-slate-200"
                    }`}
                  >
                    {ABR_TIER_LABELS[tier].label}
                  </button>
                ))}
                {Object.keys(customBitrates).length > 0 && (
                  <button
                    type="button"
                    onClick={onResetCodecBitrates}
                    className="h-6 px-2 rounded text-[10.5px] font-medium border border-amber-400/35 bg-amber-500/15 text-amber-200 cursor-pointer"
                  >
                    Reset
                  </button>
                )}
              </div>
            </div>

            <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5">
              {abrPresets.map((res: ResolutionTarget) => {
                const selected = selectedHeights.includes(res.height);
                const valKbps = customBitrates[res.height] ?? res.bitrate_kbps;
                const isCustomKbps = customBitrates[res.height] !== undefined;
                const equivHeight = probe
                  ? Math.max(probe.video.height, Math.round((probe.video.width * 9) / 16))
                  : 0;
                const isUpscale = Boolean(probe && res.height > equivHeight);
                return (
                  <button
                    key={res.height}
                    onClick={() => onToggleHeight(res.height)}
                    className={`p-3 rounded-xl border text-left transition-all cursor-pointer relative ${
                      selected
                        ? isCustomKbps
                          ? "bg-cyan-500/15 border-cyan-400/55 text-white shadow-[0_0_20px_-10px_rgba(34,211,238,0.8)]"
                          : "bg-blue-500/15 border-blue-400/50 text-white shadow-[0_0_20px_-10px_rgba(59,130,246,0.9)]"
                        : "bg-[#10131C] border-white/[0.07] text-slate-400 hover:border-white/20 hover:text-slate-200"
                    }`}
                  >
                    <div className="flex items-center justify-between">
                      <span className="text-[13px] font-semibold">{res.label}</span>
                      <span
                        className={`w-4 h-4 rounded flex items-center justify-center border ${
                          selected
                            ? "bg-cyan-400 border-cyan-300 text-[#0B0E14]"
                            : "border-white/20"
                        }`}
                      >
                        {selected && <Check className="w-3 h-3 stroke-[3]" />}
                      </span>
                    </div>
                    <div className="text-[11px] text-slate-400 mt-1 tabular-nums flex items-center justify-between gap-1">
                      {selected ? (
                        <input
                          type="number"
                          min={300}
                          max={40000}
                          step={100}
                          onClick={(e) => e.stopPropagation()}
                          value={valKbps}
                          onChange={(e) =>
                            onCustomBitrateChange(
                              res.height,
                              Math.max(300, Number(e.target.value) || res.bitrate_kbps)
                            )
                          }
                          className="pro-input h-5 w-20 px-1 text-[10.5px] font-mono text-cyan-200"
                          title={`Custom ${videoCodec.toUpperCase()} bitrate (kbps)`}
                        />
                      ) : (
                        <span>{(res.bitrate_kbps / 1000).toFixed(2).replace(/\.00$/, ".0")} Mbps</span>
                      )}
                      {isUpscale ? (
                        <span className="text-[9.5px] text-amber-300 font-medium">UP</span>
                      ) : selected ? (
                        <span className="text-[9.5px] text-slate-500">kbps</span>
                      ) : null}
                    </div>
                  </button>
                );
              })}
            </div>
          </div>
        </div>

        {/* GPU Acceleration & Encoding */}
        <div className="xl:col-span-5 pro-card p-4 space-y-4">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2">
              <Zap className="w-4 h-4 text-cyan-400" />
              <span className="text-[12.5px] font-semibold text-white">
                NVIDIA NVENC Acceleration
              </span>
            </div>
            <button
              type="button"
              onClick={() => onUseNvencChange(!useNvenc)}
              className={`w-12 h-6 rounded-full p-0.5 transition-colors cursor-pointer relative ${
                useNvenc && nvencAvailable
                  ? "bg-gradient-to-r from-blue-500 to-cyan-400"
                  : useNvenc
                  ? "bg-amber-500/60"
                  : "bg-slate-700"
              }`}
              title={nvencAvailable ? "Toggle NVENC GPU encoding" : "NVENC not detected — falls back to CPU"}
            >
              <span
                className={`block w-5 h-5 rounded-full bg-white shadow transition-transform ${
                  useNvenc ? "translate-x-6" : "translate-x-0"
                }`}
              />
            </button>
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div className="space-y-1.5">
              <label className="text-[11.5px] text-slate-400">Video Codec</label>
              <div className="grid grid-cols-3 gap-1 p-1 rounded-lg bg-[#0B0E14] border border-white/[0.06]">
                {(["h264", "hevc", "av1"] as const).map((c) => (
                  <button
                    key={c}
                    onClick={() => onVideoCodecChange(c)}
                    className={`h-7 rounded-md text-[11.5px] font-medium cursor-pointer transition ${
                      videoCodec === c
                        ? "bg-blue-500/25 text-cyan-100 border border-blue-400/35"
                        : "text-slate-400 hover:text-slate-200"
                    }`}
                  >
                    {c === "h264" ? "H.264" : c === "hevc" ? "HEVC" : "AV1"}
                  </button>
                ))}
              </div>
            </div>

            <div className="space-y-1.5">
              <label className="text-[11.5px] text-slate-400">Segment Length</label>
              <select
                value={segmentDuration}
                onChange={(e) => onSegmentDurationChange(Number(e.target.value))}
                className="pro-input w-full h-9 px-2.5 text-[12.5px]"
              >
                <option value={2}>2 seconds (Low-latency ABR)</option>
                <option value={4}>4 seconds (Recommended S3)</option>
                <option value={6}>6 seconds (HLS standard)</option>
                <option value={8}>8 seconds (Fewer R2 writes)</option>
                <option value={10}>10 seconds (Recommended Multi-Dub VOD)</option>
                <option value={12}>12 seconds (Lowest R2 Class A ops)</option>
              </select>
            </div>
          </div>

          <div className="space-y-1.5">
            <div className="flex items-center justify-between text-[11.5px]">
              <span className="text-slate-400 flex items-center gap-1">
                <SlidersHorizontal className="w-3 h-3" />
                NVENC Preset
              </span>
              <span className="text-cyan-300 font-medium">
                {NVENC_PRESETS.find((p) => p.id === nvencPreset)?.hint ?? "Balanced"}
              </span>
            </div>
            <div className="grid grid-cols-7 gap-1">
              {NVENC_PRESETS.map((p) => (
                <button
                  key={p.id}
                  onClick={() => onNvencPresetChange(p.id)}
                  className={`h-8 rounded-lg text-[12px] font-semibold cursor-pointer border transition ${
                    nvencPreset === p.id
                      ? "bg-cyan-500/20 border-cyan-400/50 text-cyan-200"
                      : "bg-[#0E1119] border-white/[0.06] text-slate-400 hover:text-slate-200"
                  }`}
                >
                  {p.label}
                </button>
              ))}
            </div>
          </div>

          <div className="text-[11px] text-slate-400 flex items-center gap-2 pt-0.5">
            <Cpu className="w-3.5 h-3.5 text-blue-400 shrink-0" />
            <span>
              {useNvenc
                ? `Auto fallback enabled: Zero-Copy CUDA → hwupload_cuda → ${
                    videoCodec === "hevc" ? "libx265" : "libx264"
                  }`
                : `Software CPU encoding (${videoCodec === "hevc" ? "libx265" : "libx264"})`}
            </span>
          </div>

          <div className="pt-2 border-t border-white/[0.06] flex items-center justify-between gap-2 flex-wrap">
            <div className="flex items-center gap-1 p-0.5 rounded-lg bg-[#0B0E14] border border-white/[0.06]">
              <button
                onClick={() => onClipEnabledChange(false)}
                className={`h-6 px-2.5 rounded text-[11px] font-medium cursor-pointer ${
                  !clipEnabled
                    ? "bg-blue-500/25 text-cyan-100 border border-blue-400/35"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                Full Video
              </button>
              <button
                onClick={() => onClipEnabledChange(true)}
                className={`h-6 px-2.5 rounded text-[11px] font-medium cursor-pointer ${
                  clipEnabled
                    ? "bg-cyan-500/25 text-cyan-100 border border-cyan-400/35"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                Sample Clip
              </button>
            </div>
            {clipEnabled && (
              <div className="flex items-center gap-1.5 text-[11px] text-slate-400 tabular-nums">
                <span>Start</span>
                <input
                  type="number"
                  min={0}
                  step={1}
                  value={clipStartSec}
                  onChange={(e) => onClipStartChange(Math.max(0, Number(e.target.value) || 0))}
                  className="pro-input w-16 h-6 px-1.5 text-[11px]"
                />
                <span>s · Len</span>
                <input
                  type="number"
                  min={5}
                  step={1}
                  value={clipDurationSec}
                  onChange={(e) => onClipDurationChange(Math.max(5, Number(e.target.value) || 45))}
                  className="pro-input w-16 h-6 px-1.5 text-[11px]"
                />
                <span>s</span>
              </div>
            )}
          </div>

          <div className="pt-2 border-t border-white/[0.06] space-y-2">
            <div className="flex items-center justify-between gap-2 flex-wrap">
              <label className="inline-flex items-center gap-1.5 text-[11.5px] text-slate-300 cursor-pointer select-none">
                <input
                  type="checkbox"
                  checked={generateThumbnails}
                  onChange={(e) => onGenerateThumbnailsChange(e.target.checked)}
                  className="accent-cyan-400 w-3.5 h-3.5 cursor-pointer"
                />
                <span>Scrub Thumbs</span>
              </label>

              <label className="inline-flex items-center gap-1.5 text-[11.5px] text-slate-300 cursor-pointer select-none">
                <input
                  type="checkbox"
                  checked={generatePoster}
                  onChange={(e) => onGeneratePosterChange(e.target.checked)}
                  className="accent-cyan-400 w-3.5 h-3.5 cursor-pointer"
                />
                <span>Poster (.webp)</span>
              </label>

              <label className="inline-flex items-center gap-1.5 text-[11.5px] text-slate-300 cursor-pointer select-none">
                <input
                  type="checkbox"
                  checked={normalizeAudio}
                  onChange={(e) => onNormalizeAudioChange(e.target.checked)}
                  className="accent-blue-400 w-3.5 h-3.5 cursor-pointer"
                />
                <span>Loudnorm ({loudnessTargetLufs} LUFS)</span>
              </label>

              <label className="inline-flex items-center gap-1.5 text-[11.5px] text-amber-200 cursor-pointer select-none">
                <input
                  type="checkbox"
                  checked={hdrToSdr}
                  onChange={(e) => onHdrToSdrChange(e.target.checked)}
                  className="accent-amber-400 w-3.5 h-3.5 cursor-pointer"
                />
                <span>HDR10 → SDR</span>
              </label>

              <label className="inline-flex items-center gap-1.5 text-[11.5px] text-slate-300 cursor-pointer select-none">
                <input
                  type="checkbox"
                  checked={encryptAes128}
                  onChange={(e) => onEncryptAes128Change(e.target.checked)}
                  className="accent-amber-400 w-3.5 h-3.5 cursor-pointer"
                />
                <span>AES-128</span>
              </label>

              <label className="inline-flex items-center gap-1.5 text-[11.5px] text-emerald-200 cursor-pointer select-none">
                <input
                  type="checkbox"
                  checked={stealthMode}
                  onChange={(e) => onStealthModeChange(e.target.checked)}
                  className="accent-emerald-400 w-3.5 h-3.5 cursor-pointer"
                />
                <span>Stealth Anti-IDM v2 (.bin + vault.bin)</span>
              </label>
            </div>
            {normalizeAudio && (
              <div className="flex items-center gap-2 text-[11px] text-slate-400">
                <span>EBU R128 Target:</span>
                <input
                  type="number"
                  min={-24}
                  max={-9}
                  step={0.5}
                  value={loudnessTargetLufs}
                  onChange={(e) => onLoudnessTargetChange(Number(e.target.value) || -14)}
                  className="pro-input w-16 h-6 px-1.5 text-[11px]"
                />
                <span>LUFS</span>
              </div>
            )}
            {stealthMode ? (
              <div className="px-2.5 py-1.5 rounded-lg bg-emerald-500/10 border border-emerald-400/25 text-[11px] text-emerald-200">
                Key URI: Auto-managed by Stealth Anti-IDM &amp; Key Gateway (../key.bin → /_bk/key — ไม่ต้องกรอก)
              </div>
            ) : encryptAes128 ? (
              <div className="space-y-1">
                <label htmlFor="aes-key-uri" className="text-[10.5px] text-amber-300/90 block">
                  Custom Key URI (Optional — เว้นว่างเพื่อใช้ ../enc.key ในโฟลเดอร์เดียวกันอัตโนมัติ)
                </label>
                <input
                  id="aes-key-uri"
                  type="text"
                  value={aes128KeyUrl}
                  onChange={(e) => onAes128KeyUrlChange(e.target.value)}
                  placeholder="../enc.key (default relative)"
                  className="pro-input w-full h-7 px-2 text-[11px] font-mono"
                />
              </div>
            ) : null}
          </div>
        </div>
      </div>

      {/* Audio & Subtitle Quick Selection */}
      <div className="grid grid-cols-1 xl:grid-cols-2 gap-4">
        {/* Audio Tracks */}
        <div className="pro-card p-4 space-y-3">
          <div className="flex items-center justify-between gap-2 flex-wrap">
            <div className="flex items-center gap-2">
              <AudioLines className="w-4 h-4 text-cyan-400" />
              <span className="text-[13px] font-semibold text-white">
                Audio Tracks ({audioTracks.filter((a) => a.enabled).length}/{audioTracks.length})
              </span>
            </div>
            <div className="flex items-center gap-1.5 flex-wrap">
              {audioTracks.length > 0 && (
                <>
                  <BulkBtn label="All" onClick={() => onBulkAudioFilter("all")} />
                  <BulkBtn label="TH/JA/EN" onClick={() => onBulkAudioFilter("thjaen")} />
                  <BulkBtn label="None" onClick={() => onBulkAudioFilter("none")} />
                  <BulkBtn label="Copy AAC" onClick={() => onBulkAudioFilter("copy_aac")} accent="emerald" />
                  <BulkBtn label="AAC" onClick={() => onBulkAudioFilter("encode_aac")} />
                </>
              )}
              <button
                onClick={onOpenAudioSubsTab}
                className="text-[11px] text-cyan-400 hover:text-cyan-300 font-medium cursor-pointer ml-1"
              >
                Adv →
              </button>
            </div>
          </div>
          {audioTracks.length === 0 ? (
            <div className="text-[12px] text-slate-500 py-6 text-center border border-dashed border-white/[0.07] rounded-lg">
              Probe an .mkv file or add external audio tracks in Audio & Subs.
            </div>
          ) : (
            <div className="space-y-2 max-h-60 overflow-y-auto pr-1">
              {audioTracks.map((a) => (
                <div
                  key={a.uid}
                  className={`flex items-center gap-2.5 p-2.5 rounded-lg border transition ${
                    a.enabled
                      ? "bg-[#11141E] border-blue-400/20"
                      : "bg-[#0D0F16] border-white/[0.05] opacity-60"
                  }`}
                >
                  <input
                    type="checkbox"
                    checked={a.enabled}
                    onChange={(e) => onUpdateAudio(a.uid, { enabled: e.target.checked })}
                    className="accent-cyan-400 w-4 h-4 cursor-pointer shrink-0"
                  />
                  <span className="text-[10.5px] px-1.5 py-0.5 rounded bg-blue-500/20 text-blue-200 font-semibold w-9 text-center shrink-0">
                    {langBadge(a.language)}
                  </span>
                  <input
                    type="text"
                    value={a.name}
                    onChange={(e) => onUpdateAudio(a.uid, { name: e.target.value })}
                    className="pro-input h-7 px-2 text-[12px] flex-1 min-w-0"
                  />
                  <span className="text-[10.5px] text-slate-400 font-mono shrink-0">
                    {a.source_codec.toUpperCase()} {channelLabel(a.source_channels)}
                  </span>
                  <span className="text-[10.5px] px-1.5 py-0.5 rounded bg-cyan-500/15 text-cyan-200 border border-cyan-400/20 shrink-0 tabular-nums">
                    → {a.target_codec.toUpperCase()} {channelLabel(a.target_channels)}
                  </span>
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Subtitle Tracks */}
        <div className="pro-card p-4 space-y-3">
          <div className="flex items-center justify-between gap-2 flex-wrap">
            <div className="flex items-center gap-2">
              <Subtitles className="w-4 h-4 text-cyan-400" />
              <span className="text-[13px] font-semibold text-white">
                Subtitles (
                {
                  subTracks.filter(
                    (s) =>
                      s.enabled &&
                      (s.kind === "text" || s.source_codec.toLowerCase().includes("pgs"))
                  ).length
                }
                /{subTracks.length})
              </span>
            </div>
            <div className="flex items-center gap-1.5 flex-wrap">
              {subTracks.length > 0 && (
                <>
                  <BulkBtn label="All" onClick={() => onBulkSubFilter("all")} />
                  <BulkBtn label="TH/JA/EN" onClick={() => onBulkSubFilter("thjaen")} />
                  <BulkBtn label="None" onClick={() => onBulkSubFilter("none")} />
                </>
              )}
              <button
                onClick={onOpenAudioSubsTab}
                className="text-[11px] text-cyan-400 hover:text-cyan-300 font-medium cursor-pointer ml-1"
              >
                +Ext →
              </button>
            </div>
          </div>
          {subTracks.length === 0 ? (
            <div className="text-[12px] text-slate-500 py-6 text-center border border-dashed border-white/[0.07] rounded-lg">
              No subtitle tracks found. You can attach external .srt/.ass/.vtt/.ttml/.smi files in Audio & Subs.
            </div>
          ) : (
            <div className="space-y-2 max-h-60 overflow-y-auto pr-1">
              {subTracks.map((s) => {
                const isImage = s.kind === "image";
                const isPgs = isImage && s.source_codec.toLowerCase().includes("pgs");
                const isUnsupportedBitmap = isImage && !isPgs;
                return (
                  <div
                    key={s.uid}
                    className={`flex items-center gap-2.5 p-2.5 rounded-lg border transition ${
                      isUnsupportedBitmap
                        ? "bg-rose-500/[0.04] border-rose-400/20 opacity-60"
                        : isPgs
                        ? "bg-amber-500/[0.05] border-amber-400/25"
                        : s.enabled
                        ? "bg-[#11141E] border-blue-400/20"
                        : "bg-[#0D0F16] border-white/[0.05] opacity-60"
                    }`}
                  >
                    <input
                      type="checkbox"
                      checked={s.enabled && !isUnsupportedBitmap}
                      disabled={isUnsupportedBitmap}
                      onChange={(e) => onUpdateSub(s.uid, { enabled: e.target.checked })}
                      className="accent-cyan-400 w-4 h-4 cursor-pointer disabled:cursor-not-allowed shrink-0"
                    />
                    <span className="text-[10.5px] px-1.5 py-0.5 rounded bg-cyan-500/15 text-cyan-200 font-semibold w-9 text-center shrink-0">
                      {langBadge(s.language)}
                    </span>
                    <input
                      type="text"
                      value={s.name}
                      disabled={isUnsupportedBitmap}
                      onChange={(e) => onUpdateSub(s.uid, { name: e.target.value })}
                      className="pro-input h-7 px-2 text-[12px] flex-1 min-w-0 disabled:opacity-60"
                    />
                    {isUnsupportedBitmap ? (
                      <span className="text-[10.5px] px-2 py-0.5 rounded bg-rose-500/15 text-rose-200 border border-rose-400/30 flex items-center gap-1 font-medium shrink-0">
                        <AlertTriangle className="w-3 h-3" />
                        VobSub (Unsupported)
                      </span>
                    ) : isPgs ? (
                      <span className="text-[10.5px] px-2 py-0.5 rounded bg-amber-500/20 text-amber-200 border border-amber-400/35 flex items-center gap-1 font-medium shrink-0">
                        <AlertTriangle className="w-3 h-3" />
                        PGS→PNG
                      </span>
                    ) : (
                      <span className="text-[10.5px] px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-300 border border-emerald-400/20 shrink-0 font-medium">
                        {s.is_ass ? "ASS→VTT+ASS" : `${s.source_codec.toUpperCase()}→VTT`}
                      </span>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>

      {/* Dynamic Logo Overlay (4-Corner, Non-Burned-In) & Forensic Watermark */}
      <div className="pro-card p-4 space-y-3">
        <div className="flex items-center justify-between flex-wrap gap-2">
          <div>
            <div className="text-[13px] font-semibold text-white">
              Dynamic Logo Overlay &amp; Forensic Watermark
            </div>
            <div className="text-[11px] text-slate-400">
              แสดงโลโก้ซ้อนทับบน Player โดยไม่ฝังลงเนื้อวิดีโอ เปลี่ยนตำแหน่ง 4 มุมได้ตลอดเวลา
            </div>
          </div>
          <label className="inline-flex items-center gap-2 text-[12px] text-cyan-200 cursor-pointer select-none">
            <input
              type="checkbox"
              checked={logoOverlay.enabled}
              onChange={(e) => onLogoOverlayChange({ enabled: e.target.checked })}
              className="accent-cyan-400 w-4 h-4 cursor-pointer"
            />
            <span>Enable Logo Overlay</span>
          </label>
        </div>

        <div className="grid grid-cols-1 lg:grid-cols-12 gap-3 items-end">
          <div className="lg:col-span-5 space-y-1">
            <label className="text-[11px] text-slate-400">Logo File (.png/.svg/.webp) or URL</label>
            <div className="flex items-center gap-2">
              <input
                type="text"
                value={logoOverlay.source_path}
                onChange={(e) => onLogoOverlayChange({ source_path: e.target.value })}
                placeholder="D:\Assets\logo.png or https://..."
                className="pro-input flex-1 h-8 px-2.5 text-[11.5px] font-mono"
              />
              <button
                type="button"
                onClick={onPickLogoFile}
                className="h-8 px-2.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.1] border border-white/[0.09] text-[11.5px] text-slate-200 cursor-pointer"
              >
                Browse
              </button>
            </div>
          </div>

          <div className="lg:col-span-4 space-y-1">
            <label className="text-[11px] text-slate-400">Overlay Position (4 Corners)</label>
            <div className="grid grid-cols-2 gap-1.5">
              {([
                ["top-left", "↖ บนซ้าย"],
                ["top-right", "↗ บนขวา"],
                ["bottom-left", "↙ ล่างซ้าย"],
                ["bottom-right", "↘ ล่างขวา"],
              ] as const).map(([id, lbl]) => (
                <button
                  key={id}
                  type="button"
                  onClick={() => onLogoOverlayChange({ position: id })}
                  className={`h-7 rounded-md text-[11px] font-medium border cursor-pointer transition ${
                    logoOverlay.position === id
                      ? "bg-cyan-500/20 border-cyan-400/50 text-cyan-100"
                      : "bg-[#0D1018] border-white/[0.07] text-slate-400 hover:text-slate-200"
                  }`}
                >
                  {lbl}
                </button>
              ))}
            </div>
          </div>

          <div className="lg:col-span-3 space-y-2">
            <div className="flex items-center justify-between text-[11px] text-slate-400">
              <span>Opacity {Math.round(logoOverlay.opacity * 100)}%</span>
              <span>Size {logoOverlay.size_px}px</span>
            </div>
            <div className="flex items-center gap-2">
              <input
                type="range"
                min={0.1}
                max={1}
                step={0.05}
                value={logoOverlay.opacity}
                onChange={(e) => onLogoOverlayChange({ opacity: Number(e.target.value) })}
                className="flex-1 accent-cyan-400"
              />
              <input
                type="number"
                min={20}
                max={120}
                value={logoOverlay.size_px}
                onChange={(e) => onLogoOverlayChange({ size_px: Math.max(20, Math.min(120, Number(e.target.value) || 44)) })}
                className="pro-input w-14 h-7 px-1.5 text-[11px]"
              />
            </div>
          </div>
        </div>

        <div className="pt-2 border-t border-white/[0.06] flex items-center gap-3 flex-wrap">
          <label className="text-[11px] text-slate-400 shrink-0">Default Forensic Watermark (optional)</label>
          <input
            type="text"
            value={forensicWatermark}
            onChange={(e) => onForensicWatermarkChange(e.target.value)}
            placeholder="e.g. BunkaiHLS · Internal Demo"
            className="pro-input flex-1 min-w-[200px] h-7 px-2.5 text-[11.5px]"
          />
        </div>
      </div>
    </div>
  );
}

function BulkBtn({
  label,
  onClick,
  accent,
}: {
  label: string;
  onClick: () => void;
  accent?: "emerald";
}) {
  return (
    <button
      onClick={onClick}
      className={`h-6 px-2 rounded text-[10.5px] font-medium border cursor-pointer transition ${
        accent === "emerald"
          ? "bg-emerald-500/15 border-emerald-400/30 text-emerald-200 hover:bg-emerald-500/25"
          : "bg-white/[0.04] border-white/[0.08] text-slate-300 hover:bg-white/[0.09] hover:text-white"
      }`}
    >
      {label}
    </button>
  );
}

function StatPill({ label, value }: { label: string; value: string }) {
  return (
    <div className="bg-[#0D1018] border border-white/[0.06] rounded-lg px-2.5 py-1.5">
      <div className="text-[9.5px] uppercase tracking-wider text-slate-500">{label}</div>
      <div className="text-[12.5px] font-semibold text-slate-100 mt-0.5">{value}</div>
    </div>
  );
}
