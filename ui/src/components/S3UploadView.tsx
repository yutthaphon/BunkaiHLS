import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  CheckCircle2,
  CloudUpload,
  Code2,
  Copy,
  Eye,
  EyeOff,
  FileJson,
  FolderOpen,
  FolderSearch,
  Pause,
  Play,
  PlugZap,
  RefreshCw,
  Square,
  Trash2,
  Upload,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { formatBytes, formatDuration } from "../lib/format";
import type {
  AppSettings,
  BatchQueueItem,
  GatewayBundlePreview,
  HlsFolderSummary,
  HlsMetadataJson,
  S3ConnectionTestResult,
  S3TargetConfig,
  S3UploadProgressEvent,
  S3UploadSummary,
  ExportEpisodeItem,
  TranscodedHlsEntry,
} from "../types";

interface S3UploadViewProps {
  outputDir: string;
  onOutputDirChange: (dir: string) => void;
  settings: AppSettings;
  onUpdateSettings: (patch: Partial<AppSettings>) => void;
  batchQueue: BatchQueueItem[];
  uploading: boolean;
  s3Paused?: boolean;
  uploadProgress: S3UploadProgressEvent | null;
  uploadSummary: S3UploadSummary | null;
  batchUploadBanner: { currentEp: number; totalEps: number; label: string } | null;
  onSetUploading: (v: boolean) => void;
  onSetUploadProgress: (p: S3UploadProgressEvent | null) => void;
  onSetUploadSummary: (s: S3UploadSummary | null) => void;
  onSetBatchUploadBanner: (
    b: { currentEp: number; totalEps: number; label: string } | null
  ) => void;
  onTogglePauseUpload?: () => void;
  onCancelUpload: () => void;
  onFreedBytes?: (bytes: number) => void;
  onOpenOutput: () => void;
  onToast: (kind: "ok" | "warn" | "err", text: string) => void;
  autoUploadSeasonDir?: string | null;
  onConsumeAutoUploadSeasonDir?: () => void;
  batchGeneratePoster?: boolean;
}

const MIME_ROWS = [
  { ext: ".m3u8", mime: "application/vnd.apple.mpegurl", cache: "max-age=60" },
  { ext: ".m4s", mime: "video/iso.segment", cache: "public, max-age=31536000, immutable" },
  { ext: ".mp4", mime: "video/mp4", cache: "public, max-age=31536000, immutable" },
  { ext: ".vtt", mime: "text/vtt; charset=utf-8", cache: "max-age=3600" },
  { ext: ".json", mime: "application/json; charset=utf-8", cache: "max-age=300" },
];

function slugifyPrefix(raw: string): string {
  return (
    raw
      .trim()
      .toLowerCase()
      .replace(/_hls$/, "")
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-|-$/g, "") || "vod"
  );
}

