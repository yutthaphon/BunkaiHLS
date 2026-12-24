export type NavTab =
  | "transcode"
  | "batch"
  | "audio-subs"
  | "metadata"
  | "preview"
  | "s3"
  | "settings"
  | "about";

export type VideoCodecId = "h264" | "hevc" | "av1";
export type AbrQualityTier = "balanced" | "high" | "saver";
export type CodecBitrateMap = Record<VideoCodecId, Record<number, number>>;

export interface TrackPresetProfile {
  id: string;
  name: string;
  audio_langs: string[];
  audio_keywords: string[];
  sub_langs: string[];
  include_image_subs: boolean;
  video_codec: VideoCodecId | string;
  heights: number[];
  abr_tier?: AbrQualityTier;
  custom_bitrates?: Record<number, number>;
  stealth_mode: boolean;
  normalize_audio: boolean;
}

export interface LogoOverlayConfig {
  enabled: boolean;
  source_path: string;
  position: "top-left" | "top-right" | "bottom-left" | "bottom-right";
  opacity: number;
  size_px: number;
  href: string;
}

export interface OutputLogoMeta {
  uri: string;
  position: "top-left" | "top-right" | "bottom-left" | "bottom-right" | string;
  opacity: number;
  size_px: number;
  href?: string;
}

export interface BatchGlobalConfig {
  // Destination & Naming
  base_output_root: string;
  series_slug: string;
  subfolder_mode: "slug-ep" | "file-stem";
  auto_sync_paths: boolean;
  skip_existing_completed: boolean;

  // Video Engine & ABR Ladder
  video_codec: VideoCodecId;
  heights: number[];
  abr_tier: AbrQualityTier;
  codec_bitrates: CodecBitrateMap;
  use_nvenc: boolean;
  nvenc_preset: string;
  segment_duration: number;

  // Audio & Subtitle Rules
  audio_filter_mode: "all" | "thjaen" | "custom";
  audio_custom_langs: string;
  audio_codec_mode: "copy_aac" | "force_aac";
  normalize_audio: boolean;
  loudness_target_lufs: number;
  sub_filter_mode: "all" | "thjaen" | "custom" | "none";
  sub_custom_langs: string;
  include_image_subs: boolean;
  preserve_ass: boolean;

  // Security, Processing & Branding
  security_mode: "stealth_v2" | "aes128" | "none";
  aes128_key_url: string;
  hdr_to_sdr: boolean;
  generate_thumbnails: boolean;
  generate_poster: boolean;
  logo_overlay: LogoOverlayConfig;
  forensic_watermark: string;

  // Post-Transcode Delivery
  auto_upload: boolean;
  auto_cleanup: boolean;
}

export interface BatchItemOverrides {
  enabled: boolean;
  video_codec?: VideoCodecId;
  heights?: number[];
  abr_tier?: AbrQualityTier;
  custom_bitrates?: Record<number, number>;
  stealth_mode?: boolean;
  normalize_audio?: boolean;
  enabled_audio_streams?: number[];
  enabled_sub_streams?: number[];
  skip_intro?: TimeRange | null;
  skip_outro?: TimeRange | null;
}

export type BatchUploadState =
  | "idle"
  | "upload_queued"
  | "uploading"
  | "uploaded"
  | "upload_error";

export interface BatchQueueItem {
  id: string;
  input_path: string;
  file_name: string;
  output_dir: string;
  s3_prefix: string;
  episode_number: number;
  episode_title: string;
  episode_title_en?: string | null;
  catalog_matched?: boolean;
  overrides?: BatchItemOverrides;
  probed?: ProbeResult | null;
  status:
    | "queued"
    | "probing"
    | "transcoding"
    | "paused"
    | "stopped"
    | "uploading"
    | "cleaning"
    | "done"
    | "error";
  progress_pct: number;
  detail: string;
  upload_status?: BatchUploadState;
  upload_pct?: number;
  upload_detail?: string;
  local_cleaned?: boolean;
  freed_bytes?: number;
}

export interface ScannedBatchVideo {
  input_path: string;
  file_name: string;
  file_size_bytes: number;
  episode_number: number;
  episode_title: string;
  episode_title_en: string | null;
  s3_prefix: string;
  output_dir: string;
  catalog_matched: boolean;
  already_completed?: boolean;
}

