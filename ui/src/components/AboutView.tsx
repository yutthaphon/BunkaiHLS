import {
  AlertCircle,
  Check,
  CheckCircle2,
  Code2,
  Copy,
  Download,
  ExternalLink,
  EyeOff,
  Globe,
  Layers,
  RefreshCw,
  Scale,
  Sparkles,
  Tag,
  User,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { AppAboutInfo, UpdateCheckResult, UpdateInstallProgress } from "../types";

interface AboutViewProps {
  about: AppAboutInfo | null;
  updateStatus: UpdateCheckResult | null;
  isCheckingUpdate: boolean;
  isInstallingUpdate?: boolean;
  installProgress?: UpdateInstallProgress | null;
  isBusy?: boolean;
  autoCheckUpdates: boolean;
  skippedVersion?: string | null;
  onCheckForUpdates: () => void;
  onInstallUpdate?: () => void;
  onToggleAutoCheck: (enabled: boolean) => void;
  onSkipVersion?: (version: string) => void;
  onOpenUrl: (url: string) => void;
}

const FALLBACK_MIT_LICENSE = `MIT License

Copyright (c) 2026 Yutthaphon Inchaiya

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.`;

const FALLBACK_ABOUT: AppAboutInfo = {
  product_name: "BunkaiHLS Studio",
  version: "1.3.0",
  author: "Yutthaphon Inchaiya",
  copyright: "Copyright (c) 2026 Yutthaphon Inchaiya",
  license: "MIT License",
  license_text: FALLBACK_MIT_LICENSE,
  repository_url: "https://github.com/yutthaphon/BunkaiHLS",
  website_url: "https://yutthaphon.github.io/BunkaiHLS/",
  releases_url: "https://github.com/yutthaphon/BunkaiHLS/releases",
  author_url: "https://github.com/yutthaphon",
  rust_edition: "Rust 2024",
  tauri_version: "2.13",
  arch: "x86_64",
};

const OPEN_SOURCE_CREDITS: { name: string; license: string; role: string }[] = [
  {
    name: "Tauri v2",
    license: "MIT / Apache-2.0",
    role: "Native Windows 11 Desktop Shell & Standalone WebView2 Bundle",
  },
  {
    name: "FFmpeg / FFprobe",
    license: "LGPL / GPL (External)",
    role: "NVENC/CUDA fMP4 HLS ABR Transcoding, Audio & Subtitle Demuxing",
  },
  {
    name: "hls.js",
    license: "Apache-2.0",
    role: "Integrated Live Preview Player & Multi-Track ABR Switching",
  },
  {
    name: "Axum & Tokio",
    license: "MIT",
    role: "Async Subprocess Engine & Local Preview HTTP Range Server",
  },
  {
    name: "reqwest & serde",
    license: "MIT / Apache-2.0",
    role: "S3/R2 SigV4 Uploader, GitHub Release Updater & JSON Schema",
  },
  {
    name: "React 19, Vite & Lucide",
    license: "MIT / ISC",
    role: "Modern Dark Studio UI, State Management & Vector Iconography",
  },
];

function formatSizeMb(bytes: number | null | undefined): string {
  if (!bytes || bytes <= 0) return "";
  return ` (${(bytes / (1024 * 1024)).toFixed(2)} MB)`;
}

function formatCheckedAt(unixSecs: number | undefined): string | null {
  if (!unixSecs) return null;
  try {
    return new Date(unixSecs * 1000).toLocaleString();
  } catch {
    return null;
  }
}

export function AboutView({
  about,
  updateStatus,
  isCheckingUpdate,
  isInstallingUpdate = false,
  installProgress = null,
  isBusy = false,
  autoCheckUpdates,
  skippedVersion = null,
  onCheckForUpdates,
  onInstallUpdate,
  onToggleAutoCheck,
  onSkipVersion,
  onOpenUrl,
}: AboutViewProps) {
  const info = about ?? FALLBACK_ABOUT;
  const [copiedKey, setCopiedKey] = useState<"version" | "license" | null>(null);
  const copyTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  const copyText = (key: "version" | "license", text: string) => {
    navigator.clipboard
      ?.writeText(text)
      .then(() => {
        setCopiedKey(key);
        if (copyTimerRef.current !== null) {
          window.clearTimeout(copyTimerRef.current);
        }
        copyTimerRef.current = window.setTimeout(() => {
          copyTimerRef.current = null;
          setCopiedKey((cur) => (cur === key ? null : cur));
        }, 1800);
      })
      .catch(() => {});
  };

  const isSkipped =
    Boolean(updateStatus?.update_available) &&
    Boolean(updateStatus?.latest_version) &&
    skippedVersion === updateStatus?.latest_version;

  return (
    <div className="h-full overflow-y-auto px-6 py-5 space-y-4">
      {/* 1. Studio Nameplate Hero */}
      <section className="pro-card p-5">
        <div className="flex flex-col lg:flex-row lg:items-center lg:justify-between gap-4">
          <div className="flex items-start gap-4 min-w-0">
            <div className="w-14 h-14 shrink-0 rounded-2xl bg-gradient-to-br from-blue-500/25 via-cyan-500/20 to-indigo-500/25 border border-cyan-400/35 flex items-center justify-center shadow-[0_0_24px_-8px_rgba(6,182,212,0.55)]">
              <Layers className="w-7 h-7 text-cyan-300" />
            </div>
            <div className="min-w-0">
              <div className="flex items-center gap-2 flex-wrap">
                <h1 className="text-[20px] font-bold tracking-tight text-white">
                  {info.product_name}
                </h1>
                <span className="text-[11px] font-mono font-semibold px-2 py-0.5 rounded-full bg-amber-500/15 border border-amber-400/30 text-amber-200">
                  v{info.version}
                </span>
                <span className="text-[11px] font-mono font-semibold px-2 py-0.5 rounded-full bg-emerald-500/15 border border-emerald-400/30 text-emerald-200">
                  {info.license}
                </span>
                <span className="text-[11px] font-mono font-semibold px-2 py-0.5 rounded-full bg-cyan-500/15 border border-cyan-400/30 text-cyan-200">
                  {info.arch.toUpperCase()}
                </span>
              </div>
              <p className="text-[12.5px] text-slate-400 mt-1.5 leading-relaxed max-w-3xl">
                Native Windows 11 NVENC Demuxed fMP4 HLS &amp; Multi-Track Studio — AV1 / HEVC / H.264
                ABR encoding, multi-audio &amp; ASS/PGS subtitle extraction, Stealth Anti-IDM packaging,
                live preview player, and concurrent S3 / Cloudflare R2 publishing.
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={() => onOpenUrl(info.repository_url)}
              className="h-8 px-3 rounded-lg bg-blue-600 hover:bg-blue-500 text-white text-[12px] font-medium flex items-center gap-1.5 cursor-pointer"
              title="Open source repository on GitHub"
            >
              <Code2 className="w-3.5 h-3.5" />
              GitHub Repo
              <ExternalLink className="w-3 h-3 opacity-80" />
            </button>
            <button
              type="button"
              onClick={() => onOpenUrl(info.website_url)}
              className="h-8 px-3 rounded-lg bg-white/[0.05] hover:bg-white/[0.09] border border-white/[0.09] text-slate-200 text-[12px] font-medium flex items-center gap-1.5 cursor-pointer"
              title="Open official BunkaiHLS documentation site"
            >
              <Globe className="w-3.5 h-3.5" />
              Website
              <ExternalLink className="w-3 h-3 opacity-70" />
            </button>
            <button
              type="button"
              onClick={() => onOpenUrl(info.releases_url)}
              className="h-8 px-3 rounded-lg bg-white/[0.05] hover:bg-white/[0.09] border border-white/[0.09] text-slate-200 text-[12px] font-medium flex items-center gap-1.5 cursor-pointer"
              title="View GitHub Releases and changelog"
            >
              <Tag className="w-3.5 h-3.5" />
              Releases
              <ExternalLink className="w-3 h-3 opacity-70" />
            </button>
          </div>
        </div>
      </section>

      {/* 2. Software Update Checker Panel */}
      <section className="pro-card p-5 space-y-3.5">
        <div className="flex items-center justify-between gap-3 flex-wrap">
          <div className="flex items-center gap-2">
            <Sparkles className="w-4 h-4 text-emerald-400" />
            <h2 className="text-[14px] font-semibold text-white">
              Software Updates (GitHub Releases)
            </h2>
          </div>

          <div className="flex items-center gap-3 flex-wrap">
            <label className="inline-flex items-center gap-2 text-[12px] text-slate-300 cursor-pointer select-none">
              <input
                type="checkbox"
                checked={autoCheckUpdates}
                onChange={(e) => onToggleAutoCheck(e.target.checked)}
                className="accent-cyan-400"
              />
              Auto-check on startup
            </label>
            <button
              type="button"
              disabled={isCheckingUpdate}
              onClick={onCheckForUpdates}
              className="h-8 px-3 rounded-lg bg-blue-600 hover:bg-blue-500 disabled:opacity-60 disabled:cursor-not-allowed text-white text-[12px] font-medium flex items-center gap-1.5 cursor-pointer"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${isCheckingUpdate ? "animate-spin" : ""}`} />
              {isCheckingUpdate ? "Checking..." : "Check Now"}
            </button>
          </div>
        </div>

        <div className="rounded-lg bg-[#0D1018] border border-white/[0.06] divide-y divide-white/[0.05] text-[12.5px]">
          <div className="px-3.5 py-2.5 flex items-center justify-between gap-3 flex-wrap">
            <span className="text-slate-400">Version Status</span>
            <div>
              {isCheckingUpdate ? (
                <span className="text-[11px] font-mono px-2.5 py-0.5 rounded-full bg-cyan-500/15 border border-cyan-400/30 text-cyan-200">
                  Checking GitHub Releases...
                </span>
              ) : updateStatus?.error ? (
                <span className="inline-flex items-center gap-1.5 text-[11px] px-2.5 py-0.5 rounded-full bg-amber-500/15 border border-amber-400/30 text-amber-200">
                  <AlertCircle className="w-3.5 h-3.5 shrink-0" />
                  {updateStatus.error}
                </span>
              ) : updateStatus?.update_available && updateStatus.latest_version ? (
                <span className="inline-flex items-center gap-1.5 text-[11px] font-mono font-semibold px-2.5 py-0.5 rounded-full bg-emerald-500/15 border border-emerald-400/35 text-emerald-200">
                  <Download className="w-3.5 h-3.5" />
                  Update Available · v{updateStatus.latest_version}
                  {isSkipped ? " (Skipped)" : ""}
                </span>
              ) : updateStatus ? (
                <span className="inline-flex items-center gap-1.5 text-[11px] font-medium px-2.5 py-0.5 rounded-full bg-emerald-500/15 border border-emerald-400/30 text-emerald-200">
                  <CheckCircle2 className="w-3.5 h-3.5" />
                  Up to date · v{info.version}
                </span>
              ) : (
                <span className="text-[11px] font-mono px-2.5 py-0.5 rounded-full bg-white/[0.06] border border-white/[0.08] text-slate-300">
                  v{info.version} — Click Check Now to query GitHub
                </span>
              )}
            </div>
          </div>

          {updateStatus && (
            <div className="px-3.5 py-2.5 flex items-center justify-between gap-3 flex-wrap">
              <span className="text-slate-400">Installed → Latest</span>
              <div className="font-mono text-[12px] text-slate-200 flex items-center gap-2 flex-wrap">
                <span>v{updateStatus.current_version}</span>
                <span className="text-slate-500">→</span>
                <span className={updateStatus.update_available ? "text-emerald-300 font-semibold" : ""}>
                  {updateStatus.latest_version ? `v${updateStatus.latest_version}` : "—"}
                </span>
                {formatCheckedAt(updateStatus.checked_at_unix) && (
                  <span className="text-[10.5px] text-slate-500">
                    (Checked: {formatCheckedAt(updateStatus.checked_at_unix)})
                  </span>
                )}
              </div>
            </div>
          )}
        </div>

        {updateStatus?.update_available && (
          <div className="space-y-2.5 pt-1">
            <div className="flex items-center justify-between gap-3 flex-wrap">
              <div>
                <div className="text-[13px] font-semibold text-white">
                  {updateStatus.release_name ?? `BunkaiHLS v${updateStatus.latest_version}`}
                </div>
                {updateStatus.published_at && (
                  <div className="text-[11px] font-mono text-slate-400">
                    Published: {updateStatus.published_at.slice(0, 10)}
                  </div>
                )}
              </div>
              <div className="flex items-center gap-2 flex-wrap">
                {updateStatus.download_url && onInstallUpdate && (
                  <button
                    type="button"
                    disabled={isInstallingUpdate || isBusy}
                    title={isBusy ? "Finish or pause active transcode/upload jobs first" : "Download, verify SHA-256, silently install (/S), and relaunch"}
                    onClick={onInstallUpdate}
                    className="h-8 px-3 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-55 disabled:cursor-not-allowed text-white text-[12px] font-medium flex items-center gap-1.5 cursor-pointer"
                  >
                    <Download className={`w-3.5 h-3.5 ${isInstallingUpdate ? "animate-bounce" : ""}`} />
                    {isInstallingUpdate ? "Installing Update…" : "Install & Restart (SHA-256 /S)"}
                  </button>
                )}
                {updateStatus.download_url && (
                  <button
                    type="button"
                    onClick={() => onOpenUrl(updateStatus.download_url!)}
                    className="h-8 px-3 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.1] text-slate-100 text-[12px] font-medium flex items-center gap-1.5 cursor-pointer"
                  >
                    <Download className="w-3.5 h-3.5" />
                    Download Setup{formatSizeMb(updateStatus.asset_size_bytes)}
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => onOpenUrl(updateStatus.release_url)}
                  className="h-8 px-3 rounded-lg bg-white/[0.05] hover:bg-white/[0.09] border border-white/[0.09] text-slate-200 text-[12px] font-medium flex items-center gap-1.5 cursor-pointer"
                >
                  <ExternalLink className="w-3.5 h-3.5" />
                  Release Page
                </button>
                {onSkipVersion && updateStatus.latest_version && !isSkipped && (
                  <button
                    type="button"
                    onClick={() => onSkipVersion(updateStatus.latest_version!)}
                    className="h-8 px-3 rounded-lg bg-white/[0.03] hover:bg-white/[0.08] border border-white/[0.08] text-slate-400 hover:text-slate-200 text-[12px] flex items-center gap-1.5 cursor-pointer"
                  >
                    <EyeOff className="w-3.5 h-3.5" />
                    Skip v{updateStatus.latest_version}
                  </button>
                )}
              </div>
            </div>

            {installProgress && (
              <div className="rounded-lg bg-[#0D1018] border border-emerald-400/25 p-3 space-y-1.5">
                <div className="flex items-center justify-between gap-2 text-[11.5px]">
                  <span className="text-emerald-200 font-medium flex items-center gap-1.5">
                    {installProgress.sha256_verified && <CheckCircle2 className="w-3.5 h-3.5 text-emerald-300" />}
                    {installProgress.message}
                  </span>
                  <span className="font-mono text-slate-300">
                    {Math.round(installProgress.percent)}%
                    {installProgress.total_bytes > 0
                      ? ` · ${(installProgress.downloaded_bytes / (1024 * 1024)).toFixed(2)} / ${(installProgress.total_bytes / (1024 * 1024)).toFixed(2)} MB`
                      : ""}
                  </span>
                </div>
                <div className="h-1.5 rounded-full bg-white/[0.08] overflow-hidden">
                  <div
                    className="h-full bg-gradient-to-r from-cyan-400 to-emerald-400 transition-all duration-150"
                    style={{ width: `${Math.max(2, Math.min(100, installProgress.percent))}%` }}
                  />
                </div>
              </div>
            )}

            {updateStatus.release_notes && (
              <pre className="rounded-lg bg-[#0A0D14] border border-white/[0.06] p-3 text-[11.5px] font-mono text-slate-300 whitespace-pre-wrap break-words max-h-48 overflow-y-auto leading-relaxed">
                {updateStatus.release_notes.trim()}
              </pre>
            )}
          </div>
        )}
      </section>

      {/* 3. Two-Column Spec & Open-Source Credits */}
      <div className="grid grid-cols-1 xl:grid-cols-2 gap-4">
        {/* Application & Author */}
        <section className="pro-card p-5 space-y-3.5">
          <div className="flex items-center gap-2">
            <User className="w-4 h-4 text-cyan-400" />
            <h2 className="text-[14px] font-semibold text-white">Application &amp; Author</h2>
          </div>

          <div className="rounded-lg bg-[#0D1018] border border-white/[0.06] divide-y divide-white/[0.05] text-[12.5px]">
            <div className="px-3.5 py-2.5 flex items-center justify-between gap-2">
              <span className="text-slate-400">Version</span>
              <span className="font-mono text-slate-100 flex items-center gap-2">
                v{info.version}
                <button
                  type="button"
                  onClick={() =>
                    copyText(
                      "version",
                      `${info.product_name} v${info.version} (${info.rust_edition}, Tauri v${info.tauri_version}, Windows ${info.arch})`
                    )
                  }
                  className="h-6 px-2 rounded bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-[11px] text-slate-200 flex items-center gap-1 cursor-pointer"
                >
                  {copiedKey === "version" ? (
                    <Check className="w-3 h-3 text-emerald-300" />
                  ) : (
                    <Copy className="w-3 h-3" />
                  )}
                  {copiedKey === "version" ? "Copied" : "Copy"}
                </button>
              </span>
            </div>

            <div className="px-3.5 py-2.5 flex items-center justify-between gap-2">
              <span className="text-slate-400">Author</span>
              <span className="flex items-center gap-2 text-slate-100">
                <span>{info.author}</span>
                <button
                  type="button"
                  onClick={() => onOpenUrl(info.author_url)}
                  className="h-6 px-2 rounded bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-[11px] font-mono text-cyan-200 flex items-center gap-1 cursor-pointer"
                >
                  @yutthaphon
                  <ExternalLink className="w-2.5 h-2.5" />
                </button>
              </span>
            </div>

            <div className="px-3.5 py-2.5 flex items-center justify-between gap-2">
              <span className="text-slate-400">License</span>
              <span className="text-[11px] font-mono px-2 py-0.5 rounded-full bg-emerald-500/15 border border-emerald-400/30 text-emerald-200">
                {info.license}
              </span>
            </div>

            <div className="px-3.5 py-2.5 flex items-center justify-between gap-2">
              <span className="text-slate-400">Copyright</span>
              <span className="font-mono text-[11.5px] text-slate-200">{info.copyright}</span>
            </div>

            <div className="px-3.5 py-2.5 flex items-center justify-between gap-2 flex-wrap">
              <span className="text-slate-400">Runtime Stack</span>
              <span className="font-mono text-[11px] text-slate-300">
                {info.rust_edition} • Tauri v{info.tauri_version} • React 19 • WebView2 • NVENC
              </span>
            </div>
          </div>

          <p className="text-[11.5px] text-slate-400 leading-relaxed">
            Released as open-source software under the <strong className="text-slate-200">MIT License</strong>.
            Free to use, copy, modify, merge, and distribute for personal or commercial workflows,
            provided the copyright and permission notice are preserved.
          </p>
        </section>

        {/* Open-Source Credits */}
        <section className="pro-card p-5 space-y-3.5">
          <div className="flex items-center gap-2">
            <Code2 className="w-4 h-4 text-emerald-400" />
            <h2 className="text-[14px] font-semibold text-white">Open-Source Credits</h2>
          </div>

          <div className="rounded-lg bg-[#0D1018] border border-white/[0.06] divide-y divide-white/[0.05]">
            {OPEN_SOURCE_CREDITS.map((item) => (
              <div
                key={item.name}
                className="px-3.5 py-2.5 flex items-center justify-between gap-3"
              >
                <div className="min-w-0">
                  <div className="text-[12.5px] font-semibold text-slate-100">{item.name}</div>
                  <div className="text-[11px] text-slate-400">{item.role}</div>
                </div>
                <span className="text-[10.5px] font-mono px-2 py-0.5 rounded bg-white/[0.06] border border-white/[0.08] text-slate-300 shrink-0">
                  {item.license}
                </span>
              </div>
            ))}
          </div>
        </section>
      </div>

      {/* 4. Verbatim MIT License Panel */}
      <section className="pro-card p-5 space-y-3">
        <div className="flex items-center justify-between gap-3 flex-wrap">
          <div className="flex items-center gap-2">
            <Scale className="w-4 h-4 text-amber-400" />
            <h2 className="text-[14px] font-semibold text-white">
              Full License Text ({info.license})
            </h2>
          </div>
          <button
            type="button"
            onClick={() => copyText("license", info.license_text)}
            className="h-8 px-3 rounded-lg bg-white/[0.05] hover:bg-white/[0.09] border border-white/[0.09] text-slate-200 text-[12px] flex items-center gap-1.5 cursor-pointer"
          >
            {copiedKey === "license" ? (
              <Check className="w-3.5 h-3.5 text-emerald-300" />
            ) : (
              <Copy className="w-3.5 h-3.5" />
            )}
            {copiedKey === "license" ? "Copied License" : "Copy License"}
          </button>
        </div>

        <pre className="rounded-lg bg-[#0A0D14] border border-white/[0.06] p-4 text-[11.5px] font-mono text-slate-300 whitespace-pre-wrap break-words leading-relaxed">
          {info.license_text.trim()}
        </pre>
      </section>
    </div>
  );
}
