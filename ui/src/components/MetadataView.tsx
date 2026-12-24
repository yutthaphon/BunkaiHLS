import { ListVideo, Plus, Save, SkipForward, Trash2 } from "lucide-react";
import { useState } from "react";
import { formatDurationPrecise } from "../lib/format";
import type { ChapterInfo, MetadataInput } from "../types";

interface MetadataViewProps {
  metadata: MetadataInput;
  onChange: (next: MetadataInput) => void;
  durationSec: number;
  outputDir: string;
  onSaveToDisk: () => Promise<void>;
}

export function MetadataView({
  metadata,
  onChange,
  durationSec,
  outputDir,
  onSaveToDisk,
}: MetadataViewProps) {
  const [saving, setSaving] = useState(false);

  const addChapter = () => {
    const lastEnd =
      metadata.chapters.length > 0
        ? metadata.chapters[metadata.chapters.length - 1].end
        : 0;
    const next: ChapterInfo = {
      id: Date.now(),
      title: `Chapter ${metadata.chapters.length + 1}`,
      start: lastEnd,
      end: Math.max(lastEnd + 30, durationSec > 0 ? Math.min(durationSec, lastEnd + 60) : lastEnd + 60),
    };
    onChange({ ...metadata, chapters: [...metadata.chapters, next] });
  };

  const updateChapter = (id: number, patch: Partial<ChapterInfo>) => {
    onChange({
      ...metadata,
      chapters: metadata.chapters.map((c) => (c.id === id ? { ...c, ...patch } : c)),
    });
  };

  const removeChapter = (id: number) => {
    onChange({
      ...metadata,
      chapters: metadata.chapters.filter((c) => c.id !== id),
    });
  };

  const handleSave = async () => {
    setSaving(true);
    try {
      await onSaveToDisk();
    } finally {
      setSaving(false);
    }
  };

  const previewJson = JSON.stringify(
    {
      title: metadata.title,
      duration: durationSec,
      chapters: metadata.chapters,
      skip_intro: metadata.skip_intro,
      skip_outro: metadata.skip_outro,
    },
    null,
    2
  );

  return (
    <div className="h-full overflow-y-auto px-6 py-5 space-y-5">
      <div className="flex items-end justify-between gap-4 flex-wrap">
        <div>
          <h1 className="text-[20px] font-semibold tracking-tight text-white">
            Metadata & Chapters
          </h1>
          <p className="text-[12.5px] text-slate-400 mt-0.5">
            Edit title, chapters, and Skip Intro / Outro markers exported to <code className="text-cyan-300">metadata.json</code>.
          </p>
        </div>
        <button
          onClick={handleSave}
          disabled={!outputDir || saving}
          className="h-9 px-4 rounded-lg bg-blue-600 hover:bg-blue-500 disabled:opacity-40 text-white text-[12.5px] font-medium flex items-center gap-1.5 cursor-pointer"
        >
          <Save className="w-3.5 h-3.5" />
          {saving ? "Saving..." : "Save metadata.json"}
        </button>
      </div>

      <div className="grid grid-cols-1 xl:grid-cols-12 gap-4">
        {/* Left Editor */}
        <div className="xl:col-span-7 space-y-4">
          <div className="pro-card p-4 space-y-3">
            <label className="text-[12px] font-medium text-slate-300">Media Title</label>
            <input
              type="text"
              value={metadata.title}
              onChange={(e) => onChange({ ...metadata, title: e.target.value })}
              className="pro-input w-full h-9 px-3 text-[13px]"
              placeholder="Episode / Movie Title"
            />
          </div>

          <div className="pro-card p-4 space-y-3">
            <div className="flex items-center gap-2 text-[13px] font-semibold text-white">
              <SkipForward className="w-4 h-4 text-cyan-400" />
              Skip Intro / Outro Windows (seconds)
            </div>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
              <div className="space-y-2">
                <div className="flex items-center justify-between text-[11.5px]">
                  <span className="text-slate-300 font-medium">Skip Intro</span>
                  <button
                    onClick={() =>
                      onChange({
                        ...metadata,
                        skip_intro: metadata.skip_intro ? null : { start: 0, end: 90 },
                      })
                    }
                    className="text-cyan-400 hover:text-cyan-300 cursor-pointer"
                  >
                    {metadata.skip_intro ? "Disable" : "Enable"}
                  </button>
                </div>
                {metadata.skip_intro && (
                  <div className="grid grid-cols-2 gap-2">
                    <input
                      type="number"
                      step="0.5"
                      value={metadata.skip_intro.start}
                      onChange={(e) =>
                        onChange({
                          ...metadata,
                          skip_intro: {
                            ...metadata.skip_intro!,
                            start: Math.max(0, Number(e.target.value) || 0),
                          },
                        })
                      }
                      className="pro-input h-8 px-2.5 text-[12px] tabular-nums"
                      placeholder="Start (s)"
                    />
                    <input
                      type="number"
                      step="0.5"
                      value={metadata.skip_intro.end}
                      onChange={(e) =>
                        onChange({
                          ...metadata,
                          skip_intro: {
                            ...metadata.skip_intro!,
                            end: Math.max(0, Number(e.target.value) || 0),
                          },
                        })
                      }
                      className="pro-input h-8 px-2.5 text-[12px] tabular-nums"
                      placeholder="End (s)"
                    />
                  </div>
                )}
              </div>

              <div className="space-y-2">
                <div className="flex items-center justify-between text-[11.5px]">
                  <span className="text-slate-300 font-medium">Skip Outro</span>
                  <button
                    onClick={() =>
                      onChange({
                        ...metadata,
                        skip_outro: metadata.skip_outro
                          ? null
                          : {
                              start: Math.max(0, durationSec - 90),
                              end: durationSec || 120,
                            },
                      })
                    }
                    className="text-cyan-400 hover:text-cyan-300 cursor-pointer"
                  >
                    {metadata.skip_outro ? "Disable" : "Enable"}
                  </button>
                </div>
                {metadata.skip_outro && (
                  <div className="grid grid-cols-2 gap-2">
                    <input
                      type="number"
                      step="0.5"
                      value={metadata.skip_outro.start}
                      onChange={(e) =>
                        onChange({
                          ...metadata,
                          skip_outro: {
                            ...metadata.skip_outro!,
                            start: Math.max(0, Number(e.target.value) || 0),
                          },
                        })
                      }
                      className="pro-input h-8 px-2.5 text-[12px] tabular-nums"
                    />
                    <input
                      type="number"
                      step="0.5"
                      value={metadata.skip_outro.end}
                      onChange={(e) =>
                        onChange({
                          ...metadata,
                          skip_outro: {
                            ...metadata.skip_outro!,
                            end: Math.max(0, Number(e.target.value) || 0),
                          },
                        })
                      }
                      className="pro-input h-8 px-2.5 text-[12px] tabular-nums"
                    />
                  </div>
                )}
              </div>
            </div>
          </div>

          <div className="pro-card p-4 space-y-3">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2 text-[13px] font-semibold text-white">
                <ListVideo className="w-4 h-4 text-cyan-400" />
                Chapters ({metadata.chapters.length})
              </div>
              <button
                onClick={addChapter}
                className="h-7 px-2.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-[11.5px] text-slate-200 flex items-center gap-1 cursor-pointer"
              >
                <Plus className="w-3.5 h-3.5" />
                Add Chapter
              </button>
            </div>
            {metadata.chapters.length === 0 ? (
              <div className="text-[12px] text-slate-500 py-6 text-center border border-dashed border-white/[0.08] rounded-lg">
                No chapters defined. Probe an MKV with chapters or add manually.
              </div>
            ) : (
              <div className="space-y-2 max-h-72 overflow-y-auto pr-1">
                {metadata.chapters.map((ch) => (
                  <div
                    key={ch.id}
                    className="grid grid-cols-12 gap-2 items-center p-2 rounded-lg bg-[#10131C] border border-white/[0.06]"
                  >
                    <input
                      type="text"
                      value={ch.title}
                      onChange={(e) => updateChapter(ch.id, { title: e.target.value })}
                      className="pro-input col-span-5 h-8 px-2 text-[12px]"
                    />
                    <input
                      type="number"
                      step="0.1"
                      value={ch.start}
                      onChange={(e) => updateChapter(ch.id, { start: Number(e.target.value) || 0 })}
                      className="pro-input col-span-2 h-8 px-2 text-[11.5px] tabular-nums"
                      title="Start seconds"
                    />
                    <input
                      type="number"
                      step="0.1"
                      value={ch.end}
                      onChange={(e) => updateChapter(ch.id, { end: Number(e.target.value) || 0 })}
                      className="pro-input col-span-2 h-8 px-2 text-[11.5px] tabular-nums"
                      title="End seconds"
                    />
                    <button
                      onClick={() =>
                        onChange({
                          ...metadata,
                          skip_intro: { start: ch.start, end: ch.end },
                        })
                      }
                      className="col-span-2 h-8 px-1 rounded bg-cyan-500/10 hover:bg-cyan-500/20 text-cyan-300 text-[10.5px] font-medium cursor-pointer"
                      title={`Set Skip Intro (${formatDurationPrecise(ch.start)}–${formatDurationPrecise(ch.end)})`}
                    >
                      Set Intro
                    </button>
                    <button
                      onClick={() => removeChapter(ch.id)}
                      className="col-span-1 h-8 flex items-center justify-center text-slate-400 hover:text-rose-300 cursor-pointer"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>

        {/* Right JSON Preview */}
        <div className="xl:col-span-5 pro-card p-4 flex flex-col">
          <div className="text-[12.5px] font-semibold text-white mb-2">
            metadata.json Preview
          </div>
          <pre className="flex-1 overflow-auto bg-[#0A0C12] border border-white/[0.06] rounded-lg p-3.5 text-[11.5px] leading-5 font-mono text-cyan-200/90 select-text">
            {previewJson}
          </pre>
        </div>
      </div>
    </div>
  );
}
