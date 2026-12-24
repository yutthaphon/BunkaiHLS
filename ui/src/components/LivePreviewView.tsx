import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import Hls from "hls.js";
import {
  AudioLines,
  Bookmark,
  Captions,
  FolderOpen,
  Gauge,
  Maximize2,
  Pause,
  Play,
  Plus,
  RefreshCw,
  SkipForward,
  Sliders,
  Volume2,
  VolumeX,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  parseAssDocument,
  parseVttCues,
  renderActiveAssCues,
  type ParsedAss,
  type SubtitleCueSimple,
} from "../lib/assRenderer";
import {
  codecNeedsBrowserBridge,
  formatDuration,
  langBadge,
} from "../lib/format";
import { createBunkaiHlsLoader } from "../lib/stealth";
import type {
  ExternalSubtitlePayload,
  HlsMetadataJson,
  PlayerAudioBridgeResult,
  PreviewServerInfo,
} from "../types";

interface LivePreviewViewProps {
  outputDir: string;
  onOutputDirChange: (dir: string) => void;
  reloadTrigger: number;
}

interface ExternalPlayerAudio {
  id: string;
  name: string;
  url: string;
  codec: string;
  transcoded: boolean;
}

interface ExternalPlayerSub {
  id: string;
  name: string;
  format: string;
  encoding: string;
  lang: string;
  cues: SubtitleCueSimple[];
  assDoc: ParsedAss | null;
}