export function S3UploadView({
  outputDir,
  onOutputDirChange,
  settings,
  onUpdateSettings,
  batchQueue,
  uploading,
  s3Paused = false,
  uploadProgress,
  uploadSummary,
  batchUploadBanner,
  onSetUploading,
  onSetUploadProgress,
  onSetUploadSummary,
  onSetBatchUploadBanner,
  onTogglePauseUpload,
  onCancelUpload,
  onFreedBytes,
  onOpenOutput,
  onToast,
  autoUploadSeasonDir,
  onConsumeAutoUploadSeasonDir,
  batchGeneratePoster = true,
}: S3UploadViewProps) {
  const [summary, setSummary] = useState<HlsFolderSummary | null>(null);
  const [singleMeta, setSingleMeta] = useState<HlsMetadataJson | null>(null);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [showSecret, setShowSecret] = useState(false);

  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<S3ConnectionTestResult | null>(null);
  const [gwTab, setGwTab] = useState<"cf" | "bun">("cf");
  const [gwPreview, setGwPreview] = useState<GatewayBundlePreview | null>(null);

  // Scanned Season HLS Parent Folder (for "transcode now, upload later")
  const [seasonRoot, setSeasonRoot] = useState("");
  const [seasonHint, setSeasonHint] = useState("");
  const [scannedEntries, setScannedEntries] = useState<TranscodedHlsEntry[]>([]);
  const [selectedPaths, setSelectedPaths] = useState<Record<string, boolean>>({});
  const [uploadedPaths, setUploadedPaths] = useState<Record<string, boolean>>({});
  const [cleanedPaths, setCleanedPaths] = useState<Record<string, boolean>>({});
  const cancelBatchRef = useRef(false);
  const autoUploadTriggeredRef = useRef(false);

  // Export manifest state
  const [exportSource, setExportSource] = useState<"auto" | "scanned" | "batch" | "single">("auto");

  const inspect = async (dirOverride?: string) => {
    const dir = (dirOverride ?? outputDir).trim();
    if (!dir) {
      setSummary(null);
      setSingleMeta(null);
      return;
    }
    try {
      const res = await invoke<HlsFolderSummary>("inspect_hls_output", { outputDir: dir });
      setSummary(res);
      if (res.has_master) {
        try {
          const entries = await invoke<TranscodedHlsEntry[]>("scan_hls_export_folders", {
            rootDir: dir,
            seriesPrefixHint: null,
          });
          if (entries.length === 1) {
            const e = entries[0];
            setSingleMeta({
              title: e.title,
              duration: e.duration_sec ?? 0,
              video_codec: e.video_codec,
              encoder_used: "",
              segment_duration: 4,
              resolutions: e.resolutions
                ? e.resolutions.split(",").map((label, i) => ({
                    id: `stream_${i}`,
                    label: label.trim(),
                    width: 0,
                    height: 0,
                    bitrate_kbps: 0,
                    codec: e.video_codec,
                    playlist: "",
                  }))
                : [],
              audio_tracks: Array.from({ length: e.audio_count }, (_, i) => ({
                id: `a${i}`,
                name: "",
                language: "",
                codec: "",
                channels: 2,
                bitrate_kbps: 0,
                is_default: i === 0,
                playlist: "",
              })),
              subtitle_tracks: Array.from({ length: e.subtitle_count }, (_, i) => ({
                id: `s${i}`,
                name: "",
                language: "",
                format: "",
                is_default: i === 0,
                is_forced: false,
                uri: "",
                playlist: "",
              })),
              chapters: [],
              stealth_mode: e.is_stealth,
              dynamic_stealth_v2: e.has_vault_v2,
              poster: e.has_poster ? "poster.webp" : undefined,
            });
          }
        } catch {
          setSingleMeta(null);
        }
      }
    } catch {
      setSummary(null);
      setSingleMeta(null);
    }
  };

  useEffect(() => {
    void inspect();
  }, [outputDir]);

  const buildConfig = (
    prefixOverride?: string,
    opts?: { skipBucketInit?: boolean }
  ): S3TargetConfig => ({
    endpoint: settings.s3_endpoint.trim(),
    region: settings.s3_region.trim() || "us-east-1",
    bucket: settings.s3_bucket.trim(),
    prefix: (prefixOverride ?? settings.s3_prefix).trim().replace(/^\/|\/$/g, ""),
    access_key: settings.s3_access_key.trim(),
    secret_key: settings.s3_secret_key.trim(),
    path_style: settings.s3_path_style,
    public_base_url: settings.s3_public_base_url.trim(),
    vault_bucket: settings.s3_vault_bucket?.trim() || null,
    exclude_secrets_from_public: Boolean(settings.s3_exclude_secrets_from_public),
    auto_create_bucket: true,
    concurrency: settings.s3_upload_concurrency ?? 64,
    skip_existing: settings.s3_skip_existing ?? true,
    skip_bucket_init: opts?.skipBucketInit ?? false,
    allowed_origins: settings.allowed_origins.trim(),
  });

  const applyPreset = (kind: "seaweed" | "cloud") => {
    setTestResult(null);
    if (kind === "seaweed") {
      onUpdateSettings({
        s3_endpoint: "http://127.0.0.1:8333",
        s3_region: "us-east-1",
        s3_bucket: settings.s3_bucket.trim() || "bunkai-vod",
        s3_path_style: true,
      });
    } else {
      onUpdateSettings({
        s3_endpoint: "",
        s3_region: "ap-southeast-1",
        s3_path_style: false,
      });
    }
  };

  const handleAutoSlug = (dirPath?: string) => {
    const base = (dirPath ?? outputDir).trim().replace(/[\\/]+$/, "").split(/[\\/]/).pop() || "vod";
    onUpdateSettings({ s3_prefix: slugifyPrefix(base) });
  };

  const handleBrowseSingleHls = async () => {
    const dir = await open({
      directory: true,
      multiple: false,
      title: "Select Single Transcoded HLS Folder (manifest.bin / master.m3u8)",
    });
    if (!dir || typeof dir !== "string") return;
    onOutputDirChange(dir);
    handleAutoSlug(dir);
    await inspect(dir);
    onToast("ok", `Loaded HLS folder: ${dir.split(/[\\/]/).pop()}`);
  };

  const handleScanSeasonHls = async (overrideDir?: string) => {
    let dir = overrideDir;
    if (!dir) {
      const picked = await open({
        directory: true,
        multiple: false,
        title: "Select Season HLS Parent Folder (containing ep folders)",
      });
      if (!picked || typeof picked !== "string") return;
      dir = picked;
    }
    setSeasonRoot(dir);
    try {
      const entries = await invoke<TranscodedHlsEntry[]>("scan_hls_export_folders", {
        rootDir: dir,
        seriesPrefixHint: seasonHint.trim() || null,
      });
      setScannedEntries(entries);
      const sel: Record<string, boolean> = {};
      for (const e of entries) sel[e.folder_path] = true;
      setSelectedPaths(sel);
      setUploadedPaths({});
      onToast("ok", `Found ${entries.length} transcoded HLS episode folders`);
    } catch (e) {
      onToast("err", String(e));
    }
  };

  const updateScannedRow = (folderPath: string, patch: Partial<TranscodedHlsEntry>) => {
    setScannedEntries((prev) =>
      prev.map((row) => (row.folder_path === folderPath ? { ...row, ...patch } : row))
    );
  };

  const selectedScanned = useMemo(
    () => scannedEntries.filter((e) => selectedPaths[e.folder_path]),
    [scannedEntries, selectedPaths]
  );

  const runSeasonUpload = async (entries: TranscodedHlsEntry[]) => {
    if (!settings.s3_bucket.trim()) {
      onToast("warn", "Enter a Bucket Name first.");
      return;
    }
    if (entries.length === 0) {
      onToast("warn", "Select at least one episode folder to upload.");
      return;
    }
    cancelBatchRef.current = false;
    onSetUploading(true);
    onSetUploadSummary(null);
    let uploadedOk = 0;

    try {
      for (let i = 0; i < entries.length; i++) {
        if (cancelBatchRef.current) break;
        const ep = entries[i];
        onSetBatchUploadBanner({
          currentEp: i + 1,
          totalEps: entries.length,
          label: ep.stream_prefix,
        });
        onSetUploadProgress({
          stage: `Starting EP ${ep.episode_number}...`,
          status: "uploading",
          percent: 0,
          uploaded_files: 0,
          skipped_files: 0,
          total_files: ep.total_files,
          uploaded_bytes: 0,
          total_bytes: ep.total_bytes,
          speed_mbps: 0,
          eta_sec: 0,
          current_key: ep.stream_prefix,
        });
        const res = await invoke<S3UploadSummary>("start_s3_upload", {
          outputDir: ep.folder_path,
          config: buildConfig(ep.stream_prefix, {
            skipBucketInit: i > 0,
          }),
        });
        onSetUploadSummary(res);
        setUploadedPaths((prev) => ({ ...prev, [ep.folder_path]: true }));
        if (settings.s3_delete_after_upload) {
          try {
            const freed = await invoke<number>("cleanup_batch_output_dir", {
              outputDir: ep.folder_path,
            });
            if (freed > 0) onFreedBytes?.(freed);
            setCleanedPaths((prev) => ({ ...prev, [ep.folder_path]: true }));
          } catch (cleanErr) {
            onToast("warn", `Uploaded ${ep.stream_prefix}, cleanup skipped: ${String(cleanErr)}`);
          }
        }
        uploadedOk += 1;
      }
      if (!cancelBatchRef.current) {
        onToast(
          "ok",
          settings.s3_delete_after_upload
            ? `Batch upload finished & cleaned local HLS: ${uploadedOk}/${entries.length} episodes`
            : `Batch upload finished: ${uploadedOk}/${entries.length} episodes`
        );
      }
    } catch (e) {
      const msg = String(e);
      if (!msg.includes("cancelled")) onToast("err", msg);
    } finally {
      onSetBatchUploadBanner(null);
      onSetUploading(false);
    }
  };

  const handleUploadSelectedSeason = async () => {
    await runSeasonUpload(selectedScanned);
  };

  useEffect(() => {
    if (!autoUploadSeasonDir || autoUploadTriggeredRef.current) return;
    if (!settings.s3_bucket.trim()) return;
    autoUploadTriggeredRef.current = true;
    const dir = autoUploadSeasonDir;
    onConsumeAutoUploadSeasonDir?.();
    void (async () => {
      try {
        setSeasonRoot(dir);
        const entries = await invoke<TranscodedHlsEntry[]>("scan_hls_export_folders", {
          rootDir: dir,
          seriesPrefixHint: null,
        });
        setScannedEntries(entries);
        const sel: Record<string, boolean> = {};
        for (const e of entries) sel[e.folder_path] = true;
        setSelectedPaths(sel);
        setUploadedPaths({});
        if (entries.length > 0) {
          onToast("ok", `Auto-resuming ${entries.length} episodes from ${dir}`);
          await runSeasonUpload(entries);
        } else {
          onToast("warn", `No HLS folders found in ${dir}`);
        }
      } catch (e) {
        onToast("err", String(e));
      }
    })();
  }, [autoUploadSeasonDir, settings.s3_bucket]);

  const handleTestConnection = async () => {
    if (!settings.s3_bucket.trim()) {
      onToast("warn", "Enter a Bucket Name first.");
      return;
    }
    setTesting(true);
    setTestResult(null);
    try {
      const res = await invoke<S3ConnectionTestResult>("test_s3_connection", {
        config: buildConfig(),
      });
      setTestResult(res);
      onToast(res.ok ? "ok" : "err", res.message);
    } catch (e) {
      const msg = String(e);
      setTestResult({
        ok: false,
        status_code: 0,
        bucket_exists: false,
        bucket_created: false,
        cors_applied: false,
        latency_ms: 0,
        bucket_url: "",
        message: msg,
      });
      onToast("err", msg);
    } finally {
      setTesting(false);
    }
  };

  const handleStartUpload = async () => {
    if (!summary?.has_master) {
      onToast("warn", "No master.m3u8 or manifest.bin found in output folder.");
      return;
    }
    if (!settings.s3_bucket.trim()) {
      onToast("warn", "Enter a Bucket Name first.");
      return;
    }
    onSetBatchUploadBanner(null);
    onSetUploading(true);
    onSetUploadSummary(null);
    onSetUploadProgress({
      stage: "Preparing bucket & CORS...",
      status: "uploading",
      percent: 0,
      uploaded_files: 0,
      total_files: summary.total_files,
      uploaded_bytes: 0,
      total_bytes: summary.total_bytes,
      speed_mbps: 0,
      eta_sec: 0,
      current_key: "",
    });
    try {
      const res = await invoke<S3UploadSummary>("start_s3_upload", {
        outputDir: outputDir.trim(),
        config: buildConfig(),
      });
      onSetUploadSummary(res);
      if (settings.s3_delete_after_upload) {
        try {
          const freed = await invoke<number>("cleanup_batch_output_dir", {
            outputDir: outputDir.trim(),
          });
          if (freed > 0) onFreedBytes?.(freed);
          setSummary(null);
          onToast(
            "ok",
            `อัปโหลดสำเร็จและลบไฟล์ในเครื่องถาวรแล้ว (คืนพื้นที่ ${formatBytes(freed)})`
          );
        } catch (cleanErr) {
          onToast("warn", `Uploaded, cleanup skipped: ${String(cleanErr)}`);
        }
      }
    } catch (e) {
      const msg = String(e);
      if (!msg.includes("cancelled")) onToast("err", msg);
    } finally {
      onSetUploading(false);
    }
  };

  const handleCancelClick = () => {
    cancelBatchRef.current = true;
    onCancelUpload();
  };

  const handleGenerateGateway = async () => {
    try {
      const s3Base =
        settings.s3_public_base_url.trim() ||
        `${settings.s3_endpoint.trim().replace(/\/+$/, "") || "https://your-r2-domain.example"}/${
          settings.s3_bucket.trim() || "bunkai-vod"
        }`;
      const bundle = await invoke<GatewayBundlePreview>("generate_key_gateway_bundle", {
        config: {
          s3_base_url: s3Base,
          allowed_origins: settings.allowed_origins.trim() || "https://example.com",
          gateway_secret: settings.gateway_master_secret || "change-me-gateway-secret",
          token_ttl_sec: 90,
          worker_name: "bunkaihls-key-gateway",
          vault_bucket_name: settings.s3_vault_bucket?.trim() || undefined,
          ticket_header: "X-Bunkai-Ticket",
        },
      });
      setGwPreview(bundle);
      onToast("ok", "Generated Key Gateway v3 (ECDH) bundle preview");
    } catch (e) {
      onToast("err", String(e));
    }
  };

  const handleExportGateway = async () => {
    const dir = await open({ directory: true, multiple: false, title: "Export Key Gateway v3 Deploy Bundle" });
    if (!dir || typeof dir !== "string") return;
    try {
      const s3Base =
        settings.s3_public_base_url.trim() ||
        `${settings.s3_endpoint.trim().replace(/\/+$/, "") || "https://your-r2-domain.example"}/${
          settings.s3_bucket.trim() || "bunkai-vod"
        }`;
      const files = await invoke<string[]>("export_key_gateway_files", {
        exportDir: dir,
        config: {
          s3_base_url: s3Base,
          allowed_origins: settings.allowed_origins.trim() || "https://example.com",
          gateway_secret: settings.gateway_master_secret || "change-me-gateway-secret",
          token_ttl_sec: 90,
          worker_name: "bunkaihls-key-gateway",
          vault_bucket_name: settings.s3_vault_bucket?.trim() || undefined,
          ticket_header: "X-Bunkai-Ticket",
        },
      });
      onToast("ok", `Exported ${files.length} Key Gateway v3 files`);
    } catch (e) {
      onToast("err", String(e));
    }
  };

  const copyText = async (id: string, value: string) => {
    await navigator.clipboard.writeText(value);
    setCopiedKey(id);
    setTimeout(() => setCopiedKey(null), 1600);
  };

  // Export payload builder
  const resolvedExportSource =
    exportSource !== "auto"
      ? exportSource
      : selectedScanned.length > 0
      ? "scanned"
      : batchQueue.length > 0
      ? "batch"
      : "single";

  const exportEpisodes: ExportEpisodeItem[] = useMemo(() => {
    const cleanPublicBase = settings.s3_public_base_url.trim().replace(/\/+$/, "");
    if (resolvedExportSource === "scanned") {
      return selectedScanned.map((e) => ({
        episodeNumber: e.episode_number,
        title: e.title,
        streamPrefix: e.stream_prefix,
        streamMode: e.is_stealth ? "stealth" : "standard",
        posterUrl:
          cleanPublicBase && e.stream_prefix && (e.has_poster ?? true)
            ? `${cleanPublicBase}/${e.stream_prefix}/poster.webp`
            : null,
        durationSec: e.duration_sec,
        resolutions: e.resolutions || null,
        videoCodec: e.video_codec || null,
        audioCount: e.audio_count > 0 ? e.audio_count : null,
        subtitleCount: e.subtitle_count > 0 ? e.subtitle_count : null,
        isPublished: 1,
      }));
    }
    if (resolvedExportSource === "batch") {
      return batchQueue.map((it) => ({
        episodeNumber: it.episode_number || 1,
        title: it.episode_title || it.file_name,
        titleEn: it.episode_title_en || null,
        streamPrefix: it.s3_prefix,
        streamMode: it.overrides?.stealth_mode === false ? "standard" : "stealth",
        posterUrl:
          cleanPublicBase && it.s3_prefix && batchGeneratePoster
            ? `${cleanPublicBase}/${it.s3_prefix}/poster.webp`
            : null,
        durationSec: it.probed ? Math.round(it.probed.duration_sec) : null,
        resolutions: it.overrides?.heights?.length
          ? it.overrides.heights.map((h) => `${h}p`).join(", ")
          : null,
        videoCodec: it.overrides?.video_codec || null,
        audioCount: it.overrides?.enabled_audio_streams?.length ?? null,
        subtitleCount: it.overrides?.enabled_sub_streams?.length ?? null,
        isPublished: 1,
      }));
    }
    if (summary?.has_master) {
      const prefixClean = settings.s3_prefix.trim().replace(/^\/|\/$/g, "") || slugifyPrefix(outputDir);
      return [
        {
          episodeNumber: 1,
          title: singleMeta?.title || prefixClean,
          streamPrefix: prefixClean,
          streamMode: singleMeta?.stealth_mode ? "stealth" : "standard",
          posterUrl:
            cleanPublicBase && prefixClean && singleMeta?.poster
              ? `${cleanPublicBase}/${prefixClean}/${singleMeta.poster.replace(/^\/+/, "")}`
              : null,
          durationSec: singleMeta && singleMeta.duration > 0 ? Math.round(singleMeta.duration) : null,
          resolutions: singleMeta?.resolutions?.map((r) => r.label).filter(Boolean).join(", ") || null,
          videoCodec: singleMeta?.video_codec || null,
          audioCount: singleMeta?.audio_tracks?.length || null,
          subtitleCount: singleMeta?.subtitle_tracks?.length || null,
          isPublished: 1,
        },
      ];
    }
    return [];
  }, [
    resolvedExportSource,
    selectedScanned,
    batchQueue,
    summary,
    singleMeta,
    settings.s3_prefix,
    settings.s3_public_base_url,
    batchGeneratePoster,
    outputDir,
  ]);

  const exportJsonText = useMemo(
    () => JSON.stringify({ episodes: exportEpisodes }, null, 2),
    [exportEpisodes]
  );

  const playerSnippetHtml = useMemo(() => {
    const first = exportEpisodes[0];
    const base = (settings.s3_public_base_url.trim() || "https://cdn.example.com").replace(/\/+$/, "");
    const firstOrigin = (settings.allowed_origins || "")
      .split(",")
      .map((s) => s.trim())
      .find((s) => s.startsWith("https://") || s.startsWith("http://"));
    const site = (firstOrigin || "https://player.example.com").replace(/\/+$/, "");
    const pref = first?.streamPrefix || settings.s3_prefix.trim() || "series-ep01";
    const file = first?.streamMode === "standard" ? "master.m3u8" : "manifest.bin";
    return `<script src="${site}/player/bunkai-player.js" async></script>
<bunkai-player
  src="${base}/${pref}/${file}"
  metadata="${base}/${pref}/metadata.json"
  stream-prefix="${pref}"
  session-endpoint="${site}/_bk/session"
  logo-src="${site}/player/logo.svg"
  logo-position="top-right"
  accent="#38bdf8"
></bunkai-player>`;
  }, [exportEpisodes, settings.s3_public_base_url, settings.allowed_origins, settings.s3_prefix]);

  const handleSaveExportJson = async () => {
    if (exportEpisodes.length === 0) {
      onToast("warn", "No episodes available to export.");
      return;
    }
    const dest = await save({
      defaultPath: "episodes.json",
      filters: [{ name: "JSON", extensions: ["json"] }],
    });
    if (!dest) return;
    try {
      await invoke("save_text_file", { path: dest, content: exportJsonText });
      onToast("ok", `Saved ${exportEpisodes.length} episodes → ${dest}`);
    } catch (e) {
      onToast("err", String(e));
    }
  };

  const bucket = settings.s3_bucket.trim() || "your-bucket-name";
  const prefix = settings.s3_prefix.trim().replace(/^\/|\/$/g, "") || "vod/title-01";
  const endpointFlag = settings.s3_endpoint.trim()
    ? ` --endpoint-url "${settings.s3_endpoint.trim()}"`
    : "";
  const localPath = outputDir || "D:\\Videos\\Movie_hls";

  const cliScript = `# 1. Upload immutable fMP4 segments & init.mp4
aws s3 sync "${localPath}" "s3://${bucket}/${prefix}/" --exclude "*" --include "*.m4s" --content-type "video/iso.segment" --cache-control "public, max-age=31536000, immutable"${endpointFlag}
aws s3 sync "${localPath}" "s3://${bucket}/${prefix}/" --exclude "*" --include "*.mp4" --content-type "video/mp4" --cache-control "public, max-age=31536000, immutable"${endpointFlag}

# 2. Upload HLS playlists, WebVTT subtitles & metadata.json
aws s3 sync "${localPath}" "s3://${bucket}/${prefix}/" --exclude "*" --include "*.m3u8" --content-type "application/vnd.apple.mpegurl" --cache-control "max-age=60"${endpointFlag}
aws s3 sync "${localPath}" "s3://${bucket}/${prefix}/" --exclude "*" --include "*.vtt" --content-type "text/vtt; charset=utf-8" --cache-control "max-age=3600"${endpointFlag}
aws s3 sync "${localPath}" "s3://${bucket}/${prefix}/" --exclude "*" --include "*.json" --content-type "application/json; charset=utf-8" --cache-control "max-age=300"${endpointFlag}`;

  const canUpload = Boolean(summary?.has_master && settings.s3_bucket.trim() && !uploading);

  return (
    <div className="h-full overflow-y-auto px-6 py-5 space-y-5">
      <div className="flex items-end justify-between gap-4 flex-wrap">
        <div>
          <div className="flex items-center gap-2 flex-wrap">
            <h1 className="text-[20px] font-semibold tracking-tight text-white">
              S3 / R2 / SeaweedFS Direct Upload &amp; Website Export
            </h1>
            <span className="text-[10.5px] px-2 py-0.5 rounded bg-emerald-500/15 text-emerald-200 border border-emerald-400/30 font-medium">
              SigV4 · S3 / R2 + Private Vault
            </span>
          </div>
          <p className="text-[12.5px] text-slate-400 mt-0.5">
            Transcode offline first, then browse a single HLS folder or scan a whole season to upload later with live progress and portable JSON / &lt;bunkai-player&gt; export.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            onClick={() => void inspect()}
            className="h-9 px-3 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.08] text-slate-200 text-[12px] flex items-center gap-1.5 cursor-pointer"
          >
            <RefreshCw className="w-3.5 h-3.5" />
            Refresh
          </button>
          <button
            onClick={onOpenOutput}
            disabled={!outputDir}
            className="h-9 px-3 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.08] text-slate-200 text-[12px] flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
          >
            <FolderOpen className="w-3.5 h-3.5" />
            Open Folder
          </button>
        </div>
      </div>

      {/* Prominent Full-Width Live Upload Progress Card */}
      {uploadProgress && (
        <div className="pro-card p-4 border-emerald-400/30 bg-emerald-950/20 space-y-2.5 tabular-nums">
          <div className="flex items-center justify-between gap-3 flex-wrap">
            <div className="flex items-center gap-2 min-w-0">
              <CloudUpload
                className={`w-4 h-4 shrink-0 ${
                  uploading ? "text-emerald-300 animate-pulse" : "text-emerald-400"
                }`}
              />
              <span className="text-[13px] font-semibold text-white truncate">
                {s3Paused ? "PAUSED · " : ""}
                {batchUploadBanner && batchUploadBanner.totalEps > 1
                  ? `Batch Episode ${batchUploadBanner.currentEp}/${batchUploadBanner.totalEps} (${batchUploadBanner.label}) · `
                  : ""}
                {uploadProgress.stage}
              </span>
            </div>
            <div className="flex items-center gap-2 text-[12px]">
              <span className="text-emerald-300 font-bold text-[14px]">
                {uploadProgress.percent.toFixed(1)}%
              </span>
              {uploading && onTogglePauseUpload && (
                <button
                  type="button"
                  onClick={onTogglePauseUpload}
                  className={`h-7 px-2.5 rounded-lg text-white text-[11px] font-semibold flex items-center gap-1 cursor-pointer ${
                    s3Paused
                      ? "bg-emerald-600 hover:bg-emerald-500"
                      : "bg-amber-600 hover:bg-amber-500"
                  }`}
                >
                  {s3Paused ? (
                    <>
                      <Play className="w-3 h-3 fill-current" />
                      Resume Upload
                    </>
                  ) : (
                    <>
                      <Pause className="w-3 h-3" />
                      Pause Upload
                    </>
                  )}
                </button>
              )}
              {uploading && (
                <button
                  type="button"
                  onClick={handleCancelClick}
                  className="h-7 px-2.5 rounded-lg bg-rose-600 hover:bg-rose-500 text-white text-[11px] font-semibold flex items-center gap-1 cursor-pointer"
                >
                  <Square className="w-3 h-3 fill-current" />
                  Cancel Upload
                </button>
              )}
            </div>
          </div>

          {batchUploadBanner && batchUploadBanner.totalEps > 1 && (
            <div className="space-y-1">
              <div className="text-[10.5px] text-slate-400">
                Overall Season Progress: {batchUploadBanner.currentEp} / {batchUploadBanner.totalEps} episodes
              </div>
              <div className="h-1.5 rounded-full bg-white/[0.08] overflow-hidden">
                <div
                  className="h-full rounded-full bg-cyan-400 transition-all duration-200"
                  style={{
                    width: `${Math.min(
                      100,
                      ((batchUploadBanner.currentEp - 1 + uploadProgress.percent / 100) /
                        batchUploadBanner.totalEps) *
                        100
                    )}%`,
                  }}
                />
              </div>
            </div>
          )}

          <div className="h-3 rounded-full bg-white/[0.08] overflow-hidden">
            <div
              className={`h-full rounded-full transition-all duration-150 ${
                uploadProgress.status === "complete"
                  ? "bg-gradient-to-r from-emerald-500 to-cyan-400"
                  : "bg-gradient-to-r from-blue-500 via-cyan-400 to-emerald-400"
              }`}
              style={{ width: `${Math.min(100, uploadProgress.percent)}%` }}
            />
          </div>

          <div className="flex items-center justify-between gap-3 flex-wrap text-[11.5px] text-slate-300">
            <span>
              <strong>{uploadProgress.uploaded_files}</strong> / {uploadProgress.total_files} files
              {(uploadProgress.skipped_files ?? 0) > 0
                ? ` (${uploadProgress.skipped_files} skipped)`
                : ""}{" "}
              · <strong>{formatBytes(uploadProgress.uploaded_bytes)}</strong> /{" "}
              {formatBytes(uploadProgress.total_bytes)}
            </span>
            <span>
              <strong className="text-cyan-300">
                {(uploadProgress.speed_mbps / 8).toFixed(1)} MB/s
              </strong>{" "}
              ({uploadProgress.speed_mbps.toFixed(1)} Mbps)
              {uploading && uploadProgress.eta_sec > 0
                ? ` · ETA ${formatDuration(uploadProgress.eta_sec)}`
                : ""}
            </span>
          </div>
          {uploadProgress.current_key && (
            <div className="text-[10.5px] text-slate-400 font-mono truncate">
              {uploadProgress.current_key}
            </div>
          )}
        </div>
      )}

      {/* Select Transcoded HLS Source (Single or Season Batch — Upload Later) */}
      <div className="pro-card p-5 space-y-4">
        <div className="flex items-center justify-between gap-3 flex-wrap">
          <div className="flex items-center gap-2 text-[13.5px] font-semibold text-white">
            <FolderSearch className="w-4 h-4 text-cyan-400" />
            Select Transcoded HLS Source (Single or Season Batch — Upload Later)
          </div>
          <div className="flex items-center gap-2 flex-wrap">
            <button
              type="button"
              onClick={() => void handleBrowseSingleHls()}
              disabled={uploading}
              className="h-8 px-3 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.12] text-slate-100 text-[12px] font-medium flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
            >
              <FolderOpen className="w-3.5 h-3.5 text-blue-300" />
              Browse Single HLS Folder...
            </button>
            <button
              type="button"
              onClick={() => void handleScanSeasonHls()}
              disabled={uploading}
              className="h-8 px-3 rounded-lg bg-cyan-500/15 hover:bg-cyan-500/25 border border-cyan-400/35 text-cyan-100 text-[12px] font-semibold flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
            >
              <FolderSearch className="w-3.5 h-3.5 text-cyan-300" />
              Scan Season HLS Parent Folder (Batch Upload)...
            </button>
          </div>
        </div>

        {/* Single folder readiness */}
        {summary ? (
          <div className="grid grid-cols-2 lg:grid-cols-5 gap-3 tabular-nums">
            <CheckCard label="Manifest" ok={summary.has_master} detail={singleMeta?.stealth_mode ? "manifest.bin (Stealth)" : "master.m3u8"} />
            <CheckCard label="metadata.json" ok={summary.has_metadata} detail="Chapters & Intro" />
            <CheckCard label="Video ABR" ok={summary.video_streams.length > 0} detail={`${summary.video_streams.length} streams`} />
            <CheckCard label="Audio Tracks" ok={summary.audio_streams.length > 0} detail={`${summary.audio_streams.length} demuxed`} />
            <CheckCard label="Bundle Size" ok={summary.total_files > 0} detail={`${summary.total_files} files · ${formatBytes(summary.total_bytes)}`} />
          </div>
        ) : (
          <div className="text-[12px] text-slate-500 py-4 border border-dashed border-white/[0.08] rounded-lg text-center">
            No single HLS folder loaded yet. Browse a transcoded folder or scan a whole season parent folder above.
          </div>
        )}

        {/* Season scanned episode table */}
        {scannedEntries.length > 0 && (
          <div className="space-y-3 pt-3 border-t border-white/[0.08]">
            <div className="flex items-center justify-between gap-2 flex-wrap">
              <div className="flex items-center gap-2 text-[12px] text-slate-300 flex-wrap">
                <span className="font-semibold text-white">
                  Season Scan: {scannedEntries.length} folders
                </span>
                <span className="font-mono text-[10.5px] text-slate-400 truncate max-w-[260px]">
                  {seasonRoot}
                </span>
                <input
                  type="text"
                  value={seasonHint}
                  onChange={(e) => setSeasonHint(e.target.value)}
                  placeholder="Prefix hint (e.g. idaten-jump)"
                  className="pro-input h-7 px-2 text-[11px] font-mono w-44"
                />
                <button
                  type="button"
                  onClick={() => void handleScanSeasonHls(seasonRoot)}
                  className="h-7 px-2.5 rounded bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-[11px] cursor-pointer"
                >
                  Re-scan
                </button>
              </div>
              <button
                type="button"
                onClick={() => void handleUploadSelectedSeason()}
                disabled={uploading || selectedScanned.length === 0 || !settings.s3_bucket.trim()}
                className="h-8 px-3.5 rounded-lg bg-gradient-to-r from-emerald-600 to-cyan-500 hover:brightness-110 disabled:opacity-40 text-white text-[12px] font-semibold flex items-center gap-1.5 cursor-pointer"
              >
                <CloudUpload className="w-3.5 h-3.5" />
                Upload Selected Episodes ({selectedScanned.length})
              </button>
            </div>

            <div className="max-h-72 overflow-y-auto space-y-1.5 pr-1">
              {scannedEntries.map((row) => (
                <div
                  key={row.folder_path}
                  className={`p-2 rounded-lg border grid grid-cols-12 gap-2 items-center text-[11.5px] ${
                    uploadedPaths[row.folder_path]
                      ? "bg-emerald-500/[0.07] border-emerald-400/25"
                      : "bg-[#0D1018] border-white/[0.06]"
                  }`}
                >
                  <div className="col-span-1 flex items-center gap-1.5">
                    <input
                      type="checkbox"
                      checked={Boolean(selectedPaths[row.folder_path])}
                      onChange={(e) =>
                        setSelectedPaths((prev) => ({
                          ...prev,
                          [row.folder_path]: e.target.checked,
                        }))
                      }
                      className="accent-cyan-400 w-3.5 h-3.5"
                    />
                    <input
                      type="number"
                      step="0.5"
                      value={row.episode_number}
                      onChange={(e) =>
                        updateScannedRow(row.folder_path, {
                          episode_number: Number(e.target.value) || 0,
                        })
                      }
                      className="pro-input w-12 h-6 px-1 text-[10.5px] font-mono text-center"
                    />
                  </div>
                  <div className="col-span-4">
                    <input
                      type="text"
                      value={row.title}
                      onChange={(e) =>
                        updateScannedRow(row.folder_path, { title: e.target.value })
                      }
                      className="pro-input w-full h-6 px-2 text-[11px]"
                    />
                  </div>
                  <div className="col-span-4">
                    <input
                      type="text"
                      value={row.stream_prefix}
                      onChange={(e) =>
                        updateScannedRow(row.folder_path, { stream_prefix: e.target.value })
                      }
                      className="pro-input w-full h-6 px-2 text-[11px] font-mono text-cyan-200"
                    />
                  </div>
                  <div className="col-span-3 flex items-center justify-end gap-1.5 text-[10.5px] font-mono text-slate-400">
                    <span className="truncate">
                      {row.total_files}f · {formatBytes(row.total_bytes)}
                    </span>
                    <span
                      className={`px-1.5 py-0.5 rounded shrink-0 ${
                        row.is_stealth
                          ? "bg-emerald-500/15 text-emerald-300"
                          : "bg-blue-500/15 text-blue-300"
                      }`}
                    >
                      {row.has_vault_v2 ? "V2" : row.is_stealth ? "ST" : "HLS"}
                    </span>
                    {cleanedPaths[row.folder_path] && (
                      <span className="px-1.5 py-0.5 rounded shrink-0 bg-rose-500/15 text-rose-200 inline-flex items-center gap-0.5">
                        <Trash2 className="w-2.5 h-2.5" />
                        CLEANED
                      </span>
                    )}
                  </div>
                </div>
              ))}
            </div>
          </div>
        )}
      </div>

      {/* Direct Upload Config & Live Controls */}
      <div className="grid grid-cols-1 xl:grid-cols-12 gap-4">
        <div className="xl:col-span-7 pro-card p-4 space-y-3.5">
          <div className="flex items-center justify-between gap-2 flex-wrap">
            <div className="text-[13px] font-semibold text-white">S3 / R2 / SeaweedFS Connection</div>
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => applyPreset("seaweed")}
                className="h-6 px-2.5 rounded text-[10.5px] font-medium bg-cyan-500/15 hover:bg-cyan-500/25 border border-cyan-400/30 text-cyan-200 cursor-pointer"
              >
                SeaweedFS / NAS (:8333)
              </button>
              <button
                type="button"
                onClick={() => applyPreset("cloud")}
                className="h-6 px-2.5 rounded text-[10.5px] font-medium bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.08] text-slate-300 cursor-pointer"
              >
                Cloudflare R2 / AWS
              </button>
            </div>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div className="space-y-1 sm:col-span-2">
              <label htmlFor="s3-endpoint" className="text-[11px] text-slate-400">
                Endpoint URL (leave empty for AWS S3)
              </label>
              <input
                id="s3-endpoint"
                type="text"
                value={settings.s3_endpoint}
                onChange={(e) => onUpdateSettings({ s3_endpoint: e.target.value })}
                placeholder="http://127.0.0.1:8333 or https://<id>.r2.cloudflarestorage.com"
                className="pro-input w-full h-8 px-2.5 text-[12px] font-mono"
              />
            </div>

            <div className="space-y-1">
              <label htmlFor="s3-bucket" className="text-[11px] text-slate-400">
                Bucket Name
              </label>
              <input
                id="s3-bucket"
                type="text"
                value={settings.s3_bucket}
                onChange={(e) => onUpdateSettings({ s3_bucket: e.target.value })}
                placeholder="vod-bucket"
                className="pro-input w-full h-8 px-2.5 text-[12px] font-mono"
              />
            </div>

            <div className="space-y-1">
              <div className="flex items-center justify-between">
                <label htmlFor="s3-prefix" className="text-[11px] text-slate-400">
                  Prefix / Folder (Single Upload)
                </label>
                <button
                  type="button"
                  onClick={() => handleAutoSlug()}
                  className="text-[10px] text-cyan-400 hover:text-cyan-300 cursor-pointer"
                >
                  Auto Slug
                </button>
              </div>
              <input
                id="s3-prefix"
                type="text"
                value={settings.s3_prefix}
                onChange={(e) => onUpdateSettings({ s3_prefix: e.target.value })}
                placeholder="idaten-jump-ep01"
                className="pro-input w-full h-8 px-2.5 text-[12px] font-mono"
              />
            </div>

            <div className="space-y-1">
              <label htmlFor="s3-access-key" className="text-[11px] text-slate-400">
                Access Key ID
              </label>
              <input
                id="s3-access-key"
                type="text"
                value={settings.s3_access_key}
                onChange={(e) => onUpdateSettings({ s3_access_key: e.target.value })}
                placeholder="bunkai-nas-key"
                className="pro-input w-full h-8 px-2.5 text-[12px] font-mono"
              />
            </div>

            <div className="space-y-1">
              <label htmlFor="s3-secret-key" className="text-[11px] text-slate-400">
                Secret Access Key
              </label>
              <div className="flex items-center gap-1.5">
                <input
                  id="s3-secret-key"
                  type={showSecret ? "text" : "password"}
                  value={settings.s3_secret_key}
                  onChange={(e) => onUpdateSettings({ s3_secret_key: e.target.value })}
                  placeholder="••••••••••••"
                  className="pro-input flex-1 h-8 px-2.5 text-[12px] font-mono"
                />
                <button
                  type="button"
                  aria-label={showSecret ? "Hide Secret Key" : "Show Secret Key"}
                  onClick={() => setShowSecret((v) => !v)}
                  className="h-8 w-8 rounded-lg border border-white/[0.08] bg-white/[0.03] hover:bg-white/[0.08] text-slate-300 flex items-center justify-center cursor-pointer"
                >
                  {showSecret ? <EyeOff className="w-3.5 h-3.5" /> : <Eye className="w-3.5 h-3.5" />}
                </button>
              </div>
            </div>

            <div className="space-y-1">
              <label htmlFor="s3-region" className="text-[11px] text-slate-400">
                Region
              </label>
              <input
                id="s3-region"
                type="text"
                value={settings.s3_region}
                onChange={(e) => onUpdateSettings({ s3_region: e.target.value })}
                placeholder="auto"
                className="pro-input w-full h-8 px-2.5 text-[12px] font-mono"
              />
            </div>

            <div className="space-y-1">
              <label htmlFor="s3-public-base" className="text-[11px] text-slate-400">
                Public Base URL (CDN)
              </label>
              <input
                id="s3-public-base"
                type="text"
                value={settings.s3_public_base_url}
                onChange={(e) => onUpdateSettings({ s3_public_base_url: e.target.value })}
                placeholder="https://cdn.example.com"
                className="pro-input w-full h-8 px-2.5 text-[12px] font-mono"
              />
            </div>
          </div>

          {/* Private Vault Bucket Isolation (Stealth v2) */}
          <div className="p-3 rounded-xl bg-emerald-500/[0.05] border border-emerald-400/20 space-y-2">
            <div className="flex items-center justify-between gap-2 flex-wrap">
              <label htmlFor="s3-vault-bucket" className="text-[11.5px] font-semibold text-emerald-200">
                Private Vault Bucket (key.bin + vault.bin) — Recommended for Stealth v2
              </label>
              {!(settings.s3_vault_bucket || "").trim() && (
                <label className="flex items-center gap-1.5 text-[11px] text-amber-200 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={Boolean(settings.s3_exclude_secrets_from_public)}
                    onChange={(e) =>
                      onUpdateSettings({ s3_exclude_secrets_from_public: e.target.checked })
                    }
                    className="accent-amber-400 w-3.5 h-3.5"
                  />
                  Exclude key.bin / vault.bin from public bucket
                </label>
              )}
            </div>
            <input
              id="s3-vault-bucket"
              type="text"
              value={settings.s3_vault_bucket ?? ""}
              onChange={(e) => onUpdateSettings({ s3_vault_bucket: e.target.value })}
              placeholder="e.g. vod-vault-private (leave blank to upload single bucket)"
              className="pro-input w-full h-8 px-2.5 text-[12px] font-mono"
            />
            <div className="text-[10.5px] text-slate-400">
              When specified, <code className="text-emerald-200">key.bin</code> and{" "}
              <code className="text-emerald-200">vault.bin</code> are routed strictly to this private bucket (no public CORS applied) and never uploaded to your public CDN bucket.
            </div>
          </div>

          <div className="flex items-center justify-between gap-3 flex-wrap pt-1 border-t border-white/[0.06]">
            <label className="flex items-center gap-2 text-[11.5px] text-slate-300 cursor-pointer">
              <input
                type="checkbox"
                checked={settings.s3_path_style}
                onChange={(e) => onUpdateSettings({ s3_path_style: e.target.checked })}
                className="accent-cyan-400 w-3.5 h-3.5"
              />
              Path-Style URL (SeaweedFS / MinIO)
            </label>
            <label className="flex items-center gap-2 text-[11.5px] text-emerald-200 cursor-pointer">
              <input
                type="checkbox"
                checked={settings.s3_skip_existing ?? true}
                onChange={(e) => onUpdateSettings({ s3_skip_existing: e.target.checked })}
                className="accent-emerald-400 w-3.5 h-3.5"
              />
              Smart Resume (Skip existing files on R2)
            </label>
            <label
              className="flex items-center gap-2 text-[11.5px] text-rose-200 cursor-pointer"
              title="ลบโฟลเดอร์ HLS ที่แปลงแล้วออกจากเครื่องถาวรเมื่ออัปโหลดสำเร็จ (ไฟล์ต้นฉบับ .mkv จะไม่ถูกลบ)"
            >
              <input
                type="checkbox"
                checked={settings.s3_delete_after_upload ?? false}
                onChange={(e) => onUpdateSettings({ s3_delete_after_upload: e.target.checked })}
                className="accent-rose-400 w-3.5 h-3.5"
              />
              <Trash2 className="w-3.5 h-3.5 text-rose-300 shrink-0" />
              ลบโฟลเดอร์ไฟล์ที่แปลงออกถาวรหลังอัปโหลดสำเร็จ
            </label>
            <label className="flex items-center gap-2 text-[11.5px] text-slate-300">
              <span>Parallel Connections</span>
              <select
                value={settings.s3_upload_concurrency ?? 64}
                onChange={(e) =>
                  onUpdateSettings({ s3_upload_concurrency: Number(e.target.value) || 64 })
                }
                className="pro-input h-7 px-2 text-[11px] font-mono"
              >
                <option value={16}>16</option>
                <option value={32}>32</option>
                <option value={64}>64 (High Speed)</option>
                <option value={96}>96 (Turbo)</option>
              </select>
            </label>
          </div>

          <div className="flex items-center gap-2.5 flex-wrap pt-1">
            <button
              type="button"
              onClick={handleTestConnection}
              disabled={testing || uploading}
              className="h-9 px-3.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.12] text-slate-100 text-[12px] font-medium flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
            >
              <PlugZap className="w-3.5 h-3.5 text-cyan-300" />
              {testing ? "Testing..." : "Test Connection"}
            </button>

            {uploading ? (
              <div className="flex items-center gap-2">
                {onTogglePauseUpload && (
                  <button
                    type="button"
                    onClick={onTogglePauseUpload}
                    className={`h-9 px-3.5 rounded-lg text-white text-[12px] font-semibold flex items-center gap-1.5 cursor-pointer ${
                      s3Paused
                        ? "bg-emerald-600 hover:bg-emerald-500"
                        : "bg-amber-600 hover:bg-amber-500"
                    }`}
                  >
                    {s3Paused ? (
                      <>
                        <Play className="w-3.5 h-3.5 fill-current" />
                        Resume Upload
                      </>
                    ) : (
                      <>
                        <Pause className="w-3.5 h-3.5" />
                        Pause Upload
                      </>
                    )}
                  </button>
                )}
                <button
                  type="button"
                  onClick={handleCancelClick}
                  className="h-9 px-4 rounded-lg bg-rose-600 hover:bg-rose-500 text-white text-[12px] font-semibold flex items-center gap-1.5 cursor-pointer"
                >
                  <Square className="w-3.5 h-3.5 fill-current" />
                  Cancel Upload
                </button>
              </div>
            ) : (
              <button
                type="button"
                onClick={handleStartUpload}
                disabled={!canUpload}
                className="h-9 px-4 rounded-lg bg-gradient-to-r from-blue-600 to-cyan-500 hover:from-blue-500 hover:to-cyan-400 disabled:from-slate-700 disabled:to-slate-700 disabled:text-slate-400 text-white text-[12px] font-semibold flex items-center gap-1.5 cursor-pointer disabled:cursor-not-allowed"
              >
                <Upload className="w-3.5 h-3.5" />
                Upload Single Folder to Bucket
              </button>
            )}

            {testResult && (
              <span
                className={`text-[11.5px] px-2.5 py-1 rounded-lg border ${
                  testResult.ok
                    ? "bg-emerald-500/15 border-emerald-400/30 text-emerald-200"
                    : "bg-rose-500/15 border-rose-400/30 text-rose-200"
                }`}
              >
                {testResult.message}
              </span>
            )}
          </div>
        </div>

        <div className="xl:col-span-5 pro-card p-4 space-y-3">
          <div className="text-[13px] font-semibold text-white">Required S3 Content-Type Headers</div>
          <div className="space-y-1.5 text-[11.5px]">
            {MIME_ROWS.map((row) => (
              <div
                key={row.ext}
                className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded bg-[#0D1018] border border-white/[0.05] font-mono"
              >
                <span className="text-cyan-300 font-semibold w-14">{row.ext}</span>
                <span className="text-slate-200 flex-1 truncate">{row.mime}</span>
                <span className="text-slate-500 text-[10px] hidden sm:inline">{row.cache}</span>
              </div>
            ))}
          </div>
        </div>
      </div>

      {/* Export Episodes Manifest & Embed Snippet */}
      <div className="pro-card p-5 space-y-4 border-blue-400/20">
        <div className="flex items-start justify-between gap-3 flex-wrap">
          <div>
            <div className="text-[13.5px] font-semibold text-white flex items-center gap-2">
              <FileJson className="w-4 h-4 text-cyan-400" />
              Export Episodes Manifest &amp; &lt;bunkai-player&gt; Embed
            </div>
            <div className="text-[11.5px] text-slate-400 mt-0.5">
              Export portable JSON metadata for external CMS / AI API ingestion, or copy the ready-to-use &lt;bunkai-player&gt; embed snippet.
            </div>
          </div>
          <div className="flex items-center gap-1.5 flex-wrap">
            {(
              [
                ["auto", `Auto (${exportEpisodes.length})`],
                ["scanned", `Scanned (${selectedScanned.length})`],
                ["batch", `Queue (${batchQueue.length})`],
                ["single", `Single (${summary?.has_master ? 1 : 0})`],
              ] as const
            ).map(([k, lbl]) => (
              <button
                key={k}
                type="button"
                onClick={() => setExportSource(k)}
                className={`h-7 px-2.5 rounded-lg text-[11px] font-medium border cursor-pointer ${
                  exportSource === k
                    ? "bg-blue-500/25 border-blue-400/45 text-blue-100"
                    : "bg-white/[0.04] border-white/[0.08] text-slate-400"
                }`}
              >
                {lbl}
              </button>
            ))}
          </div>
        </div>

        <div className="flex items-center gap-2 flex-wrap">
          <button
            type="button"
            onClick={() => void handleSaveExportJson()}
            disabled={exportEpisodes.length === 0}
            className="h-8 px-3 rounded-lg bg-blue-500/20 hover:bg-blue-500/30 border border-blue-400/35 text-blue-100 text-[11.5px] font-semibold flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
          >
            <FileJson className="w-3.5 h-3.5" />
            Save episodes.json ({exportEpisodes.length})
          </button>
          <button
            type="button"
            onClick={() => void copyText("exp-json", exportJsonText)}
            disabled={exportEpisodes.length === 0}
            className="h-8 px-3 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.1] text-slate-100 text-[11.5px] font-medium flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
          >
            <Copy className="w-3.5 h-3.5" />
            {copiedKey === "exp-json" ? "Copied JSON!" : "Copy JSON"}
          </button>
          <button
            type="button"
            onClick={() => void copyText("exp-html", playerSnippetHtml)}
            className="h-8 px-3 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.1] text-slate-100 text-[11.5px] font-medium flex items-center gap-1.5 cursor-pointer"
          >
            <Code2 className="w-3.5 h-3.5 text-cyan-300" />
            {copiedKey === "exp-html" ? "Copied HTML!" : "Copy <bunkai-player> HTML Snippet"}
          </button>
        </div>
      </div>

      {/* Published URLs */}
      {uploadSummary && (
        <div className="pro-card p-4 border-emerald-400/25 bg-emerald-500/[0.04] space-y-3">
          <div className="flex items-center justify-between gap-2 flex-wrap">
            <div className="flex items-center gap-2 text-[13px] font-semibold text-emerald-200">
              <CheckCircle2 className="w-4 h-4 text-emerald-400" />
              Published {uploadSummary.uploaded_files} files ({formatBytes(uploadSummary.uploaded_bytes)}) in{" "}
              {uploadSummary.elapsed_sec.toFixed(1)}s · {uploadSummary.avg_mbps.toFixed(1)} Mbps
            </div>
          </div>
          <div className="space-y-2">
            <PublishedRow
              label="Master M3U8 / BIN"
              url={uploadSummary.master_url}
              copied={copiedKey === "master"}
              onCopy={() => copyText("master", uploadSummary.master_url)}
            />
            <PublishedRow
              label="Metadata JSON"
              url={uploadSummary.metadata_url}
              copied={copiedKey === "meta"}
              onCopy={() => copyText("meta", uploadSummary.metadata_url)}
            />
            {uploadSummary.vault_bucket_used && (uploadSummary.vault_files_uploaded ?? 0) > 0 && (
              <div className="flex items-center gap-2 px-3 py-2 rounded-lg bg-emerald-950/50 border border-emerald-400/30 text-[11.5px]">
                <span className="text-emerald-300 w-36 shrink-0">Private Vault</span>
                <span className="font-mono text-emerald-100 flex-1 truncate">
                  {uploadSummary.vault_bucket_used} ({uploadSummary.vault_files_uploaded} secret file(s) isolated)
                </span>
              </div>
            )}
          </div>
        </div>
      )}

      {/* Generated CLI */}
      <div className="pro-card p-4 space-y-2.5">
        <div className="flex items-center justify-between">
          <span className="text-[13px] font-semibold text-white">AWS CLI / R2 Sync Commands (Optional)</span>
          <button
            onClick={() => copyText("cli", cliScript)}
            className="h-7 px-2.5 rounded-lg bg-blue-500/15 hover:bg-blue-500/25 border border-blue-400/35 text-blue-200 text-[11.5px] font-medium flex items-center gap-1.5 cursor-pointer"
          >
            <Copy className="w-3.5 h-3.5" />
            {copiedKey === "cli" ? "Copied!" : "Copy Commands"}
          </button>
        </div>
        <pre className="bg-[#0A0C12] border border-white/[0.06] rounded-lg p-3.5 text-[11.5px] leading-5 font-mono text-slate-300 overflow-x-auto select-text">
          {cliScript}
        </pre>
      </div>

      {/* One-Click Production Key Gateway Exporter */}
      <div className="pro-card p-4 space-y-3">
        <div className="flex items-center justify-between flex-wrap gap-2">
          <div>
            <div className="text-[13px] font-semibold text-white">Production Key Gateway v3 Exporter (ECDH P-256 + Private Vault)</div>
            <div className="text-[11px] text-slate-400">
              Generate hardened Cloudflare Worker (R2 binding) or Bun + Docker (AWS SigV4 vault) gateway using ECDH P-256 POST /api/session &amp; BNKW3 key wrapping.
            </div>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={handleGenerateGateway}
              className="h-8 px-3 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.1] text-slate-100 text-[11.5px] font-medium cursor-pointer"
            >
              Preview Code
            </button>
            <button
              type="button"
              onClick={handleExportGateway}
              className="h-8 px-3 rounded-lg bg-cyan-500/20 hover:bg-cyan-500/30 border border-cyan-400/40 text-cyan-100 text-[11.5px] font-semibold cursor-pointer"
            >
              Export Bundle
            </button>
          </div>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
          <div className="space-y-1">
            <label className="text-[11px] text-slate-400">Allowed Origins (comma-separated)</label>
            <input
              type="text"
              value={settings.allowed_origins}
              onChange={(e) => onUpdateSettings({ allowed_origins: e.target.value })}
              className="pro-input w-full h-8 px-2.5 text-[11.5px] font-mono"
            />
          </div>
          <div className="space-y-1">
            <label className="text-[11px] text-slate-400">Gateway Master Secret (for vault.bin)</label>
            <input
              type="text"
              value={settings.gateway_master_secret}
              onChange={(e) => onUpdateSettings({ gateway_master_secret: e.target.value })}
              className="pro-input w-full h-8 px-2.5 text-[11.5px] font-mono"
            />
          </div>
        </div>

        {gwPreview && (
          <div className="space-y-2">
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => setGwTab("cf")}
                className={`h-7 px-3 rounded-lg text-[11px] font-medium cursor-pointer border ${gwTab === "cf" ? "bg-cyan-500/20 border-cyan-400/45 text-cyan-100" : "bg-white/[0.04] border-white/[0.08] text-slate-400"}`}
              >
                Cloudflare Worker (worker.ts)
              </button>
              <button
                type="button"
                onClick={() => setGwTab("bun")}
                className={`h-7 px-3 rounded-lg text-[11px] font-medium cursor-pointer border ${gwTab === "bun" ? "bg-cyan-500/20 border-cyan-400/45 text-cyan-100" : "bg-white/[0.04] border-white/[0.08] text-slate-400"}`}
              >
                Bun + Docker (server.ts)
              </button>
              <button
                type="button"
                onClick={() => copyText("gw", gwTab === "cf" ? gwPreview.cloudflare_worker_ts : gwPreview.bun_server_ts)}
                className="ml-auto h-7 px-2.5 rounded-lg bg-white/[0.05] text-slate-200 text-[11px] cursor-pointer"
              >
                {copiedKey === "gw" ? "Copied!" : "Copy"}
              </button>
            </div>
            <pre className="bg-[#0A0C12] border border-white/[0.06] rounded-lg p-3 max-h-56 text-[10.5px] leading-4 font-mono text-slate-300 overflow-auto select-text">
              {gwTab === "cf" ? gwPreview.cloudflare_worker_ts : gwPreview.bun_server_ts}
            </pre>
          </div>
        )}
      </div>
    </div>
  );
}