export interface TranscodedHlsEntry {
  folder_path: string;
  folder_name: string;
  episode_number: number;
  title: string;
  stream_prefix: string;
  stream_mode: "stealth" | "standard" | string;
  is_stealth: boolean;
  has_vault_v2: boolean;
  duration_sec: number | null;
  resolutions: string;
  video_codec: string;
  audio_count: number;
  subtitle_count: number;
  total_files: number;
  total_bytes: number;
  has_poster?: boolean;
}

export interface ExportEpisodeItem {
  episodeNumber: number;
  title: string;
  titleEn?: string | null;
  streamPrefix: string;
  streamMode: "stealth" | "standard" | "direct";
  posterUrl?: string | null;
  durationSec?: number | null;
  resolutions?: string | null;
  videoCodec?: string | null;
  audioCount?: number | null;
  subtitleCount?: number | null;
  isPublished: number;
}

export interface GatewayExportConfig {
  s3_base_url: string;
  allowed_origins: string;
  gateway_secret: string;
  token_ttl_sec: number;
  worker_name: string;
  vault_bucket_name?: string;
  ticket_header?: string;
}

export interface GatewayBundlePreview {
  cloudflare_worker_ts: string;
  cloudflare_wrangler_toml: string;
  bun_server_ts: string;
  bun_dockerfile: string;
  env_example: string;
}

export interface AppSettings {
  ffmpeg_path: string;
  ffprobe_path: string;
  default_video_codec: "h264" | "hevc" | "av1" | string;
  default_nvenc_preset: string;
  segment_duration_sec: number;
  preserve_original_ass: boolean;
  s3_bucket: string;
  s3_prefix: string;
  s3_region: string;
  s3_endpoint: string;
  s3_access_key: string;
  s3_secret_key: string;
  s3_path_style: boolean;
  s3_public_base_url: string;
  s3_vault_bucket?: string;
  s3_exclude_secrets_from_public?: boolean;
  s3_delete_after_upload?: boolean;
  s3_upload_concurrency?: number;
  s3_skip_existing?: boolean;
  gateway_master_secret: string;
  allowed_origins: string;
  auto_check_updates?: boolean;
  skipped_update_version?: string | null;
  track_presets: TrackPresetProfile[];
}

export interface AppAboutInfo {
  product_name: string;
  version: string;
  author: string;
  copyright: string;
  license: string;
  license_text: string;
  repository_url: string;
  website_url: string;
  releases_url: string;
  author_url: string;
  rust_edition: string;
  tauri_version: string;
  arch: string;
}

export interface UpdateCheckResult {
  current_version: string;
  latest_version: string | null;
  update_available: boolean;
  release_name: string | null;
  release_notes: string | null;
  release_url: string;
  download_url: string | null;
  sha256_url?: string | null;
  asset_name: string | null;
  asset_size_bytes: number | null;
  published_at: string | null;
  checked_at_unix: number;
  error: string | null;
}

export interface UpdateInstallProgress {
  stage: string;
  percent: number;
  downloaded_bytes: number;
  total_bytes: number;
  sha256_verified: boolean;
  message: string;
}

export interface S3TargetConfig {
  endpoint: string;
  region: string;
  bucket: string;
  prefix: string;
  access_key: string;
  secret_key: string;
  path_style: boolean;
  public_base_url: string;
  vault_bucket?: string | null;
  exclude_secrets_from_public?: boolean;
  auto_create_bucket?: boolean;
  concurrency?: number;
  skip_existing?: boolean;
  skip_bucket_init?: boolean;
  allowed_origins?: string;
}

export interface S3ConnectionTestResult {
  ok: boolean;
  status_code: number;
  bucket_exists: boolean;
  bucket_created: boolean;
  cors_applied: boolean;
  latency_ms: number;
  bucket_url: string;
  message: string;
}

export interface S3UploadProgressEvent {
  stage: string;
  status: string;
  percent: number;
  uploaded_files: number;
  skipped_files?: number;
  total_files: number;
  uploaded_bytes: number;
  total_bytes: number;
  speed_mbps: number;
  eta_sec: number;
  current_key: string;
}

export interface S3UploadSummary {
  uploaded_files: number;
  skipped_files?: number;
  uploaded_bytes: number;
  elapsed_sec: number;
  avg_mbps: number;
  bucket_base_url: string;
  master_url: string;
  metadata_url: string;
  vault_files_uploaded?: number;
  vault_bucket_used?: string | null;
}