export function LivePreviewView({
  outputDir,
  onOutputDirChange,
  reloadTrigger,
}: LivePreviewViewProps) {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const extAudioRef = useRef<HTMLAudioElement | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const hlsRef = useRef<Hls | null>(null);
  const vuCanvasRef = useRef<HTMLCanvasElement | null>(null);

  // Web Audio graph refs
  const audioCtxRef = useRef<AudioContext | null>(null);
  const gainNodeRef = useRef<GainNode | null>(null);
  const vocalFilterRef = useRef<BiquadFilterNode | null>(null);
  const delayNodeRef = useRef<DelayNode | null>(null);
  const splitterRef = useRef<ChannelSplitterNode | null>(null);
  const analyserLRef = useRef<AnalyserNode | null>(null);
  const analyserRRef = useRef<AnalyserNode | null>(null);
  const videoSourceConnectedRef = useRef(false);

  const [serverInfo, setServerInfo] = useState<PreviewServerInfo | null>(null);
  const [metadata, setMetadata] = useState<HlsMetadataJson | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  // Player state
  const [isPlaying, setIsPlaying] = useState(false);
  const [currentTime, setCurrentTime] = useState(0);
  const [duration, setDuration] = useState(0);
  const [volume, setVolume] = useState(1);
  const [muted, setMuted] = useState(false);
  const [playbackRate, setPlaybackRate] = useState(1);
  const [playerHeight, setPlayerHeight] = useState(480);
  const [videoRect, setVideoRect] = useState<{ width: number; height: number }>({
    width: 854,
    height: 480,
  });

  const recomputeVideoRect = () => {
    const c = containerRef.current;
    const v = videoRef.current;
    if (!c) return;
    const cw = c.clientWidth || 1;
    const ch = c.clientHeight || 1;
    const vw = v?.videoWidth || metadata?.resolutions?.[0]?.width || 16;
    const vh = v?.videoHeight || metadata?.resolutions?.[0]?.height || 9;
    const scale = Math.min(cw / vw, ch / vh);
    const rw = Math.max(100, Math.round(vw * scale));
    const rh = Math.max(100, Math.round(vh * scale));
    setPlayerHeight(rh);
    setVideoRect({ width: rw, height: rh });
  };

  // Quality / ABR state
  const [levels, setLevels] = useState<{ index: number; label: string; bitrate: number }[]>([]);
  const [selectedLevel, setSelectedLevel] = useState<number>(-1); // -1 = Auto
  const [activeLevelLabel, setActiveLevelLabel] = useState("Auto");
  const [bandwidthMbps, setBandwidthMbps] = useState<string>("—");

  // Audio track state (HLS + External + Bridge)
  const [hlsAudioTracks, setHlsAudioTracks] = useState<{ index: number; name: string; lang: string }[]>([]);
  const [selectedAudioKey, setSelectedAudioKey] = useState<string>("hls:0");
  const [externalAudios, setExternalAudios] = useState<ExternalPlayerAudio[]>([]);
  const [activeExternalAudio, setActiveExternalAudio] = useState<ExternalPlayerAudio | null>(null);
  const [audioBridgeLoading, setAudioBridgeLoading] = useState(false);
  const [audioBridgeStatus, setAudioBridgeStatus] = useState<string | null>(null);

  // Web Audio Studio controls
  const [gainBoost, setGainBoost] = useState(1);
  const [vocalBoost, setVocalBoost] = useState(false);
  const [audioDelayMs, setAudioDelayMs] = useState(0);

  // Subtitle state (HLS WebVTT + Sidecar ASS + External multi-format)
  const [selectedSubKey, setSelectedSubKey] = useState<string>("off");
  const [hlsSubTracks, setHlsSubTracks] = useState<{ index: number; name: string; lang: string }[]>([]);
  const [externalSubs, setExternalSubs] = useState<ExternalPlayerSub[]>([]);
  const [sidecarAssDocs, setSidecarAssDocs] = useState<Record<string, ParsedAss>>({});
  const [sidecarVttCues, setSidecarVttCues] = useState<Record<number, SubtitleCueSimple[]>>({});
  const [sidecarPgsDocs, setSidecarPgsDocs] = useState<Record<string, { manifest: { canvas_width: number; canvas_height: number; cues: { start: number; end: number; x: number; y: number; w: number; h: number; uri: string }[] }; baseUrl: string }>>({});
  const epKeyRef = useRef<string>("");
  const [subOffsetSec, setSubOffsetSec] = useState(0);
  const [subFontScale, setSubFontScale] = useState(1);
  const [subBgOpacity, setSubBgOpacity] = useState(0.62);
  const [subVerticalPct, setSubVerticalPct] = useState(7);

  const [showStudioDrawer, setShowStudioDrawer] = useState(true);
  const activeExternalAudioRef = useRef<ExternalPlayerAudio | null>(null);
  activeExternalAudioRef.current = activeExternalAudio;
  const audioDelayMsRef = useRef(0);
  audioDelayMsRef.current = audioDelayMs;

  const ensureWebAudio = () => {
    const video = videoRef.current;
    const extAudio = extAudioRef.current;
    if (!video || audioCtxRef.current) return;
    try {
      const ctx = new AudioContext();
      const source = ctx.createMediaElementSource(video);
      videoSourceConnectedRef.current = true;
      const vocal = ctx.createBiquadFilter();
      vocal.type = "peaking";
      vocal.frequency.value = 1800;
      vocal.Q.value = 1.1;
      vocal.gain.value = vocalBoost ? 7 : 0;

      const delay = ctx.createDelay(2.5);
      delay.delayTime.value = activeExternalAudioRef.current
        ? 0
        : Math.max(0, Math.min(2.0, audioDelayMsRef.current / 1000));

      const gain = ctx.createGain();
      gain.gain.value = gainBoost;

      const splitter = ctx.createChannelSplitter(2);
      const analyserL = ctx.createAnalyser();
      const analyserR = ctx.createAnalyser();
      analyserL.fftSize = 256;
      analyserR.fftSize = 256;

      source.connect(vocal);
      if (extAudio) {
        const extSource = ctx.createMediaElementSource(extAudio);
        extSource.connect(vocal);
      }
      vocal.connect(delay);
      delay.connect(gain);
      gain.connect(ctx.destination);
      gain.connect(splitter);
      splitter.connect(analyserL, 0);
      splitter.connect(analyserR, 1);

      audioCtxRef.current = ctx;
      vocalFilterRef.current = vocal;
      delayNodeRef.current = delay;
      gainNodeRef.current = gain;
      splitterRef.current = splitter;
      analyserLRef.current = analyserL;
      analyserRRef.current = analyserR;
    } catch {
      // Ignore if media element cannot bind Web Audio
    }
  };

  // Sync Web Audio DSP params (when external audio is active, bidirectional delay is handled by extAudio seek offset)
  useEffect(() => {
    if (gainNodeRef.current) gainNodeRef.current.gain.value = gainBoost;
    if (vocalFilterRef.current) vocalFilterRef.current.gain.value = vocalBoost ? 7 : 0;
    if (delayNodeRef.current) {
      delayNodeRef.current.delayTime.value = activeExternalAudio
        ? 0
        : Math.max(0, Math.min(2.0, audioDelayMs / 1000));
    }
  }, [gainBoost, vocalBoost, audioDelayMs, activeExternalAudio]);

  // Real-time stereo VU meter animation
  useEffect(() => {
    let raf = 0;
    const dataL = new Uint8Array(128);
    const dataR = new Uint8Array(128);

    const draw = () => {
      const canvas = vuCanvasRef.current;
      if (canvas) {
        const ctx = canvas.getContext("2d");
        if (ctx) {
          ctx.clearRect(0, 0, canvas.width, canvas.height);
          let peakL = 0;
          let peakR = 0;
          if (analyserLRef.current && analyserRRef.current && isPlaying) {
            analyserLRef.current.getByteTimeDomainData(dataL);
            analyserRRef.current.getByteTimeDomainData(dataR);
            for (let i = 0; i < dataL.length; i++) {
              peakL = Math.max(peakL, Math.abs(dataL[i] - 128) / 128);
              peakR = Math.max(peakR, Math.abs(dataR[i] - 128) / 128);
            }
          }
          const barH = 5;
          const renderBar = (y: number, level: number) => {
            ctx.fillStyle = "rgba(255,255,255,0.08)";
            ctx.fillRect(0, y, canvas.width, barH);
            const w = Math.min(1, level * 1.45) * canvas.width;
            const grad = ctx.createLinearGradient(0, 0, canvas.width, 0);
            grad.addColorStop(0, "#10b981");
            grad.addColorStop(0.7, "#06b6d4");
            grad.addColorStop(0.92, "#f59e0b");
            grad.addColorStop(1, "#ef4444");
            ctx.fillStyle = grad;
            ctx.fillRect(0, y, w, barH);
          };
          renderBar(1, peakL);
          renderBar(9, peakR);
        }
      }
      raf = requestAnimationFrame(draw);
    };
    raf = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(raf);
  }, [isPlaying]);

  // Measure rendered object-contain video box for exact ASS scaling & anchor placement
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => {
      recomputeVideoRect();
    });
    ro.observe(el);
    recomputeVideoRect();
    return () => ro.disconnect();
  }, [metadata]);

  const audioMimeForCodec = (codec: string): string => {
    const c = codec.toLowerCase();
    if (c === "eac3" || c === "ec3") return 'audio/mp4; codecs="ec-3"';
    if (c === "ac3") return 'audio/mp4; codecs="ac-3"';
    if (c === "opus") return 'audio/mp4; codecs="opus"';
    if (c === "flac") return 'audio/mp4; codecs="fLaC"';
    if (c === "mp3") return 'audio/mp4; codecs="mp4a.40.34"';
    return 'audio/mp4; codecs="mp4a.40.2"';
  };

  const trackNeedsMseBridge = (codec: string): boolean => {
    const c = codec.toLowerCase();
    if (c === "aac" || c === "mp4a") return false;
    if (typeof MediaSource === "undefined") return codecNeedsBrowserBridge(c);
    return !MediaSource.isTypeSupported(audioMimeForCodec(c));
  };

  // Load HLS output directory via Rust Axum preview server
  const loadPreviewFolder = async (dir: string) => {
    if (!dir.trim()) return;
    setLoading(true);
    setErrorMsg(null);
    setAudioBridgeStatus(null);
    setActiveExternalAudio(null);
    setSidecarAssDocs({});
    setSidecarVttCues({});
    try {
      const info = await invoke<PreviewServerInfo>("start_preview_server", {
        outputDir: dir,
      });
      setServerInfo(info);
      if (!info.has_master) {
        setMetadata(null);
        setErrorMsg(`No master.m3u8 found in ${dir}. Run a transcode or pick an HLS output folder.`);
        return;
      }

      let loadedMeta: HlsMetadataJson | null = null;
      if (info.has_metadata) {
        const res = await fetch(`${info.metadata_url}?t=${Date.now()}`);
        if (res.ok) {
          const meta = (await res.json()) as HlsMetadataJson;
          loadedMeta = meta;
          setMetadata(meta);
          setDuration(meta.duration || 0);

          // Preload any rich sidecar ASS files, WebVTT cues & PGS bitmap manifests
          const assMap: Record<string, ParsedAss> = {};
          const vttMap: Record<number, SubtitleCueSimple[]> = {};
          const pgsMap: Record<string, { manifest: { canvas_width: number; canvas_height: number; cues: { start: number; end: number; x: number; y: number; w: number; h: number; uri: string }[] }; baseUrl: string }> = {};
          await Promise.all(
            (meta.subtitle_tracks || []).map(async (st, idx) => {
              if (st.pgs_uri) {
                try {
                  const pUrl = `${info.base_url}/hls/${st.pgs_uri}`;
                  const rp = await fetch(`${pUrl}?t=${Date.now()}`);
                  if (rp.ok) {
                    pgsMap[st.id] = { manifest: await rp.json(), baseUrl: pUrl };
                  }
                } catch {
                  // ignore
                }
              }
              if (st.ass_uri) {
                try {
                  const r = await fetch(`${info.base_url}/hls/${st.ass_uri}?t=${Date.now()}`);
                  if (r.ok) {
                    assMap[st.id] = parseAssDocument(await r.text());
                  }
                } catch {
                  // Fallback silently to WebVTT
                }
              }
              if (st.uri) {
                try {
                  const rv = await fetch(`${info.base_url}/hls/${st.uri}?t=${Date.now()}`);
                  if (rv.ok) {
                    vttMap[idx] = parseVttCues(await rv.text());
                  }
                } catch {
                  // Fallback silently to native hls.js cue rendering
                }
              }
            })
          );
          setSidecarAssDocs(assMap);
          setSidecarVttCues(vttMap);
          setSidecarPgsDocs(pgsMap);
          // Fetch dynamic v2 episode secret from local preview server when vault.bin exists
          epKeyRef.current = "";
          if (meta.dynamic_stealth_v2) {
            try {
              const sr = await fetch(`${info.base_url}/__bunkai_session`);
              if (sr.ok) {
                const sj = (await sr.json()) as { ep_key?: string };
                if (sj.ep_key) epKeyRef.current = sj.ep_key;
              }
            } catch {
              // ignore
            }
          }
        }
      }

      const video = videoRef.current;
      if (!video) return;
      if (hlsRef.current) {
        hlsRef.current.destroy();
        hlsRef.current = null;
      }

      const src = `${info.master_url}?t=${Date.now()}`;
      if (Hls.isSupported()) {
        const hls = new Hls({
          enableWorker: true,
          enableSoftwareAES: true,
          progressive: false,
          lowLatencyMode: false,
          backBufferLength: 60,
          loader: createBunkaiHlsLoader(Hls, () => epKeyRef.current),
        });
        hlsRef.current = hls;
        hls.loadSource(src);
        hls.attachMedia(video);

        hls.on(Hls.Events.MANIFEST_PARSED, (_evt, data) => {
          const lvls = data.levels.map((lv, idx) => ({
            index: idx,
            label: lv.height ? `${lv.height}p` : `Level ${idx}`,
            bitrate: lv.bitrate || 0,
          }));
          setLevels(lvls);
          setSelectedLevel(-1);
          setActiveLevelLabel("Auto");

          // In hls.js v1.7+, hls.audioTracks/hls.subtitleTracks are still empty during MANIFEST_PARSED
          // until LEVEL_LOADING triggers AUDIO_TRACKS_UPDATED / SUBTITLE_TRACKS_UPDATED.
          const rawAudio =
            data.audioTracks?.length
              ? data.audioTracks
              : hls.audioTracks.length
              ? hls.audioTracks
              : (loadedMeta?.audio_tracks || []).map((t) => ({
                  name: t.name,
                  lang: t.language,
                  default: t.is_default,
                }));
          const atracks = rawAudio.map((t, idx) => ({
            index: idx,
            name: t.name || `Audio ${idx + 1}`,
            lang: t.lang || "und",
          }));
          setHlsAudioTracks(atracks);
          const defIdxRaw = rawAudio.findIndex((t) => Boolean((t as { default?: boolean }).default));
          const defAudioIdx = Math.max(0, hls.audioTrack >= 0 ? hls.audioTrack : defIdxRaw >= 0 ? defIdxRaw : 0);
          setSelectedAudioKey(`hls:${defAudioIdx}`);

          // Auto-bridge initial audio track if WebView2 MSE lacks codec support (e.g. EAC3 / AC3 / Opus / FLAC)
          const defMeta = loadedMeta?.audio_tracks?.[defAudioIdx];
          if (defMeta && trackNeedsMseBridge(defMeta.codec)) {
            setAudioBridgeLoading(true);
            void invoke<PlayerAudioBridgeResult>("prepare_audio_for_player", {
              path: `${info.base_url}/hls/${defMeta.playlist}`,
            })
              .then((bridge) => {
                setActiveExternalAudio({
                  id: `bridge-${defAudioIdx}`,
                  name: defMeta.name,
                  url: bridge.url,
                  codec: defMeta.codec,
                  transcoded: true,
                });
                if (videoRef.current) videoRef.current.muted = true;
                setAudioBridgeStatus(
                  `Auto-bridged default audio (${defMeta.codec.toUpperCase()} → AAC)`
                );
              })
              .catch(() => {})
              .finally(() => setAudioBridgeLoading(false));
          }

          const rawSubs =
            data.subtitleTracks?.length
              ? data.subtitleTracks
              : hls.subtitleTracks.length
              ? hls.subtitleTracks
              : (loadedMeta?.subtitle_tracks || []).map((t) => ({
                  name: t.name,
                  lang: t.language,
                }));
          const stracks = rawSubs.map((t, idx) => ({
            index: idx,
            name: t.name || `Subtitle ${idx + 1}`,
            lang: t.lang || "und",
          }));
          setHlsSubTracks(stracks);
          hls.subtitleDisplay = false;
          hls.subtitleTrack = -1;
        });

        hls.on(Hls.Events.AUDIO_TRACKS_UPDATED, (_evt, d) => {
          const atracks = d.audioTracks.map((t, idx) => ({
            index: idx,
            name: t.name || `Audio ${idx + 1}`,
            lang: t.lang || "und",
          }));
          setHlsAudioTracks(atracks);
          const defIdx = Math.max(
            0,
            hls.audioTrack >= 0
              ? hls.audioTrack
              : d.audioTracks.findIndex((t) => Boolean(t.default))
          );
          if (!activeExternalAudioRef.current) {
            setSelectedAudioKey(`hls:${defIdx >= 0 ? defIdx : 0}`);
          }
        });

        hls.on(Hls.Events.AUDIO_TRACK_SWITCHED, (_evt, d) => {
          if (!activeExternalAudioRef.current) {
            setSelectedAudioKey(`hls:${d.id}`);
          }
        });

        hls.on(Hls.Events.SUBTITLE_TRACKS_UPDATED, (_evt, d) => {
          const stracks = d.subtitleTracks.map((t, idx) => ({
            index: idx,
            name: t.name || `Subtitle ${idx + 1}`,
            lang: t.lang || "und",
          }));
          setHlsSubTracks(stracks);
          hls.subtitleDisplay = false;
          hls.subtitleTrack = -1;
        });

        hls.on(Hls.Events.LEVEL_SWITCHED, (_evt, data) => {
          const lv = hls.levels[data.level];
          if (lv?.height) {
            setActiveLevelLabel(`${lv.height}p`);
          }
        });

        hls.on(Hls.Events.FRAG_LOADED, () => {
          if (hls.bandwidthEstimate) {
            setBandwidthMbps(
              hls.bandwidthEstimate > 500_000_000
                ? "Local Stream"
                : `${(hls.bandwidthEstimate / 1_000_000).toFixed(1)} Mbps`
            );
          }
        });

        hls.on(Hls.Events.ERROR, (_evt, data) => {
          if (data.fatal) {
            setErrorMsg(`HLS playback error: ${data.type} (${data.details})`);
          }
        });
      } else if (video.canPlayType("application/vnd.apple.mpegurl")) {
        video.src = src;
      }
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    if (outputDir) {
      loadPreviewFolder(outputDir);
    }
    return () => {
      if (hlsRef.current) {
        hlsRef.current.destroy();
        hlsRef.current = null;
      }
    };
  }, [outputDir, reloadTrigger]);

  // Synchronize external audio element with <video>
  useEffect(() => {
    const video = videoRef.current;
    const ext = extAudioRef.current;
    if (!video || !ext || !activeExternalAudio) return;

    const syncTime = () => {
      const target = Math.max(0, video.currentTime - audioDelayMs / 1000);
      if (Math.abs(ext.currentTime - target) > 0.14) {
        ext.currentTime = target;
      }
    };
    const onPlay = () => {
      syncTime();
      ext.playbackRate = video.playbackRate;
      ext.volume = muted ? 0 : Math.min(1, volume);
      void ext.play().catch(() => {});
    };
    const onPause = () => ext.pause();
    const onSeek = () => syncTime();
    const onRate = () => {
      ext.playbackRate = video.playbackRate;
    };

    const interval = window.setInterval(() => {
      if (!video.paused) syncTime();
    }, 350);

    video.addEventListener("play", onPlay);
    video.addEventListener("pause", onPause);
    video.addEventListener("seeked", onSeek);
    video.addEventListener("ratechange", onRate);

    if (!video.paused) onPlay();
    else syncTime();

    return () => {
      window.clearInterval(interval);
      video.removeEventListener("play", onPlay);
      video.removeEventListener("pause", onPause);
      video.removeEventListener("seeked", onSeek);
      video.removeEventListener("ratechange", onRate);
    };
  }, [activeExternalAudio, audioDelayMs, muted, volume]);

  const handleQualityChange = (levelIdx: number) => {
    setSelectedLevel(levelIdx);
    if (hlsRef.current) {
      hlsRef.current.currentLevel = levelIdx;
      if (levelIdx === -1) setActiveLevelLabel("Auto");
      else {
        const lv = levels.find((l) => l.index === levelIdx);
        if (lv) setActiveLevelLabel(lv.label);
      }
    }
  };

  const handleAudioSwitch = async (key: string) => {
    setSelectedAudioKey(key);
    setAudioBridgeStatus(null);
    const video = videoRef.current;
    if (!video) return;

    if (key.startsWith("ext:")) {
      const id = key.slice(4);
      const found = externalAudios.find((a) => a.id === id);
      if (found) {
        setActiveExternalAudio(found);
        video.muted = true;
        setAudioBridgeStatus(
          found.transcoded
            ? `External audio bridged to AAC (${found.codec.toUpperCase()} source)`
            : `Playing native ${found.codec.toUpperCase()} external track`
        );
      }
      return;
    }

    const idx = Number(key.slice(4));
    const metaTrack = metadata?.audio_tracks?.[idx];
    const needsBridge = Boolean(metaTrack && trackNeedsMseBridge(metaTrack.codec));

    if (needsBridge && metaTrack && serverInfo) {
      setAudioBridgeLoading(true);
      try {
        const bridge = await invoke<PlayerAudioBridgeResult>("prepare_audio_for_player", {
          path: `${serverInfo.base_url}/hls/${metaTrack.playlist}`,
        });
        setActiveExternalAudio({
          id: `bridge-${idx}`,
          name: metaTrack.name,
          url: bridge.url,
          codec: metaTrack.codec,
          transcoded: true,
        });
        video.muted = true;
        setAudioBridgeStatus(`FFmpeg audio bridge active (${metaTrack.codec.toUpperCase()} → AAC)`);
      } catch (e) {
        setErrorMsg(`Audio bridge failed: ${String(e)}`);
      } finally {
        setAudioBridgeLoading(false);
      }
      return;
    }

    setActiveExternalAudio(null);
    video.muted = muted;
    if (hlsRef.current) {
      hlsRef.current.audioTrack = idx;
    }
  };

  const handleLoadExternalAudio = async () => {
    const picked = await open({
      multiple: false,
      title: "Load External Audio Track",
      filters: [
        {
          name: "Audio Files",
          extensions: ["aac", "m4a", "mp3", "flac", "opus", "ogg", "wav", "weba", "mka", "ac3", "eac3", "dts", "thd", "wma"],
        },
      ],
    });
    if (!picked || typeof picked !== "string") return;
    setAudioBridgeLoading(true);
    setErrorMsg(null);
    try {
      const result = await invoke<PlayerAudioBridgeResult>("prepare_audio_for_player", {
        path: picked,
      });
      const item: ExternalPlayerAudio = {
        id: result.id,
        name: result.file_name,
        url: result.url,
        codec: result.source_codec,
        transcoded: result.transcoded,
      };
      setExternalAudios((prev) => [...prev.filter((x) => x.id !== item.id), item]);
      setSelectedAudioKey(`ext:${item.id}`);
      setActiveExternalAudio(item);
      if (videoRef.current) videoRef.current.muted = true;
      setAudioBridgeStatus(
        item.transcoded
          ? `Bridged ${item.codec.toUpperCase()} → AAC for live preview`
          : `Loaded native ${item.codec.toUpperCase()} audio`
      );
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setAudioBridgeLoading(false);
    }
  };

  const handleLoadExternalSubtitle = async () => {
    const picked = await open({
      multiple: false,
      title: "Load External Subtitle File",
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
        fps: 23.976,
      });
      const item: ExternalPlayerSub = {
        id: `${Date.now()}`,
        name: payload.file_name,
        format: payload.detected_format,
        encoding: payload.detected_encoding,
        lang: payload.language_guess,
        cues: parseVttCues(payload.vtt_content),
        assDoc: payload.ass_content ? parseAssDocument(payload.ass_content) : null,
      };
      setExternalSubs((prev) => [...prev, item]);
      setSelectedSubKey(`ext:${item.id}`);
      if (hlsRef.current) {
        hlsRef.current.subtitleDisplay = false;
        hlsRef.current.subtitleTrack = -1;
      }
    } catch (e) {
      setErrorMsg(String(e));
    }
  };

  const handleSubSwitch = (key: string) => {
    setSelectedSubKey(key);
    const hls = hlsRef.current;
    if (!hls) return;

    if (key === "off" || key.startsWith("ext:") || key.startsWith("ass:")) {
      hls.subtitleDisplay = false;
      hls.subtitleTrack = -1;
      return;
    }
    if (key.startsWith("hls:")) {
      const idx = Number(key.slice(4));
      if (sidecarVttCues[idx]) {
        // Render preloaded VTT cues through styled overlay so offset/scale/position/opacity sliders apply
        hls.subtitleDisplay = false;
        hls.subtitleTrack = -1;
      } else {
        hls.subtitleTrack = idx;
        hls.subtitleDisplay = true;
      }
    }
  };

  const handlePickHlsFolder = async () => {
    const picked = await open({
      directory: true,
      multiple: false,
      title: "Open Demuxed HLS Output Folder",
    });
    if (picked && typeof picked === "string") {
      onOutputDirChange(picked);
    }
  };

  const togglePlay = () => {
    const v = videoRef.current;
    if (!v) return;
    ensureWebAudio();
    if (audioCtxRef.current?.state === "suspended") {
      void audioCtxRef.current.resume();
    }
    if (v.paused) {
      void v.play().catch((e) => setErrorMsg(String(e)));
    } else {
      v.pause();
    }
  };

  const seekTo = (t: number) => {
    const v = videoRef.current;
    if (!v) return;
    const maxDur = Number.isFinite(v.duration) && v.duration > 0 ? v.duration : duration || 999999;
    v.currentTime = Math.max(0, Math.min(maxDur, t));
  };

  // Compute active custom subtitle overlay (ASS or external VTT/SRT/TTML/etc.)
  const effectiveSubTime = currentTime - subOffsetSec;
  const activeAssDoc = useMemo(() => {
    if (selectedSubKey.startsWith("ass:")) {
      return sidecarAssDocs[selectedSubKey.slice(4)] ?? null;
    }
    if (selectedSubKey.startsWith("ext:")) {
      const ext = externalSubs.find((s) => s.id === selectedSubKey.slice(4));
      return ext?.assDoc ?? null;
    }
    return null;
  }, [selectedSubKey, sidecarAssDocs, externalSubs]);

  const activeAssCues = useMemo(() => {
    if (!activeAssDoc) return [];
    return renderActiveAssCues(activeAssDoc, effectiveSubTime, playerHeight, subFontScale);
  }, [activeAssDoc, effectiveSubTime, playerHeight, subFontScale]);

  // Player keyboard shortcuts (ignore inputs/textareas/selects)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName?.toLowerCase();
      if (tag === "input" || tag === "textarea" || tag === "select") return;
      if (e.code === "Space" || e.key === "k" || e.key === "K") {
        e.preventDefault();
        togglePlay();
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        seekTo((videoRef.current?.currentTime ?? 0) - 5);
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        seekTo((videoRef.current?.currentTime ?? 0) + 5);
      } else if (e.key === "m" || e.key === "M") {
        const next = !muted;
        setMuted(next);
        if (videoRef.current && !activeExternalAudio) videoRef.current.muted = next;
      } else if (e.key === "f" || e.key === "F") {
        void containerRef.current?.requestFullscreen?.().catch(() => {});
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [muted, activeExternalAudio, duration]);

  const activeSimpleCues = useMemo(() => {
    if (activeAssDoc) return [];
    if (selectedSubKey.startsWith("ext:")) {
      const ext = externalSubs.find((s) => s.id === selectedSubKey.slice(4));
      if (!ext) return [];
      return ext.cues.filter((c) => effectiveSubTime >= c.start && effectiveSubTime <= c.end);
    }
    if (selectedSubKey.startsWith("hls:")) {
      const idx = Number(selectedSubKey.slice(4));
      const cues = sidecarVttCues[idx];
      if (!cues) return [];
      return cues.filter((c) => effectiveSubTime >= c.start && effectiveSubTime <= c.end);
    }
    return [];
  }, [activeAssDoc, selectedSubKey, externalSubs, sidecarVttCues, effectiveSubTime]);

  const showSkipIntro = Boolean(
    metadata?.skip_intro &&
      currentTime >= metadata.skip_intro.start &&
      currentTime < metadata.skip_intro.end - 0.5
  );

  const showSkipOutro = Boolean(
    metadata?.skip_outro &&
      currentTime >= metadata.skip_outro.start &&
      currentTime < metadata.skip_outro.end - 0.5
  );

  return (
    <div className="h-full flex flex-col overflow-hidden">
      {/* Top Toolbar */}
      <div className="px-5 py-3 border-b border-white/[0.06] flex items-center justify-between gap-3 shrink-0 bg-[#11141D]">
        <div className="flex items-center gap-3 min-w-0">
          <div className="text-[14px] font-semibold text-white truncate">
            {metadata?.title || "Live HLS Preview Studio"}
          </div>
          {serverInfo && (
            <span className="text-[10.5px] px-2 py-0.5 rounded bg-emerald-500/15 text-emerald-300 border border-emerald-400/25 font-mono shrink-0">
              127.0.0.1:{serverInfo.port}
            </span>
          )}
          <span className="text-[10.5px] px-2 py-0.5 rounded bg-blue-500/15 text-blue-200 border border-blue-400/25 font-mono shrink-0 tabular-nums">
            {selectedLevel === -1 ? `ABR ${activeLevelLabel}` : activeLevelLabel} · {bandwidthMbps}
          </span>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          <button
            onClick={handleLoadExternalAudio}
            className="h-8 px-2.5 rounded-lg bg-violet-500/15 hover:bg-violet-500/25 border border-violet-400/30 text-violet-200 text-[11.5px] font-medium flex items-center gap-1 cursor-pointer"
          >
            <Plus className="w-3.5 h-3.5" />
            Audio
          </button>
          <button
            onClick={handleLoadExternalSubtitle}
            className="h-8 px-2.5 rounded-lg bg-cyan-500/15 hover:bg-cyan-500/25 border border-cyan-400/30 text-cyan-200 text-[11.5px] font-medium flex items-center gap-1 cursor-pointer"
          >
            <Plus className="w-3.5 h-3.5" />
            Subtitle
          </button>
          <button
            onClick={() => setShowStudioDrawer((v) => !v)}
            className={`h-8 px-2.5 rounded-lg border text-[11.5px] font-medium flex items-center gap-1 cursor-pointer ${
              showStudioDrawer
                ? "bg-blue-500/20 border-blue-400/35 text-blue-100"
                : "bg-white/[0.04] border-white/[0.08] text-slate-300"
            }`}
          >
            <Sliders className="w-3.5 h-3.5" />
            Studio
          </button>
          <button
            onClick={() => outputDir && loadPreviewFolder(outputDir)}
            disabled={loading || !outputDir}
            className="h-8 w-8 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.08] text-slate-300 flex items-center justify-center cursor-pointer disabled:opacity-40"
            title="Reload stream"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${loading ? "animate-spin" : ""}`} />
          </button>
          <button
            onClick={handlePickHlsFolder}
            className="h-8 px-2.5 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.08] text-slate-200 text-[11.5px] font-medium flex items-center gap-1.5 cursor-pointer"
          >
            <FolderOpen className="w-3.5 h-3.5 text-cyan-300" />
            Open HLS
          </button>
        </div>
      </div>

      {errorMsg && (
        <div className="mx-5 mt-3 px-3.5 py-2 rounded-lg bg-rose-500/15 border border-rose-400/30 text-rose-200 text-[12px] shrink-0">
          {errorMsg}
        </div>
      )}
      {audioBridgeStatus && (
        <div className="mx-5 mt-2 px-3.5 py-1.5 rounded-lg bg-violet-500/15 border border-violet-400/30 text-violet-200 text-[11.5px] shrink-0">
          {audioBridgeLoading ? "Transcoding audio track for browser playback..." : audioBridgeStatus}
        </div>
      )}

      {/* Main Split: Player + Optional Studio Sidebar */}
      <div className="flex-1 min-h-0 flex overflow-hidden">
        {/* Player Stage */}
        <div className="flex-1 min-w-0 flex flex-col bg-[#080A0F]">
          <div
            ref={containerRef}
            onDoubleClick={() => containerRef.current?.requestFullscreen?.().catch(() => {})}
            className="flex-1 min-h-0 relative flex items-center justify-center overflow-hidden bg-black"
          >
            <video
              ref={videoRef}
              crossOrigin="anonymous"
              onClick={togglePlay}
              onPlay={() => setIsPlaying(true)}
              onPause={() => setIsPlaying(false)}
              onTimeUpdate={(e) => setCurrentTime(e.currentTarget.currentTime)}
              onLoadedMetadata={(e) => {
                setDuration(e.currentTarget.duration || metadata?.duration || 0);
                recomputeVideoRect();
              }}
              onResize={recomputeVideoRect}
              className="w-full h-full object-contain cursor-pointer"
            />
            {/* Hidden synced external audio element */}
            <audio
              ref={extAudioRef}
              src={activeExternalAudio?.url}
              crossOrigin="anonymous"
              preload="auto"
              className="hidden"
            />

            {/* Dynamic 4-Corner Logo Overlay */}
            {metadata?.logo_overlay?.uri && serverInfo && (
              <img
                src={
                  /^https?:|^data:/.test(metadata.logo_overlay.uri)
                    ? metadata.logo_overlay.uri
                    : `${serverInfo.base_url}/hls/${metadata.logo_overlay.uri}`
                }
                alt="Logo overlay"
                style={{
                  position: "absolute",
                  height: `${metadata.logo_overlay.size_px || 44}px`,
                  opacity: metadata.logo_overlay.opacity ?? 0.9,
                  pointerEvents: "none",
                  zIndex: 12,
                  ...(metadata.logo_overlay.position === "top-left"
                    ? { top: 14, left: 14 }
                    : metadata.logo_overlay.position === "bottom-left"
                    ? { bottom: 56, left: 14 }
                    : metadata.logo_overlay.position === "bottom-right"
                    ? { bottom: 56, right: 14 }
                    : { top: 14, right: 14 }),
                }}
              />
            )}

            {/* PGS Bitmap Subtitle Overlay */}
            {selectedSubKey.startsWith("hls:") && (() => {
              const idx = Number(selectedSubKey.slice(4));
              const st = metadata?.subtitle_tracks?.[idx];
              const pdoc = st ? sidecarPgsDocs[st.id] : undefined;
              if (!pdoc) return null;
              const active = pdoc.manifest.cues.filter(
                (c) => effectiveSubTime >= c.start && effectiveSubTime <= c.end
              );
              if (active.length === 0) return null;
              const dir = pdoc.baseUrl.slice(0, pdoc.baseUrl.lastIndexOf("/") + 1);
              return (
                <div
                  className="pointer-events-none absolute overflow-hidden"
                  style={{ width: `${videoRect.width}px`, height: `${videoRect.height}px` }}
                >
                  {active.map((c, i) => (
                    <img
                      key={i}
                      src={`${dir}${c.uri}`}
                      alt=""
                      style={{
                        position: "absolute",
                        left: `${(c.x / Math.max(1, pdoc.manifest.canvas_width)) * 100}%`,
                        top: `${(c.y / Math.max(1, pdoc.manifest.canvas_height)) * 100}%`,
                        width: `${(c.w / Math.max(1, pdoc.manifest.canvas_width)) * 100}%`,
                        height: `${(c.h / Math.max(1, pdoc.manifest.canvas_height)) * 100}%`,
                      }}
                    />
                  ))}
                </div>
              );
            })()}

            {/* Rich ASS / SSA Overlay Renderer anchored to rendered video box */}
            {activeAssCues.length > 0 && (
              <div
                className="pointer-events-none absolute overflow-hidden"
                style={{ width: `${videoRect.width}px`, height: `${videoRect.height}px` }}
              >
                {activeAssCues.map((cue) => {
                  const posStyle: React.CSSProperties =
                    cue.posXPct !== null && cue.posYPct !== null
                      ? {
                          left: `${cue.posXPct}%`,
                          top: `${cue.posYPct}%`,
                          transform: "translate(-50%, -50%)",
                        }
                      : cue.alignment >= 7
                      ? {
                          top: `${cue.marginVPct}%`,
                          left: "5%",
                          right: "5%",
                          textAlign:
                            cue.alignment === 7
                              ? "left"
                              : cue.alignment === 9
                              ? "right"
                              : "center",
                        }
                      : cue.alignment >= 4
                      ? {
                          top: "50%",
                          left: "5%",
                          right: "5%",
                          transform: "translateY(-50%)",
                          textAlign:
                            cue.alignment === 4
                              ? "left"
                              : cue.alignment === 6
                              ? "right"
                              : "center",
                        }
                      : {
                          bottom: `${Math.max(cue.marginVPct, subVerticalPct)}%`,
                          left: "5%",
                          right: "5%",
                          textAlign:
                            cue.alignment === 1
                              ? "left"
                              : cue.alignment === 3
                              ? "right"
                              : "center",
                        };

                  const o = cue.outline;
                  const shadow = `${-o}px ${-o}px 0 ${cue.outlineColor}, ${o}px ${-o}px 0 ${cue.outlineColor}, ${-o}px ${o}px 0 ${cue.outlineColor}, ${o}px ${o}px 0 ${cue.outlineColor}, 0 ${cue.shadow + 1}px 4px rgba(0,0,0,0.85)`;
                  return (
                    <div
                      key={cue.key}
                      style={{
                        position: "absolute",
                        zIndex: 10 + cue.layer,
                        color: cue.color,
                        fontFamily: cue.fontFamily,
                        fontSize: `${cue.fontSizePx}px`,
                        fontWeight: cue.bold ? 700 : 500,
                        fontStyle: cue.italic ? "italic" : "normal",
                        lineHeight: 1.32,
                        textShadow: shadow,
                        ...posStyle,
                      }}
                    >
                      {cue.textLines.map((ln, idx) => (
                        <div key={idx}>{ln}</div>
                      ))}
                    </div>
                  );
                })}
              </div>
            )}

            {/* External VTT / SRT / TTML / SAMI / LRC / MicroDVD Overlay */}
            {activeSimpleCues.length > 0 && (
              <div
                className="pointer-events-none absolute flex flex-col items-center justify-end gap-1 text-center px-4"
                style={{
                  width: `${videoRect.width}px`,
                  height: `${videoRect.height}px`,
                  paddingBottom: `${subVerticalPct}%`,
                }}
              >
                {activeSimpleCues.map((c, idx) => (
                  <div
                    key={idx}
                    className="px-3 py-1 rounded-md text-slate-50 whitespace-pre-line"
                    style={{
                      backgroundColor: `rgba(0,0,0,${subBgOpacity})`,
                      fontSize: `${Math.round(18 * subFontScale)}px`,
                      fontFamily: `"Noto Sans Thai", "Sarabun", "Inter", sans-serif`,
                      textShadow: "0 1px 3px rgba(0,0,0,0.95)",
                    }}
                  >
                    {c.text}
                  </div>
                ))}
              </div>
            )}

            {/* Skip Intro / Outro Buttons */}
            {showSkipIntro && metadata?.skip_intro && (
              <button
                onClick={() => seekTo(metadata.skip_intro!.end)}
                className="absolute bottom-20 right-6 z-30 h-10 px-4 rounded-xl bg-white/95 hover:bg-white text-slate-950 font-semibold text-[13px] flex items-center gap-2 shadow-2xl cursor-pointer"
              >
                <span>Skip Intro</span>
                <SkipForward className="w-4 h-4 fill-current" />
              </button>
            )}
            {showSkipOutro && metadata?.skip_outro && (
              <button
                onClick={() => seekTo(metadata.skip_outro!.end)}
                className="absolute bottom-20 right-6 z-30 h-10 px-4 rounded-xl bg-white/95 hover:bg-white text-slate-950 font-semibold text-[13px] flex items-center gap-2 shadow-2xl cursor-pointer"
              >
                <span>Skip Outro</span>
                <SkipForward className="w-4 h-4 fill-current" />
              </button>
            )}

            {!outputDir && (
              <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 text-slate-400">
                <Play className="w-12 h-12 text-slate-600" />
                <div className="text-[14px]">Transcode an MKV or click “Open HLS” to preview</div>
              </div>
            )}
          </div>

          {/* Transport Bar */}
          <div className="px-4 py-3 bg-[#0E1118] border-t border-white/[0.07] space-y-2 shrink-0">
            {/* Seekbar with chapter ticks */}
            <div className="relative flex items-center group">
              <div className="relative w-full h-2 rounded-full bg-white/[0.1] overflow-visible">
                <div
                  className="absolute inset-y-0 left-0 rounded-full bg-gradient-to-r from-blue-500 to-cyan-400 pointer-events-none"
                  style={{ width: `${duration > 0 ? Math.min(100, (currentTime / duration) * 100) : 0}%` }}
                />
                {metadata?.chapters?.map((ch) =>
                  duration > 0 && ch.start > 0 ? (
                    <div
                      key={ch.id}
                      title={`${ch.title} (${formatDuration(ch.start)})`}
                      className="absolute top-0 bottom-0 w-0.5 bg-amber-300/80 pointer-events-none"
                      style={{ left: `${(ch.start / duration) * 100}%` }}
                    />
                  ) : null
                )}
                <input
                  type="range"
                  aria-label="Seek timeline"
                  min={0}
                  max={duration || 100}
                  step={0.1}
                  value={currentTime}
                  onChange={(e) => seekTo(Number(e.target.value))}
                  className="absolute inset-0 w-full h-full opacity-0 cursor-pointer"
                />
              </div>
            </div>

            {/* Bottom Controls */}
            <div className="flex items-center justify-between gap-3 flex-wrap">
              <div className="flex items-center gap-2.5">
                <button
                  onClick={togglePlay}
                  aria-label={isPlaying ? "Pause" : "Play"}
                  title={isPlaying ? "Pause" : "Play"}
                  className="w-8 h-8 rounded-lg bg-blue-500/20 hover:bg-blue-500/30 border border-blue-400/35 text-cyan-200 flex items-center justify-center cursor-pointer"
                >
                  {isPlaying ? <Pause className="w-4 h-4 fill-current" /> : <Play className="w-4 h-4 fill-current" />}
                </button>
                <span className="text-[12px] text-slate-300 tabular-nums">
                  {formatDuration(currentTime)} <span className="text-slate-600">/</span>{" "}
                  {formatDuration(duration)}
                </span>

                <button
                  aria-label={muted || volume === 0 ? "Unmute" : "Mute"}
                  title={muted || volume === 0 ? "Unmute" : "Mute"}
                  onClick={() => {
                    const next = !muted;
                    setMuted(next);
                    if (videoRef.current && !activeExternalAudio) videoRef.current.muted = next;
                  }}
                  className="w-7 h-7 rounded flex items-center justify-center text-slate-300 hover:text-white cursor-pointer"
                >
                  {muted || volume === 0 ? <VolumeX className="w-4 h-4" /> : <Volume2 className="w-4 h-4" />}
                </button>
                <input
                  type="range"
                  aria-label="Volume"
                  min={0}
                  max={1}
                  step={0.02}
                  value={muted ? 0 : volume}
                  onChange={(e) => {
                    const val = Number(e.target.value);
                    setVolume(val);
                    setMuted(val === 0);
                    if (videoRef.current) videoRef.current.volume = val;
                    if (extAudioRef.current) extAudioRef.current.volume = val;
                  }}
                  className="studio-slider w-20"
                />

                {/* Real-time L/R VU Meter */}
                <canvas
                  ref={vuCanvasRef}
                  width={68}
                  height={16}
                  className="hidden sm:block rounded bg-black/40 border border-white/[0.06] px-0.5"
                  title="Stereo L/R VU Meter"
                />
              </div>

              <div className="flex items-center gap-2 flex-wrap">
                {/* Quality Switcher */}
                <select
                  value={selectedLevel}
                  onChange={(e) => handleQualityChange(Number(e.target.value))}
                  className="pro-input h-7 px-2 text-[11.5px]"
                  title="Quality (ABR / Manual)"
                >
                  <option value={-1}>Quality: Auto ({activeLevelLabel})</option>
                  {levels.map((lv) => (
                    <option key={lv.index} value={lv.index}>
                      {lv.label} ({(lv.bitrate / 1_000_000).toFixed(1)} Mbps)
                    </option>
                  ))}
                </select>

                {/* Speed */}
                <select
                  value={playbackRate}
                  onChange={(e) => {
                    const r = Number(e.target.value);
                    setPlaybackRate(r);
                    if (videoRef.current) videoRef.current.playbackRate = r;
                  }}
                  className="pro-input h-7 px-2 text-[11.5px]"
                  title="Playback Speed"
                >
                  {[0.5, 0.75, 1, 1.25, 1.5, 2].map((r) => (
                    <option key={r} value={r}>
                      {r}x
                    </option>
                  ))}
                </select>

                <button
                  onClick={() => containerRef.current?.requestFullscreen?.().catch(() => {})}
                  className="w-7 h-7 rounded flex items-center justify-center text-slate-300 hover:text-white cursor-pointer"
                  title="Fullscreen"
                >
                  <Maximize2 className="w-3.5 h-3.5" />
                </button>
              </div>
            </div>
          </div>
        </div>

        {/* Right Studio Drawer: Multi-Format Audio, Subtitles & Chapters */}
        {showStudioDrawer && (
          <aside className="w-[300px] shrink-0 border-l border-white/[0.07] bg-[#11141D] overflow-y-auto p-4 space-y-5">
            {/* Audio Tracks */}
            <div className="space-y-2">
              <div className="flex items-center justify-between text-[12px] font-semibold text-white">
                <span className="flex items-center gap-1.5">
                  <AudioLines className="w-3.5 h-3.5 text-cyan-400" />
                  Audio Track ({hlsAudioTracks.length + externalAudios.length})
                </span>
                <button
                  onClick={handleLoadExternalAudio}
                  className="text-[10.5px] text-violet-300 hover:text-violet-200 cursor-pointer"
                >
                  + Load File
                </button>
              </div>
              <div className="space-y-1.5 max-h-40 overflow-y-auto pr-1">
                {hlsAudioTracks.map((t) => {
                  const key = `hls:${t.index}`;
                  const metaT = metadata?.audio_tracks?.[t.index];
                  const active = selectedAudioKey === key;
                  return (
                    <button
                      key={key}
                      onClick={() => handleAudioSwitch(key)}
                      className={`w-full text-left px-2.5 py-2 rounded-lg border text-[11.5px] flex items-center justify-between gap-2 cursor-pointer transition ${
                        active
                          ? "bg-blue-500/20 border-blue-400/40 text-blue-100"
                          : "bg-[#0B0E14] border-white/[0.06] text-slate-300 hover:border-white/20"
                      }`}
                    >
                      <span className="truncate">{t.name}</span>
                      <span className="text-[9.5px] px-1.5 py-0.5 rounded bg-white/[0.06] text-slate-300 shrink-0">
                        {langBadge(t.lang)}
                        {metaT ? ` · ${metaT.codec.toUpperCase()}` : ""}
                      </span>
                    </button>
                  );
                })}
                {externalAudios.map((a) => {
                  const key = `ext:${a.id}`;
                  const active = selectedAudioKey === key;
                  return (
                    <button
                      key={key}
                      onClick={() => handleAudioSwitch(key)}
                      className={`w-full text-left px-2.5 py-2 rounded-lg border text-[11.5px] flex items-center justify-between gap-2 cursor-pointer transition ${
                        active
                          ? "bg-violet-500/20 border-violet-400/40 text-violet-100"
                          : "bg-[#0B0E14] border-white/[0.06] text-slate-300 hover:border-white/20"
                      }`}
                    >
                      <span className="truncate">{a.name}</span>
                      <span className="text-[9.5px] px-1.5 py-0.5 rounded bg-violet-500/20 text-violet-200 shrink-0">
                        EXT · {a.codec.toUpperCase()}
                      </span>
                    </button>
                  );
                })}
              </div>

              {/* Web Audio Studio DSP Controls */}
              <div className="pt-2 space-y-2.5 border-t border-white/[0.06]">
                <div className="flex items-center gap-1.5 text-[11px] font-medium text-slate-400">
                  <Gauge className="w-3 h-3 text-cyan-400" />
                  Audio DSP (Gain · EQ · Sync)
                </div>
                <div className="space-y-1">
                  <div className="flex justify-between text-[10.5px] text-slate-400 tabular-nums">
                    <span>Gain Boost</span>
                    <span className="text-cyan-300">{Math.round(gainBoost * 100)}%</span>
                  </div>
                  <input
                    type="range"
                    min={0.5}
                    max={2.5}
                    step={0.05}
                    value={gainBoost}
                    onChange={(e) => {
                      ensureWebAudio();
                      setGainBoost(Number(e.target.value));
                    }}
                    className="studio-slider w-full"
                  />
                </div>
                <div className="space-y-1">
                  <div className="flex justify-between text-[10.5px] text-slate-400 tabular-nums">
                    <span>Lip-Sync Delay</span>
                    <span className="text-cyan-300">{audioDelayMs} ms</span>
                  </div>
                  <input
                    type="range"
                    min={-1500}
                    max={1500}
                    step={25}
                    value={audioDelayMs}
                    onChange={(e) => {
                      ensureWebAudio();
                      setAudioDelayMs(Number(e.target.value));
                    }}
                    className="studio-slider w-full"
                  />
                </div>
                <button
                  onClick={() => {
                    ensureWebAudio();
                    setVocalBoost((v) => !v);
                  }}
                  className={`w-full h-7 rounded-lg text-[11px] font-medium border cursor-pointer ${
                    vocalBoost
                      ? "bg-cyan-500/20 border-cyan-400/35 text-cyan-200"
                      : "bg-[#0B0E14] border-white/[0.06] text-slate-400"
                  }`}
                >
                  Dialogue Clarity EQ {vocalBoost ? "ON" : "OFF"}
                </button>
              </div>
            </div>

            {/* Subtitle Tracks & Styling */}
            <div className="space-y-2 border-t border-white/[0.07] pt-4">
              <div className="flex items-center justify-between text-[12px] font-semibold text-white">
                <span className="flex items-center gap-1.5">
                  <Captions className="w-3.5 h-3.5 text-cyan-400" />
                  Subtitles ({hlsSubTracks.length + externalSubs.length})
                </span>
                <button
                  onClick={handleLoadExternalSubtitle}
                  className="text-[10.5px] text-cyan-300 hover:text-cyan-200 cursor-pointer"
                >
                  + Load File
                </button>
              </div>
              <div className="space-y-1.5 max-h-44 overflow-y-auto pr-1">
                <button
                  onClick={() => handleSubSwitch("off")}
                  className={`w-full text-left px-2.5 py-1.5 rounded-lg border text-[11.5px] cursor-pointer ${
                    selectedSubKey === "off"
                      ? "bg-blue-500/20 border-blue-400/40 text-blue-100"
                      : "bg-[#0B0E14] border-white/[0.06] text-slate-400"
                  }`}
                >
                  Off
                </button>
                {hlsSubTracks.map((s) => {
                  const key = `hls:${s.index}`;
                  const metaSub = metadata?.subtitle_tracks?.[s.index];
                  const hasAss = metaSub && sidecarAssDocs[metaSub.id];
                  return (
                    <div key={key} className="space-y-1">
                      <button
                        onClick={() => handleSubSwitch(key)}
                        className={`w-full text-left px-2.5 py-1.5 rounded-lg border text-[11.5px] flex items-center justify-between gap-2 cursor-pointer ${
                          selectedSubKey === key
                            ? "bg-blue-500/20 border-blue-400/40 text-blue-100"
                            : "bg-[#0B0E14] border-white/[0.06] text-slate-300"
                        }`}
                      >
                        <span className="truncate">{s.name}</span>
                        <span className="text-[9.5px] px-1.5 py-0.5 rounded bg-white/[0.06] shrink-0">
                          {langBadge(s.lang)} · VTT
                        </span>
                      </button>
                      {hasAss && metaSub && (
                        <button
                          onClick={() => handleSubSwitch(`ass:${metaSub.id}`)}
                          className={`w-full text-left px-2.5 py-1.5 rounded-lg border text-[11px] flex items-center justify-between gap-2 cursor-pointer ${
                            selectedSubKey === `ass:${metaSub.id}`
                              ? "bg-cyan-500/20 border-cyan-400/45 text-cyan-100"
                              : "bg-[#0B0E14] border-white/[0.06] text-cyan-300/80"
                          }`}
                        >
                          <span className="truncate">{s.name} (Styled ASS)</span>
                          <span className="text-[9.5px] px-1.5 py-0.5 rounded bg-cyan-500/20 text-cyan-200 shrink-0">
                            ASS
                          </span>
                        </button>
                      )}
                    </div>
                  );
                })}
                {externalSubs.map((ext) => {
                  const key = `ext:${ext.id}`;
                  return (
                    <button
                      key={key}
                      onClick={() => handleSubSwitch(key)}
                      className={`w-full text-left px-2.5 py-1.5 rounded-lg border text-[11.5px] flex items-center justify-between gap-2 cursor-pointer ${
                        selectedSubKey === key
                          ? "bg-cyan-500/20 border-cyan-400/45 text-cyan-100"
                          : "bg-[#0B0E14] border-white/[0.06] text-slate-300"
                      }`}
                    >
                      <span className="truncate">{ext.name}</span>
                      <span className="text-[9.5px] px-1.5 py-0.5 rounded bg-violet-500/20 text-violet-200 shrink-0 uppercase">
                        {ext.format}
                      </span>
                    </button>
                  );
                })}
              </div>

              <div className="pt-2 space-y-2 border-t border-white/[0.06]">
                <div className="space-y-1">
                  <div className="flex justify-between text-[10.5px] text-slate-400 tabular-nums">
                    <span>Timing Offset</span>
                    <span className="text-cyan-300">{subOffsetSec.toFixed(1)} s</span>
                  </div>
                  <input
                    type="range"
                    min={-5}
                    max={5}
                    step={0.1}
                    value={subOffsetSec}
                    onChange={(e) => setSubOffsetSec(Number(e.target.value))}
                    className="studio-slider w-full"
                  />
                </div>
                <div className="space-y-1">
                  <div className="flex justify-between text-[10.5px] text-slate-400 tabular-nums">
                    <span>Font Scale</span>
                    <span className="text-cyan-300">{Math.round(subFontScale * 100)}%</span>
                  </div>
                  <input
                    type="range"
                    min={0.75}
                    max={1.75}
                    step={0.05}
                    value={subFontScale}
                    onChange={(e) => setSubFontScale(Number(e.target.value))}
                    className="studio-slider w-full"
                  />
                </div>
                <div className="grid grid-cols-2 gap-2">
                  <div className="space-y-1">
                    <div className="text-[10px] text-slate-400">Position</div>
                    <input
                      type="range"
                      min={2}
                      max={28}
                      step={1}
                      value={subVerticalPct}
                      onChange={(e) => setSubVerticalPct(Number(e.target.value))}
                      className="studio-slider w-full"
                    />
                  </div>
                  <div className="space-y-1">
                    <div className="text-[10px] text-slate-400">Backdrop</div>
                    <input
                      type="range"
                      min={0}
                      max={0.95}
                      step={0.05}
                      value={subBgOpacity}
                      onChange={(e) => setSubBgOpacity(Number(e.target.value))}
                      className="studio-slider w-full"
                    />
                  </div>
                </div>
              </div>
            </div>

            {/* Chapters */}
            <div className="space-y-2 border-t border-white/[0.07] pt-4">
              <div className="flex items-center gap-1.5 text-[12px] font-semibold text-white">
                <Bookmark className="w-3.5 h-3.5 text-amber-400" />
                Chapters ({metadata?.chapters?.length ?? 0})
              </div>
              {metadata?.chapters && metadata.chapters.length > 0 ? (
                <div className="space-y-1 max-h-40 overflow-y-auto pr-1">
                  {metadata.chapters.map((ch) => {
                    const active = currentTime >= ch.start && currentTime < ch.end;
                    return (
                      <button
                        key={ch.id}
                        onClick={() => seekTo(ch.start)}
                        className={`w-full text-left px-2.5 py-2 rounded-lg border text-[11.5px] flex items-center justify-between gap-2 cursor-pointer transition ${
                          active
                            ? "bg-amber-500/15 border-amber-400/40 text-amber-100"
                            : "bg-[#0B0E14] border-white/[0.06] text-slate-300 hover:border-white/20"
                        }`}
                      >
                        <span className="truncate">{ch.title}</span>
                        <span className="text-[10.5px] text-slate-400 tabular-nums shrink-0">
                          {formatDuration(ch.start)}
                        </span>
                      </button>
                    );
                  })}
                </div>
              ) : (
                <div className="text-[11px] text-slate-500">No chapters in metadata.json</div>
              )}
            </div>
          </aside>
        )}
      </div>
    </div>
  );
}
