import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  CloudUpload,
  Cpu,
  ExternalLink,
  FileJson,
  FolderOpen,
  FolderPlus,
  HardDrive,
  Loader2,
  Pause,
  Play,
  RotateCcw,
  ScanSearch,
  Settings2,
  ShieldCheck,
  SlidersHorizontal,
  Square,
  Trash2,
  XCircle,
  Zap,
} from "lucide-react";
import { useMemo, useState } from "react";
import { formatBytes } from "../lib/format";
import {
  ABR_TIER_LABELS,
  ENCODER_ABR_META,
  estimateEpisodeSizeMb,
  getEncoderAbrPresets,
  normalizeVideoCodec,
  resolveEncoderResolutionTargets,
  type AbrQualityTier,
  type BatchGlobalConfig,
  type BatchItemOverrides,
  type BatchQueueItem,
  type ProbeResult,
  type ResolutionTarget,
  type ExportEpisodeItem,
  type TrackPresetProfile,
  type VideoCodecId,
} from "../types";

interface BatchQueueViewProps {
  queue: BatchQueueItem[];
  config: BatchGlobalConfig;
  onUpdateConfig: (patch: Partial<BatchGlobalConfig>) => void;
  nvencAvailable: boolean;
  presets: TrackPresetProfile[];
  onLoadPresetIntoBatch: (presetId: string) => void;
  onSaveBatchAsPreset: (name: string) => void;
  onPickBatchLogoFile: () => void;
  onReapplyPaths: () => void;
  onResetAllItemOverrides: () => void;
  isRunning: boolean;
  isTranscodePaused: boolean;
  isUploadingLater: boolean;
  s3Paused: boolean;
  uploadQueuedCount: number;
  totalFreedBytes: number;
  pauseRequested: boolean;
  onAddFiles: () => void;
  onImportFolder: () => void;
  onUpdateItem: (id: string, patch: Partial<BatchQueueItem>) => void;
  onOpenInSingleTab: (inputPath: string) => void;
  onStartQueue: () => void;
  onResumeQueue: () => void;
  onRestartStoppedAndRemaining: () => void;
  onRestartSingleItem: (id: string, startNow: boolean) => void;
  onTogglePauseTranscode: () => void;
  onStopCurrentItem: () => void;
  onUploadDoneItems: () => void;
  onUploadSingleItem: (id: string) => void;
  onTogglePauseUpload: () => void;
  onCancelUpload: () => void;
  onPauseQueue: () => void;
  onRetryFailed: () => void;
  onClearDone: () => void;
  onClearAll: () => void;
  onRemoveItem: (id: string) => void;
  onToast: (kind: "ok" | "warn" | "err", text: string) => void;
}

const HEIGHT_OPTIONS = [2160, 1080, 720, 480];

const NVENC_PRESETS = [
  { id: "p1", label: "p1", hint: "Fastest" },
  { id: "p2", label: "p2", hint: "Faster" },
  { id: "p3", label: "p3", hint: "Fast" },
  { id: "p4", label: "p4", hint: "Balanced" },
  { id: "p5", label: "p5", hint: "Good" },
  { id: "p6", label: "p6", hint: "Better" },
  { id: "p7", label: "p7", hint: "Best" },
];