export interface ToolchainStatus {
  ffmpeg_resolved: string;
  ffmpeg_ok: boolean;
  ffmpeg_version: string;
  ffprobe_resolved: string;
  ffprobe_ok: boolean;
  ffprobe_version: string;
  has_h264_nvenc: boolean;
  has_hevc_nvenc: boolean;
  has_av1_nvenc: boolean;
  has_libsvtav1?: boolean;
  has_webp?: boolean;
  has_scale_cuda: boolean;
  has_zscale?: boolean;
  has_tonemap?: boolean;
  has_loudnorm?: boolean;
  has_libx264: boolean;
  has_libx265: boolean;
}

export interface GpuStats {
  available: boolean;
  name: string;
  vram_used_mb: number;
  vram_total_mb: number;
  gpu_util_percent: number;
  enc_util_percent: number;
  temp_c: number;
  driver_version: string;
}

export interface VideoStreamInfo {
  stream_index: number;
  video_ordinal: number;
  codec_name: string;
  profile: string;
  width: number;
  height: number;
  fps: number;
  pix_fmt: string;
  bit_depth: number;
  bitrate_bps: number | null;
  hwdecode_compatible: boolean;
  color_transfer?: string;
  color_primaries?: string;
  color_space?: string;
  is_hdr?: boolean;
}

export interface AudioTrackInfo {
  stream_index: number;
  audio_ordinal: number;
  codec_name: string;
  language: string;
  title: string;
  channels: number;
  channel_layout: string;
  sample_rate: number;
  bitrate_bps: number | null;
  is_default: boolean;
  needs_transcode: boolean;
  recommended_codec: string;
  recommended_channels: number;
  recommended_bitrate_kbps: number;
}

export interface SubtitleTrackInfo {
  stream_index: number;
  subtitle_ordinal: number;
  codec_name: string;
  language: string;
  title: string;
  is_default: boolean;
  is_forced: boolean;
  kind: "text" | "image" | string;
  is_ass: boolean;
}

export interface ChapterInfo {
  id: number;
  title: string;
  start: number;
  end: number;
}

export interface TimeRange {
  start: number;
  end: number;
}

export interface FontAttachmentInfo {
  stream_index: number;
  file_name: string;
  mime_type: string;
}

export interface ProbeResult {
  path: string;
  file_name: string;
  file_size_bytes: number;
  duration_sec: number;
  container_format: string;
  title: string;
  video: VideoStreamInfo;
  audio_tracks: AudioTrackInfo[];
  subtitle_tracks: SubtitleTrackInfo[];
  attachments?: FontAttachmentInfo[];
  chapters: ChapterInfo[];
  skip_intro: TimeRange | null;
  skip_outro: TimeRange | null;
}

export interface ExternalAudioTrackInfo {
  path: string;
  file_name: string;
  codec_name: string;
  channels: number;
  sample_rate: number;
  duration_sec: number;
  bitrate_bps: number | null;
  browser_native: boolean;
  language_guess: string;
}

export interface ExternalSubtitlePayload {
  file_name: string;
  path: string;
  detected_format: string;
  detected_encoding: string;
  language_guess: string;
  cue_count: number;
  vtt_content: string;
  ass_content: string | null;
}

export interface ResolutionTarget {
  label: string;
  height: number;
  bitrate_kbps: number;
  maxrate_kbps: number;
  bufsize_kbps: number;
}

export interface AudioSelection {
  uid: string;
  enabled: boolean;
  source_type: "embedded" | "external";
  stream_index: number | null;
  audio_ordinal: number | null;
  source_path: string | null;
  source_codec: string;
  source_channels: number;
  needs_transcode: boolean;
  name: string;
  language: string;
  is_default: boolean;
  target_codec: string;
  target_channels: number;
  bitrate_kbps: number;
}

export interface SubtitleSelection {
  uid: string;
  enabled: boolean;
  source_type: "embedded" | "external";
  stream_index: number | null;
  source_path: string | null;
  source_codec: string;
  encoding_label?: string;
  cue_count?: number;
  name: string;
  language: string;
  is_default: boolean;
  is_forced: boolean;
  is_ass: boolean;
  preserve_ass: boolean;
  kind: "text" | "image";
}

