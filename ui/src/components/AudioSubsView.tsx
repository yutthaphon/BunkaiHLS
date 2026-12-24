import {
  AlertTriangle,
  AudioLines,
  FilePlus2,
  Plus,
  Subtitles,
  Trash2,
} from "lucide-react";
import { channelLabel, langBadge } from "../lib/format";
import type { AudioSelection, SubtitleSelection } from "../types";

interface AudioSubsViewProps {
  audioTracks: AudioSelection[];
  onUpdateAudio: (uid: string, patch: Partial<AudioSelection>) => void;
  onRemoveAudio: (uid: string) => void;
  onAddExternalAudio: () => void;
  subTracks: SubtitleSelection[];
  onUpdateSub: (uid: string, patch: Partial<SubtitleSelection>) => void;
  onRemoveSub: (uid: string) => void;
  onAddExternalSub: () => void;
  onBulkAudioFilter: (mode: "all" | "thjaen" | "none" | "copy_aac" | "encode_aac") => void;
  onBulkSubFilter: (mode: "all" | "thjaen" | "none") => void;
}

export function AudioSubsView({
  audioTracks,
  onUpdateAudio,
  onRemoveAudio,
  onAddExternalAudio,
  subTracks,
  onUpdateSub,
  onRemoveSub,
  onAddExternalSub,
  onBulkAudioFilter,
  onBulkSubFilter,
}: AudioSubsViewProps) {
  return (
    <div className="h-full overflow-y-auto px-6 py-5 space-y-6">
      <div>
        <h1 className="text-[20px] font-semibold tracking-tight text-white">
          Audio & Subtitle Engineering
        </h1>
        <p className="text-[12.5px] text-slate-400 mt-0.5">
          Configure output codecs, channel downmixes, default flags, or attach external audio (DTS / TrueHD / FLAC / Opus / MKA / MP3) and subtitle files (SRT / ASS / SSA / VTT / TTML / SAMI / LRC / MicroDVD with Thai Windows-874 auto-decoding).
        </p>
      </div>

      {/* Audio Engineering Table */}
      <section className="pro-card p-5 space-y-4">
        <div className="flex items-center justify-between flex-wrap gap-3">
          <div className="flex items-center gap-2">
            <AudioLines className="w-4 h-4 text-cyan-400" />
            <h2 className="text-[14px] font-semibold text-white">Audio Tracks</h2>
            <span className="text-[11px] px-2 py-0.5 rounded bg-white/[0.06] text-slate-300 tabular-nums">
              {audioTracks.length}
            </span>
          </div>
          <div className="flex items-center gap-2 flex-wrap">
            {audioTracks.length > 0 && (
              <>
                <button onClick={() => onBulkAudioFilter("all")} className="h-7 px-2.5 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.08] text-[11px] text-slate-200 cursor-pointer">All</button>
                <button onClick={() => onBulkAudioFilter("thjaen")} className="h-7 px-2.5 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.08] text-[11px] text-slate-200 cursor-pointer">TH/JA/EN</button>
                <button onClick={() => onBulkAudioFilter("none")} className="h-7 px-2.5 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.08] text-[11px] text-slate-200 cursor-pointer">None</button>
                <button onClick={() => onBulkAudioFilter("copy_aac")} className="h-7 px-2.5 rounded-lg bg-emerald-500/15 hover:bg-emerald-500/25 border border-emerald-400/30 text-[11px] text-emerald-200 cursor-pointer">Copy Compatible AAC</button>
                <button onClick={() => onBulkAudioFilter("encode_aac")} className="h-7 px-2.5 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.08] text-[11px] text-slate-200 cursor-pointer">Encode AAC</button>
              </>
            )}
            <button
              onClick={onAddExternalAudio}
              className="h-8 px-3 rounded-lg bg-blue-500/15 hover:bg-blue-500/25 border border-blue-400/35 text-blue-200 text-[12px] font-medium flex items-center gap-1.5 cursor-pointer"
            >
              <Plus className="w-3.5 h-3.5" />
              Add External Audio File
            </button>
          </div>
        </div>

        {audioTracks.length === 0 ? (
          <div className="py-10 text-center text-[12.5px] text-slate-500 border border-dashed border-white/[0.08] rounded-xl">
            No audio tracks loaded yet. Probe an MKV or click “Add External Audio File”.
          </div>
        ) : (
          <div className="space-y-2.5">
            {audioTracks.map((a) => (
              <div
                key={a.uid}
                className={`p-3.5 rounded-xl border transition grid grid-cols-1 lg:grid-cols-12 gap-3 items-center ${
                  a.enabled
                    ? "bg-[#11141E] border-white/[0.09]"
                    : "bg-[#0C0F16] border-white/[0.04] opacity-60"
                }`}
              >
                <div className="lg:col-span-4 flex items-center gap-2.5 min-w-0">
                  <input
                    type="checkbox"
                    checked={a.enabled}
                    onChange={(e) => onUpdateAudio(a.uid, { enabled: e.target.checked })}
                    className="accent-cyan-400 w-4 h-4 cursor-pointer shrink-0"
                  />
                  <span
                    className={`text-[10px] px-1.5 py-0.5 rounded font-semibold shrink-0 ${
                      a.source_type === "external"
                        ? "bg-violet-500/20 text-violet-200 border border-violet-400/30"
                        : "bg-blue-500/20 text-blue-200 border border-blue-400/30"
                    }`}
                  >
                    {a.source_type === "external" ? "EXT" : "MKV"}
                  </span>
                  <div className="min-w-0 flex-1">
                    <input
                      type="text"
                      value={a.name}
                      onChange={(e) => onUpdateAudio(a.uid, { name: e.target.value })}
                      className="pro-input w-full h-8 px-2.5 text-[12.5px]"
                      placeholder="Track display name"
                    />
                    <div className="text-[10.5px] text-slate-400 mt-1 flex items-center gap-2">
                      <span>
                        Src: {a.source_codec.toUpperCase()} {channelLabel(a.source_channels)}
                      </span>
                      {a.needs_transcode && (
                        <span className="text-amber-300">· Incompatible with HLS fMP4</span>
                      )}
                    </div>
                  </div>
                </div>

                <div className="lg:col-span-2">
                  <label className="block text-[10px] text-slate-500 mb-1">Language (ISO)</label>
                  <input
                    type="text"
                    value={a.language}
                    onChange={(e) => onUpdateAudio(a.uid, { language: e.target.value.toLowerCase().slice(0, 5) })}
                    className="pro-input w-full h-8 px-2 text-[12px] font-mono uppercase"
                  />
                </div>

                <div className="lg:col-span-2">
                  <label className="block text-[10px] text-slate-500 mb-1">Target Codec</label>
                  <select
                    value={a.target_codec}
                    onChange={(e) => onUpdateAudio(a.uid, { target_codec: e.target.value })}
                    className="pro-input w-full h-8 px-2 text-[12px]"
                  >
                    <option value="aac">AAC (Universal HLS)</option>
                    <option value="eac3">E-AC-3 (Dolby Digital+)</option>
                    <option value="ac3">AC-3 (Dolby Digital)</option>
                    <option value="opus">Opus (Modern)</option>
                    <option value="flac">FLAC (Lossless)</option>
                    <option value="mp3">MP3 (Stereo)</option>
                    <option value="copy">Stream Copy</option>
                  </select>
                </div>

                <div className="lg:col-span-2 grid grid-cols-2 gap-1.5">
                  <div>
                    <label className="block text-[10px] text-slate-500 mb-1">Channels</label>
                    <select
                      value={a.target_channels}
                      onChange={(e) => {
                        const ch = Number(e.target.value);
                        onUpdateAudio(a.uid, {
                          target_channels: ch,
                          bitrate_kbps: ch >= 6 ? Math.max(a.bitrate_kbps, 384) : Math.min(a.bitrate_kbps, 256),
                        });
                      }}
                      className="pro-input w-full h-8 px-1.5 text-[11.5px]"
                    >
                      <option value={2}>2.0</option>
                      <option value={6}>5.1</option>
                    </select>
                  </div>
                  <div>
                    <label className="block text-[10px] text-slate-500 mb-1">Bitrate</label>
                    <select
                      value={a.bitrate_kbps}
                      onChange={(e) => onUpdateAudio(a.uid, { bitrate_kbps: Number(e.target.value) })}
                      className="pro-input w-full h-8 px-1.5 text-[11.5px]"
                    >
                      <option value={128}>128k</option>
                      <option value={192}>192k</option>
                      <option value={256}>256k</option>
                      <option value={384}>384k</option>
                      <option value={448}>448k</option>
                      <option value={512}>512k</option>
                    </select>
                  </div>
                </div>

                <div className="lg:col-span-2 flex items-center justify-end gap-2">
                  <button
                    onClick={() => onUpdateAudio(a.uid, { is_default: !a.is_default })}
                    className={`h-8 px-2.5 rounded-lg text-[11px] font-medium border cursor-pointer ${
                      a.is_default
                        ? "bg-emerald-500/15 border-emerald-400/35 text-emerald-200"
                        : "bg-white/[0.03] border-white/[0.07] text-slate-400 hover:text-slate-200"
                    }`}
                  >
                    {a.is_default ? "Default" : "Set Default"}
                  </button>
                  {a.source_type === "external" && (
                    <button
                      onClick={() => onRemoveAudio(a.uid)}
                      className="h-8 w-8 rounded-lg border border-white/[0.07] text-slate-400 hover:text-rose-300 hover:border-rose-400/30 flex items-center justify-center cursor-pointer"
                      title="Remove external audio"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  )}
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Subtitle Engineering Table */}
      <section className="pro-card p-5 space-y-4">
        <div className="flex items-center justify-between flex-wrap gap-3">
          <div className="flex items-center gap-2">
            <Subtitles className="w-4 h-4 text-cyan-400" />
            <h2 className="text-[14px] font-semibold text-white">Subtitle Tracks</h2>
            <span className="text-[11px] px-2 py-0.5 rounded bg-white/[0.06] text-slate-300 tabular-nums">
              {subTracks.length}
            </span>
          </div>
          <div className="flex items-center gap-2 flex-wrap">
            {subTracks.length > 0 && (
              <>
                <button onClick={() => onBulkSubFilter("all")} className="h-7 px-2.5 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.08] text-[11px] text-slate-200 cursor-pointer">All</button>
                <button onClick={() => onBulkSubFilter("thjaen")} className="h-7 px-2.5 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.08] text-[11px] text-slate-200 cursor-pointer">TH/JA/EN</button>
                <button onClick={() => onBulkSubFilter("none")} className="h-7 px-2.5 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.08] text-[11px] text-slate-200 cursor-pointer">None</button>
              </>
            )}
            <button
              onClick={onAddExternalSub}
              className="h-8 px-3 rounded-lg bg-cyan-500/15 hover:bg-cyan-500/25 border border-cyan-400/35 text-cyan-200 text-[12px] font-medium flex items-center gap-1.5 cursor-pointer"
            >
              <FilePlus2 className="w-3.5 h-3.5" />
              Add External Subtitle (.srt / .ass / .vtt / .ttml / .smi)
            </button>
          </div>
        </div>

        {subTracks.length === 0 ? (
          <div className="py-10 text-center text-[12.5px] text-slate-500 border border-dashed border-white/[0.08] rounded-xl">
            No subtitles loaded yet. Supports Thai Windows-874 (TIS-620), UTF-8, UTF-16LE/BE auto-detection!
          </div>
        ) : (
          <div className="space-y-2.5">
            {subTracks.map((s) => {
              const isImage = s.kind === "image";
              const isPgs = isImage && s.source_codec.toLowerCase().includes("pgs");
              const isUnsupportedBitmap = isImage && !isPgs;
              return (
                <div
                  key={s.uid}
                  className={`p-3.5 rounded-xl border transition grid grid-cols-1 lg:grid-cols-12 gap-3 items-center ${
                    isUnsupportedBitmap
                      ? "bg-rose-500/[0.04] border-rose-400/25 opacity-65"
                      : isPgs
                      ? "bg-amber-500/[0.05] border-amber-400/30"
                      : s.enabled
                      ? "bg-[#11141E] border-white/[0.09]"
                      : "bg-[#0C0F16] border-white/[0.04] opacity-60"
                  }`}
                >
                  <div className="lg:col-span-5 flex items-center gap-2.5 min-w-0">
                    <input
                      type="checkbox"
                      checked={s.enabled && !isUnsupportedBitmap}
                      disabled={isUnsupportedBitmap}
                      onChange={(e) => onUpdateSub(s.uid, { enabled: e.target.checked })}
                      className="accent-cyan-400 w-4 h-4 cursor-pointer disabled:cursor-not-allowed shrink-0"
                    />
                    <span
                      className={`text-[10px] px-1.5 py-0.5 rounded font-semibold shrink-0 ${
                        s.source_type === "external"
                          ? "bg-violet-500/20 text-violet-200 border border-violet-400/30"
                          : "bg-cyan-500/15 text-cyan-200 border border-cyan-400/25"
                      }`}
                    >
                      {s.source_type === "external" ? "EXT" : langBadge(s.language)}
                    </span>
                    <div className="min-w-0 flex-1">
                      <input
                        type="text"
                        value={s.name}
                        disabled={isUnsupportedBitmap}
                        onChange={(e) => onUpdateSub(s.uid, { name: e.target.value })}
                        className="pro-input w-full h-8 px-2.5 text-[12.5px] disabled:opacity-60"
                      />
                      <div className="text-[10.5px] text-slate-400 mt-1 flex items-center gap-2 flex-wrap">
                        <span>Format: {s.source_codec.toUpperCase()}</span>
                        {s.encoding_label && (
                          <span className="text-emerald-300">· {s.encoding_label}</span>
                        )}
                        {typeof s.cue_count === "number" && (
                          <span className="tabular-nums">· {s.cue_count} cues</span>
                        )}
                      </div>
                    </div>
                  </div>

                  <div className="lg:col-span-2">
                    <label className="block text-[10px] text-slate-500 mb-1">Language</label>
                    <input
                      type="text"
                      value={s.language}
                      disabled={isUnsupportedBitmap}
                      onChange={(e) => onUpdateSub(s.uid, { language: e.target.value.toLowerCase().slice(0, 5) })}
                      className="pro-input w-full h-8 px-2 text-[12px] font-mono uppercase disabled:opacity-60"
                    />
                  </div>

                  <div className="lg:col-span-5 flex items-center justify-end gap-2 flex-wrap">
                    {isUnsupportedBitmap ? (
                      <div className="flex items-center gap-1.5 text-[11.5px] text-rose-200 bg-rose-500/15 border border-rose-400/30 px-2.5 py-1.5 rounded-lg">
                        <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                        <span>Unsupported Bitmap ({s.source_codec}) — Blu-ray PGS only</span>
                      </div>
                    ) : isPgs ? (
                      <>
                        <div className="flex items-center gap-1.5 text-[11px] text-amber-200 bg-amber-500/15 border border-amber-400/35 px-2.5 py-1.5 rounded-lg">
                          <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                          <span>Blu-ray PGS Bitmap (pgs.json + PNG)</span>
                        </div>
                        <button
                          onClick={() => onUpdateSub(s.uid, { is_default: !s.is_default })}
                          className={`h-8 px-2.5 rounded-lg text-[11px] font-medium border cursor-pointer ${
                            s.is_default
                              ? "bg-emerald-500/15 border-emerald-400/35 text-emerald-200"
                              : "bg-white/[0.03] border-white/[0.07] text-slate-400"
                          }`}
                        >
                          Default
                        </button>
                      </>
                    ) : (
                      <>
                        {s.is_ass && (
                          <label className="flex items-center gap-1.5 text-[11px] text-cyan-200 bg-cyan-500/10 border border-cyan-400/25 px-2.5 py-1.5 rounded-lg cursor-pointer">
                            <input
                              type="checkbox"
                              checked={s.preserve_ass}
                              onChange={(e) =>
                                onUpdateSub(s.uid, { preserve_ass: e.target.checked })
                              }
                              className="accent-cyan-400"
                            />
                            Keep .ass for Player
                          </label>
                        )}
                        <button
                          onClick={() => onUpdateSub(s.uid, { is_default: !s.is_default })}
                          className={`h-8 px-2.5 rounded-lg text-[11px] font-medium border cursor-pointer ${
                            s.is_default
                              ? "bg-emerald-500/15 border-emerald-400/35 text-emerald-200"
                              : "bg-white/[0.03] border-white/[0.07] text-slate-400"
                          }`}
                        >
                          Default
                        </button>
                        <button
                          onClick={() => onUpdateSub(s.uid, { is_forced: !s.is_forced })}
                          className={`h-8 px-2.5 rounded-lg text-[11px] font-medium border cursor-pointer ${
                            s.is_forced
                              ? "bg-blue-500/20 border-blue-400/35 text-blue-200"
                              : "bg-white/[0.03] border-white/[0.07] text-slate-400"
                          }`}
                        >
                          Forced
                        </button>
                        {s.source_type === "external" && (
                          <button
                            onClick={() => onRemoveSub(s.uid)}
                            className="h-8 w-8 rounded-lg border border-white/[0.07] text-slate-400 hover:text-rose-300 flex items-center justify-center cursor-pointer"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                          </button>
                        )}
                      </>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </section>
    </div>
  );
}