export function BatchQueueView({
  queue,
  config,
  onUpdateConfig,
  nvencAvailable,
  presets,
  onLoadPresetIntoBatch,
  onSaveBatchAsPreset,
  onPickBatchLogoFile,
  onReapplyPaths,
  onResetAllItemOverrides,
  isRunning,
  isTranscodePaused,
  isUploadingLater,
  s3Paused,
  uploadQueuedCount,
  totalFreedBytes,
  pauseRequested,
  onAddFiles,
  onImportFolder,
  onUpdateItem,
  onOpenInSingleTab,
  onStartQueue,
  onResumeQueue,
  onRestartStoppedAndRemaining,
  onRestartSingleItem,
  onTogglePauseTranscode,
  onStopCurrentItem,
  onUploadDoneItems,
  onUploadSingleItem,
  onTogglePauseUpload,
  onCancelUpload,
  onPauseQueue,
  onRetryFailed,
  onClearDone,
  onClearAll,
  onRemoveItem,
  onToast,
}: BatchQueueViewProps) {
  const [settingsOpen, setSettingsOpen] = useState(true);
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const [probingId, setProbingId] = useState<string | null>(null);

  const pendingCount = queue.filter((q) => q.status === "queued").length;
  const stoppedCount = queue.filter((q) => q.status === "stopped").length;
  const doneCount = queue.filter((q) => q.status === "done").length;
  const errCount = queue.filter((q) => q.status === "error").length;
  const cleanedCount = queue.filter((q) => Boolean(q.local_cleaned)).length;
  const customCount = queue.filter((q) => Boolean(q.overrides?.enabled)).length;
  const readyToUploadCount = queue.filter(
    (q) =>
      q.status === "done" &&
      !q.local_cleaned &&
      q.output_dir.trim() &&
      q.upload_status !== "uploaded" &&
      q.upload_status !== "uploading" &&
      q.upload_status !== "upload_queued"
  ).length;
  const uploadingNowCount =
    queue.filter(
      (q) => q.upload_status === "uploading" || q.upload_status === "upload_queued"
    ).length || uploadQueuedCount;
  const uploadedDoneCount = queue.filter((q) => q.upload_status === "uploaded").length;

  const cleanSlugPreview = useMemo(() => {
    const s = config.series_slug
      .trim()
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-|-$/g, "");
    return s || "series";
  }, [config.series_slug]);

  const examplePrefix = `${cleanSlugPreview}-ep01`;
  const exampleSubfolder =
    config.subfolder_mode === "file-stem" ? "MyEpisode01_hls" : examplePrefix;
  const exampleRoot = config.base_output_root.trim()
    ? config.base_output_root.trim().replace(/[\\/]+$/, "")
    : "<SourceFolder>\\_hls_out";

  const securityLabel =
    config.security_mode === "stealth_v2"
      ? "Stealth v2"
      : config.security_mode === "aes128"
      ? "AES-128"
      : "No Encrypt";

  const audioRuleLabel =
    config.audio_filter_mode === "all"
      ? "All Audio"
      : config.audio_filter_mode === "thjaen"
      ? "TH/JP/EN Audio"
      : `Audio: ${config.audio_custom_langs || "custom"}`;

  const subRuleLabel =
    config.sub_filter_mode === "none"
      ? "No Subs"
      : config.sub_filter_mode === "all"
      ? "All Subs"
      : config.sub_filter_mode === "thjaen"
      ? "TH/JP/EN Subs"
      : `Subs: ${config.sub_custom_langs || "custom"}`;

  const activeCodec: VideoCodecId = normalizeVideoCodec(config.video_codec);
  const activeAbrMeta = ENCODER_ABR_META[activeCodec];
  const activeCustomBitrates = config.codec_bitrates[activeCodec] ?? {};
  const activeAbrPresets = getEncoderAbrPresets(activeCodec, config.abr_tier);
  const activeResolvedTargets = resolveEncoderResolutionTargets(
    activeCodec,
    config.heights,
    activeCustomBitrates,
    config.abr_tier
  );
  const estAudioCount =
    config.audio_filter_mode === "thjaen"
      ? 3
      : config.audio_filter_mode === "custom"
      ? Math.max(1, config.audio_custom_langs.split(/[\s,;]+/).filter(Boolean).length)
      : 2;
  const estEpSizeMb = estimateEpisodeSizeMb(activeResolvedTargets, 1440, estAudioCount);

  const summaryBadge = [
    `${activeCodec.toUpperCase()} (${ABR_TIER_LABELS[config.abr_tier].label})`,
    activeResolvedTargets.map((r) => `${r.height}p@${r.bitrate_kbps}k`).join("/"),
    config.use_nvenc ? `NVENC ${config.nvenc_preset}` : "CPU",
    audioRuleLabel,
    subRuleLabel,
    securityLabel,
  ].join(" · ");

  const handlePickBaseOut = async () => {
    const dir = await open({
      directory: true,
      multiple: false,
      title: "Select Destination Output Folder for Batch HLS",
    });
    if (dir && typeof dir === "string") {
      onUpdateConfig({ base_output_root: dir });
    }
  };

  const handleOpenBaseOut = async () => {
    const dir = config.base_output_root.trim();
    if (!dir) return;
    try {
      await invoke("open_folder", { path: dir });
    } catch (e) {
      onToast("err", String(e));
    }
  };

  const handleToggleHeight = (h: number) => {
    const on = config.heights.includes(h);
    const next = on
      ? config.heights.length > 1
        ? config.heights.filter((x) => x !== h)
        : config.heights
      : [...config.heights, h].sort((a, b) => b - a);
    onUpdateConfig({ heights: next });
  };

  const handleProbeRow = async (item: BatchQueueItem) => {
    setProbingId(item.id);
    try {
      const pr = await invoke<ProbeResult>("probe_mkv", { path: item.input_path });
      const prevOv = item.overrides ?? { enabled: true };
      const nextAudio =
        prevOv.enabled_audio_streams ?? pr.audio_tracks.map((a) => a.stream_index);
      const nextSubs =
        prevOv.enabled_sub_streams ??
        pr.subtitle_tracks.filter((s) => s.kind === "text").map((s) => s.stream_index);
      onUpdateItem(item.id, {
        probed: pr,
        overrides: {
          ...prevOv,
          enabled: true,
          enabled_audio_streams: nextAudio,
          enabled_sub_streams: nextSubs,
          skip_intro: prevOv.skip_intro ?? pr.skip_intro,
          skip_outro: prevOv.skip_outro ?? pr.skip_outro,
        },
      });
      onToast(
        "ok",
        `Probed ${item.file_name}: ${pr.audio_tracks.length} audio · ${pr.subtitle_tracks.length} subs`
      );
    } catch (e) {
      onToast("err", `Probe failed: ${String(e)}`);
    } finally {
      setProbingId(null);
    }
  };

  const updateOverride = (item: BatchQueueItem, patch: Partial<BatchItemOverrides>) => {
    const base: BatchItemOverrides = item.overrides ?? {
      enabled: true,
      video_codec: config.video_codec,
      heights: [...config.heights],
      stealth_mode: config.security_mode === "stealth_v2",
      normalize_audio: config.normalize_audio,
    };
    onUpdateItem(item.id, { overrides: { ...base, ...patch } });
  };

  const handleExportWebsiteJson = async () => {
    if (queue.length === 0) {
      onToast("warn", "Queue is empty.");
      return;
    }
    const defaultStealth = config.security_mode === "stealth_v2";
    const episodes: ExportEpisodeItem[] = queue.map((it) => {
      const ov = it.overrides?.enabled ? it.overrides : undefined;
      const isStealth = ov?.stealth_mode ?? defaultStealth;
      const heights = ov?.heights?.length ? ov.heights : config.heights;
      return {
        episodeNumber: it.episode_number || 1,
        title: it.episode_title || it.file_name,
        titleEn: it.episode_title_en || null,
        streamPrefix: it.s3_prefix,
        streamMode: isStealth ? "stealth" : "standard",
        durationSec: it.probed ? Math.round(it.probed.duration_sec) : null,
        resolutions: heights.length > 0 ? heights.map((h) => `${h}p`).join(", ") : null,
        videoCodec: ov?.video_codec || config.video_codec,
        audioCount:
          ov?.enabled_audio_streams?.length ??
          (it.probed ? it.probed.audio_tracks.length : null),
        subtitleCount:
          ov?.enabled_sub_streams?.length ??
          (it.probed ? it.probed.subtitle_tracks.length : null),
        isPublished: 1,
      };
    });
    const dest = await save({
      defaultPath: `${config.series_slug.trim() || "episodes"}-episodes.json`,
      filters: [{ name: "JSON", extensions: ["json"] }],
    });
    if (!dest) return;
    try {
      const content = JSON.stringify({ episodes }, null, 2);
      await invoke("save_text_file", { path: dest, content });
      onToast("ok", `Saved ${episodes.length} episodes JSON → ${dest}`);
    } catch (e) {
      onToast("err", String(e));
    }
  };

  return (
    <div className="h-full overflow-y-auto px-6 py-5 space-y-4">
      {/* Header */}
      <div className="flex items-end justify-between gap-4 flex-wrap">
        <div>
          <h1 className="text-[20px] font-semibold tracking-tight text-white">
            Batch Queue &amp; Season Pipeline
          </h1>
          <p className="text-[12.5px] text-slate-400 mt-0.5">
            ตั้งค่าโฟลเดอร์ปลายทางและการแปลงทั้งหมดได้ในหน้าเดียว รองรับนำเข้าทั้งโฟลเดอร์หรือลากไฟล์มาวางได้เลย
          </p>
        </div>
        <div className="flex items-center gap-2 flex-wrap">
          <button
            type="button"
            onClick={onImportFolder}
            disabled={isRunning}
            className="h-9 px-3.5 rounded-lg bg-cyan-500/15 hover:bg-cyan-500/25 border border-cyan-400/35 text-cyan-100 text-[12.5px] font-semibold flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
          >
            <FolderOpen className="w-4 h-4 text-cyan-300" />
            Import Folder (Season)
          </button>
          <button
            type="button"
            onClick={onAddFiles}
            disabled={isRunning}
            className="h-9 px-3.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.1] text-slate-100 text-[12.5px] font-medium flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
          >
            <FolderPlus className="w-4 h-4 text-blue-300" />
            Add .mkv Files
          </button>
          {isRunning ? (
            <div className="flex items-center gap-2 flex-wrap">
              <button
                type="button"
                onClick={onTogglePauseTranscode}
                className={`h-9 px-3.5 rounded-lg border text-[12.5px] font-semibold flex items-center gap-1.5 cursor-pointer ${
                  isTranscodePaused
                    ? "bg-emerald-600 hover:bg-emerald-500 border-emerald-400/50 text-white"
                    : "bg-amber-500/20 hover:bg-amber-500/30 border-amber-400/45 text-amber-100"
                }`}
              >
                {isTranscodePaused ? (
                  <>
                    <Play className="w-4 h-4 fill-current" />
                    Resume Now (ทำต่อ)
                  </>
                ) : (
                  <>
                    <Pause className="w-4 h-4" />
                    Pause Now (พักทันที)
                  </>
                )}
              </button>
              <button
                type="button"
                onClick={onPauseQueue}
                className={`h-9 px-3 rounded-lg border text-[12px] font-medium flex items-center gap-1.5 cursor-pointer ${
                  pauseRequested
                    ? "bg-amber-500/30 border-amber-300/60 text-amber-50"
                    : "bg-white/[0.06] hover:bg-white/[0.11] border-white/[0.12] text-slate-200"
                }`}
                title="คลิกซ้ำเพื่อยกเลิกการพักหลังจบตอนนี้"
              >
                <Pause className="w-3.5 h-3.5" />
                {pauseRequested ? "Will Pause After Ep ✓" : "Pause After Ep"}
              </button>
              <button
                type="button"
                onClick={onStopCurrentItem}
                className="h-9 px-3.5 rounded-lg bg-rose-600 hover:bg-rose-500 text-white text-[12.5px] font-semibold flex items-center gap-1.5 cursor-pointer"
              >
                <Square className="w-3.5 h-3.5 fill-current" />
                Stop Current
              </button>
            </div>
          ) : (
            <div className="flex items-center gap-2 flex-wrap">
              {stoppedCount > 0 || (doneCount > 0 && pendingCount > 0) ? (
                <button
                  type="button"
                  onClick={onResumeQueue}
                  disabled={stoppedCount + pendingCount === 0}
                  className="h-9 px-4 rounded-lg bg-gradient-to-r from-emerald-600 to-cyan-500 hover:brightness-110 text-white text-[12.5px] font-semibold flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
                >
                  <Play className="w-4 h-4 fill-current" />
                  Resume Queue ({stoppedCount + pendingCount})
                </button>
              ) : (
                <button
                  type="button"
                  onClick={onStartQueue}
                  disabled={pendingCount === 0}
                  className="h-9 px-4 rounded-lg bg-gradient-to-r from-blue-600 to-cyan-500 hover:brightness-110 text-white text-[12.5px] font-semibold flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
                >
                  <Play className="w-4 h-4 fill-current" />
                  Start Queue ({pendingCount})
                </button>
              )}
              {stoppedCount + errCount > 0 && (
                <button
                  type="button"
                  onClick={onRestartStoppedAndRemaining}
                  className="h-9 px-3.5 rounded-lg bg-amber-500/20 hover:bg-amber-500/30 border border-amber-400/45 text-amber-100 text-[12px] font-semibold flex items-center gap-1.5 cursor-pointer"
                  title="รีเซ็ตตอนที่หยุด/พลาดทั้งหมดแล้วเริ่มแปลงต่อพร้อมตอนที่เหลือ"
                >
                  <RotateCcw className="w-3.5 h-3.5" />
                  Restart Stopped &amp; Remaining ({stoppedCount + errCount + pendingCount})
                </button>
              )}
            </div>
          )}
        </div>
      </div>

      {/* Section A: Destination Folder & Season Naming */}
      <div className="pro-card p-4 space-y-3">
        <div className="flex items-center justify-between gap-2 flex-wrap">
          <div className="flex items-center gap-2">
            <HardDrive className="w-4 h-4 text-cyan-400" />
            <span className="text-[13px] font-semibold text-white">
              โฟลเดอร์ปลายทาง &amp; การตั้งชื่อตอน (Destination Folder &amp; Naming)
            </span>
          </div>
          <div className="flex items-center gap-3 flex-wrap">
            <label className="inline-flex items-center gap-1.5 text-[11.5px] text-emerald-200 cursor-pointer select-none">
              <input
                type="checkbox"
                checked={config.skip_existing_completed}
                onChange={(e) => onUpdateConfig({ skip_existing_completed: e.target.checked })}
                className="accent-emerald-400 w-3.5 h-3.5 cursor-pointer"
              />
              <span>Skip already completed</span>
            </label>
            <label className="inline-flex items-center gap-1.5 text-[11.5px] text-slate-300 cursor-pointer select-none">
              <input
                type="checkbox"
                checked={config.auto_sync_paths}
                onChange={(e) => onUpdateConfig({ auto_sync_paths: e.target.checked })}
                className="accent-cyan-400 w-3.5 h-3.5 cursor-pointer"
              />
              <span>Auto-sync queued paths</span>
            </label>
            <button
              type="button"
              onClick={onReapplyPaths}
              disabled={pendingCount === 0}
              className="h-7 px-2.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.12] border border-white/[0.12] text-slate-100 text-[11px] font-medium cursor-pointer disabled:opacity-40"
            >
              Apply Paths Now
            </button>
          </div>
        </div>

        <div className="grid grid-cols-1 lg:grid-cols-12 gap-3 items-end">
          <div className="lg:col-span-6 space-y-1">
            <label
              htmlFor="batch-base-out"
              className="text-[11px] font-medium text-slate-300"
            >
              โฟลเดอร์ปลายทางหลัก (Base Output Folder)
            </label>
            <div className="flex items-center gap-2">
              <input
                id="batch-base-out"
                type="text"
                value={config.base_output_root}
                onChange={(e) => onUpdateConfig({ base_output_root: e.target.value })}
                placeholder="เลือกโฟลเดอร์ปลายทาง เช่น D:\HLS_Output\BakuganS1 (เว้นว่าง = <ต้นฉบับ>\_hls_out)"
                className="pro-input flex-1 h-9 px-2.5 text-[12px] font-mono"
              />
              <button
                type="button"
                onClick={() => void handlePickBaseOut()}
                className="h-9 px-3 rounded-lg bg-cyan-500/15 hover:bg-cyan-500/25 border border-cyan-400/35 text-cyan-100 text-[12px] font-medium flex items-center gap-1.5 cursor-pointer shrink-0"
              >
                <FolderOpen className="w-3.5 h-3.5" />
                Browse Folder
              </button>
              <button
                type="button"
                onClick={() => void handleOpenBaseOut()}
                disabled={!config.base_output_root.trim()}
                className="h-9 px-2.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.1] text-slate-200 text-[11.5px] cursor-pointer disabled:opacity-35 shrink-0"
                title="Open output folder in Explorer"
              >
                Open
              </button>
            </div>
          </div>

          <div className="lg:col-span-3 space-y-1">
            <label
              htmlFor="batch-series-slug"
              className="text-[11px] font-medium text-slate-300"
            >
              Series Slug (สำหรับชื่อโฟลเดอร์ &amp; R2)
            </label>
            <input
              id="batch-series-slug"
              type="text"
              value={config.series_slug}
              onChange={(e) => onUpdateConfig({ series_slug: e.target.value })}
              placeholder="e.g. bakugan-s1"
              className="pro-input w-full h-9 px-2.5 text-[12px] font-mono"
            />
          </div>

          <div className="lg:col-span-3 space-y-1">
            <label className="text-[11px] font-medium text-slate-300">
              รูปแบบโฟลเดอร์ย่อย (Subfolder)
            </label>
            <div className="grid grid-cols-2 gap-1 p-1 rounded-lg bg-[#0B0E14] border border-white/[0.06]">
              <button
                type="button"
                onClick={() => onUpdateConfig({ subfolder_mode: "slug-ep" })}
                className={`h-7 rounded-md text-[11px] font-medium cursor-pointer transition ${
                  config.subfolder_mode === "slug-ep"
                    ? "bg-blue-500/25 text-cyan-100 border border-blue-400/35"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                slug-ep01
              </button>
              <button
                type="button"
                onClick={() => onUpdateConfig({ subfolder_mode: "file-stem" })}
                className={`h-7 rounded-md text-[11px] font-medium cursor-pointer transition ${
                  config.subfolder_mode === "file-stem"
                    ? "bg-blue-500/25 text-cyan-100 border border-blue-400/35"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                ชื่อไฟล์_hls
              </button>
            </div>
          </div>
        </div>

        <div className="px-3 py-2 rounded-lg bg-[#0C0F17] border border-white/[0.06] text-[11px] font-mono text-slate-300 truncate">
          <span className="text-slate-500">ตัวอย่างผลลัพธ์: </span>
          <span className="text-cyan-200">
            {exampleRoot}\{exampleSubfolder}\master.m3u8
          </span>
          <span className="text-slate-500">  →  R2 Prefix: </span>
          <span className="text-blue-300">{examplePrefix}/</span>
        </div>
      </div>

      {/* Section B: All-in-One Batch Conversion Settings */}
      <div className="pro-card p-4 space-y-4">
        <div className="flex items-center justify-between gap-3 flex-wrap">
          <button
            type="button"
            onClick={() => setSettingsOpen((v) => !v)}
            className="flex items-center gap-2 text-left cursor-pointer min-w-0 flex-1"
          >
            <Settings2 className="w-4 h-4 text-blue-400 shrink-0" />
            <span className="text-[13px] font-semibold text-white shrink-0">
              ตั้งค่าการแปลงทั้งหมด (Batch Encode Settings)
            </span>
            <span className="hidden md:inline-block text-[10.5px] font-mono px-2 py-0.5 rounded-full bg-white/[0.05] border border-white/[0.08] text-cyan-200 truncate">
              {summaryBadge}
            </span>
            {settingsOpen ? (
              <ChevronUp className="w-4 h-4 text-slate-400 shrink-0" />
            ) : (
              <ChevronDown className="w-4 h-4 text-slate-400 shrink-0" />
            )}
          </button>

          <div className="flex items-center gap-2 flex-wrap">
            {customCount > 0 && (
              <button
                type="button"
                onClick={onResetAllItemOverrides}
                className="h-8 px-2.5 rounded-lg bg-amber-500/15 hover:bg-amber-500/25 border border-amber-400/35 text-amber-100 text-[11px] font-medium cursor-pointer"
              >
                Reset Custom Overrides ({customCount})
              </button>
            )}
            {presets.length > 0 && (
              <select
                aria-label="Load Preset into Batch Settings"
                defaultValue=""
                onChange={(e) => {
                  if (e.target.value) onLoadPresetIntoBatch(e.target.value);
                  e.target.value = "";
                }}
                className="pro-input h-8 px-2.5 text-[11.5px] text-cyan-200"
              >
                <option value="">Load Preset…</option>
                {presets.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name} ({p.video_codec.toUpperCase()} · {p.heights.map((h) => `${h}p`).join("/")})
                  </option>
                ))}
              </select>
            )}
            <button
              type="button"
              onClick={() => {
                const name = window.prompt("Save current Batch settings as Preset:");
                if (name?.trim()) onSaveBatchAsPreset(name.trim());
              }}
              className="h-8 px-2.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.09] text-[11px] text-slate-200 cursor-pointer"
            >
              Save Preset
            </button>
          </div>
        </div>

        {settingsOpen && (
          <div className="grid grid-cols-1 xl:grid-cols-12 gap-4 pt-3 border-t border-white/[0.07]">
            {/* Left Column: Video Engine & ABR Renditions */}
            <div className="xl:col-span-6 space-y-4">
              <div className="space-y-2.5">
                <div className="flex items-center justify-between gap-2 flex-wrap">
                  <label className="text-[12px] font-medium text-slate-300">
                    Target ABR Renditions ({activeAbrMeta.name} · {activeAbrMeta.bitDepth})
                  </label>
                  <span className="text-[10.5px] font-mono text-emerald-300 tabular-nums">
                    ~{estEpSizeMb >= 1024 ? `${(estEpSizeMb / 1024).toFixed(2)} GB` : `${estEpSizeMb} MB`} / 24m ep
                  </span>
                </div>

                {/* Per-Encoder ABR Profile Bar */}
                <div className="flex items-center justify-between gap-2 flex-wrap px-2.5 py-2 rounded-lg bg-[#0D1018] border border-white/[0.06]">
                  <span className="text-[10.5px] text-cyan-200/90">
                    {activeAbrMeta.efficiencyHint}
                  </span>
                  <div className="flex items-center gap-1 flex-wrap">
                    {(["balanced", "high", "saver"] as const).map((tier) => (
                      <button
                        key={tier}
                        type="button"
                        onClick={() =>
                          onUpdateConfig({
                            abr_tier: tier,
                            codec_bitrates: {
                              ...config.codec_bitrates,
                              [activeCodec]: {},
                            },
                          })
                        }
                        title={ABR_TIER_LABELS[tier].hint}
                        className={`h-6 px-2 rounded text-[10px] font-semibold border cursor-pointer transition ${
                          config.abr_tier === tier
                            ? "bg-cyan-500/20 border-cyan-400/50 text-cyan-100"
                            : "bg-white/[0.04] border-white/[0.08] text-slate-400 hover:text-slate-200"
                        }`}
                      >
                        {ABR_TIER_LABELS[tier].label}
                      </button>
                    ))}
                    {Object.keys(activeCustomBitrates).length > 0 && (
                      <button
                        type="button"
                        onClick={() =>
                          onUpdateConfig({
                            codec_bitrates: {
                              ...config.codec_bitrates,
                              [activeCodec]: {},
                            },
                          })
                        }
                        className="h-6 px-2 rounded text-[10px] font-medium border border-amber-400/35 bg-amber-500/15 text-amber-200 cursor-pointer"
                      >
                        Reset
                      </button>
                    )}
                  </div>
                </div>

                <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
                  {activeAbrPresets.map((res: ResolutionTarget) => {
                    const selected = config.heights.includes(res.height);
                    const valKbps = activeCustomBitrates[res.height] ?? res.bitrate_kbps;
                    const isCustomKbps = activeCustomBitrates[res.height] !== undefined;
                    return (
                      <button
                        key={res.height}
                        type="button"
                        onClick={() => handleToggleHeight(res.height)}
                        className={`p-2.5 rounded-xl border text-left transition-all cursor-pointer ${
                          selected
                            ? isCustomKbps
                              ? "bg-cyan-500/15 border-cyan-400/55 text-white"
                              : "bg-blue-500/15 border-blue-400/50 text-white"
                            : "bg-[#10131C] border-white/[0.07] text-slate-400 hover:border-white/20 hover:text-slate-200"
                        }`}
                      >
                        <div className="flex items-center justify-between gap-1">
                          <span className="text-[12.5px] font-semibold">{res.label}</span>
                          <span
                            className={`w-4 h-4 rounded flex items-center justify-center border shrink-0 ${
                              selected
                                ? "bg-cyan-400 border-cyan-300 text-[#0B0E14]"
                                : "border-white/20"
                            }`}
                          >
                            {selected && <Check className="w-3 h-3 stroke-[3]" />}
                          </span>
                        </div>
                        <div className="text-[10.5px] text-slate-400 mt-1 tabular-nums flex items-center justify-between gap-1">
                          {selected ? (
                            <>
                              <input
                                type="number"
                                min={300}
                                max={40000}
                                step={100}
                                onClick={(e) => e.stopPropagation()}
                                value={valKbps}
                                onChange={(e) => {
                                  const val = Math.max(
                                    300,
                                    Number(e.target.value) || res.bitrate_kbps
                                  );
                                  onUpdateConfig({
                                    codec_bitrates: {
                                      ...config.codec_bitrates,
                                      [activeCodec]: {
                                        ...activeCustomBitrates,
                                        [res.height]: val,
                                      },
                                    },
                                  });
                                }}
                                className="pro-input h-5 w-16 px-1 text-[10.5px] font-mono text-cyan-200"
                                title={`Custom ${activeCodec.toUpperCase()} bitrate (kbps)`}
                              />
                              <span className="text-[9.5px] text-slate-500">kbps</span>
                            </>
                          ) : (
                            <span>{(res.bitrate_kbps / 1000).toFixed(2).replace(/\.00$/, ".0")} Mbps</span>
                          )}
                        </div>
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <div className="space-y-1.5">
                  <label className="text-[11.5px] text-slate-300">Video Codec</label>
                  <div className="grid grid-cols-3 gap-1 p-1 rounded-lg bg-[#0B0E14] border border-white/[0.06]">
                    {(["h264", "hevc", "av1"] as const).map((c) => (
                      <button
                        key={c}
                        type="button"
                        onClick={() => onUpdateConfig({ video_codec: c })}
                        className={`h-7 rounded-md text-[11.5px] font-medium cursor-pointer transition ${
                          config.video_codec === c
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
                  <label className="text-[11.5px] text-slate-300">Segment Length</label>
                  <select
                    value={config.segment_duration}
                    onChange={(e) =>
                      onUpdateConfig({ segment_duration: Number(e.target.value) || 4 })
                    }
                    className="pro-input w-full h-9 px-2.5 text-[12px]"
                  >
                    <option value={2}>2 seconds (Low-latency ABR)</option>
                    <option value={4}>4 seconds (Recommended S3/R2)</option>
                    <option value={6}>6 seconds (HLS standard)</option>
                    <option value={8}>8 seconds (Fewer R2 writes)</option>
                    <option value={10}>10 seconds (Recommended Multi-Dub VOD)</option>
                    <option value={12}>12 seconds (Lowest R2 Class A ops)</option>
                  </select>
                </div>
              </div>

              <div className="p-3 rounded-xl bg-[#0D1018] border border-white/[0.06] space-y-2.5">
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <Zap className="w-4 h-4 text-cyan-400" />
                    <span className="text-[12px] font-semibold text-white">
                      NVIDIA NVENC Acceleration
                    </span>
                  </div>
                  <button
                    type="button"
                    onClick={() => onUpdateConfig({ use_nvenc: !config.use_nvenc })}
                    className={`w-11 h-5.5 rounded-full p-0.5 transition-colors cursor-pointer relative ${
                      config.use_nvenc && nvencAvailable
                        ? "bg-gradient-to-r from-blue-500 to-cyan-400"
                        : config.use_nvenc
                        ? "bg-amber-500/60"
                        : "bg-slate-700"
                    }`}
                  >
                    <span
                      className={`block w-4.5 h-4.5 rounded-full bg-white shadow transition-transform ${
                        config.use_nvenc ? "translate-x-5.5" : "translate-x-0"
                      }`}
                    />
                  </button>
                </div>

                <div className="space-y-1">
                  <div className="flex items-center justify-between text-[11px]">
                    <span className="text-slate-400">NVENC Preset</span>
                    <span className="text-cyan-300 font-medium">
                      {NVENC_PRESETS.find((p) => p.id === config.nvenc_preset)?.hint ?? "Balanced"}
                    </span>
                  </div>
                  <div className="grid grid-cols-7 gap-1">
                    {NVENC_PRESETS.map((p) => (
                      <button
                        key={p.id}
                        type="button"
                        onClick={() => onUpdateConfig({ nvenc_preset: p.id })}
                        className={`h-7 rounded-lg text-[11.5px] font-semibold cursor-pointer border transition ${
                          config.nvenc_preset === p.id
                            ? "bg-cyan-500/20 border-cyan-400/50 text-cyan-200"
                            : "bg-[#111520] border-white/[0.06] text-slate-400 hover:text-slate-200"
                        }`}
                      >
                        {p.label}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="text-[10.5px] text-slate-400 flex items-center gap-1.5">
                  <Cpu className="w-3 h-3 text-blue-400 shrink-0" />
                  <span>
                    {config.use_nvenc
                      ? `Auto fallback: NVENC CUDA → CPU (${config.video_codec === "hevc" ? "libx265" : "libx264"})`
                      : `CPU Software (${config.video_codec === "hevc" ? "libx265" : "libx264"})`}
                  </span>
                </div>
              </div>
            </div>

            {/* Right Column: Audio/Subs Rules, Security, Branding & Delivery */}
            <div className="xl:col-span-6 space-y-3">
              {/* Audio Rule */}
              <div className="p-3 rounded-xl bg-[#0D1018] border border-white/[0.06] space-y-2">
                <div className="flex items-center justify-between gap-2 flex-wrap">
                  <span className="text-[11.5px] font-semibold text-slate-200">
                    กติกาเสียงพากย์ (Audio Tracks)
                  </span>
                  <div className="flex items-center gap-1">
                    {(
                      [
                        ["all", "All Audio"],
                        ["thjaen", "TH/JP/EN"],
                        ["custom", "Custom"],
                      ] as const
                    ).map(([mode, label]) => (
                      <button
                        key={mode}
                        type="button"
                        onClick={() => onUpdateConfig({ audio_filter_mode: mode })}
                        className={`h-6 px-2 rounded text-[10.5px] font-medium border cursor-pointer ${
                          config.audio_filter_mode === mode
                            ? "bg-blue-500/25 border-blue-400/50 text-blue-100"
                            : "bg-white/[0.04] border-white/[0.08] text-slate-400"
                        }`}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                </div>
                {config.audio_filter_mode === "custom" && (
                  <input
                    type="text"
                    value={config.audio_custom_langs}
                    onChange={(e) => onUpdateConfig({ audio_custom_langs: e.target.value })}
                    placeholder="tha, jpn, eng, chi"
                    className="pro-input w-full h-7 px-2 text-[11px] font-mono"
                  />
                )}
                <div className="flex items-center gap-3 flex-wrap pt-1 text-[11px]">
                  <div className="flex items-center gap-1">
                    <button
                      type="button"
                      onClick={() => onUpdateConfig({ audio_codec_mode: "copy_aac" })}
                      className={`h-6 px-2 rounded text-[10.5px] border cursor-pointer ${
                        config.audio_codec_mode === "copy_aac"
                          ? "bg-emerald-500/20 border-emerald-400/45 text-emerald-100"
                          : "bg-white/[0.04] border-white/[0.08] text-slate-400"
                      }`}
                    >
                      Copy AAC (เร็ว)
                    </button>
                    <button
                      type="button"
                      onClick={() => onUpdateConfig({ audio_codec_mode: "force_aac" })}
                      className={`h-6 px-2 rounded text-[10.5px] border cursor-pointer ${
                        config.audio_codec_mode === "force_aac"
                          ? "bg-blue-500/25 border-blue-400/45 text-blue-100"
                          : "bg-white/[0.04] border-white/[0.08] text-slate-400"
                      }`}
                    >
                      Force AAC
                    </button>
                  </div>
                  <label className="inline-flex items-center gap-1.5 text-slate-300 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={config.normalize_audio}
                      onChange={(e) => onUpdateConfig({ normalize_audio: e.target.checked })}
                      className="accent-blue-400"
                    />
                    <span>Loudnorm</span>
                  </label>
                  {config.normalize_audio && (
                    <div className="flex items-center gap-1 text-slate-400">
                      <input
                        type="number"
                        min={-24}
                        max={-9}
                        step={0.5}
                        value={config.loudness_target_lufs}
                        onChange={(e) =>
                          onUpdateConfig({ loudness_target_lufs: Number(e.target.value) || -14 })
                        }
                        className="pro-input w-14 h-6 px-1 text-[10.5px] font-mono"
                      />
                      <span>LUFS</span>
                    </div>
                  )}
                </div>
              </div>

              {/* Subtitle Rule */}
              <div className="p-3 rounded-xl bg-[#0D1018] border border-white/[0.06] space-y-2">
                <div className="flex items-center justify-between gap-2 flex-wrap">
                  <span className="text-[11.5px] font-semibold text-slate-200">
                    กติกาซับไตเติ้ล (Subtitles)
                  </span>
                  <div className="flex items-center gap-1">
                    {(
                      [
                        ["all", "All Subs"],
                        ["thjaen", "TH/JP/EN"],
                        ["custom", "Custom"],
                        ["none", "None"],
                      ] as const
                    ).map(([mode, label]) => (
                      <button
                        key={mode}
                        type="button"
                        onClick={() => onUpdateConfig({ sub_filter_mode: mode })}
                        className={`h-6 px-2 rounded text-[10.5px] font-medium border cursor-pointer ${
                          config.sub_filter_mode === mode
                            ? "bg-cyan-500/20 border-cyan-400/50 text-cyan-100"
                            : "bg-white/[0.04] border-white/[0.08] text-slate-400"
                        }`}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                </div>
                {config.sub_filter_mode === "custom" && (
                  <input
                    type="text"
                    value={config.sub_custom_langs}
                    onChange={(e) => onUpdateConfig({ sub_custom_langs: e.target.value })}
                    placeholder="tha, eng, jpn"
                    className="pro-input w-full h-7 px-2 text-[11px] font-mono"
                  />
                )}
                <div className="flex items-center gap-4 flex-wrap text-[11px]">
                  <label className="inline-flex items-center gap-1.5 text-slate-300 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={config.preserve_ass}
                      onChange={(e) => onUpdateConfig({ preserve_ass: e.target.checked })}
                      className="accent-cyan-400"
                    />
                    <span>Keep Styled .ASS</span>
                  </label>
                  <label className="inline-flex items-center gap-1.5 text-amber-200 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={config.include_image_subs}
                      onChange={(e) => onUpdateConfig({ include_image_subs: e.target.checked })}
                      className="accent-amber-400"
                    />
                    <span>Include Blu-ray PGS</span>
                  </label>
                </div>
              </div>

              {/* Security Mode */}
              <div className="p-3 rounded-xl bg-[#0D1018] border border-white/[0.06] space-y-2">
                <div className="flex items-center gap-1.5 text-[11.5px] font-semibold text-slate-200">
                  <ShieldCheck className="w-3.5 h-3.5 text-emerald-400" />
                  <span>การป้องกันสตรีม (Security / Anti-IDM)</span>
                </div>
                <div className="grid grid-cols-3 gap-1.5">
                  {(
                    [
                      ["stealth_v2", "Stealth v2 (Vault)"],
                      ["aes128", "AES-128"],
                      ["none", "No Encrypt"],
                    ] as const
                  ).map(([mode, label]) => (
                    <button
                      key={mode}
                      type="button"
                      onClick={() => onUpdateConfig({ security_mode: mode })}
                      className={`h-7 rounded-md text-[10.5px] font-semibold border cursor-pointer transition ${
                        config.security_mode === mode
                          ? mode === "stealth_v2"
                            ? "bg-emerald-500/20 border-emerald-400/50 text-emerald-100"
                            : mode === "none"
                            ? "bg-slate-600/30 border-slate-400/50 text-slate-100"
                            : "bg-cyan-500/20 border-cyan-400/50 text-cyan-100"
                          : "bg-white/[0.03] border-white/[0.08] text-slate-400 hover:text-slate-200"
                      }`}
                    >
                      {label}
                    </button>
                  ))}
                </div>
                {config.security_mode === "aes128" && (
                  <input
                    type="text"
                    value={config.aes128_key_url}
                    onChange={(e) => onUpdateConfig({ aes128_key_url: e.target.value })}
                    placeholder="../enc.key (optional custom Key URI)"
                    className="pro-input w-full h-7 px-2 text-[11px] font-mono"
                  />
                )}
              </div>

              {/* Extras, Logo Overlay & Delivery */}
              <div className="p-3 rounded-xl bg-[#0D1018] border border-white/[0.06] space-y-2.5">
                <div className="flex items-center gap-3.5 flex-wrap text-[11px]">
                  <label className="inline-flex items-center gap-1.5 text-slate-300 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={config.generate_thumbnails}
                      onChange={(e) => onUpdateConfig({ generate_thumbnails: e.target.checked })}
                      className="accent-cyan-400"
                    />
                    <span>Scrub Thumbs</span>
                  </label>
                  <label className="inline-flex items-center gap-1.5 text-slate-300 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={config.generate_poster}
                      onChange={(e) => onUpdateConfig({ generate_poster: e.target.checked })}
                      className="accent-cyan-400"
                    />
                    <span>Poster (.webp)</span>
                  </label>
                  <label className="inline-flex items-center gap-1.5 text-amber-200 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={config.hdr_to_sdr}
                      onChange={(e) => onUpdateConfig({ hdr_to_sdr: e.target.checked })}
                      className="accent-amber-400"
                    />
                    <span>HDR10 → SDR</span>
                  </label>
                  <label className="inline-flex items-center gap-1.5 text-cyan-200 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={config.logo_overlay.enabled}
                      onChange={(e) =>
                        onUpdateConfig({
                          logo_overlay: { ...config.logo_overlay, enabled: e.target.checked },
                        })
                      }
                      className="accent-cyan-400"
                    />
                    <span>Logo Overlay</span>
                  </label>
                </div>

                {config.logo_overlay.enabled && (
                  <div className="grid grid-cols-1 sm:grid-cols-12 gap-2 items-center pt-1.5 border-t border-white/[0.06]">
                    <div className="sm:col-span-6 flex items-center gap-1.5">
                      <input
                        type="text"
                        value={config.logo_overlay.source_path}
                        onChange={(e) =>
                          onUpdateConfig({
                            logo_overlay: { ...config.logo_overlay, source_path: e.target.value },
                          })
                        }
                        placeholder="Logo .webp/.png/.svg or URL"
                        className="pro-input flex-1 h-7 px-2 text-[10.5px] font-mono"
                      />
                      <button
                        type="button"
                        onClick={onPickBatchLogoFile}
                        className="h-7 px-2 rounded bg-white/[0.06] border border-white/[0.1] text-[10.5px] text-slate-200 cursor-pointer shrink-0"
                      >
                        Browse
                      </button>
                    </div>
                    <div className="sm:col-span-4 grid grid-cols-4 gap-1">
                      {(
                        [
                          ["top-left", "↖"],
                          ["top-right", "↗"],
                          ["bottom-left", "↙"],
                          ["bottom-right", "↘"],
                        ] as const
                      ).map(([pos, arrow]) => (
                        <button
                          key={pos}
                          type="button"
                          title={pos}
                          onClick={() =>
                            onUpdateConfig({
                              logo_overlay: { ...config.logo_overlay, position: pos },
                            })
                          }
                          className={`h-7 rounded border text-[12px] cursor-pointer ${
                            config.logo_overlay.position === pos
                              ? "bg-cyan-500/20 border-cyan-400/50 text-cyan-100"
                              : "bg-white/[0.03] border-white/[0.08] text-slate-400"
                          }`}
                        >
                          {arrow}
                        </button>
                      ))}
                    </div>
                    <div className="sm:col-span-2">
                      <input
                        type="number"
                        min={20}
                        max={120}
                        value={config.logo_overlay.size_px}
                        onChange={(e) =>
                          onUpdateConfig({
                            logo_overlay: {
                              ...config.logo_overlay,
                              size_px: Math.max(20, Math.min(120, Number(e.target.value) || 40)),
                            },
                          })
                        }
                        title="Logo height (px)"
                        className="pro-input w-full h-7 px-1.5 text-[10.5px] font-mono"
                      />
                    </div>
                  </div>
                )}

                <div className="flex items-center gap-3 flex-wrap pt-2 border-t border-white/[0.06]">
                  <input
                    type="text"
                    value={config.forensic_watermark}
                    onChange={(e) => onUpdateConfig({ forensic_watermark: e.target.value })}
                    placeholder="Watermark (optional, e.g. STUDIO-4K)"
                    className="pro-input flex-1 min-w-[160px] h-7 px-2 text-[10.5px]"
                  />
                  <label
                    className="inline-flex items-center gap-1.5 text-[11px] text-slate-200 cursor-pointer shrink-0"
                    title="Dual-Lane Pipeline: เมื่อแปลงแต่ละตอนเสร็จ จะส่งเข้าคิวอัปโหลด R2 เบื้องหลังทันทีโดยไม่หยุดรอให้ GPU ว่าง (ปรับเปิด/ปิดกลางคันได้)"
                  >
                    <input
                      type="checkbox"
                      checked={config.auto_upload}
                      onChange={(e) => onUpdateConfig({ auto_upload: e.target.checked })}
                      className="accent-cyan-400"
                    />
                    <CloudUpload className="w-3.5 h-3.5 text-cyan-400" />
                    <span>Auto-Upload (แยกท่ออัปโหลดทันทีเมื่อแปลงเสร็จ)</span>
                  </label>
                  <label
                    className="inline-flex items-center gap-1.5 text-[11px] text-rose-200 cursor-pointer shrink-0"
                    title="ลบโฟลเดอร์ HLS ที่แปลงแล้วออกจากเครื่องถาวรเมื่ออัปโหลดสำเร็จ (ไฟล์ต้นฉบับ .mkv จะไม่ถูกลบ)"
                  >
                    <input
                      type="checkbox"
                      checked={config.auto_cleanup}
                      onChange={(e) => onUpdateConfig({ auto_cleanup: e.target.checked })}
                      className="accent-rose-400"
                    />
                    <Trash2 className="w-3.5 h-3.5 text-rose-300" />
                    <span>ลบไฟล์ที่แปลงออกถาวรเมื่ออัปโหลดสำเร็จ</span>
                  </label>
                  {totalFreedBytes > 0 && (
                    <span className="text-[10.5px] font-mono px-2 py-0.5 rounded-full bg-emerald-500/15 border border-emerald-400/30 text-emerald-200 shrink-0">
                      คืนพื้นที่แล้ว {formatBytes(totalFreedBytes)}
                    </span>
                  )}
                </div>
              </div>
            </div>
          </div>
        )}
      </div>

      {/* Section C: Queue Actions & Episode List */}
      <div className="pro-card p-4 space-y-3">
        <div className="flex items-center justify-between gap-2 flex-wrap">
          <div className="text-[12.5px] font-semibold text-white">
            คิวงาน ({queue.length} รายการ · รอ {pendingCount}
            {stoppedCount > 0 ? ` · หยุด ${stoppedCount}` : ""} · เสร็จ {doneCount}
            {uploadedDoneCount > 0 ? ` · อัปโหลดแล้ว ${uploadedDoneCount}` : ""}
            {cleanedCount > 0 ? ` · ลบคืนพื้นที่ ${cleanedCount}` : ""}
            {uploadingNowCount > 0 ? ` · กำลังอัปโหลด/รอคิว ${uploadingNowCount}` : ""}
            {errCount > 0 ? ` · พลาด ${errCount}` : ""})
          </div>
          <div className="flex items-center gap-2 flex-wrap">
            {readyToUploadCount > 0 && (
              <button
                type="button"
                onClick={onUploadDoneItems}
                className="h-7 px-2.5 rounded-lg bg-emerald-500/20 hover:bg-emerald-500/30 border border-emerald-400/35 text-emerald-100 text-[11px] font-semibold flex items-center gap-1 cursor-pointer"
              >
                <CloudUpload className="w-3.5 h-3.5" />
                Upload Ready ({readyToUploadCount})
              </button>
            )}
            {(isUploadingLater || uploadingNowCount > 0) && (
              <>
                <button
                  type="button"
                  onClick={onTogglePauseUpload}
                  className={`h-7 px-2.5 rounded-lg border text-[11px] font-semibold flex items-center gap-1 cursor-pointer ${
                    s3Paused
                      ? "bg-emerald-500/20 hover:bg-emerald-500/30 border-emerald-400/40 text-emerald-100"
                      : "bg-amber-500/20 hover:bg-amber-500/30 border-amber-400/40 text-amber-100"
                  }`}
                >
                  {s3Paused ? <Play className="w-3 h-3 fill-current" /> : <Pause className="w-3 h-3" />}
                  {s3Paused ? "Resume Upload" : "Pause Upload"}
                </button>
                <button
                  type="button"
                  onClick={onCancelUpload}
                  className="h-7 px-2.5 rounded-lg bg-rose-500/20 hover:bg-rose-500/30 border border-rose-400/35 text-rose-100 text-[11px] font-semibold flex items-center gap-1 cursor-pointer"
                >
                  <XCircle className="w-3.5 h-3.5" />
                  Cancel Upload
                </button>
              </>
            )}
            <button
              type="button"
              onClick={() => void handleExportWebsiteJson()}
              disabled={queue.length === 0}
              className="h-7 px-2.5 rounded-lg bg-blue-500/15 hover:bg-blue-500/25 border border-blue-400/35 text-blue-100 text-[11px] font-medium flex items-center gap-1 cursor-pointer disabled:opacity-40"
            >
              <FileJson className="w-3.5 h-3.5" />
              Export JSON for Website
            </button>
            {errCount > 0 && (
              <button
                type="button"
                onClick={onRetryFailed}
                className="h-7 px-2.5 rounded-lg bg-amber-500/15 border border-amber-400/30 text-amber-200 text-[11px] flex items-center gap-1 cursor-pointer"
              >
                <RotateCcw className="w-3 h-3" />
                Retry Failed ({errCount})
              </button>
            )}
            {doneCount > 0 && (
              <button
                type="button"
                onClick={onClearDone}
                className="h-7 px-2.5 rounded-lg bg-white/[0.05] border border-white/[0.08] text-slate-300 text-[11px] cursor-pointer"
              >
                Clear Done ({doneCount})
              </button>
            )}
            {queue.length > 0 && !isRunning && !isUploadingLater && (
              <button
                type="button"
                onClick={onClearAll}
                className="h-7 px-2.5 rounded-lg bg-white/[0.04] hover:bg-rose-500/15 border border-white/[0.08] text-slate-400 hover:text-rose-200 text-[11px] cursor-pointer"
              >
                Clear All
              </button>
            )}
          </div>
        </div>

        {queue.length === 0 ? (
          <div className="py-10 border border-dashed border-white/[0.1] rounded-xl text-center space-y-1.5">
            <div className="text-[13.5px] font-medium text-slate-300">Batch queue is empty</div>
            <div className="text-[12px] text-slate-500">
              ลากโฟลเดอร์ทั้งซีซันหรือไฟล์ .mkv มาวางบนหน้านี้ หรือกด &ldquo;Import Folder (Season)&rdquo; / &ldquo;Add .mkv Files&rdquo;
            </div>
          </div>
        ) : (
          queue.map((item, idx) => {
            const isExpanded = expandedId === item.id;
            const busy =
              item.status === "transcoding" ||
              item.status === "probing" ||
              item.status === "paused" ||
              item.upload_status === "uploading" ||
              item.upload_status === "upload_queued";
            const canUploadRow =
              item.status === "done" &&
              !item.local_cleaned &&
              Boolean(item.output_dir.trim()) &&
              (!item.upload_status ||
                item.upload_status === "idle" ||
                item.upload_status === "upload_error");
            const canRestartRow =
              !busy &&
              (item.status === "stopped" || item.status === "error" || item.status === "done");
            const ov = item.overrides;
            const useCustom = Boolean(ov?.enabled);
            const effCodec = ov?.video_codec || config.video_codec;
            const effHeights = ov?.heights?.length ? ov.heights : config.heights;
            const effStealth =
              ov?.stealth_mode ?? config.security_mode === "stealth_v2";
            const effNorm = ov?.normalize_audio ?? config.normalize_audio;

            return (
              <div
                key={item.id}
                className={`rounded-xl border transition ${
                  useCustom
                    ? "bg-[#111622] border-cyan-400/25"
                    : "bg-[#10131C] border-white/[0.07]"
                }`}
              >
                <div className="p-3 flex items-center gap-3">
                  <span className="text-[11px] font-mono text-slate-500 w-6 text-right tabular-nums">
                    {idx + 1}.
                  </span>
                  <div className="shrink-0">
                    {item.status === "done" ? (
                      <CheckCircle2 className="w-4 h-4 text-emerald-400" />
                    ) : item.status === "error" ? (
                      <XCircle className="w-4 h-4 text-rose-400" />
                    ) : item.status === "paused" ? (
                      <Pause className="w-4 h-4 text-amber-400" />
                    ) : item.status === "stopped" ? (
                      <Square className="w-3.5 h-3.5 text-amber-300 fill-amber-300/30 mx-0.5" />
                    ) : item.status === "queued" ? (
                      <span className="block w-3 h-3 rounded-full bg-slate-600 mx-0.5" />
                    ) : (
                      <Loader2 className="w-4 h-4 text-cyan-400 animate-spin" />
                    )}
                  </div>
                  <div className="min-w-0 flex-1 space-y-1">
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-2 min-w-0">
                        <span className="text-[10.5px] font-mono px-1.5 py-0.5 rounded bg-blue-500/20 text-blue-200 shrink-0">
                          EP {item.episode_number}
                        </span>
                        <span className="text-[12.5px] font-semibold text-white truncate">
                          {item.episode_title || item.file_name}
                        </span>
                        {item.catalog_matched && (
                          <span className="text-[9.5px] px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-300 border border-emerald-400/25 shrink-0">
                            Catalog
                          </span>
                        )}
                        {useCustom && (
                          <span className="text-[9.5px] px-1.5 py-0.5 rounded bg-cyan-500/20 text-cyan-200 border border-cyan-400/35 shrink-0">
                            Custom
                          </span>
                        )}
                      </div>
                      <div className="flex items-center gap-1.5 shrink-0 flex-wrap justify-end">
                        <span
                          className={`text-[10.5px] font-mono uppercase px-2 py-0.5 rounded shrink-0 ${
                            item.status === "paused" || item.status === "stopped"
                              ? "bg-amber-500/20 border border-amber-400/35 text-amber-200"
                              : "bg-white/[0.05] text-slate-300"
                          }`}
                        >
                          {item.status} · {Math.round(item.progress_pct)}%
                        </span>
                        {item.local_cleaned && (
                          <span className="text-[10px] font-mono uppercase px-2 py-0.5 rounded bg-rose-500/15 border border-rose-400/35 text-rose-200 inline-flex items-center gap-1 shrink-0">
                            <Trash2 className="w-2.5 h-2.5" />
                            CLEANED
                            {item.freed_bytes ? ` · ${formatBytes(item.freed_bytes)}` : ""}
                          </span>
                        )}
                        {item.upload_status === "upload_queued" && (
                          <span className="text-[10px] font-mono uppercase px-2 py-0.5 rounded bg-amber-500/20 border border-amber-400/35 text-amber-200 shrink-0">
                            WAIT UPLOAD
                          </span>
                        )}
                        {item.upload_status === "uploading" && (
                          <span className="text-[10px] font-mono uppercase px-2 py-0.5 rounded bg-emerald-500/20 border border-emerald-400/40 text-emerald-200 shrink-0 animate-pulse">
                            UPLOADING · {Math.round(item.upload_pct ?? 0)}%
                          </span>
                        )}
                        {item.upload_status === "uploaded" && (
                          <span className="text-[10px] font-mono uppercase px-2 py-0.5 rounded bg-emerald-500/20 border border-emerald-400/35 text-emerald-300 shrink-0">
                            UPLOADED ✓
                          </span>
                        )}
                        {item.upload_status === "upload_error" && (
                          <span className="text-[10px] font-mono uppercase px-2 py-0.5 rounded bg-rose-500/20 border border-rose-400/35 text-rose-200 shrink-0">
                            UPLOAD ERR
                          </span>
                        )}
                      </div>
                    </div>
                    <div className="h-1.5 w-full bg-white/[0.06] rounded-full overflow-hidden">
                      <div
                        className={`h-full transition-all duration-300 ${
                          item.status === "error"
                            ? "bg-rose-500"
                            : item.status === "paused" || item.status === "stopped"
                            ? "bg-amber-400"
                            : item.status === "done"
                            ? "bg-emerald-400"
                            : "bg-gradient-to-r from-blue-500 to-cyan-400"
                        }`}
                        style={{ width: `${Math.min(100, Math.max(0, item.progress_pct))}%` }}
                      />
                    </div>
                    {(item.upload_status === "uploading" ||
                      item.upload_status === "upload_queued" ||
                      item.upload_status === "upload_error") && (
                      <div className="space-y-0.5 pt-0.5">
                        <div className="h-1.5 w-full bg-white/[0.05] rounded-full overflow-hidden">
                          <div
                            className={`h-full transition-all duration-200 ${
                              item.upload_status === "upload_error"
                                ? "bg-rose-500"
                                : item.upload_status === "upload_queued"
                                ? "bg-amber-400/60"
                                : "bg-gradient-to-r from-emerald-500 to-cyan-400"
                            }`}
                            style={{
                              width: `${
                                item.upload_status === "upload_queued"
                                  ? 100
                                  : Math.min(100, Math.max(0, item.upload_pct ?? 0))
                              }%`,
                            }}
                          />
                        </div>
                        {item.upload_detail && (
                          <div className="text-[10px] font-mono truncate text-emerald-200/85">
                            R2: {item.upload_detail}
                          </div>
                        )}
                      </div>
                    )}
                    <div className="text-[10.5px] text-slate-400 font-mono truncate">
                      {item.file_name} → {item.output_dir} · R2: {item.s3_prefix}/ · {item.detail}
                    </div>
                  </div>
                  {canRestartRow && (
                    <button
                      type="button"
                      onClick={() => onRestartSingleItem(item.id, !isRunning)}
                      className="h-8 px-2.5 rounded-lg bg-amber-500/15 hover:bg-amber-500/25 border border-amber-400/35 text-amber-200 text-[11px] font-semibold flex items-center gap-1 cursor-pointer shrink-0"
                      title={
                        isRunning
                          ? "รีเซ็ตตอนนี้กลับเข้าคิวเพื่อแปลงใหม่"
                          : "Restart แปลงตอนนี้ใหม่ทันที"
                      }
                    >
                      <RotateCcw className="w-3.5 h-3.5" />
                      <span className="hidden sm:inline">Restart</span>
                    </button>
                  )}
                  {canUploadRow && (
                    <button
                      type="button"
                      onClick={() => onUploadSingleItem(item.id)}
                      className="h-8 px-2.5 rounded-lg bg-emerald-500/15 hover:bg-emerald-500/25 border border-emerald-400/35 text-emerald-200 text-[11px] font-semibold flex items-center gap-1 cursor-pointer shrink-0"
                      title={
                        item.upload_status === "upload_error"
                          ? "Retry uploading this episode"
                          : "Queue this episode for background R2 upload"
                      }
                    >
                      <CloudUpload className="w-3.5 h-3.5" />
                      <span className="hidden sm:inline">
                        {item.upload_status === "upload_error" ? "Retry Upload" : "Upload"}
                      </span>
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => setExpandedId(isExpanded ? null : item.id)}
                    className={`h-8 px-2.5 rounded-lg border text-[11px] font-medium flex items-center gap-1 cursor-pointer shrink-0 ${
                      isExpanded
                        ? "bg-cyan-500/20 border-cyan-400/40 text-cyan-100"
                        : "bg-white/[0.04] hover:bg-white/[0.08] border-white/[0.08] text-slate-300"
                    }`}
                    title="Customize per-file settings"
                  >
                    <SlidersHorizontal className="w-3.5 h-3.5" />
                    <span className="hidden sm:inline">Customize</span>
                    {isExpanded ? <ChevronUp className="w-3 h-3" /> : <ChevronDown className="w-3 h-3" />}
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => onRemoveItem(item.id)}
                    className="w-8 h-8 rounded-lg hover:bg-white/[0.08] text-slate-400 hover:text-rose-300 flex items-center justify-center cursor-pointer disabled:opacity-30 shrink-0"
                    title="Remove from queue"
                  >
                    <Trash2 className="w-4 h-4" />
                  </button>
                </div>

                {/* Inline Per-File Settings Drawer */}
                {isExpanded && (
                  <div className="px-4 pb-4 pt-2 border-t border-white/[0.07] space-y-3 bg-[#0C0F17] rounded-b-xl">
                    <div className="grid grid-cols-1 md:grid-cols-12 gap-2.5">
                      <div className="md:col-span-2 space-y-1">
                        <label className="text-[10.5px] text-slate-400">EP #</label>
                        <input
                          type="number"
                          step="0.5"
                          min="0"
                          value={item.episode_number}
                          onChange={(e) =>
                            onUpdateItem(item.id, { episode_number: Number(e.target.value) || 0 })
                          }
                          className="pro-input w-full h-7 px-2 text-[11.5px] font-mono"
                        />
                      </div>
                      <div className="md:col-span-5 space-y-1">
                        <label className="text-[10.5px] text-slate-400">Episode Title (TH)</label>
                        <input
                          type="text"
                          value={item.episode_title}
                          onChange={(e) => onUpdateItem(item.id, { episode_title: e.target.value })}
                          className="pro-input w-full h-7 px-2 text-[11.5px]"
                        />
                      </div>
                      <div className="md:col-span-5 space-y-1">
                        <label className="text-[10.5px] text-slate-400">Title (EN optional)</label>
                        <input
                          type="text"
                          value={item.episode_title_en || ""}
                          onChange={(e) =>
                            onUpdateItem(item.id, { episode_title_en: e.target.value || null })
                          }
                          className="pro-input w-full h-7 px-2 text-[11.5px]"
                        />
                      </div>
                      <div className="md:col-span-5 space-y-1">
                        <label className="text-[10.5px] text-slate-400">R2 Prefix / Folder</label>
                        <input
                          type="text"
                          value={item.s3_prefix}
                          onChange={(e) => onUpdateItem(item.id, { s3_prefix: e.target.value })}
                          className="pro-input w-full h-7 px-2 text-[11.5px] font-mono"
                        />
                      </div>
                      <div className="md:col-span-7 space-y-1">
                        <label className="text-[10.5px] text-slate-400">Local Output Dir</label>
                        <input
                          type="text"
                          value={item.output_dir}
                          onChange={(e) => onUpdateItem(item.id, { output_dir: e.target.value })}
                          className="pro-input w-full h-7 px-2 text-[11.5px] font-mono"
                        />
                      </div>
                    </div>

                    <div className="flex items-center justify-between gap-3 flex-wrap pt-2 border-t border-white/[0.06]">
                      <label className="inline-flex items-center gap-2 text-[11.5px] text-cyan-200 cursor-pointer">
                        <input
                          type="checkbox"
                          checked={useCustom}
                          onChange={(e) => updateOverride(item, { enabled: e.target.checked })}
                          className="accent-cyan-400 w-3.5 h-3.5"
                        />
                        <span>Custom Encode Settings for This File</span>
                      </label>
                      <div className="flex items-center gap-2">
                        <button
                          type="button"
                          onClick={() => void handleProbeRow(item)}
                          disabled={probingId === item.id}
                          className="h-7 px-2.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.1] text-slate-200 text-[11px] flex items-center gap-1 cursor-pointer disabled:opacity-40"
                        >
                          <ScanSearch className="w-3.5 h-3.5 text-cyan-300" />
                          {probingId === item.id ? "Probing..." : "Probe Audio & Subs of This File"}
                        </button>
                        <button
                          type="button"
                          onClick={() => onOpenInSingleTab(item.input_path)}
                          className="h-7 px-2.5 rounded-lg bg-blue-500/15 hover:bg-blue-500/25 border border-blue-400/35 text-blue-100 text-[11px] flex items-center gap-1 cursor-pointer"
                        >
                          <ExternalLink className="w-3 h-3" />
                          Open in Single Transcode Tab
                        </button>
                      </div>
                    </div>

                    {useCustom && (() => {
                      const rowCodec: VideoCodecId = normalizeVideoCodec(effCodec);
                      const rowTier: AbrQualityTier = ov?.abr_tier ?? config.abr_tier;
                      const rowAbrPresets = getEncoderAbrPresets(rowCodec, rowTier);
                      const rowCustomMap = ov?.custom_bitrates ?? {};
                      return (
                      <div className="space-y-3 pt-1">
                        <div className="flex items-center gap-3.5 flex-wrap">
                          <div className="flex items-center gap-1.5">
                            <span className="text-[11px] text-slate-400">Codec:</span>
                            {(["h264", "hevc", "av1"] as const).map((c) => (
                              <button
                                key={c}
                                type="button"
                                onClick={() =>
                                  updateOverride(item, {
                                    video_codec: c,
                                    custom_bitrates: undefined,
                                  })
                                }
                                className={`h-6 px-2 rounded text-[10.5px] uppercase font-mono border cursor-pointer ${
                                  rowCodec === c
                                    ? "bg-blue-500/25 border-blue-400/50 text-blue-100"
                                    : "bg-white/[0.04] border-white/[0.08] text-slate-400"
                                }`}
                              >
                                {c}
                              </button>
                            ))}
                          </div>
                          <div className="flex items-center gap-1">
                            <span className="text-[11px] text-slate-400">ABR:</span>
                            {(["balanced", "high", "saver"] as const).map((tier) => (
                              <button
                                key={tier}
                                type="button"
                                onClick={() =>
                                  updateOverride(item, {
                                    abr_tier: tier,
                                    custom_bitrates: undefined,
                                  })
                                }
                                className={`h-6 px-1.5 rounded text-[10px] border cursor-pointer ${
                                  rowTier === tier
                                    ? "bg-cyan-500/20 border-cyan-400/50 text-cyan-100"
                                    : "bg-white/[0.04] border-white/[0.08] text-slate-400"
                                }`}
                              >
                                {tier === "balanced" ? "Bal" : tier === "high" ? "High" : "Saver"}
                              </button>
                            ))}
                          </div>
                          <label className="inline-flex items-center gap-1.5 text-[11px] text-emerald-200 cursor-pointer">
                            <input
                              type="checkbox"
                              checked={effStealth}
                              onChange={(e) =>
                                updateOverride(item, { stealth_mode: e.target.checked })
                              }
                              className="accent-emerald-400"
                            />
                            Stealth v2 (Vault)
                          </label>
                          <label className="inline-flex items-center gap-1.5 text-[11px] text-slate-300 cursor-pointer">
                            <input
                              type="checkbox"
                              checked={effNorm}
                              onChange={(e) =>
                                updateOverride(item, { normalize_audio: e.target.checked })
                              }
                              className="accent-blue-400"
                            />
                            Loudnorm
                          </label>
                        </div>

                        <div className="flex items-center gap-2 flex-wrap">
                          <span className="text-[11px] text-slate-400">
                            Res ({rowCodec.toUpperCase()}):
                          </span>
                          {HEIGHT_OPTIONS.map((h) => {
                            const on = effHeights.includes(h);
                            const presetObj = rowAbrPresets.find((r) => r.height === h);
                            const defKbps = presetObj?.bitrate_kbps ?? 2800;
                            const valKbps = rowCustomMap[h] ?? defKbps;
                            return (
                              <div
                                key={h}
                                className={`inline-flex items-center gap-1 h-7 px-1.5 rounded border ${
                                  on
                                    ? "bg-cyan-500/15 border-cyan-400/45 text-cyan-100"
                                    : "bg-white/[0.03] border-white/[0.08] text-slate-400"
                                }`}
                              >
                                <button
                                  type="button"
                                  onClick={() => {
                                    const next = on
                                      ? effHeights.length > 1
                                        ? effHeights.filter((x) => x !== h)
                                        : effHeights
                                      : [...effHeights, h].sort((a, b) => b - a);
                                    updateOverride(item, { heights: next });
                                  }}
                                  className="text-[10.5px] font-mono font-semibold cursor-pointer px-0.5"
                                >
                                  {h}p
                                </button>
                                {on && (
                                  <input
                                    type="number"
                                    min={300}
                                    max={40000}
                                    step={100}
                                    value={valKbps}
                                    onChange={(e) => {
                                      const nextVal = Math.max(300, Number(e.target.value) || defKbps);
                                      updateOverride(item, {
                                        custom_bitrates: { ...rowCustomMap, [h]: nextVal },
                                      });
                                    }}
                                    title={`${rowCodec.toUpperCase()} ${h}p bitrate (kbps)`}
                                    className="pro-input w-14 h-5 px-1 text-[10px] font-mono text-cyan-200"
                                  />
                                )}
                              </div>
                            );
                          })}
                        </div>

                        <div className="flex items-center gap-4 flex-wrap text-[11px] text-slate-400">
                          <div className="flex items-center gap-1.5">
                            <span>Skip Intro (s):</span>
                            <input
                              type="number"
                              min="0"
                              placeholder="start"
                              value={ov?.skip_intro?.start ?? ""}
                              onChange={(e) => {
                                const val = e.target.value;
                                if (val === "") updateOverride(item, { skip_intro: null });
                                else {
                                  updateOverride(item, {
                                    skip_intro: {
                                      start: Number(val) || 0,
                                      end: ov?.skip_intro?.end ?? (Number(val) || 0) + 90,
                                    },
                                  });
                                }
                              }}
                              className="pro-input w-16 h-6 px-1.5 text-[10.5px] font-mono"
                            />
                            <span>–</span>
                            <input
                              type="number"
                              min="0"
                              placeholder="end"
                              value={ov?.skip_intro?.end ?? ""}
                              onChange={(e) => {
                                const val = e.target.value;
                                if (val === "") updateOverride(item, { skip_intro: null });
                                else {
                                  updateOverride(item, {
                                    skip_intro: {
                                      start: ov?.skip_intro?.start ?? 0,
                                      end: Number(val) || 0,
                                    },
                                  });
                                }
                              }}
                              className="pro-input w-16 h-6 px-1.5 text-[10.5px] font-mono"
                            />
                          </div>
                          <div className="flex items-center gap-1.5">
                            <span>Skip Outro (s):</span>
                            <input
                              type="number"
                              min="0"
                              placeholder="start"
                              value={ov?.skip_outro?.start ?? ""}
                              onChange={(e) => {
                                const val = e.target.value;
                                if (val === "") updateOverride(item, { skip_outro: null });
                                else {
                                  updateOverride(item, {
                                    skip_outro: {
                                      start: Number(val) || 0,
                                      end: ov?.skip_outro?.end ?? (Number(val) || 0) + 90,
                                    },
                                  });
                                }
                              }}
                              className="pro-input w-16 h-6 px-1.5 text-[10.5px] font-mono"
                            />
                            <span>–</span>
                            <input
                              type="number"
                              min="0"
                              placeholder="end"
                              value={ov?.skip_outro?.end ?? ""}
                              onChange={(e) => {
                                const val = e.target.value;
                                if (val === "") updateOverride(item, { skip_outro: null });
                                else {
                                  updateOverride(item, {
                                    skip_outro: {
                                      start: ov?.skip_outro?.start ?? 0,
                                      end: Number(val) || 0,
                                    },
                                  });
                                }
                              }}
                              className="pro-input w-16 h-6 px-1.5 text-[10.5px] font-mono"
                            />
                          </div>
                        </div>
                      </div>
                      );
                    })()}

                    {/* Per-file Audio & Sub checkboxes when probed */}
                    {item.probed && (
                      <div className="grid grid-cols-1 lg:grid-cols-2 gap-3 pt-2 border-t border-white/[0.06]">
                        <div className="space-y-1">
                          <div className="text-[10.5px] font-semibold text-slate-300">
                            Audio Tracks ({item.probed.audio_tracks.length} ·{" "}
                            {formatBytes(item.probed.file_size_bytes)})
                          </div>
                          <div className="max-h-36 overflow-y-auto space-y-1 pr-1">
                            {item.probed.audio_tracks.map((a) => {
                              const list =
                                ov?.enabled_audio_streams ??
                                item.probed!.audio_tracks.map((x) => x.stream_index);
                              const checked = list.includes(a.stream_index);
                              return (
                                <label
                                  key={a.stream_index}
                                  className="flex items-center gap-2 text-[11px] text-slate-300 cursor-pointer"
                                >
                                  <input
                                    type="checkbox"
                                    checked={checked}
                                    onChange={(e) => {
                                      const next = e.target.checked
                                        ? Array.from(new Set([...list, a.stream_index]))
                                        : list.filter((i) => i !== a.stream_index);
                                      updateOverride(item, {
                                        enabled: true,
                                        enabled_audio_streams: next,
                                      });
                                    }}
                                    className="accent-cyan-400"
                                  />
                                  <span className="font-mono text-[10px] text-cyan-300 uppercase w-8">
                                    {a.language}
                                  </span>
                                  <span className="truncate flex-1">{a.title}</span>
                                  <span className="font-mono text-[10px] text-slate-500">
                                    {a.codec_name} {a.channels}ch
                                  </span>
                                </label>
                              );
                            })}
                          </div>
                        </div>

                        <div className="space-y-1">
                          <div className="text-[10.5px] font-semibold text-slate-300">
                            Subtitle Tracks ({item.probed.subtitle_tracks.length})
                          </div>
                          <div className="max-h-36 overflow-y-auto space-y-1 pr-1">
                            {item.probed.subtitle_tracks.map((s) => {
                              const list =
                                ov?.enabled_sub_streams ??
                                item.probed!.subtitle_tracks
                                  .filter((x) => x.kind === "text")
                                  .map((x) => x.stream_index);
                              const checked = list.includes(s.stream_index);
                              return (
                                <label
                                  key={s.stream_index}
                                  className="flex items-center gap-2 text-[11px] text-slate-300 cursor-pointer"
                                >
                                  <input
                                    type="checkbox"
                                    checked={checked}
                                    onChange={(e) => {
                                      const next = e.target.checked
                                        ? Array.from(new Set([...list, s.stream_index]))
                                        : list.filter((i) => i !== s.stream_index);
                                      updateOverride(item, {
                                        enabled: true,
                                        enabled_sub_streams: next,
                                      });
                                    }}
                                    className="accent-cyan-400"
                                  />
                                  <span className="font-mono text-[10px] text-cyan-300 uppercase w-8">
                                    {s.language}
                                  </span>
                                  <span className="truncate flex-1">{s.title}</span>
                                  <span className="font-mono text-[10px] text-slate-500">
                                    {s.kind === "image" ? "IMG" : s.codec_name}
                                  </span>
                                </label>
                              );
                            })}
                          </div>
                        </div>
                      </div>
                    )}
                  </div>
                )}
              </div>
            );
          })
        )}
      </div>
    </div>
  );
}