export interface MetadataInput {
  title: string;
  chapters: ChapterInfo[];
  skip_intro: TimeRange | null;
  skip_outro: TimeRange | null;
}

export interface TranscodeConfig {
  input_path: string;
  output_dir: string;
  resolutions: ResolutionTarget[];
  video_codec: string;
  use_nvenc: boolean;
  nvenc_preset: string;
  segment_duration: number;
  audio_tracks: Omit<AudioSelection, "uid" | "source_codec" | "source_channels" | "needs_transcode">[];
  subtitle_tracks: Omit<SubtitleSelection, "uid" | "source_codec" | "encoding_label" | "cue_count">[];
  metadata_override: MetadataInput;
  clip_start_sec?: number | null;
  clip_duration_sec?: number | null;
  generate_thumbnails?: boolean;
  generate_poster?: boolean;
  extract_fonts?: boolean;
  hdr_to_sdr?: boolean;
  normalize_audio?: boolean;
  loudness_target_lufs?: number;
  encrypt_aes128?: boolean;
  aes128_key_url?: string;
  stealth_mode?: boolean;
  dynamic_stealth_secret?: boolean;
  logo_overlay?: LogoOverlayConfig | null;
  forensic_watermark?: string;
}

export interface TranscodeProgressEvent {
  status: string;
  percent: number;
  speed: string;
  fps: number;
  eta_sec: number;
  current_time_sec: number;
  total_duration_sec: number;
  encoder_label: string;
  bitrate: string;
}

export interface TranscodeCompleteSummary {
  output_dir: string;
  master_playlist: string;
  metadata_path: string;
  encoder_used: string;
  video_count: number;
  audio_count: number;
  subtitle_count: number;
}

export interface PreviewServerInfo {
  port: number;
  base_url: string;
  master_url: string;
  metadata_url: string;
  has_master: boolean;
  has_metadata: boolean;
}

export interface PlayerAudioBridgeResult {
  id: string;
  url: string;
  source_codec: string;
  transcoded: boolean;
  file_name: string;
}

export interface HlsMetadataJson {
  title: string;
  duration: number;
  fps?: number;
  video_codec: string;
  encoder_used: string;
  segment_duration: number;
  resolutions: {
    id: string;
    label: string;
    width: number;
    height: number;
    bitrate_kbps: number;
    codec: string;
    playlist: string;
  }[];
  audio_tracks: {
    id: string;
    name: string;
    language: string;
    codec: string;
    channels: number;
    bitrate_kbps: number;
    is_default: boolean;
    playlist: string;
  }[];
  subtitle_tracks: {
    id: string;
    name: string;
    language: string;
    format: string;
    is_default: boolean;
    is_forced: boolean;
    uri: string;
    playlist: string;
    ass_uri?: string;
    pgs_uri?: string;
  }[];
  chapters: ChapterInfo[];
  skip_intro?: TimeRange;
  skip_outro?: TimeRange;
  thumbnails_vtt?: string;
  fonts?: {
    file_name: string;
    family: string;
    uri: string;
    mime_type: string;
  }[];
  encrypted_aes128?: boolean;
  stealth_mode?: boolean;
  dynamic_stealth_v2?: boolean;
  poster?: string;
  logo_overlay?: OutputLogoMeta;
  forensic_watermark?: string;
}

export interface HlsFolderSummary {
  path: string;
  total_files: number;
  total_bytes: number;
  has_master: boolean;
  has_metadata: boolean;
  video_streams: string[];
  audio_streams: string[];
  subtitle_dirs: string[];
}

function makeTarget(label: string, height: number, bitrate_kbps: number): ResolutionTarget {
  return {
    label,
    height,
    bitrate_kbps,
    maxrate_kbps: Math.round(bitrate_kbps * 1.25),
    bufsize_kbps: bitrate_kbps * 2,
  };
}

export const ENCODER_ABR_META: Record<
  VideoCodecId,
  { name: string; bitDepth: string; efficiencyHint: string }
> = {
  h264: {
    name: "H.264 / AVC",
    bitDepth: "8-bit",
    efficiencyHint: "Universal · Baseline 1.00×",
  },
  hevc: {
    name: "HEVC / H.265",
    bitDepth: "10-bit",
    efficiencyHint: "~33% smaller vs H.264",
  },
  av1: {
    name: "AV1",
    bitDepth: "10-bit",
    efficiencyHint: "~47% smaller · Ideal for 4K Anime & R2",
  },
};

