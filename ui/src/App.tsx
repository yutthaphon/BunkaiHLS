import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { Download, Sparkles, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { AboutView } from "./components/AboutView";
import { AudioSubsView } from "./components/AudioSubsView";
import { BatchQueueView } from "./components/BatchQueueView";
import { LivePreviewView } from "./components/LivePreviewView";
import { MetadataView } from "./components/MetadataView";
import { ProgressDock } from "./components/ProgressDock";
import { S3UploadView } from "./components/S3UploadView";
import { SettingsView } from "./components/SettingsView";
import { Sidebar } from "./components/Sidebar";
import { TranscodeView } from "./components/TranscodeView";
import { defaultOutputDirForMkv } from "./lib/format";
import {
  normalizeVideoCodec,
  resolveEncoderResolutionTargets,
  type AbrQualityTier,
  type AppAboutInfo,
  type AppSettings,
  type AudioSelection,
  type BatchGlobalConfig,
  type BatchQueueItem,
  type CodecBitrateMap,
  type ExternalAudioTrackInfo,
  type ExternalSubtitlePayload,
  type GpuStats,
  type LogoOverlayConfig,
  type MetadataInput,
  type NavTab,
  type ProbeResult,
  type S3TargetConfig,
  type S3UploadProgressEvent,
  type S3UploadSummary,
  type ScannedBatchVideo,
  type SubtitleSelection,
  type ToolchainStatus,
  type TrackPresetProfile,
  type TranscodeCompleteSummary,
  type TranscodeConfig,
  type TranscodeProgressEvent,
  type UpdateCheckResult,
  type UpdateInstallProgress,
} from "./types";

const DEFAULT_SETTINGS: AppSettings = {
  ffmpeg_path: "",
  ffprobe_path: "",
  default_video_codec: "h264",
  default_nvenc_preset: "p4",
  segment_duration_sec: 4,
  preserve_original_ass: true,
  s3_bucket: "",
  s3_prefix: "vod",
  s3_region: "ap-southeast-1",
  s3_endpoint: "",
  s3_access_key: "",
  s3_secret_key: "",
  s3_path_style: true,
  s3_public_base_url: "",
  s3_vault_bucket: "",
  s3_exclude_secrets_from_public: false,
  s3_delete_after_upload: false,
  s3_upload_concurrency: 64,
  s3_skip_existing: true,
  gateway_master_secret: "BunkaiHLS_Gateway_Vault_Master_2026",
  allowed_origins: "http://127.0.0.1:4173, http://localhost:4173",
  auto_check_updates: true,
  skipped_update_version: null,
  track_presets: [],
};

function batchQueueStructuralKey(items: BatchQueueItem[]): string {
  return items
    .map(
      (it) =>
        `${it.id}|${it.status}|${it.upload_status ?? ""}|${it.local_cleaned ? 1 : 0}|${
          it.freed_bytes ?? 0
        }|${it.s3_prefix}|${it.output_dir}|${it.episode_title}|${it.overrides?.enabled ? 1 : 0}`
    )
    .join(";");
}

function persistBatchQueueSnapshot(items: BatchQueueItem[]) {
  try {
    const compact = items.map((it) => ({ ...it, probed: null }));
    localStorage.setItem("bunkai:batch_queue:v1", JSON.stringify(compact));
  } catch {
    // ignore storage quota errors
  }
}

export function App() {
  const [activeTab, setActiveTab] = useState<NavTab>("transcode");
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [toolchains, setToolchains] = useState<ToolchainStatus | null>(null);
  const [gpuStats, setGpuStats] = useState<GpuStats | null>(null);
  const [aboutInfo, setAboutInfo] = useState<AppAboutInfo | null>(null);
  const [updateStatus, setUpdateStatus] = useState<UpdateCheckResult | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [installingUpdate, setInstallingUpdate] = useState(false);
  const [installProgress, setInstallProgress] = useState<UpdateInstallProgress | null>(null);
  const [dismissedUpdateBanner, setDismissedUpdateBanner] = useState(false);

  const [probe, setProbe] = useState<ProbeResult | null>(null);
  const [probing, setProbing] = useState(false);
  const [isDraggingFile, setIsDraggingFile] = useState(false);
  const [outputDir, setOutputDir] = useState("");

  const [selectedHeights, setSelectedHeights] = useState<number[]>([1080, 720]);
  const [abrTier, setAbrTier] = useState<AbrQualityTier>("balanced");
  const [codecBitrates, setCodecBitrates] = useState<CodecBitrateMap>({
    h264: {},
    hevc: {},
    av1: {},
  });
  const [videoCodec, setVideoCodec] = useState<"h264" | "hevc" | "av1">("h264");
  const [useNvenc, setUseNvenc] = useState(true);
  const [nvencPreset, setNvencPreset] = useState("p4");
  const [segmentDuration, setSegmentDuration] = useState(4);

  const [audioTracks, setAudioTracks] = useState<AudioSelection[]>([]);
  const [subTracks, setSubTracks] = useState<SubtitleSelection[]>([]);
  const [clipEnabled, setClipEnabled] = useState(false);
  const [clipStartSec, setClipStartSec] = useState(40);
  const [clipDurationSec, setClipDurationSec] = useState(45);
  const [generateThumbnails, setGenerateThumbnails] = useState(true);
  const [generatePoster, setGeneratePoster] = useState(true);
  const [hdrToSdr, setHdrToSdr] = useState(false);
  const [normalizeAudio, setNormalizeAudio] = useState(false);
  const [loudnessTargetLufs, setLoudnessTargetLufs] = useState(-14);
  const [encryptAes128, setEncryptAes128] = useState(false);
  const [aes128KeyUrl, setAes128KeyUrl] = useState("");
  const [stealthMode, setStealthMode] = useState(false);
  const [logoOverlay, setLogoOverlay] = useState<LogoOverlayConfig>({
    enabled: false,
    source_path: "",
    position: "top-right",
    opacity: 0.9,
    size_px: 44,
    href: "",
  });
  const [forensicWatermark, setForensicWatermark] = useState("");

  // Batch Queue state (unified all-in-one config, persisted to localStorage)
  const [batchQueue, setBatchQueue] = useState<BatchQueueItem[]>(() => {
    try {
      const raw = localStorage.getItem("bunkai:batch_queue:v1");
      if (!raw) return [];
      const parsed = JSON.parse(raw) as BatchQueueItem[];
      if (!Array.isArray(parsed)) return [];
      return parsed.map((it) => {
        const interrupted =
          it.status === "transcoding" || it.status === "probing" || it.status === "paused";
        const upInterrupted =
          it.upload_status === "uploading" || it.upload_status === "upload_queued";
        return {
          ...it,
          probed: null,
          status: interrupted ? "stopped" : it.status,
          detail: interrupted
            ? `หยุดค้างไว้ที่ ${Math.round(it.progress_pct || 0)}% (พร้อมกด Resume / Restart)`
            : it.detail,
          upload_status: upInterrupted ? "idle" : it.upload_status,
          upload_detail: upInterrupted ? "รอสั่งอัปโหลดต่อ" : it.upload_detail,
        };
      });
    } catch {
      return [];
    }
  });
  const [batchConfig, setBatchConfig] = useState<BatchGlobalConfig>(() => {
    const defaults: BatchGlobalConfig = {
      base_output_root: "",
      series_slug: "",
      subfolder_mode: "slug-ep",
      auto_sync_paths: true,
      skip_existing_completed: true,
      video_codec: "h264",
      heights: [2160, 1080, 720, 480],
      abr_tier: "balanced",
      codec_bitrates: { h264: {}, hevc: {}, av1: {} },
      use_nvenc: true,
      nvenc_preset: "p4",
      segment_duration: 4,
      audio_filter_mode: "all",
      audio_custom_langs: "tha, jpn, eng",
      audio_codec_mode: "copy_aac",
      normalize_audio: false,
      loudness_target_lufs: -14,
      sub_filter_mode: "all",
      sub_custom_langs: "tha, eng, jpn",
      include_image_subs: true,
      preserve_ass: true,
      security_mode: "stealth_v2",
      aes128_key_url: "",
      hdr_to_sdr: false,
      generate_thumbnails: true,
      generate_poster: true,
      logo_overlay: {
        enabled: false,
        source_path: "",
        position: "top-right",
        opacity: 0.9,
        size_px: 40,
        href: "",
      },
      forensic_watermark: "",
      auto_upload: false,
      auto_cleanup: false,
    };
    try {
      const raw = localStorage.getItem("bunkai:batch_config:v1");
      if (!raw) return defaults;
      const parsed = JSON.parse(raw) as Omit<Partial<BatchGlobalConfig>, "security_mode"> & {
        security_mode?: string;
      };
      const secMode =
        parsed.security_mode === "stealth_v1"
          ? "stealth_v2"
          : parsed.security_mode === "aes128" || parsed.security_mode === "none"
          ? parsed.security_mode
          : "stealth_v2";
      return {
        ...defaults,
        ...parsed,
        security_mode: secMode,
        codec_bitrates: {
          ...defaults.codec_bitrates,
          ...(parsed.codec_bitrates ?? {}),
        },
        logo_overlay: {
          ...defaults.logo_overlay,
          ...(parsed.logo_overlay ?? {}),
        },
      };
    } catch {
      return defaults;
    }
  });
  const [totalFreedBytes, setTotalFreedBytes] = useState<number>(() => {
    try {
      return Number(localStorage.getItem("bunkai:total_freed_bytes:v1") || "0") || 0;
    } catch {
      return 0;
    }
  });
  const [batchRunning, setBatchRunning] = useState(false);
  const [batchPauseReq, setBatchPauseReq] = useState(false);
  const [transcodePaused, setTranscodePaused] = useState(false);
  const transcodePausedRef = useRef(false);
  transcodePausedRef.current = transcodePaused;
  const batchPauseRef = useRef(false);
  const batchQueueRef = useRef<BatchQueueItem[]>(batchQueue);
  batchQueueRef.current = batchQueue;
  const activeBatchTranscodeItemIdRef = useRef<string | null>(null);
  const activeTabRef = useRef<NavTab>("transcode");
  activeTabRef.current = activeTab;
  const batchConfigRef = useRef<BatchGlobalConfig>(batchConfig);
  batchConfigRef.current = batchConfig;
  const settingsRef = useRef<AppSettings>(settings);
  settingsRef.current = settings;
  const batchRunningRef = useRef<boolean>(false);
  batchRunningRef.current = batchRunning;

  // Global S3 Upload Progress state (visible in ProgressDock across all tabs)
  const [s3Uploading, setS3Uploading] = useState(false);
  const [s3Paused, setS3Paused] = useState(false);
  const s3PausedRef = useRef(false);
  s3PausedRef.current = s3Paused;
  const s3UploadingRef = useRef<boolean>(false);
  s3UploadingRef.current = s3Uploading;
  const [uploadQueuedCount, setUploadQueuedCount] = useState<number>(0);
  const [s3UploadProgress, setS3UploadProgress] = useState<S3UploadProgressEvent | null>(null);
  const [s3UploadSummary, setS3UploadSummary] = useState<S3UploadSummary | null>(null);
  const [batchUploadBanner, setBatchUploadBanner] = useState<{
    currentEp: number;
    totalEps: number;
    label: string;
  } | null>(null);
  const [autoUploadSeasonDir, setAutoUploadSeasonDir] = useState<string | null>(null);
  const activeBatchUploadItemIdRef = useRef<string | null>(null);
  const s3CancelBatchRef = useRef(false);
  const uploadQueueRef = useRef<
    Array<{ itemId: string; outputDir: string; s3Prefix: string; autoCleanup: boolean }>
  >([]);
  const uploadWorkerActiveRef = useRef<boolean>(false);
  const uploadedSessionCountRef = useRef<number>(0);
  const bucketInitDoneRef = useRef<boolean>(false);
  const [metadata, setMetadata] = useState<MetadataInput>({
    title: "",
    chapters: [],
    skip_intro: null,
    skip_outro: null,
  });

  const [isRunning, setIsRunning] = useState(false);
  const [progress, setProgress] = useState<TranscodeProgressEvent | null>(null);
  const [logs, setLogs] = useState<string[]>([]);
  const [toast, setToast] = useState<{ kind: "ok" | "warn" | "err"; text: string } | null>(null);
  const [previewReady, setPreviewReady] = useState(false);
  const [previewReloadTick, setPreviewReloadTick] = useState(0);

  const pushToast = (kind: "ok" | "warn" | "err", text: string) => {
    setToast({ kind, text });
    window.setTimeout(() => {
      setToast((prev) => (prev?.text === text ? null : prev));
    }, 4500);
  };

  // Load initial settings & toolchains
  const refreshToolchains = async () => {
    try {
      const tc = await invoke<ToolchainStatus>("check_toolchains");
      setToolchains(tc);
    } catch (e) {
      pushToast("err", `Toolchain check failed: ${String(e)}`);
    }
  };

  useEffect(() => {
    (async () => {
      try {
        const s = await invoke<AppSettings>("get_settings");
        setSettings(s);
        const defCodec =
          s.default_video_codec === "hevc" || s.default_video_codec === "av1"
            ? s.default_video_codec
            : "h264";
        const defPreset = s.default_nvenc_preset || "p4";
        const defSeg = s.segment_duration_sec || 4;
        setVideoCodec(defCodec);
        setNvencPreset(defPreset);
        setSegmentDuration(defSeg);
        setBatchConfig((prev) => ({
          ...prev,
          video_codec: defCodec,
          nvenc_preset: defPreset,
          segment_duration: defSeg,
          preserve_ass: s.preserve_original_ass ?? true,
          auto_cleanup: Boolean(s.s3_delete_after_upload ?? prev.auto_cleanup),
        }));
      } catch {
        // Keep defaults
      }
      await refreshToolchains();
      try {
        const [about, cachedUpdate] = await Promise.all([
          invoke<AppAboutInfo>("get_app_about_info"),
          invoke<UpdateCheckResult | null>("get_update_status"),
        ]);
        setAboutInfo(about);
        if (cachedUpdate) setUpdateStatus(cachedUpdate);
      } catch {
        // Ignore outside Tauri
      }
      try {
        const startup = await invoke<{
          probe_path: string | null;
          preview_dir: string | null;
          upload_season_dir: string | null;
        }>("get_startup_args");
        if (startup.upload_season_dir) {
          setAutoUploadSeasonDir(startup.upload_season_dir);
          setActiveTab("s3");
        } else if (startup.preview_dir) {
          setOutputDir(startup.preview_dir);
          setPreviewReady(true);
          setActiveTab("preview");
        } else if (startup.probe_path) {
          void handleProbeFileRef.current(startup.probe_path);
        }
      } catch {
        // Ignore when running outside Tauri
      }
    })();
  }, []);

  // Persist batchConfig, batchQueue, and totalFreedBytes across app restarts
  useEffect(() => {
    try {
      localStorage.setItem("bunkai:batch_config:v1", JSON.stringify(batchConfig));
    } catch {
      // ignore storage quota errors
    }
  }, [batchConfig]);

  const lastQueueStructKeyRef = useRef<string>("");
  const queueSaveTimerRef = useRef<number | null>(null);
  const queueStructKey = batchQueueStructuralKey(batchQueue);

  useEffect(() => {
    if (queueStructKey === lastQueueStructKeyRef.current) return;
    lastQueueStructKeyRef.current = queueStructKey;
    if (queueSaveTimerRef.current !== null) {
      window.clearTimeout(queueSaveTimerRef.current);
    }
    queueSaveTimerRef.current = window.setTimeout(() => {
      queueSaveTimerRef.current = null;
      persistBatchQueueSnapshot(batchQueueRef.current);
    }, 350);
  }, [queueStructKey]);

  useEffect(() => {
    if (!batchRunning && !s3Uploading) return;
    const id = window.setInterval(() => {
      persistBatchQueueSnapshot(batchQueueRef.current);
    }, 10000);
    return () => window.clearInterval(id);
  }, [batchRunning, s3Uploading]);

  useEffect(() => {
    const flushQueue = () => {
      if (queueSaveTimerRef.current !== null) {
        window.clearTimeout(queueSaveTimerRef.current);
        queueSaveTimerRef.current = null;
      }
      persistBatchQueueSnapshot(batchQueueRef.current);
    };
    const onVisibility = () => {
      if (document.hidden) {
        flushQueue();
      } else {
        window.requestAnimationFrame(() => {
          void document.body.offsetHeight;
        });
      }
    };
    window.addEventListener("beforeunload", flushQueue);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      window.removeEventListener("beforeunload", flushQueue);
      document.removeEventListener("visibilitychange", onVisibility);
      if (queueSaveTimerRef.current !== null) {
        window.clearTimeout(queueSaveTimerRef.current);
        queueSaveTimerRef.current = null;
      }
    };
  }, []);

  useEffect(() => {
    try {
      localStorage.setItem("bunkai:total_freed_bytes:v1", String(totalFreedBytes));
    } catch {
      // ignore
    }
  }, [totalFreedBytes]);

  // Poll nvidia-smi GPU stats (pause while window is hidden/minimized)
  useEffect(() => {
    let alive = true;
    const poll = async () => {
      if (document.hidden) return;
      try {
        const stats = await invoke<GpuStats>("get_gpu_stats");
        if (alive) setGpuStats(stats);
      } catch {
        // Ignore if unavailable
      }
    };
    const onWake = () => {
      if (!document.hidden) void poll();
    };
    void poll();
    const id = window.setInterval(poll, isRunning ? 1500 : 3500);
    document.addEventListener("visibilitychange", onWake);
    window.addEventListener("focus", onWake);
    return () => {
      alive = false;
      window.clearInterval(id);
      document.removeEventListener("visibilitychange", onWake);
      window.removeEventListener("focus", onWake);
    };
  }, [isRunning]);

  // Listen to Tauri transcode & upload events (throttled to reduce WebView2 CPU/GPU thrashing)
  useEffect(() => {
    const unsubs: (() => void)[] = [];
    let lastTxEmit = 0;
    let lastS3Emit = 0;
    const pendingLogs: string[] = [];
    const flushPendingLogs = () => {
      if (pendingLogs.length === 0) return;
      const chunk = pendingLogs.splice(0, pendingLogs.length);
      setLogs((prev) => [...prev, ...chunk].slice(-250));
    };
    const logFlushId = window.setInterval(flushPendingLogs, 300);

    void (async () => {
      unsubs.push(
        await listen<TranscodeProgressEvent>("transcode-progress", (e) => {
          const now = performance.now();
          const minGap = document.hidden ? 1500 : 250;
          const isBoundary =
            e.payload.percent >= 99.5 ||
            e.payload.status === "complete" ||
            e.payload.status === "error" ||
            e.payload.status === "cancelled";
          if (!isBoundary && now - lastTxEmit < minGap) return;
          lastTxEmit = now;

          setProgress(e.payload);
          const itemId = activeBatchTranscodeItemIdRef.current;
          if (itemId) {
            const pct = Math.max(2, Math.min(99, e.payload.percent));
            const eta =
              e.payload.eta_sec > 0
                ? ` · ETA ${Math.floor(e.payload.eta_sec / 60)}:${String(
                    Math.round(e.payload.eta_sec % 60)
                  ).padStart(2, "0")}`
                : "";
            setBatchQueue((prev) =>
              prev.map((it) =>
                it.id === itemId
                  ? {
                      ...it,
                      progress_pct: pct,
                      detail: `Encoding ${Math.round(e.payload.percent)}% · ${Math.round(
                        e.payload.fps
                      )} fps · ${e.payload.speed}${eta}`,
                    }
                  : it
              )
            );
          }
        })
      );
      unsubs.push(
        await listen<string>("transcode-log", (e) => {
          pendingLogs.push(e.payload);
          if (pendingLogs.length > 250) {
            pendingLogs.splice(0, pendingLogs.length - 250);
          }
        })
      );
      unsubs.push(
        await listen<string>("transcode-fallback", (e) => {
          pushToast("warn", e.payload);
        })
      );
      unsubs.push(
        await listen<TranscodeCompleteSummary>("transcode-complete", (e) => {
          flushPendingLogs();
          setPreviewReady(true);
          setPreviewReloadTick((t) => t + 1);
          pushToast(
            "ok",
            `Done! ${e.payload.video_count} video · ${e.payload.audio_count} audio · ${e.payload.subtitle_count} subs`
          );
        })
      );
      unsubs.push(
        await listen<string>("transcode-cancelled", () => {
          setTranscodePaused(false);
          pushToast("warn", "Transcode stopped.");
        })
      );
      unsubs.push(
        await listen<boolean>("transcode-paused", () => {
          setTranscodePaused(true);
        })
      );
      unsubs.push(
        await listen<boolean>("transcode-resumed", () => {
          setTranscodePaused(false);
        })
      );
      unsubs.push(
        await listen<boolean>("s3-upload-paused", () => {
          setS3Paused(true);
        })
      );
      unsubs.push(
        await listen<boolean>("s3-upload-resumed", () => {
          setS3Paused(false);
        })
      );
      unsubs.push(
        await listen<S3UploadProgressEvent>("s3-upload-progress", (e) => {
          const now = performance.now();
          const minGap = document.hidden ? 1500 : 250;
          const isBoundary =
            e.payload.percent >= 99.5 ||
            (e.payload.total_files > 0 &&
              e.payload.uploaded_files >= e.payload.total_files);
          if (!isBoundary && now - lastS3Emit < minGap) return;
          lastS3Emit = now;

          setS3UploadProgress(e.payload);
          const itemId = activeBatchUploadItemIdRef.current;
          if (itemId) {
            const mbDone = (e.payload.uploaded_bytes / 1048576).toFixed(1);
            const mbps = (e.payload.speed_mbps / 8).toFixed(1);
            setBatchQueue((prev) =>
              prev.map((it) =>
                it.id === itemId
                  ? {
                      ...it,
                      upload_status: "uploading",
                      upload_pct: e.payload.percent,
                      upload_detail: `Uploading ${e.payload.uploaded_files}/${e.payload.total_files} files · ${mbDone} MB · ${mbps} MB/s`,
                    }
                  : it
              )
            );
          }
        })
      );
      unsubs.push(
        await listen<S3UploadSummary>("s3-upload-complete", (e) => {
          setS3UploadSummary(e.payload);
          pushToast(
            "ok",
            `Uploaded ${e.payload.uploaded_files} files (${(e.payload.avg_mbps / 8).toFixed(1)} MB/s)`
          );
        })
      );
      unsubs.push(
        await listen<string>("s3-upload-cancelled", () => {
          pushToast("warn", "S3 upload cancelled.");
        })
      );
      unsubs.push(
        await listen<UpdateCheckResult>("bunkai://update-status", (e) => {
          setUpdateStatus(e.payload);
          if (e.payload.update_available) {
            setDismissedUpdateBanner(false);
          }
        })
      );
      unsubs.push(
        await listen<UpdateInstallProgress>("bunkai://update-install-progress", (e) => {
          setInstallProgress(e.payload);
        })
      );
    })();
    return () => {
      window.clearInterval(logFlushId);
      unsubs.forEach((u) => u());
    };
  }, []);

  const handleProbeFileRef = useRef<(path: string) => Promise<void>>(async () => {});
  const batchDropHandlerRef = useRef<(paths: string[]) => Promise<void>>(async () => {});
  const s3SaveTimerRef = useRef<number | null>(null);

  // Native Tauri drag-and-drop: routes to Batch Queue when on Batch tab, else Single Transcode
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    void (async () => {
      try {
        unlisten = await getCurrentWebview().onDragDropEvent((event) => {
          if (event.payload.type === "over" || event.payload.type === "enter") {
            setIsDraggingFile(true);
          } else if (event.payload.type === "leave") {
            setIsDraggingFile(false);
          } else if (event.payload.type === "drop") {
            setIsDraggingFile(false);
            const paths = event.payload.paths ?? [];
            if (paths.length === 0) return;
            if (activeTabRef.current === "batch") {
              void batchDropHandlerRef.current(paths);
            } else {
              void handleProbeFileRef.current(paths[0]);
            }
          }
        });
      } catch {
        // Not running in Tauri webview (e.g., dev browser)
      }
    })();
    return () => {
      unlisten?.();
    };
  }, []);

  const handleProbeFile = async (path: string) => {
    setProbing(true);
    try {
      const res = await invoke<ProbeResult>("probe_mkv", { path });
      setProbe(res);
      setOutputDir(defaultOutputDirForMkv(res.path));

      // Auto-select sensible ABR ladder using 16:9 equivalent height so CinemaScope 1920x800 gets 1080p!
      const equivHeight = Math.max(res.video.height, Math.round((res.video.width * 9) / 16));
      const defaults =
        res.video.width >= 3800 || equivHeight >= 2160
          ? [2160, 1080, 720, 480]
          : res.video.width >= 1900 || equivHeight >= 1080
          ? [1080, 720, 480]
          : res.video.width >= 1260 || equivHeight >= 720
          ? [720, 480]
          : [480];
      setSelectedHeights(defaults);

      setAudioTracks(
        res.audio_tracks.map((a, idx) => ({
          uid: `emb-a-${a.stream_index}`,
          enabled: true,
          source_type: "embedded",
          stream_index: a.stream_index,
          audio_ordinal: a.audio_ordinal,
          source_path: null,
          source_codec: a.codec_name,
          source_channels: a.channels,
          needs_transcode: a.needs_transcode,
          name: a.title,
          language: a.language,
          is_default: a.is_default || idx === 0,
          target_codec: "aac",
          target_channels: a.recommended_channels,
          bitrate_kbps: a.recommended_bitrate_kbps,
        }))
      );

      setSubTracks(
        res.subtitle_tracks.map((s) => ({
          uid: `emb-s-${s.stream_index}`,
          enabled: s.kind === "text",
          source_type: "embedded",
          stream_index: s.stream_index,
          source_path: null,
          source_codec: s.codec_name,
          name: s.title,
          language: s.language,
          is_default: s.is_default,
          is_forced: s.is_forced,
          is_ass: s.is_ass,
          preserve_ass: settings.preserve_original_ass,
          kind: s.kind === "image" ? "image" : "text",
        }))
      );

      setMetadata({
        title: res.title,
        chapters: res.chapters,
        skip_intro: res.skip_intro,
        skip_outro: res.skip_outro,
      });

      setPreviewReady(false);
      setProgress(null);
      pushToast("ok", `Probed ${res.file_name} (${res.video.width}×${res.video.height})`);
    } catch (e) {
      pushToast("err", `Probe failed: ${String(e)}`);
    } finally {
      setProbing(false);
    }
  };
  handleProbeFileRef.current = handleProbeFile;

  const updateAudioTrack = (uid: string, patch: Partial<AudioSelection>) => {
    setAudioTracks((prev) =>
      prev.map((a) => {
        if (a.uid === uid) return { ...a, ...patch };
        if (patch.is_default === true) return { ...a, is_default: false };
        return a;
      })
    );
  };

  const updateSubTrack = (uid: string, patch: Partial<SubtitleSelection>) => {
    setSubTracks((prev) =>
      prev.map((s) => {
        if (s.uid === uid) return { ...s, ...patch };
        if (patch.is_default === true) return { ...s, is_default: false };
        return s;
      })
    );
  };

  const updateS3Settings = (patch: Partial<AppSettings>) => {
    setSettings((prev) => {
      const next = { ...prev, ...patch };
      if (s3SaveTimerRef.current) window.clearTimeout(s3SaveTimerRef.current);
      s3SaveTimerRef.current = window.setTimeout(() => {
        void invoke("update_settings", { newSettings: next }).catch(() => {});
      }, 450);
      return next;
    });
    if ("s3_delete_after_upload" in patch && patch.s3_delete_after_upload !== undefined) {
      const nextCfg: BatchGlobalConfig = {
        ...batchConfigRef.current,
        auto_cleanup: Boolean(patch.s3_delete_after_upload),
      };
      batchConfigRef.current = nextCfg;
      setBatchConfig(nextCfg);
    }
  };

  const handlePickInput = async () => {
    const picked = await open({
      multiple: false,
      title: "Select Source MKV Video",
      filters: [{ name: "Matroska / Video", extensions: ["mkv", "mp4", "mov", "m2ts", "ts", "webm"] }],
    });
    if (picked && typeof picked === "string") {
      await handleProbeFile(picked);
    }
  };

  const handlePickOutput = async () => {
    const picked = await open({
      directory: true,
      multiple: false,
      title: "Select S3 HLS Output Folder",
    });
    if (picked && typeof picked === "string") {
      setOutputDir(picked);
    }
  };

  const handleAddExternalAudio = async () => {
    const picked = await open({
      multiple: false,
      title: "Add External Audio Track",
      filters: [
        {
          name: "Audio Files",
          extensions: ["mka", "aac", "m4a", "mp3", "flac", "opus", "ogg", "wav", "ac3", "eac3", "dts", "thd"],
        },
      ],
    });
    if (!picked || typeof picked !== "string") return;
    try {
      const info = await invoke<ExternalAudioTrackInfo>("probe_external_audio", { path: picked });
      setAudioTracks((prev) => [
        ...prev,
        {
          uid: `ext-a-${Date.now()}`,
          enabled: true,
          source_type: "external",
          stream_index: null,
          audio_ordinal: null,
          source_path: info.path,
          source_codec: info.codec_name,
          source_channels: info.channels,
          needs_transcode: info.codec_name.toLowerCase() !== "aac",
          name: info.file_name.replace(/\.[^.]+$/, ""),
          language: info.language_guess,
          is_default: prev.length === 0,
          target_codec: "aac",
          target_channels: info.channels >= 6 ? 6 : 2,
          bitrate_kbps: info.channels >= 6 ? 384 : 192,
        },
      ]);
      pushToast("ok", `Added external audio: ${info.file_name}`);
    } catch (e) {
      pushToast("err", String(e));
    }
  };

  const handleAddExternalSub = async () => {
    const picked = await open({
      multiple: false,
      title: "Add External Subtitle File",
      filters: [
        {
          name: "Subtitle Files",
          extensions: ["srt", "ass", "ssa", "vtt", "ttml", "dfxp", "smi", "sami", "lrc", "sub"],
        },
      ],
    });
    if (!picked || typeof picked !== "string") return;
    try {
      const payload = await invoke<ExternalSubtitlePayload>("load_external_subtitle", {
        path: picked,
        fps: probe?.video.fps ?? 23.976,
      });
      setSubTracks((prev) => [
        ...prev,
        {
          uid: `ext-s-${Date.now()}`,
          enabled: true,
          source_type: "external",
          stream_index: null,
          source_path: payload.path,
          source_codec: payload.detected_format,
          encoding_label: payload.detected_encoding,
          cue_count: payload.cue_count,
          name: payload.file_name.replace(/\.[^.]+$/, ""),
          language: payload.language_guess,
          is_default: prev.filter((x) => x.kind === "text").length === 0,
          is_forced: false,
          is_ass: payload.detected_format === "ass",
          preserve_ass: settings.preserve_original_ass,
          kind: "text",
        },
      ]);
      pushToast(
        "ok",
        `Loaded ${payload.file_name} (${payload.detected_format.toUpperCase()}, ${payload.detected_encoding}, ${payload.cue_count} cues)`
      );
    } catch (e) {
      pushToast("err", String(e));
    }
  };

  const handleBulkAudioFilter = (
    mode: "all" | "thjaen" | "none" | "copy_aac" | "encode_aac"
  ) => {
    setAudioTracks((prev) =>
      prev.map((a) => {
        if (mode === "all") return { ...a, enabled: true };
        if (mode === "none") return { ...a, enabled: false };
        if (mode === "thjaen") {
          const l = a.language.toLowerCase();
          return { ...a, enabled: ["tha", "th", "jpn", "ja", "eng", "en"].includes(l) };
        }
        if (mode === "copy_aac") {
          return !a.needs_transcode ? { ...a, target_codec: "copy" } : a;
        }
        return { ...a, target_codec: "aac" };
      })
    );
  };

  const handleBulkSubFilter = (mode: "all" | "thjaen" | "none") => {
    setSubTracks((prev) =>
      prev.map((s) => {
        if (s.kind === "image") return s;
        if (mode === "all") return { ...s, enabled: true };
        if (mode === "none") return { ...s, enabled: false };
        const l = s.language.toLowerCase();
        return { ...s, enabled: ["tha", "th", "jpn", "ja", "eng", "en"].includes(l) };
      })
    );
  };

  const handleStartTranscode = async () => {
    if (!probe || !outputDir.trim() || selectedHeights.length === 0) return;
    const resolutions = resolveEncoderResolutionTargets(
      videoCodec,
      selectedHeights,
      codecBitrates[videoCodec],
      abrTier
    );
    const config: TranscodeConfig = {
      input_path: probe.path,
      output_dir: outputDir.trim(),
      resolutions,
      video_codec: videoCodec,
      use_nvenc: useNvenc,
      nvenc_preset: nvencPreset,
      segment_duration: segmentDuration,
      audio_tracks: audioTracks.map(
        ({ uid: _u, source_codec: _sc, source_channels: _ch, needs_transcode: _nt, ...rest }) => rest
      ),
      subtitle_tracks: subTracks.map(
        ({ uid: _u, source_codec: _sc, encoding_label: _e, cue_count: _c, ...rest }) => rest
      ),
      metadata_override: metadata,
      clip_start_sec: clipEnabled ? clipStartSec : null,
      clip_duration_sec: clipEnabled ? clipDurationSec : null,
      generate_thumbnails: generateThumbnails,
      generate_poster: generatePoster,
      extract_fonts: true,
      hdr_to_sdr: hdrToSdr,
      normalize_audio: normalizeAudio,
      loudness_target_lufs: loudnessTargetLufs,
      encrypt_aes128: encryptAes128 || stealthMode,
      aes128_key_url: stealthMode ? "" : aes128KeyUrl.trim(),
      stealth_mode: stealthMode,
      dynamic_stealth_secret: stealthMode,
      logo_overlay: logoOverlay.enabled ? logoOverlay : null,
      forensic_watermark: forensicWatermark.trim(),
    };

    setIsRunning(true);
    setTranscodePaused(false);
    setLogs([]);
    setProgress({
      status: "starting",
      percent: 0,
      speed: "—",
      fps: 0,
      eta_sec: 0,
      current_time_sec: 0,
      total_duration_sec: probe.duration_sec,
      encoder_label: "Starting pipeline...",
      bitrate: "",
    });

    try {
      await invoke<TranscodeCompleteSummary>("start_transcode", { config });
      setPreviewReady(true);
    } catch (e) {
      const msg = String(e);
      setLogs((prev) => [...prev, `[error] ${msg}`]);
      setProgress((prev) =>
        prev ? { ...prev, status: msg.includes("Cancelled") ? "cancelled" : "error" } : null
      );
      if (!msg.includes("Cancelled")) pushToast("err", msg);
    } finally {
      setTranscodePaused(false);
      setIsRunning(false);
    }
  };

  const handlePauseResumeTranscode = async () => {
    try {
      const activeId = activeBatchTranscodeItemIdRef.current;
      if (!transcodePausedRef.current) {
        await invoke("pause_transcode");
        setTranscodePaused(true);
        if (activeId) {
          updateBatchItem(activeId, {
            status: "paused",
            detail: "พักชั่วคราว (Paused) — กด Resume เพื่อทำต่อจากจุดเดิม",
          });
        }
      } else {
        await invoke("resume_transcode");
        setTranscodePaused(false);
        if (activeId) {
          updateBatchItem(activeId, {
            status: "transcoding",
            detail: "กำลังแปลงต่อ (Resumed)...",
          });
        }
      }
    } catch (e) {
      pushToast("err", String(e));
    }
  };

  const handlePauseResumeS3Upload = async () => {
    try {
      if (!s3PausedRef.current) {
        await invoke("pause_s3_upload");
        setS3Paused(true);
      } else {
        await invoke("resume_s3_upload");
        setS3Paused(false);
      }
    } catch (e) {
      pushToast("err", String(e));
    }
  };

  const handleCancelTranscode = async () => {
    if (batchRunningRef.current) {
      batchPauseRef.current = true;
      setBatchPauseReq(true);
    }
    setTranscodePaused(false);
    try {
      await invoke("cancel_transcode");
    } catch (e) {
      pushToast("err", String(e));
    }
  };

  const handleOpenOutput = async () => {
    if (!outputDir.trim()) return;
    try {
      await invoke("open_folder", { path: outputDir.trim() });
    } catch (e) {
      pushToast("err", String(e));
    }
  };

  const handleSaveMetadata = async () => {
    try {
      await invoke("save_metadata_json", { outputDir: outputDir.trim(), metadata });
      setPreviewReloadTick((t) => t + 1);
      pushToast("ok", "Saved metadata.json");
    } catch (e) {
      pushToast("err", String(e));
    }
  };

  const handleSaveSettings = async () => {
    try {
      const saved = await invoke<AppSettings>("update_settings", { newSettings: settings });
      setSettings(saved);
      await refreshToolchains();
      pushToast("ok", "Settings saved");
    } catch (e) {
      pushToast("err", String(e));
    }
  };

  const handlePickLogoFile = async () => {
    const picked = await open({
      multiple: false,
      title: "Select Logo Overlay Image",
      filters: [{ name: "Images", extensions: ["png", "svg", "webp", "jpg", "jpeg", "gif"] }],
    });
    if (picked && typeof picked === "string") {
      setLogoOverlay((prev) => ({ ...prev, enabled: true, source_path: picked }));
    }
  };

  const applyPresetById = (id: string) => {
    const p = settings.track_presets.find((x) => x.id === id);
    if (!p) return;
    const nextCodec = normalizeVideoCodec(p.video_codec);
    setVideoCodec(nextCodec);
    if (p.abr_tier) setAbrTier(p.abr_tier);
    if (p.custom_bitrates && Object.keys(p.custom_bitrates).length > 0) {
      setCodecBitrates((prev) => ({ ...prev, [nextCodec]: { ...p.custom_bitrates } }));
    }
    if (p.heights.length > 0) setSelectedHeights([...p.heights].sort((a, b) => b - a));
    setStealthMode(p.stealth_mode);
    if (p.stealth_mode) setEncryptAes128(true);
    setNormalizeAudio(p.normalize_audio);
    if (audioTracks.length > 0) {
      setAudioTracks((prev) =>
        prev.map((a) => {
          const langOk = p.audio_langs.length === 0 || p.audio_langs.includes(a.language.toLowerCase());
          const kwOk = p.audio_keywords.length === 0 || p.audio_keywords.some((k) => a.name.toLowerCase().includes(k.toLowerCase()));
          return { ...a, enabled: langOk && (p.audio_keywords.length === 0 || kwOk || p.audio_langs.length > 0) };
        })
      );
    }
    if (subTracks.length > 0) {
      setSubTracks((prev) =>
        prev.map((s) => {
          if (s.kind === "image" && !p.include_image_subs) return { ...s, enabled: false };
          const langOk = p.sub_langs.length === 0 || p.sub_langs.includes(s.language.toLowerCase());
          return { ...s, enabled: langOk };
        })
      );
    }
    pushToast("ok", `Applied preset: ${p.name}`);
  };

  const handleSavePreset = (name: string) => {
    const id = name.toLowerCase().replace(/[^a-z0-9]+/g, "-") + "-" + Date.now().toString().slice(-4);
    const nextPreset: TrackPresetProfile = {
      id,
      name,
      audio_langs: Array.from(new Set(audioTracks.filter((a) => a.enabled).map((a) => a.language.toLowerCase()))),
      audio_keywords: [],
      sub_langs: Array.from(new Set(subTracks.filter((s) => s.enabled).map((s) => s.language.toLowerCase()))),
      include_image_subs: subTracks.some((s) => s.kind === "image" && s.enabled),
      video_codec: videoCodec,
      heights: selectedHeights,
      abr_tier: abrTier,
      custom_bitrates: { ...codecBitrates[videoCodec] },
      stealth_mode: stealthMode,
      normalize_audio: normalizeAudio,
    };
    const nextSettings = { ...settings, track_presets: [...settings.track_presets, nextPreset] };
    setSettings(nextSettings);
    void invoke("update_settings", { newSettings: nextSettings }).catch(() => {});
    pushToast("ok", `Saved preset: ${name}`);
  };

  const handleCancelS3Upload = async () => {
    s3CancelBatchRef.current = true;
    setS3Paused(false);
    if (uploadQueueRef.current.length > 0) {
      const pendingIds = new Set(uploadQueueRef.current.map((t) => t.itemId));
      uploadQueueRef.current = [];
      setUploadQueuedCount(0);
      setBatchQueue((prev) =>
        prev.map((it) =>
          pendingIds.has(it.id)
            ? {
                ...it,
                upload_status: "idle",
                upload_pct: 0,
                upload_detail: "Upload cancelled",
              }
            : it
        )
      );
    }
    try {
      await invoke("cancel_s3_upload");
    } catch (e) {
      pushToast("err", String(e));
    }
  };

  const computeBatchItemPaths = (
    item: Pick<BatchQueueItem, "input_path" | "file_name" | "episode_number" | "s3_prefix">,
    cfg: BatchGlobalConfig
  ) => {
    const cleanSlug = cfg.series_slug
      .trim()
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-|-$/g, "");
    const rawStem = item.file_name.replace(/\.[^.]+$/, "");
    const slugStem =
      rawStem
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, "-")
        .replace(/^-|-$/g, "")
        .slice(0, 48) || "ep";
    const epVal = Number(item.episode_number || 1);
    const epSuffix =
      Math.abs(epVal - Math.round(epVal)) < 1e-6
        ? String(Math.max(0, Math.round(epVal))).padStart(2, "0")
        : epVal.toFixed(2).replace(/0+$/, "").replace(/\.$/, "").replace(".", "p");

    const nextPrefix = cleanSlug
      ? `${cleanSlug}-ep${epSuffix}`
      : item.s3_prefix || slugStem;
    const folderLeaf =
      cfg.subfolder_mode === "file-stem" ? `${rawStem}_hls` : nextPrefix;
    const srcParent = item.input_path.replace(/[\\/][^\\/]+$/, "");
    const baseRoot = cfg.base_output_root.trim()
      ? cfg.base_output_root.trim().replace(/[\\/]+$/, "")
      : `${srcParent}\\_hls_out`;
    return {
      s3_prefix: nextPrefix,
      output_dir: `${baseRoot}\\${folderLeaf}`,
    };
  };

  const AUTO_SKIP_DETAIL = "Already completed in output folder (skipped)";

  const refreshCompletedFlagsForQueue = async (
    items: BatchQueueItem[],
    skipExisting: boolean
  ) => {
    if (items.length === 0) return;
    if (!skipExisting) {
      setBatchQueue((prev) =>
        prev.map((it) =>
          it.detail === AUTO_SKIP_DETAIL
            ? { ...it, status: "queued", progress_pct: 0, detail: "Waiting in queue" }
            : it
        )
      );
      return;
    }
    try {
      const flags = await invoke<boolean[]>("check_completed_batch_outputs", {
        outputDirs: items.map((it) => it.output_dir),
      });
      const flagById = new Map<string, boolean>();
      items.forEach((it, idx) => flagById.set(it.id, Boolean(flags[idx])));
      setBatchQueue((prev) =>
        prev.map((it) => {
          const doneOnDisk = flagById.get(it.id);
          if (doneOnDisk === undefined) return it;
          if (it.status === "queued" && doneOnDisk) {
            return { ...it, status: "done", progress_pct: 100, detail: AUTO_SKIP_DETAIL };
          }
          if (it.detail === AUTO_SKIP_DETAIL && !doneOnDisk && !it.local_cleaned && it.upload_status !== "uploaded") {
            return { ...it, status: "queued", progress_pct: 0, detail: "Waiting in queue" };
          }
          return it;
        })
      );
    } catch {
      // Ignore if unavailable outside Tauri
    }
  };

  const updateBatchConfig = (patch: Partial<BatchGlobalConfig>) => {
    const nextCfg: BatchGlobalConfig = { ...batchConfigRef.current, ...patch };
    batchConfigRef.current = nextCfg;
    setBatchConfig(nextCfg);
    if ("auto_cleanup" in patch && patch.auto_cleanup !== undefined) {
      const val = Boolean(patch.auto_cleanup);
      setSettings((prev) => {
        const next = { ...prev, s3_delete_after_upload: val };
        if (s3SaveTimerRef.current) window.clearTimeout(s3SaveTimerRef.current);
        s3SaveTimerRef.current = window.setTimeout(() => {
          void invoke("update_settings", { newSettings: next }).catch(() => {});
        }, 450);
        return next;
      });
    }
    const pathKeysChanged =
      "base_output_root" in patch ||
      "series_slug" in patch ||
      "subfolder_mode" in patch;
    const skipChanged = "skip_existing_completed" in patch;
    if (pathKeysChanged && nextCfg.auto_sync_paths) {
      const updated = batchQueue.map((it) => {
        if (it.status !== "queued" && it.detail !== AUTO_SKIP_DETAIL) return it;
        const computed = computeBatchItemPaths(it, nextCfg);
        return { ...it, ...computed };
      });
      setBatchQueue(updated);
      void refreshCompletedFlagsForQueue(updated, nextCfg.skip_existing_completed);
    } else if (skipChanged) {
      void refreshCompletedFlagsForQueue(batchQueue, nextCfg.skip_existing_completed);
    }
  };

  const handleReapplyBatchPaths = () => {
    const cfg = batchConfigRef.current;
    const updated = batchQueue.map((it) => {
      if (it.status !== "queued" && it.detail !== AUTO_SKIP_DETAIL) return it;
      const computed = computeBatchItemPaths(it, cfg);
      return { ...it, ...computed };
    });
    setBatchQueue(updated);
    void refreshCompletedFlagsForQueue(updated, cfg.skip_existing_completed);
    pushToast("ok", "Applied destination folder & naming to queued episodes");
  };

  const handleLoadPresetIntoBatch = (presetId: string) => {
    const p = settings.track_presets.find((x) => x.id === presetId);
    if (!p) return;
    const codec = normalizeVideoCodec(p.video_codec);
    const aMode: BatchGlobalConfig["audio_filter_mode"] =
      p.audio_langs.length === 0 ? "all" : "custom";
    const sMode: BatchGlobalConfig["sub_filter_mode"] =
      p.sub_langs.length === 0 ? "all" : "custom";
    const curBitrates = batchConfigRef.current.codec_bitrates;
    updateBatchConfig({
      video_codec: codec,
      heights: p.heights.length > 0 ? [...p.heights].sort((a, b) => b - a) : [1080, 720],
      abr_tier: p.abr_tier ?? batchConfigRef.current.abr_tier,
      codec_bitrates: {
        ...curBitrates,
        [codec]: p.custom_bitrates ? { ...p.custom_bitrates } : {},
      },
      security_mode: p.stealth_mode ? "stealth_v2" : "none",
      normalize_audio: p.normalize_audio,
      audio_filter_mode: aMode,
      audio_custom_langs: p.audio_langs.join(", ") || "tha, jpn, eng",
      sub_filter_mode: sMode,
      sub_custom_langs: p.sub_langs.join(", ") || "tha, eng, jpn",
      include_image_subs: p.include_image_subs,
    });
    pushToast("ok", `Loaded preset "${p.name}" into Batch settings`);
  };

  const handleSaveBatchAsPreset = (name: string) => {
    const cfg = batchConfigRef.current;
    const parseLangs = (raw: string) =>
      raw
        .split(/[\s,;]+/)
        .map((s) => s.trim().toLowerCase())
        .filter(Boolean);
    const id =
      name.toLowerCase().replace(/[^a-z0-9]+/g, "-") + "-" + Date.now().toString().slice(-4);
    const nextPreset: TrackPresetProfile = {
      id,
      name,
      audio_langs:
        cfg.audio_filter_mode === "all"
          ? []
          : cfg.audio_filter_mode === "thjaen"
          ? ["tha", "jpn", "eng"]
          : parseLangs(cfg.audio_custom_langs),
      audio_keywords: [],
      sub_langs:
        cfg.sub_filter_mode === "all"
          ? []
          : cfg.sub_filter_mode === "thjaen"
          ? ["tha", "jpn", "eng"]
          : cfg.sub_filter_mode === "none"
          ? []
          : parseLangs(cfg.sub_custom_langs),
      include_image_subs: cfg.include_image_subs,
      video_codec: cfg.video_codec,
      heights: [...cfg.heights],
      abr_tier: cfg.abr_tier,
      custom_bitrates: { ...(cfg.codec_bitrates[cfg.video_codec] ?? {}) },
      stealth_mode: cfg.security_mode === "stealth_v2",
      normalize_audio: cfg.normalize_audio,
    };
    const nextSettings = { ...settings, track_presets: [...settings.track_presets, nextPreset] };
    setSettings(nextSettings);
    void invoke("update_settings", { newSettings: nextSettings }).catch(() => {});
    pushToast("ok", `Saved preset: ${name}`);
  };

  const handlePickBatchLogoFile = async () => {
    const picked = await open({
      multiple: false,
      title: "Select Batch Logo Overlay Image",
      filters: [{ name: "Images", extensions: ["png", "svg", "webp", "jpg", "jpeg", "gif"] }],
    });
    if (picked && typeof picked === "string") {
      updateBatchConfig({
        logo_overlay: { ...batchConfigRef.current.logo_overlay, enabled: true, source_path: picked },
      });
    }
  };

  const addBatchFilePaths = (files: string[]) => {
    const cfg = batchConfigRef.current;
    const baseIdx = batchQueue.length;
    const items: BatchQueueItem[] = files.map((fp, i) => {
      const fileName = fp.split(/[\\/]/).pop() || fp;
      const m = fileName.match(/(?:s\d{1,2}\s*e|ep\.?\s*|episode\s*)(\d{1,4}(?:\.\d+)?)/i);
      const epNum = m ? Number(m[1]) || baseIdx + i + 1 : baseIdx + i + 1;
      const fallbackSlug =
        fileName
          .replace(/\.[^.]+$/, "")
          .toLowerCase()
          .replace(/[^a-z0-9]+/g, "-")
          .replace(/^-|-$/g, "")
          .slice(0, 48) || `ep-${Date.now()}-${i}`;
      const paths = computeBatchItemPaths(
        {
          input_path: fp,
          file_name: fileName,
          episode_number: epNum,
          s3_prefix: fallbackSlug,
        },
        cfg
      );
      return {
        id: `b-${Date.now()}-${i}`,
        input_path: fp,
        file_name: fileName,
        output_dir: paths.output_dir,
        s3_prefix: paths.s3_prefix,
        episode_number: epNum,
        episode_title: `ตอนที่ ${epNum}`,
        status: "queued",
        progress_pct: 0,
        detail: "Waiting in queue",
      };
    });
    setBatchQueue((prev) => [...prev, ...items]);
    void refreshCompletedFlagsForQueue(items, cfg.skip_existing_completed);
    pushToast("ok", `Added ${items.length} file(s) to Batch Queue`);
  };

  const handleAddBatchFiles = async () => {
    const picked = await open({
      multiple: true,
      title: "Select .mkv Episodes for Batch Queue",
      filters: [{ name: "Video", extensions: ["mkv", "mp4", "mov", "m2ts", "ts", "webm"] }],
    });
    if (!picked) return;
    addBatchFilePaths(Array.isArray(picked) ? picked : [picked]);
  };

  const importBatchFolderPath = async (dir: string) => {
    const curCfg = batchConfigRef.current;
    try {
      const scanned = await invoke<ScannedBatchVideo[]>("scan_video_folder", {
        folderPath: dir,
        baseOutputRoot: curCfg.base_output_root.trim() || null,
        seriesSlug: curCfg.series_slug.trim() || null,
      });
      if (scanned.length === 0) {
        pushToast("warn", "No supported video files found in that folder.");
        return;
      }
      // Surface discovered slug & output root into BatchGlobalConfig if user left them blank
      const discoveredSlug = scanned[0].s3_prefix.replace(/-ep\d+.*$/i, "");
      const discoveredRoot = scanned[0].output_dir.replace(/[\\/][^\\/]+$/, "");
      const nextCfg: BatchGlobalConfig = {
        ...curCfg,
        series_slug: curCfg.series_slug.trim() || discoveredSlug,
        base_output_root: curCfg.base_output_root.trim() || discoveredRoot,
      };
      batchConfigRef.current = nextCfg;
      setBatchConfig(nextCfg);

      const items: BatchQueueItem[] = scanned.map((sv, i) => {
        const computed = computeBatchItemPaths(
          {
            input_path: sv.input_path,
            file_name: sv.file_name,
            episode_number: sv.episode_number,
            s3_prefix: sv.s3_prefix,
          },
          nextCfg
        );
        return {
          id: `b-${Date.now()}-${i}`,
          input_path: sv.input_path,
          file_name: sv.file_name,
          output_dir: computed.output_dir,
          s3_prefix: computed.s3_prefix,
          episode_number: sv.episode_number,
          episode_title: sv.episode_title,
          episode_title_en: sv.episode_title_en,
          catalog_matched: sv.catalog_matched,
          status: "queued",
          progress_pct: 0,
          detail: sv.catalog_matched ? "Loaded with Catalog metadata" : "Waiting in queue",
        };
      });
      setBatchQueue((prev) => [...prev, ...items]);
      void refreshCompletedFlagsForQueue(items, nextCfg.skip_existing_completed);
      const matched = scanned.filter((s) => s.catalog_matched).length;
      pushToast(
        "ok",
        `Imported ${scanned.length} episodes${matched > 0 ? ` (${matched} matched _Metadata catalog)` : ""}`
      );
    } catch (e) {
      pushToast("err", `Folder scan failed: ${String(e)}`);
    }
  };

  const handleImportBatchFolder = async () => {
    const dir = await open({
      directory: true,
      multiple: false,
      title: "Import Season Folder of Video Episodes",
    });
    if (!dir || typeof dir !== "string") return;
    await importBatchFolderPath(dir);
  };

  batchDropHandlerRef.current = async (paths: string[]) => {
    if (paths.length === 1) {
      try {
        const curCfg = batchConfigRef.current;
        const probeDir = await invoke<ScannedBatchVideo[]>("scan_video_folder", {
          folderPath: paths[0],
          baseOutputRoot: curCfg.base_output_root.trim() || null,
          seriesSlug: curCfg.series_slug.trim() || null,
        });
        if (probeDir.length >= 0) {
          await importBatchFolderPath(paths[0]);
          return;
        }
      } catch {
        // Not a folder — fall through to add as single video file
      }
    }
    const videoPaths = paths.filter((p) => /\.(mkv|mp4|mov|m2ts|ts|webm)$/i.test(p));
    if (videoPaths.length > 0) {
      addBatchFilePaths(videoPaths);
    } else {
      pushToast("warn", "Drop a season folder or .mkv/.mp4 video files.");
    }
  };

  const updateBatchItem = (id: string, patch: Partial<BatchQueueItem>) => {
    setBatchQueue((prev) => prev.map((it) => (it.id === id ? { ...it, ...patch } : it)));
  };

  const pumpBatchUploadWorker = async () => {
    if (uploadWorkerActiveRef.current) return;
    while (s3UploadingRef.current && !activeBatchUploadItemIdRef.current) {
      if (uploadQueueRef.current.length === 0) return;
      await new Promise((r) => window.setTimeout(r, 500));
    }
    if (uploadQueueRef.current.length === 0 || uploadWorkerActiveRef.current) return;

    uploadWorkerActiveRef.current = true;
    s3CancelBatchRef.current = false;
    setS3Uploading(true);
    s3UploadingRef.current = true;

    try {
      while (uploadQueueRef.current.length > 0 && !s3CancelBatchRef.current) {
        const task = uploadQueueRef.current.shift()!;
        setUploadQueuedCount(uploadQueueRef.current.length);
        activeBatchUploadItemIdRef.current = task.itemId;
        const curEp = uploadedSessionCountRef.current + 1;
        const totalEps = curEp + uploadQueueRef.current.length;
        setBatchUploadBanner({
          currentEp: curEp,
          totalEps,
          label: task.s3Prefix,
        });
        const curSettings = settingsRef.current;
        updateBatchItem(task.itemId, {
          upload_status: "uploading",
          upload_pct: 0,
          upload_detail: `Uploading to ${curSettings.s3_bucket}...`,
        });

        const s3Cfg: S3TargetConfig = {
          endpoint: curSettings.s3_endpoint.trim(),
          region: curSettings.s3_region.trim() || "us-east-1",
          bucket: curSettings.s3_bucket.trim(),
          prefix: task.s3Prefix,
          access_key: curSettings.s3_access_key.trim(),
          secret_key: curSettings.s3_secret_key.trim(),
          path_style: curSettings.s3_path_style,
          public_base_url: curSettings.s3_public_base_url.trim(),
          vault_bucket: curSettings.s3_vault_bucket?.trim() || null,
          exclude_secrets_from_public: Boolean(curSettings.s3_exclude_secrets_from_public),
          auto_create_bucket: true,
          concurrency: curSettings.s3_upload_concurrency ?? 64,
          skip_existing: curSettings.s3_skip_existing ?? true,
          skip_bucket_init: bucketInitDoneRef.current,
          allowed_origins: curSettings.allowed_origins.trim(),
        };

        try {
          const maxPasses = 3;
          let lastErr: unknown = null;
          for (let pass = 1; pass <= maxPasses; pass++) {
            try {
              const passCfg: S3TargetConfig =
                pass === 1 ? s3Cfg : { ...s3Cfg, skip_existing: true };
              if (pass > 1) {
                updateBatchItem(task.itemId, {
                  upload_status: "uploading",
                  upload_detail: `Auto-resuming upload (attempt ${pass}/${maxPasses})...`,
                });
              }
              await invoke("start_s3_upload", { outputDir: task.outputDir, config: passCfg });
              lastErr = null;
              break;
            } catch (passErr) {
              lastErr = passErr;
              const pMsg = String(passErr);
              const isFatal =
                s3CancelBatchRef.current ||
                pMsg.toLowerCase().includes("cancel") ||
                pMsg.includes("No master.m3u8");
              if (isFatal || pass === maxPasses) {
                throw passErr;
              }
              const waitMs = pass * 4000;
              updateBatchItem(task.itemId, {
                upload_status: "uploading",
                upload_detail: `Transient R2 drop — retrying in ${Math.round(
                  waitMs / 1000
                )}s (${pass}/${maxPasses - 1})...`,
              });
              await new Promise((r) => window.setTimeout(r, waitMs));
              if (s3CancelBatchRef.current) {
                throw new Error("Upload cancelled by user");
              }
            }
          }
          if (lastErr) throw lastErr;

          bucketInitDoneRef.current = true;
          uploadedSessionCountRef.current += 1;
          const shouldCleanup =
            task.autoCleanup ||
            batchConfigRef.current.auto_cleanup ||
            Boolean(settingsRef.current.s3_delete_after_upload);
          let freed = 0;
          if (shouldCleanup) {
            updateBatchItem(task.itemId, {
              upload_detail: "กำลังลบไฟล์ HLS ในเครื่องเพื่อคืนพื้นที่...",
            });
            try {
              freed = await invoke<number>("cleanup_batch_output_dir", {
                outputDir: task.outputDir,
              });
              if (freed > 0) setTotalFreedBytes((prev) => prev + freed);
            } catch (cleanErr) {
              pushToast("warn", `Uploaded ${task.s3Prefix}, cleanup skipped: ${String(cleanErr)}`);
            }
          }
          updateBatchItem(task.itemId, {
            upload_status: "uploaded",
            upload_pct: 100,
            local_cleaned: shouldCleanup ? true : undefined,
            freed_bytes: freed > 0 ? freed : undefined,
            upload_detail: shouldCleanup
              ? `อัปโหลดสำเร็จ · ลบไฟล์ในเครื่องถาวรแล้ว${
                  freed > 0 ? ` (คืนพื้นที่ ${(freed / 1073741824).toFixed(2)} GB)` : ""
                }`
              : "Uploaded to Storage",
          });
        } catch (e) {
          const msg = String(e);
          if (s3CancelBatchRef.current || msg.toLowerCase().includes("cancel")) {
            const pendingIds = new Set(uploadQueueRef.current.map((t) => t.itemId));
            uploadQueueRef.current = [];
            setUploadQueuedCount(0);
            setBatchQueue((prev) =>
              prev.map((it) =>
                it.id === task.itemId || pendingIds.has(it.id)
                  ? {
                      ...it,
                      upload_status: "idle",
                      upload_pct: 0,
                      upload_detail: "Upload cancelled",
                    }
                  : it
              )
            );
            break;
          }
          updateBatchItem(task.itemId, {
            upload_status: "upload_error",
            upload_detail: msg,
          });
          pushToast("err", `Upload failed (${task.s3Prefix}): ${msg}`);
        }
      }
    } finally {
      activeBatchUploadItemIdRef.current = null;
      uploadWorkerActiveRef.current = false;
      setUploadQueuedCount(uploadQueueRef.current.length);
      setBatchUploadBanner(null);
      setS3Paused(false);
      setS3Uploading(false);
      s3UploadingRef.current = false;
      if (!s3CancelBatchRef.current && uploadQueueRef.current.length > 0) {
        void pumpBatchUploadWorker();
      } else if (!batchRunningRef.current) {
        uploadedSessionCountRef.current = 0;
      }
    }
  };

  const enqueueBatchUploadItems = (items: BatchQueueItem[], autoCleanup: boolean): number => {
    const curSettings = settingsRef.current;
    if (!curSettings.s3_bucket.trim()) {
      pushToast("warn", "Configure Bucket Name in S3 Upload tab first.");
      if (!batchRunningRef.current) setActiveTab("s3");
      return 0;
    }
    const existingIds = new Set(uploadQueueRef.current.map((t) => t.itemId));
    if (activeBatchUploadItemIdRef.current) {
      existingIds.add(activeBatchUploadItemIdRef.current);
    }
    const fresh = items.filter(
      (it) => it.output_dir.trim() && !existingIds.has(it.id)
    );
    if (fresh.length === 0) return 0;

    for (const it of fresh) {
      uploadQueueRef.current.push({
        itemId: it.id,
        outputDir: it.output_dir,
        s3Prefix: it.s3_prefix,
        autoCleanup,
      });
    }
    setUploadQueuedCount(uploadQueueRef.current.length);
    const freshIds = new Set(fresh.map((it) => it.id));
    setBatchQueue((prev) =>
      prev.map((it) =>
        freshIds.has(it.id)
          ? {
              ...it,
              upload_status: "upload_queued",
              upload_pct: 0,
              upload_detail: "Queued for background upload",
            }
          : it
      )
    );
    void pumpBatchUploadWorker();
    return fresh.length;
  };

  const handleUploadDoneBatchItems = () => {
    const targets = batchQueue.filter(
      (q) =>
        q.status === "done" &&
        !q.local_cleaned &&
        q.output_dir.trim() &&
        q.upload_status !== "uploaded" &&
        q.upload_status !== "uploading" &&
        q.upload_status !== "upload_queued"
    );
    if (targets.length === 0) return;
    const shouldCleanup =
      batchConfigRef.current.auto_cleanup || Boolean(settingsRef.current.s3_delete_after_upload);
    const count = enqueueBatchUploadItems(targets, shouldCleanup);
    if (count > 0) {
      pushToast("ok", `Queued ${count} completed episode(s) for background upload`);
    }
  };

  const handleUploadSingleBatchItem = (itemId: string) => {
    const target = batchQueue.find(
      (q) =>
        q.id === itemId &&
        q.status === "done" &&
        !q.local_cleaned &&
        q.output_dir.trim() &&
        q.upload_status !== "uploading" &&
        q.upload_status !== "upload_queued"
    );
    if (!target) return;
    const shouldCleanup =
      batchConfigRef.current.auto_cleanup || Boolean(settingsRef.current.s3_delete_after_upload);
    const count = enqueueBatchUploadItems([target], shouldCleanup);
    if (count > 0) {
      pushToast("ok", `Queued ${target.s3_prefix} for background upload`);
    }
  };

  const handleStartBatchQueue = async () => {
    if (batchRunningRef.current) return;
    setBatchRunning(true);
    batchRunningRef.current = true;
    setBatchPauseReq(false);
    setTranscodePaused(false);
    batchPauseRef.current = false;
    if (!uploadWorkerActiveRef.current) {
      s3CancelBatchRef.current = false;
    }
    const parseLangs = (raw: string) =>
      raw
        .split(/[\s,;]+/)
        .map((s) => s.trim().toLowerCase())
        .filter(Boolean);
    const matchesLang = (lang: string, allowed: string[]) => {
      const l = lang.toLowerCase();
      return allowed.some((tok) => l === tok || l.startsWith(tok.slice(0, 2)));
    };
    const thJaEn = ["tha", "th", "jpn", "ja", "eng", "en"];

    let processedCount = 0;
    while (!batchPauseRef.current) {
      const item = batchQueueRef.current.find((q) => q.status === "queued");
      if (!item) break;
      processedCount += 1;
      const cfgGlobal = batchConfigRef.current;
      const aCustom = parseLangs(cfgGlobal.audio_custom_langs);
      const sCustom = parseLangs(cfgGlobal.sub_custom_langs);
      const remainingAtStart = batchQueueRef.current.filter((q) => q.status === "queued").length;
      const totalPlan = processedCount - 1 + remainingAtStart;
      try {
        updateBatchItem(item.id, { status: "probing", progress_pct: 2, detail: "Probing streams..." });
        const pr =
          item.probed ?? (await invoke<ProbeResult>("probe_mkv", { path: item.input_path }));
        const ov = item.overrides?.enabled ? item.overrides : undefined;
        const heights = ov?.heights?.length ? ov.heights : cfgGlobal.heights;
        const effCodec = normalizeVideoCodec(ov?.video_codec || cfgGlobal.video_codec);
        const effTier = ov?.abr_tier ?? cfgGlobal.abr_tier;
        const effBitrateOverrides =
          ov?.custom_bitrates ?? cfgGlobal.codec_bitrates[effCodec];
        const resolutions = resolveEncoderResolutionTargets(
          effCodec,
          heights,
          effBitrateOverrides,
          effTier
        );

        let effStealth = cfgGlobal.security_mode === "stealth_v2";
        let effVault = effStealth;
        let effAes = effStealth || cfgGlobal.security_mode === "aes128";
        let effAesUrl = cfgGlobal.security_mode === "aes128" ? cfgGlobal.aes128_key_url.trim() : "";
        if (ov && ov.stealth_mode !== undefined) {
          effStealth = ov.stealth_mode;
          effVault = ov.stealth_mode;
          effAes = effStealth || cfgGlobal.security_mode === "aes128";
          effAesUrl = effStealth ? "" : effAesUrl;
        }
        const effNorm = ov?.normalize_audio ?? cfgGlobal.normalize_audio;

        let audioEnabledFlags = pr.audio_tracks.map((a) => {
          if (ov?.enabled_audio_streams) {
            return ov.enabled_audio_streams.includes(a.stream_index);
          }
          if (cfgGlobal.audio_filter_mode === "all") return true;
          if (cfgGlobal.audio_filter_mode === "thjaen") return matchesLang(a.language, thJaEn);
          return aCustom.length === 0 || matchesLang(a.language, aCustom);
        });
        if (!audioEnabledFlags.some(Boolean) && pr.audio_tracks.length > 0 && !ov?.enabled_audio_streams) {
          audioEnabledFlags = pr.audio_tracks.map((_, idx) => idx === 0);
        }

        const cfg: TranscodeConfig = {
          input_path: pr.path,
          output_dir: item.output_dir,
          resolutions,
          video_codec: effCodec,
          use_nvenc: cfgGlobal.use_nvenc,
          nvenc_preset: cfgGlobal.nvenc_preset,
          segment_duration: cfgGlobal.segment_duration,
          audio_tracks: pr.audio_tracks.map((a, idx) => ({
            enabled: audioEnabledFlags[idx],
            source_type: "embedded",
            stream_index: a.stream_index,
            audio_ordinal: a.audio_ordinal,
            source_path: null,
            name: a.title,
            language: a.language,
            is_default: a.is_default || idx === 0,
            target_codec:
              cfgGlobal.audio_codec_mode === "copy_aac" && !a.needs_transcode ? "copy" : "aac",
            target_channels: a.recommended_channels,
            bitrate_kbps: a.recommended_bitrate_kbps,
          })),
          subtitle_tracks: pr.subtitle_tracks.map((s) => {
            if (ov?.enabled_sub_streams) {
              return {
                enabled: ov.enabled_sub_streams.includes(s.stream_index),
                source_type: "embedded" as const,
                stream_index: s.stream_index,
                source_path: null,
                name: s.title,
                language: s.language,
                is_default: s.is_default,
                is_forced: s.is_forced,
                is_ass: s.is_ass,
                preserve_ass: cfgGlobal.preserve_ass,
                kind: s.kind === "image" ? ("image" as const) : ("text" as const),
              };
            }
            const kindAllowed =
              s.kind === "text" ||
              (cfgGlobal.include_image_subs && s.codec_name.toLowerCase().includes("pgs"));
            const langAllowed =
              cfgGlobal.sub_filter_mode === "none"
                ? false
                : cfgGlobal.sub_filter_mode === "all"
                ? true
                : cfgGlobal.sub_filter_mode === "thjaen"
                ? matchesLang(s.language, thJaEn)
                : sCustom.length === 0 || matchesLang(s.language, sCustom);
            return {
              enabled: kindAllowed && langAllowed,
              source_type: "embedded" as const,
              stream_index: s.stream_index,
              source_path: null,
              name: s.title,
              language: s.language,
              is_default: s.is_default,
              is_forced: s.is_forced,
              is_ass: s.is_ass,
              preserve_ass: cfgGlobal.preserve_ass,
              kind: s.kind === "image" ? ("image" as const) : ("text" as const),
            };
          }),
          metadata_override: {
            title: item.episode_title?.trim() || pr.title,
            chapters: pr.chapters,
            skip_intro: ov?.skip_intro !== undefined ? ov.skip_intro : pr.skip_intro,
            skip_outro: ov?.skip_outro !== undefined ? ov.skip_outro : pr.skip_outro,
          },
          generate_thumbnails: cfgGlobal.generate_thumbnails,
          generate_poster: cfgGlobal.generate_poster,
          extract_fonts: true,
          hdr_to_sdr: cfgGlobal.hdr_to_sdr && Boolean(pr.video.is_hdr),
          normalize_audio: effNorm,
          loudness_target_lufs: cfgGlobal.loudness_target_lufs,
          encrypt_aes128: effAes,
          aes128_key_url: effAesUrl,
          stealth_mode: effStealth,
          dynamic_stealth_secret: effVault,
          logo_overlay: cfgGlobal.logo_overlay.enabled ? cfgGlobal.logo_overlay : null,
          forensic_watermark: cfgGlobal.forensic_watermark.trim(),
        };

        activeBatchTranscodeItemIdRef.current = item.id;
        updateBatchItem(item.id, {
          status: "transcoding",
          progress_pct: 2,
          detail: `Encoding (${cfg.video_codec.toUpperCase()}${effVault ? " · Stealth v2" : effStealth ? " · Stealth" : ""})...`,
        });
        setProgress({
          status: "starting",
          percent: 0,
          speed: "—",
          fps: 0,
          eta_sec: 0,
          current_time_sec: 0,
          total_duration_sec: pr.duration_sec,
          encoder_label: `Batch ${processedCount}/${totalPlan}: ${item.s3_prefix}`,
          bitrate: "",
        });
        await invoke<TranscodeCompleteSummary>("start_transcode", { config: cfg });
        activeBatchTranscodeItemIdRef.current = null;
        setTranscodePaused(false);

        const liveCfg = batchConfigRef.current;
        const willAutoUpload =
          liveCfg.auto_upload && Boolean(settingsRef.current.s3_bucket.trim());
        updateBatchItem(item.id, {
          status: "done",
          progress_pct: 100,
          detail: willAutoUpload
            ? "Transcode complete → queued for upload"
            : "Transcode complete (ready to upload)",
        });
        if (willAutoUpload) {
          enqueueBatchUploadItems(
            [item],
            liveCfg.auto_cleanup || Boolean(settingsRef.current.s3_delete_after_upload)
          );
        }
      } catch (e) {
        activeBatchTranscodeItemIdRef.current = null;
        setTranscodePaused(false);
        const msg = String(e);
        if (msg.includes("Cancelled") || msg.includes("cancelled")) {
          const curPct = Math.round(
            batchQueueRef.current.find((x) => x.id === item.id)?.progress_pct ?? 0
          );
          updateBatchItem(item.id, {
            status: "stopped",
            detail: `หยุดที่ ${curPct}% — กด Resume หรือ Restart เพื่อเริ่มตอนนี้ใหม่`,
          });
          break;
        }
        updateBatchItem(item.id, { status: "error", detail: msg });
      }
    }
    activeBatchTranscodeItemIdRef.current = null;
    setTranscodePaused(false);
    setBatchRunning(false);
    batchRunningRef.current = false;
    setBatchPauseReq(false);
    if (!uploadWorkerActiveRef.current && uploadQueueRef.current.length === 0) {
      uploadedSessionCountRef.current = 0;
    }
  };

  const handleResumeBatchQueue = () => {
    const nextQueue = batchQueueRef.current.map((it) =>
      it.status === "stopped"
        ? { ...it, status: "queued" as const, progress_pct: 0, detail: "Queued to resume" }
        : it
    );
    batchQueueRef.current = nextQueue;
    setBatchQueue(nextQueue);
    void handleStartBatchQueue();
  };

  const handleRestartStoppedAndRemaining = () => {
    const nextQueue = batchQueueRef.current.map((it) =>
      it.status === "stopped" || it.status === "error"
        ? {
            ...it,
            status: "queued" as const,
            progress_pct: 0,
            detail: "Queued for clean restart",
          }
        : it
    );
    batchQueueRef.current = nextQueue;
    setBatchQueue(nextQueue);
    const failedUploads = nextQueue.filter(
      (it) => it.status === "done" && !it.local_cleaned && it.upload_status === "upload_error"
    );
    if (failedUploads.length > 0 && batchConfigRef.current.auto_upload) {
      enqueueBatchUploadItems(
        failedUploads,
        batchConfigRef.current.auto_cleanup || Boolean(settingsRef.current.s3_delete_after_upload)
      );
    }
    void handleStartBatchQueue();
  };

  const handleRestartSingleBatchItem = (itemId: string, startNow: boolean) => {
    const nextQueue = batchQueueRef.current.map((it) =>
      it.id === itemId
        ? {
            ...it,
            status: "queued" as const,
            progress_pct: 0,
            detail: "Queued for restart",
            local_cleaned: false,
            freed_bytes: undefined,
            upload_status: "idle" as const,
            upload_pct: 0,
            upload_detail: undefined,
          }
        : it
    );
    batchQueueRef.current = nextQueue;
    setBatchQueue(nextQueue);
    if (startNow && !batchRunningRef.current) {
      void handleStartBatchQueue();
    } else {
      pushToast("ok", "Reset episode back to queue");
    }
  };

  const handleOpenUrl = async (url: string) => {
    try {
      await invoke("open_url", { url });
    } catch (e) {
      pushToast("err", `Failed to open URL: ${String(e)}`);
    }
  };

  const handleCheckForUpdates = async () => {
    setCheckingUpdate(true);
    try {
      const res = await invoke<UpdateCheckResult>("check_for_updates");
      setUpdateStatus(res);
      if (res.error) {
        pushToast("warn", res.error);
      } else if (res.update_available && res.latest_version) {
        setDismissedUpdateBanner(false);
        pushToast("ok", `Update available: v${res.latest_version}`);
      } else {
        pushToast("ok", `Up to date (v${res.current_version})`);
      }
    } catch (e) {
      pushToast("err", `Update check failed: ${String(e)}`);
    } finally {
      setCheckingUpdate(false);
    }
  };

  const handleToggleAutoCheckUpdates = async (enabled: boolean) => {
    setSettings((s) => ({ ...s, auto_check_updates: enabled }));
    try {
      const updated = await invoke<AppSettings>("set_update_preferences", {
        autoCheck: enabled,
        skippedVersion: null,
      });
      setSettings(updated);
    } catch (e) {
      pushToast("err", `Failed saving update preference: ${String(e)}`);
    }
  };

  const handleSkipUpdateVersion = async (version: string) => {
    setDismissedUpdateBanner(true);
    setSettings((s) => ({ ...s, skipped_update_version: version }));
    try {
      const updated = await invoke<AppSettings>("set_update_preferences", {
        autoCheck: null,
        skippedVersion: version,
      });
      setSettings(updated);
      pushToast("ok", `Muted banner for v${version}`);
    } catch (e) {
      pushToast("err", `Failed saving skipped version: ${String(e)}`);
    }
  };

  const handleInstallUpdate = async () => {
    if (!updateStatus?.download_url) return;
    setInstallingUpdate(true);
    setInstallProgress({
      stage: "checking",
      percent: 1,
      downloaded_bytes: 0,
      total_bytes: updateStatus.asset_size_bytes ?? 0,
      sha256_verified: false,
      message: "Starting SHA-256 verified silent update…",
    });
    try {
      await invoke("install_update", {
        downloadUrl: updateStatus.download_url,
        sha256Url: updateStatus.sha256_url ?? null,
        assetName: updateStatus.asset_name ?? null,
      });
    } catch (e) {
      setInstallingUpdate(false);
      setInstallProgress(null);
      pushToast("err", String(e));
    }
  };

  const hasUpdateAvailable =
    Boolean(updateStatus?.update_available) && Boolean(updateStatus?.latest_version);
  const showUpdateBanner =
    hasUpdateAvailable &&
    !dismissedUpdateBanner &&
    settings.skipped_update_version !== updateStatus?.latest_version &&
    activeTab !== "about";

  const nvencAvailable =
    Boolean(gpuStats?.available) &&
    Boolean(toolchains?.has_h264_nvenc || toolchains?.has_hevc_nvenc || toolchains?.has_av1_nvenc);

  return (
    <div className="h-screen w-screen flex bg-[#0F1117] text-slate-100 overflow-hidden">
      <Sidebar
        activeTab={activeTab}
        onTabChange={setActiveTab}
        gpuStats={gpuStats}
        toolchains={toolchains}
        useNvenc={useNvenc}
        batchCount={batchQueue.filter((q) => q.status !== "done" || q.upload_status === "uploading" || q.upload_status === "upload_queued").length}
        audioCount={audioTracks.filter((a) => a.enabled).length}
        subCount={subTracks.filter((s) => s.enabled).length}
        chapterCount={metadata.chapters.length}
        hasPreviewReady={previewReady}
        appVersion={aboutInfo?.version ?? "1.3.0"}
        latestVersion={updateStatus?.latest_version ?? null}
        hasUpdateAvailable={hasUpdateAvailable}
      />

      <div className="flex-1 min-w-0 flex flex-col overflow-hidden relative">
        {showUpdateBanner && updateStatus?.latest_version && (
          <div className="shrink-0 px-5 py-2 bg-emerald-950/70 border-b border-emerald-400/25 flex items-center justify-between gap-3 text-[12px]">
            <div className="flex items-center gap-2 text-emerald-100 min-w-0">
              <Sparkles className="w-3.5 h-3.5 text-emerald-300 shrink-0" />
              <span className="truncate">
                BunkaiHLS <strong className="font-mono">v{updateStatus.latest_version}</strong> is available
                (installed <span className="font-mono">v{updateStatus.current_version}</span>).
              </span>
            </div>
            <div className="flex items-center gap-2 shrink-0">
              <button
                type="button"
                onClick={() => setActiveTab("about")}
                className="h-7 px-2.5 rounded-md bg-white/[0.08] hover:bg-white/[0.14] text-emerald-50 font-medium cursor-pointer"
              >
                View Notes
              </button>
              {updateStatus.download_url && (
                <button
                  type="button"
                  disabled={installingUpdate || isRunning || batchRunning || s3Uploading}
                  onClick={() => void handleInstallUpdate()}
                  className="h-7 px-2.5 rounded-md bg-emerald-600 hover:bg-emerald-500 disabled:opacity-55 text-white font-medium flex items-center gap-1 cursor-pointer"
                >
                  <Download className="w-3 h-3" />
                  {installingUpdate ? "Installing…" : "Install & Restart"}
                </button>
              )}
              <button
                type="button"
                onClick={() => setDismissedUpdateBanner(true)}
                className="h-7 w-7 rounded-md hover:bg-white/[0.08] text-emerald-200/80 hover:text-white flex items-center justify-center cursor-pointer"
                title="Dismiss"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            </div>
          </div>
        )}
        {/* Main Active View */}
        <main className="flex-1 min-h-0 overflow-hidden">
          {activeTab === "transcode" && (
            <TranscodeView
              probe={probe}
              probing={probing}
              isDraggingFile={isDraggingFile}
              outputDir={outputDir}
              onPickInput={handlePickInput}
              onPickOutput={handlePickOutput}
              onOutputDirChange={setOutputDir}
              selectedHeights={selectedHeights}
              onToggleHeight={(h) =>
                setSelectedHeights((prev) =>
                  prev.includes(h)
                    ? prev.length > 1
                      ? prev.filter((x) => x !== h)
                      : prev
                    : [...prev, h].sort((a, b) => b - a)
                )
              }
              abrTier={abrTier}
              onAbrTierChange={(tier) => {
                setAbrTier(tier);
                setCodecBitrates((prev) => ({ ...prev, [videoCodec]: {} }));
              }}
              customBitrates={codecBitrates[videoCodec]}
              onCustomBitrateChange={(h, kbps) =>
                setCodecBitrates((prev) => ({
                  ...prev,
                  [videoCodec]: { ...prev[videoCodec], [h]: kbps },
                }))
              }
              onResetCodecBitrates={() =>
                setCodecBitrates((prev) => ({ ...prev, [videoCodec]: {} }))
              }
              videoCodec={videoCodec}
              onVideoCodecChange={setVideoCodec}
              useNvenc={useNvenc}
              onUseNvencChange={setUseNvenc}
              nvencPreset={nvencPreset}
              onNvencPresetChange={setNvencPreset}
              segmentDuration={segmentDuration}
              onSegmentDurationChange={setSegmentDuration}
              nvencAvailable={nvencAvailable}
              audioTracks={audioTracks}
              onUpdateAudio={updateAudioTrack}
              subTracks={subTracks}
              onUpdateSub={updateSubTrack}
              onOpenAudioSubsTab={() => setActiveTab("audio-subs")}
              onBulkAudioFilter={handleBulkAudioFilter}
              onBulkSubFilter={handleBulkSubFilter}
              clipEnabled={clipEnabled}
              onClipEnabledChange={setClipEnabled}
              clipStartSec={clipStartSec}
              onClipStartChange={setClipStartSec}
              clipDurationSec={clipDurationSec}
              onClipDurationChange={setClipDurationSec}
              generateThumbnails={generateThumbnails}
              onGenerateThumbnailsChange={setGenerateThumbnails}
              generatePoster={generatePoster}
              onGeneratePosterChange={setGeneratePoster}
              hdrToSdr={hdrToSdr}
              onHdrToSdrChange={setHdrToSdr}
              normalizeAudio={normalizeAudio}
              onNormalizeAudioChange={setNormalizeAudio}
              loudnessTargetLufs={loudnessTargetLufs}
              onLoudnessTargetChange={setLoudnessTargetLufs}
              encryptAes128={encryptAes128}
              onEncryptAes128Change={(v) => {
                setEncryptAes128(v);
                if (!v) {
                  setStealthMode(false);
                }
              }}
              aes128KeyUrl={aes128KeyUrl}
              onAes128KeyUrlChange={setAes128KeyUrl}
              stealthMode={stealthMode}
              onStealthModeChange={(v) => {
                setStealthMode(v);
                if (v) setEncryptAes128(true);
              }}
              logoOverlay={logoOverlay}
              onLogoOverlayChange={(patch) => setLogoOverlay((prev) => ({ ...prev, ...patch }))}
              onPickLogoFile={handlePickLogoFile}
              forensicWatermark={forensicWatermark}
              onForensicWatermarkChange={setForensicWatermark}
              presets={settings.track_presets}
              onApplyPreset={applyPresetById}
              onSavePreset={handleSavePreset}
            />
          )}

          {activeTab === "batch" && (
            <BatchQueueView
              queue={batchQueue}
              config={batchConfig}
              onUpdateConfig={updateBatchConfig}
              nvencAvailable={nvencAvailable}
              presets={settings.track_presets}
              onLoadPresetIntoBatch={handleLoadPresetIntoBatch}
              onSaveBatchAsPreset={handleSaveBatchAsPreset}
              onPickBatchLogoFile={() => void handlePickBatchLogoFile()}
              onReapplyPaths={handleReapplyBatchPaths}
              onResetAllItemOverrides={() => {
                setBatchQueue((prev) =>
                  prev.map((q) => ({ ...q, overrides: undefined }))
                );
                pushToast("ok", "Reset all custom per-file overrides");
              }}
              isRunning={batchRunning}
              isTranscodePaused={transcodePaused}
              isUploadingLater={s3Uploading}
              s3Paused={s3Paused}
              uploadQueuedCount={uploadQueuedCount}
              totalFreedBytes={totalFreedBytes}
              pauseRequested={batchPauseReq}
              onAddFiles={() => void handleAddBatchFiles()}
              onImportFolder={() => void handleImportBatchFolder()}
              onUpdateItem={updateBatchItem}
              onOpenInSingleTab={(inputPath) => {
                setActiveTab("transcode");
                void handleProbeFile(inputPath);
              }}
              onStartQueue={() => void handleStartBatchQueue()}
              onResumeQueue={handleResumeBatchQueue}
              onRestartStoppedAndRemaining={handleRestartStoppedAndRemaining}
              onRestartSingleItem={handleRestartSingleBatchItem}
              onTogglePauseTranscode={() => void handlePauseResumeTranscode()}
              onStopCurrentItem={() => void handleCancelTranscode()}
              onUploadDoneItems={() => handleUploadDoneBatchItems()}
              onUploadSingleItem={(id) => handleUploadSingleBatchItem(id)}
              onTogglePauseUpload={() => void handlePauseResumeS3Upload()}
              onCancelUpload={() => void handleCancelS3Upload()}
              onPauseQueue={() => {
                const next = !batchPauseRef.current;
                batchPauseRef.current = next;
                setBatchPauseReq(next);
              }}
              onRetryFailed={() =>
                setBatchQueue((prev) =>
                  prev.map((q) =>
                    q.status === "error"
                      ? { ...q, status: "queued", progress_pct: 0, detail: "Queued for retry" }
                      : q
                  )
                )
              }
              onClearDone={() =>
                setBatchQueue((prev) =>
                  prev.filter(
                    (q) =>
                      q.status !== "done" ||
                      q.upload_status === "uploading" ||
                      q.upload_status === "upload_queued"
                  )
                )
              }
              onClearAll={() => setBatchQueue([])}
              onRemoveItem={(id) => setBatchQueue((prev) => prev.filter((q) => q.id !== id))}
              onToast={pushToast}
            />
          )}

          {activeTab === "audio-subs" && (
            <AudioSubsView
              audioTracks={audioTracks}
              onUpdateAudio={updateAudioTrack}
              onRemoveAudio={(uid) =>
                setAudioTracks((prev) => prev.filter((a) => a.uid !== uid))
              }
              onAddExternalAudio={handleAddExternalAudio}
              subTracks={subTracks}
              onUpdateSub={updateSubTrack}
              onRemoveSub={(uid) =>
                setSubTracks((prev) => prev.filter((s) => s.uid !== uid))
              }
              onAddExternalSub={handleAddExternalSub}
              onBulkAudioFilter={handleBulkAudioFilter}
              onBulkSubFilter={handleBulkSubFilter}
            />
          )}

          {activeTab === "metadata" && (
            <MetadataView
              metadata={metadata}
              onChange={setMetadata}
              durationSec={probe?.duration_sec ?? 0}
              outputDir={outputDir}
              onSaveToDisk={handleSaveMetadata}
            />
          )}

          {activeTab === "preview" && (
            <LivePreviewView
              outputDir={outputDir}
              onOutputDirChange={(d) => {
                setOutputDir(d);
                setPreviewReady(true);
              }}
              reloadTrigger={previewReloadTick}
            />
          )}

          {activeTab === "s3" && (
            <S3UploadView
              outputDir={outputDir}
              onOutputDirChange={(d) => {
                setOutputDir(d);
                setPreviewReady(true);
              }}
              settings={settings}
              onUpdateSettings={updateS3Settings}
              batchQueue={batchQueue}
              uploading={s3Uploading}
              s3Paused={s3Paused}
              uploadProgress={s3UploadProgress}
              uploadSummary={s3UploadSummary}
              batchUploadBanner={batchUploadBanner}
              onSetUploading={setS3Uploading}
              onSetUploadProgress={setS3UploadProgress}
              onSetUploadSummary={setS3UploadSummary}
              onSetBatchUploadBanner={setBatchUploadBanner}
              onTogglePauseUpload={() => void handlePauseResumeS3Upload()}
              onCancelUpload={() => void handleCancelS3Upload()}
              onFreedBytes={(bytes) => setTotalFreedBytes((prev) => prev + bytes)}
              onOpenOutput={handleOpenOutput}
              onToast={pushToast}
              autoUploadSeasonDir={autoUploadSeasonDir}
              onConsumeAutoUploadSeasonDir={() => setAutoUploadSeasonDir(null)}
              batchGeneratePoster={batchConfig.generate_poster}
            />
          )}

          {activeTab === "settings" && (
            <SettingsView
              settings={settings}
              onUpdateSettings={(patch) => setSettings((s) => ({ ...s, ...patch }))}
              onSaveSettings={handleSaveSettings}
              toolchains={toolchains}
              onRefreshToolchains={refreshToolchains}
              updateStatus={updateStatus}
              isCheckingUpdate={checkingUpdate}
              onCheckForUpdates={() => void handleCheckForUpdates()}
              onToggleAutoCheckUpdates={(enabled) => void handleToggleAutoCheckUpdates(enabled)}
              onOpenAbout={() => setActiveTab("about")}
            />
          )}

          {activeTab === "about" && (
            <AboutView
              about={aboutInfo}
              updateStatus={updateStatus}
              isCheckingUpdate={checkingUpdate}
              isInstallingUpdate={installingUpdate}
              installProgress={installProgress}
              isBusy={isRunning || batchRunning || s3Uploading}
              autoCheckUpdates={settings.auto_check_updates ?? true}
              skippedVersion={settings.skipped_update_version ?? null}
              onCheckForUpdates={() => void handleCheckForUpdates()}
              onInstallUpdate={() => void handleInstallUpdate()}
              onToggleAutoCheck={(enabled) => void handleToggleAutoCheckUpdates(enabled)}
              onSkipVersion={(ver) => void handleSkipUpdateVersion(ver)}
              onOpenUrl={(url) => void handleOpenUrl(url)}
            />
          )}
        </main>

        {/* Bottom Progress Dock */}
        <ProgressDock
          isRunning={isRunning || batchRunning}
          isPaused={transcodePaused}
          canStart={
            activeTab === "batch"
              ? batchQueue.some((q) => q.status === "queued" || q.status === "stopped") &&
                !batchRunning
              : Boolean(probe && outputDir.trim() && selectedHeights.length > 0)
          }
          progress={progress}
          s3Uploading={s3Uploading}
          s3Paused={s3Paused}
          s3Progress={s3UploadProgress}
          batchUploadBanner={batchUploadBanner}
          gpuStats={gpuStats}
          logs={logs}
          outputDir={outputDir}
          hasPreviewReady={previewReady}
          onStart={
            activeTab === "batch" ? handleResumeBatchQueue : handleStartTranscode
          }
          onTogglePause={() => void handlePauseResumeTranscode()}
          onCancel={handleCancelTranscode}
          onTogglePauseUpload={() => void handlePauseResumeS3Upload()}
          onCancelUpload={() => void handleCancelS3Upload()}
          onPreview={() => {
            setPreviewReloadTick((t) => t + 1);
            setActiveTab("preview");
          }}
          onOpenOutput={handleOpenOutput}
          onClearLogs={() => setLogs([])}
        />

        {/* Floating Toast */}
        {toast && (
          <div
            className={`fixed bottom-20 right-5 z-50 pointer-events-none px-4 py-2.5 rounded-xl border text-[12.5px] font-medium shadow-2xl backdrop-blur ${
              toast.kind === "ok"
                ? "bg-emerald-950/90 border-emerald-400/35 text-emerald-100"
                : toast.kind === "warn"
                ? "bg-amber-950/90 border-amber-400/35 text-amber-100"
                : "bg-rose-950/90 border-rose-400/35 text-rose-100"
            }`}
          >
            {toast.text}
          </div>
        )}
      </div>
    </div>
  );
}

export default App;