function PublishedRow({
  label,
  url,
  copied,
  copyLabel = "Copy",
  onCopy,
}: {
  label: string;
  url: string;
  copied: boolean;
  copyLabel?: string;
  onCopy: () => void;
}) {
  return (
    <div className="flex items-center gap-2 px-3 py-2 rounded-lg bg-[#0A0D14] border border-white/[0.08] text-[11.5px]">
      <span className="text-slate-400 w-36 shrink-0">{label}</span>
      <span className="font-mono text-cyan-200 flex-1 truncate select-text">{url}</span>
      <button
        type="button"
        onClick={onCopy}
        className="h-6 px-2 rounded bg-white/[0.05] hover:bg-white/[0.1] text-slate-200 text-[10.5px] cursor-pointer shrink-0"
      >
        {copied ? "Copied!" : copyLabel}
      </button>
    </div>
  );
}

function CheckCard({ label, ok, detail }: { label: string; ok: boolean; detail: string }) {
  return (
    <div
      className={`p-3 rounded-xl border ${
        ok ? "bg-emerald-500/[0.07] border-emerald-400/25" : "bg-[#0D1018] border-white/[0.06]"
      }`}
    >
      <div className="flex items-center justify-between gap-2">
        <span className="text-[12px] font-semibold text-white">{label}</span>
        <CheckCircle2 className={`w-4 h-4 ${ok ? "text-emerald-400" : "text-slate-600"}`} />
      </div>
      <div className="text-[11px] text-slate-400 mt-1">{detail}</div>
    </div>
  );
}