export const ABR_TIER_LABELS: Record<AbrQualityTier, { label: string; hint: string }> = {
  balanced: { label: "Balanced", hint: "Recommended" },
  high: { label: "High / Master", hint: "Archival sharpness" },
  saver: { label: "R2 Saver", hint: "Lower egress/storage" },
};

export const ENCODER_ABR_PROFILES: Record<
  VideoCodecId,
  Record<AbrQualityTier, ResolutionTarget[]>
> = {
  h264: {
    balanced: [
      makeTarget("4K 2160p", 2160, 14000),
      makeTarget("1080p", 1080, 5000),
      makeTarget("720p", 720, 2800),
      makeTarget("480p", 480, 1400),
    ],
    high: [
      makeTarget("4K 2160p", 2160, 18000),
      makeTarget("1080p", 1080, 6800),
      makeTarget("720p", 720, 3600),
      makeTarget("480p", 480, 1800),
    ],
    saver: [
      makeTarget("4K 2160p", 2160, 10500),
      makeTarget("1080p", 1080, 3800),
      makeTarget("720p", 720, 2100),
      makeTarget("480p", 480, 1050),
    ],
  },
  hevc: {
    balanced: [
      makeTarget("4K 2160p", 2160, 9500),
      makeTarget("1080p", 1080, 3400),
      makeTarget("720p", 720, 1900),
      makeTarget("480p", 480, 950),
    ],
    high: [
      makeTarget("4K 2160p", 2160, 12500),
      makeTarget("1080p", 1080, 4500),
      makeTarget("720p", 720, 2500),
      makeTarget("480p", 480, 1250),
    ],
    saver: [
      makeTarget("4K 2160p", 2160, 7200),
      makeTarget("1080p", 1080, 2600),
      makeTarget("720p", 720, 1450),
      makeTarget("480p", 480, 720),
    ],
  },
  av1: {
    balanced: [
      makeTarget("4K 2160p", 2160, 7500),
      makeTarget("1080p", 1080, 2700),
      makeTarget("720p", 720, 1500),
      makeTarget("480p", 480, 750),
    ],
    high: [
      makeTarget("4K 2160p", 2160, 9800),
      makeTarget("1080p", 1080, 3500),
      makeTarget("720p", 720, 1950),
      makeTarget("480p", 480, 980),
    ],
    saver: [
      makeTarget("4K 2160p", 2160, 5500),
      makeTarget("1080p", 1080, 2000),
      makeTarget("720p", 720, 1150),
      makeTarget("480p", 480, 580),
    ],
  },
};

export function normalizeVideoCodec(c?: string): VideoCodecId {
  if (c === "hevc") return "hevc";
  if (c === "av1") return "av1";
  return "h264";
}

export function getEncoderAbrPresets(
  codec?: string,
  tier: AbrQualityTier = "balanced"
): ResolutionTarget[] {
  return ENCODER_ABR_PROFILES[normalizeVideoCodec(codec)][tier];
}

export function resolveEncoderResolutionTargets(
  codec: string | undefined,
  heights: number[],
  customForCodec?: Record<number, number>,
  tier: AbrQualityTier = "balanced"
): ResolutionTarget[] {
  const presets = getEncoderAbrPresets(codec, tier);
  return presets
    .filter((r) => heights.includes(r.height))
    .map((r) => {
      const custom = customForCodec?.[r.height];
      const br = custom && custom >= 300 ? Math.round(custom) : r.bitrate_kbps;
      return {
        ...r,
        bitrate_kbps: br,
        maxrate_kbps: Math.round(br * 1.25),
        bufsize_kbps: br * 2,
      };
    });
}

export function estimateEpisodeSizeMb(
  targets: ResolutionTarget[],
  durationSec = 1440,
  audioTracksCount = 2
): number {
  const videoKbps = targets.reduce((sum, r) => sum + (r.bitrate_kbps || 0), 0);
  const audioKbps = Math.max(0, audioTracksCount) * 192;
  const totalKbps = videoKbps + audioKbps;
  return Math.round((totalKbps * Math.max(1, durationSec)) / 8 / 1024);
}

export const RESOLUTION_PRESETS: ResolutionTarget[] = ENCODER_ABR_PROFILES.h264.balanced;
