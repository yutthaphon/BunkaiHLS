export interface AssStyle {
  name: string;
  fontName: string;
  fontSize: number;
  primaryColor: string;
  secondaryColor: string;
  outlineColor: string;
  backColor: string;
  bold: boolean;
  italic: boolean;
  underline: boolean;
  strikeOut: boolean;
  scaleX: number;
  scaleY: number;
  spacing: number;
  angle: number;
  outline: number;
  shadow: number;
  alignment: number;
  marginL: number;
  marginR: number;
  marginV: number;
}

export interface AssEvent {
  layer: number;
  start: number;
  end: number;
  styleName: string;
  marginL: number;
  marginR: number;
  marginV: number;
  text: string;
  isAnimated: boolean;
}

export interface ParsedAss {
  playResX: number;
  playResY: number;
  styles: Record<string, AssStyle>;
  events: AssEvent[];
  hasAnimations: boolean;
}

export interface SubtitleCueSimple {
  start: number;
  end: number;
  text: string;
}

export interface AssRenderedSpan {
  text: string;
  fontFamily: string;
  fontSizePx: number;
  color: string;
  secondaryColor: string;
  outlineColor: string;
  bold: boolean;
  italic: boolean;
  underline: boolean;
  strikeOut: boolean;
  outline: number;
  shadow: number;
  spacing: number;
  karaokeProgress: number | null;
}

export interface RenderedAssCue {
  key: string;
  layer: number;
  textLines: string[];
  lines: AssRenderedSpan[][];
  color: string;
  outlineColor: string;
  fontFamily: string;
  fontSizePx: number;
  bold: boolean;
  italic: boolean;
  outline: number;
  shadow: number;
  alignment: number;
  posXPct: number | null;
  posYPct: number | null;
  marginVPct: number;
  opacity: number;
  rotateDeg: number;
  scaleX: number;
  scaleY: number;
  blurPx: number;
}

function parseHexRgba(raw: string): { r: number; g: number; b: number; a: number } {
  const clean = raw.trim().replace(/^&H/i, "").replace(/&$/, "");
  const hex = clean.padStart(8, "0");
  const aa = parseInt(hex.slice(0, 2), 16);
  const bb = parseInt(hex.slice(2, 4), 16);
  const gg = parseInt(hex.slice(4, 6), 16);
  const rr = parseInt(hex.slice(6, 8), 16);
  if ([aa, bb, gg, rr].some((n) => Number.isNaN(n))) {
    return { r: 255, g: 255, b: 255, a: 1 };
  }
  return { r: rr, g: gg, b: bb, a: Math.max(0, Math.min(1, 1 - aa / 255)) };
}

function parseAssColor(raw: string, alphaOverride?: number): string {
  const { r, g, b, a } = parseHexRgba(raw);
  const finalA = alphaOverride !== undefined ? Math.max(0, Math.min(1, alphaOverride)) : a;
  return `rgba(${r}, ${g}, ${b}, ${finalA.toFixed(3)})`;
}

function applyAlphaToRgba(rgba: string, alphaVal: number): string {
  const m = rgba.match(/rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)/);
  if (!m) return rgba;
  const a = Math.max(0, Math.min(1, alphaVal));
  return `rgba(${m[1]}, ${m[2]}, ${m[3]}, ${a.toFixed(3)})`;
}

function parseAssAlpha(raw: string): number {
  const clean = raw.trim().replace(/^&H/i, "").replace(/&$/, "");
  const val = parseInt(clean, 16);
  if (Number.isNaN(val)) return 1;
  return Math.max(0, Math.min(1, 1 - val / 255));
}

function parseAssTime(t: string): number {
  const parts = t.trim().split(":");
  if (parts.length !== 3) return 0;
  const h = Number(parts[0]) || 0;
  const m = Number(parts[1]) || 0;
  const s = Number(parts[2]) || 0;
  return h * 3600 + m * 60 + s;
}

const ANIMATED_TAG_RE = /\\(?:move|fad|fade|k|kf|K|ko|t)\b|\\t\(/i;

export function parseAssDocument(content: string): ParsedAss {
  const lines = content
    .replace(/^\uFEFF/, "")
    .replace(/\r\n/g, "\n")
    .replace(/\r/g, "\n")
    .split("\n");
  let section = "";
  let playResX = 1920;
  let playResY = 1080;
  let styleFields: string[] = [];
  let eventFields: string[] = [];
  let hasAnimations = false;
  const styles: Record<string, AssStyle> = {
    Default: {
      name: "Default",
      fontName: "Noto Sans Thai",
      fontSize: 48,
      primaryColor: "rgba(255,255,255,1)",
      secondaryColor: "rgba(255,255,0,1)",
      outlineColor: "rgba(0,0,0,0.92)",
      backColor: "rgba(0,0,0,0.6)",
      bold: false,
      italic: false,
      underline: false,
      strikeOut: false,
      scaleX: 1,
      scaleY: 1,
      spacing: 0,
      angle: 0,
      outline: 2.5,
      shadow: 1.5,
      alignment: 2,
      marginL: 30,
      marginR: 30,
      marginV: 40,
    },
  };
  const events: AssEvent[] = [];

  for (const rawLine of lines) {
    const line = rawLine.trim();
    if (!line || line.startsWith(";")) continue;
    if (line.startsWith("[") && line.endsWith("]")) {
      section = line.slice(1, -1).toLowerCase();
      continue;
    }
    if (section === "script info") {
      const idx = line.indexOf(":");
      if (idx > 0) {
        const key = line.slice(0, idx).trim().toLowerCase();
        const val = line.slice(idx + 1).trim();
        if (key === "playresx") playResX = Math.max(1, Number(val) || 1920);
        if (key === "playresy") playResY = Math.max(1, Number(val) || 1080);
      }
      continue;
    }
    if (section === "v4+ styles" || section === "v4 styles") {
      if (line.toLowerCase().startsWith("format:")) {
        styleFields = line.slice(7).split(",").map((s) => s.trim().toLowerCase());
      } else if (line.toLowerCase().startsWith("style:")) {
        const vals = line.slice(6).split(",").map((s) => s.trim());
        const get = (field: string, fallback: string) => {
          const i = styleFields.indexOf(field);
          return i >= 0 && i < vals.length ? vals[i] : fallback;
        };
        const name = get("name", "Default");
        const alignmentRaw = Number(get("alignment", "2")) || 2;
        styles[name] = {
          name,
          fontName: get("fontname", "Noto Sans Thai"),
          fontSize: Number(get("fontsize", "48")) || 48,
          primaryColor: parseAssColor(get("primarycolour", "&H00FFFFFF")),
          secondaryColor: parseAssColor(get("secondarycolour", "&H0000FFFF")),
          outlineColor: parseAssColor(get("outlinecolour", "&H00000000")),
          backColor: parseAssColor(get("backcolour", "&H80000000")),
          bold: Number(get("bold", "0")) !== 0,
          italic: Number(get("italic", "0")) !== 0,
          underline: Number(get("underline", "0")) !== 0,
          strikeOut: Number(get("strikeout", "0")) !== 0,
          scaleX: (Number(get("scalex", "100")) || 100) / 100,
          scaleY: (Number(get("scaley", "100")) || 100) / 100,
          spacing: Number(get("spacing", "0")) || 0,
          angle: Number(get("angle", "0")) || 0,
          outline: Number(get("outline", "2")) || 0,
          shadow: Number(get("shadow", "1")) || 0,
          alignment: alignmentRaw >= 1 && alignmentRaw <= 9 ? alignmentRaw : 2,
          marginL: Number(get("marginl", "20")) || 0,
          marginR: Number(get("marginr", "20")) || 0,
          marginV: Number(get("marginv", "30")) || 0,
        };
      }
      continue;
    }
    if (section === "events") {
      if (line.toLowerCase().startsWith("format:")) {
        eventFields = line.slice(7).split(",").map((s) => s.trim().toLowerCase());
      } else if (line.toLowerCase().startsWith("dialogue:")) {
        const fieldCount = eventFields.length || 10;
        const payload = line.slice(9);
        const vals: string[] = [];
        let cursor = 0;
        for (let k = 0; k < fieldCount - 1; k++) {
          const comma = payload.indexOf(",", cursor);
          if (comma === -1) break;
          vals.push(payload.slice(cursor, comma).trim());
          cursor = comma + 1;
        }
        vals.push(payload.slice(cursor));
        const idxOf = (f: string, def: number) => {
          const i = eventFields.indexOf(f);
          return i >= 0 ? i : def;
        };
        const layer = Number(vals[idxOf("layer", 0)]) || 0;
        const start = parseAssTime(vals[idxOf("start", 1)] ?? "0:00:00.00");
        const end = parseAssTime(vals[idxOf("end", 2)] ?? "0:00:00.00");
        const styleName = vals[idxOf("style", 3)] ?? "Default";
        const marginL = Number(vals[idxOf("marginl", 5)]) || 0;
        const marginR = Number(vals[idxOf("marginr", 6)]) || 0;
        const marginV = Number(vals[idxOf("marginv", 7)]) || 0;
        const text = vals[idxOf("text", vals.length - 1)] ?? "";
        if (end > start && text.trim()) {
          const isAnimated = ANIMATED_TAG_RE.test(text);
          if (isAnimated) hasAnimations = true;
          events.push({ layer, start, end, styleName, marginL, marginR, marginV, text, isAnimated });
        }
      }
    }
  }
  return { playResX, playResY, styles, events, hasAnimations };
}

interface SpanState {
  fontName: string;
  fontSize: number;
  primaryColor: string;
  secondaryColor: string;
  outlineColor: string;
  bold: boolean;
  italic: boolean;
  underline: boolean;
  strikeOut: boolean;
  outline: number;
  shadow: number;
  spacing: number;
  karaokeStartMs: number;
  karaokeDurMs: number;
}

function makeSpanState(st: AssStyle): SpanState {
  return {
    fontName: st.fontName,
    fontSize: st.fontSize,
    primaryColor: st.primaryColor,
    secondaryColor: st.secondaryColor,
    outlineColor: st.outlineColor,
    bold: st.bold,
    italic: st.italic,
    underline: st.underline,
    strikeOut: st.strikeOut,
    outline: st.outline,
    shadow: st.shadow,
    spacing: st.spacing,
    karaokeStartMs: 0,
    karaokeDurMs: 0,
  };
}

function fontStack(name: string): string {
  const clean = name.replace(/["\\]/g, "");
  return `"${clean}", "Noto Sans Thai", "Sarabun", "Inter", system-ui, sans-serif`;
}

export function renderActiveAssCues(
  doc: ParsedAss,
  timeSec: number,
  containerHeight: number,
  fontScale: number
): RenderedAssCue[] {
  const active = doc.events.filter((ev) => timeSec >= ev.start && timeSec <= ev.end);
  if (active.length === 0) return [];
  const scale = containerHeight / doc.playResY;

  return active
    .sort((a, b) => a.layer - b.layer)
    .map((ev, idx) => {
      const baseStyle = doc.styles[ev.styleName] ?? doc.styles.Default;
      const elapsedMs = Math.max(0, (timeSec - ev.start) * 1000);
      const totalMs = Math.max(1, (ev.end - ev.start) * 1000);

      let alignment = baseStyle.alignment;
      let posXPct: number | null = null;
      let posYPct: number | null = null;
      let opacity = 1;
      let rotateDeg = baseStyle.angle;
      let scaleX = baseStyle.scaleX;
      let scaleY = baseStyle.scaleY;
      let blurPx = 0;

      let cur = makeSpanState(baseStyle);
      let karaokeCursorMs = 0;
      const lines: AssRenderedSpan[][] = [[]];
      const tokenRe = /(\{[^}]*\}|\\N|\\n|\\h)/g;
      let lastIdx = 0;

      const pushChunk = (rawText: string) => {
        if (!rawText) return;
        let kProg: number | null = null;
        if (cur.karaokeDurMs > 0) {
          kProg = Math.max(0, Math.min(1, (elapsedMs - cur.karaokeStartMs) / cur.karaokeDurMs));
        }
        lines[lines.length - 1].push({
          text: rawText,
          fontFamily: fontStack(cur.fontName),
          fontSizePx: Math.max(11, Math.round(cur.fontSize * scale * 0.78 * fontScale)),
          color: cur.primaryColor,
          secondaryColor: cur.secondaryColor,
          outlineColor: cur.outlineColor,
          bold: cur.bold,
          italic: cur.italic,
          underline: cur.underline,
          strikeOut: cur.strikeOut,
          outline: Math.max(0.8, cur.outline * scale),
          shadow: Math.max(0, cur.shadow * scale),
          spacing: cur.spacing * scale,
          karaokeProgress: kProg,
        });
      };

      const applyTagBlock = (block: string) => {
        const inner = block.slice(1, -1);
        const tags = inner.match(/\\[a-zA-Z0-9]+(?:\([^)]*\)|&H[0-9A-Fa-f]+&?|[+-]?\d*(?:\.\d+)?|[^\\]*)/g) ?? [];
        for (const tag of tags) {
          if (tag.startsWith("\\an")) {
            const m = tag.match(/^\\an([1-9])/);
            if (m) alignment = Number(m[1]);
          } else if (tag.startsWith("\\move(")) {
            const m = tag.match(/^\\move\(\s*([0-9.-]+)\s*,\s*([0-9.-]+)\s*,\s*([0-9.-]+)\s*,\s*([0-9.-]+)(?:\s*,\s*([0-9.-]+)\s*,\s*([0-9.-]+))?\s*\)/);
            if (m) {
              const x1 = Number(m[1]);
              const y1 = Number(m[2]);
              const x2 = Number(m[3]);
              const y2 = Number(m[4]);
              const t1 = m[5] !== undefined ? Number(m[5]) : 0;
              const t2 = m[6] !== undefined && Number(m[6]) > t1 ? Number(m[6]) : totalMs;
              const p = Math.max(0, Math.min(1, (elapsedMs - t1) / Math.max(1, t2 - t1)));
              posXPct = ((x1 + (x2 - x1) * p) / doc.playResX) * 100;
              posYPct = ((y1 + (y2 - y1) * p) / doc.playResY) * 100;
            }
          } else if (tag.startsWith("\\pos(")) {
            const m = tag.match(/^\\pos\(\s*([0-9.-]+)\s*,\s*([0-9.-]+)\s*\)/);
            if (m) {
              posXPct = (Number(m[1]) / doc.playResX) * 100;
              posYPct = (Number(m[2]) / doc.playResY) * 100;
            }
          } else if (tag.startsWith("\\fade(")) {
            const m = tag.match(/^\\fade\(\s*([0-9.-]+)\s*,\s*([0-9.-]+)\s*,\s*([0-9.-]+)\s*,\s*([0-9.-]+)\s*,\s*([0-9.-]+)\s*,\s*([0-9.-]+)\s*,\s*([0-9.-]+)\s*\)/);
            if (m) {
              const a1 = 1 - Number(m[1]) / 255;
              const a2 = 1 - Number(m[2]) / 255;
              const a3 = 1 - Number(m[3]) / 255;
              const t1 = Number(m[4]);
              const t2 = Number(m[5]);
              const t3 = Number(m[6]);
              const t4 = Number(m[7]);
              if (elapsedMs < t1) opacity = a1;
              else if (elapsedMs < t2) opacity = a1 + ((a2 - a1) * (elapsedMs - t1)) / Math.max(1, t2 - t1);
              else if (elapsedMs < t3) opacity = a2;
              else if (elapsedMs < t4) opacity = a2 + ((a3 - a2) * (elapsedMs - t3)) / Math.max(1, t4 - t3);
              else opacity = a3;
            }
          } else if (tag.startsWith("\\fad(")) {
            const m = tag.match(/^\\fad\(\s*([0-9.-]+)\s*,\s*([0-9.-]+)\s*\)/);
            if (m) {
              const fIn = Number(m[1]);
              const fOut = Number(m[2]);
              let fo = 1;
              if (fIn > 0 && elapsedMs < fIn) fo = Math.min(fo, elapsedMs / fIn);
              const rem = totalMs - elapsedMs;
              if (fOut > 0 && rem < fOut) fo = Math.min(fo, rem / fOut);
              opacity = Math.max(0, Math.min(1, fo));
            }
          } else if (tag.startsWith("\\frz") || tag.startsWith("\\fr")) {
            const m = tag.match(/^\\frz?([+-]?[0-9.]+)/);
            if (m) rotateDeg = -Number(m[1]);
          } else if (tag.startsWith("\\fscx")) {
            const m = tag.match(/^\\fscx([0-9.]+)/);
            if (m) scaleX = Math.max(0.1, Number(m[1]) / 100);
          } else if (tag.startsWith("\\fscy")) {
            const m = tag.match(/^\\fscy([0-9.]+)/);
            if (m) scaleY = Math.max(0.1, Number(m[1]) / 100);
          } else if (tag.startsWith("\\fsp")) {
            const m = tag.match(/^\\fsp([+-]?[0-9.]+)/);
            if (m) cur.spacing = Number(m[1]);
          } else if (tag.startsWith("\\fn")) {
            const name = tag.slice(3).trim();
            if (name) cur.fontName = name;
          } else if (tag.startsWith("\\fs")) {
            const m = tag.match(/^\\fs([0-9.]+)/);
            if (m) cur.fontSize = Math.max(8, Number(m[1]));
          } else if (tag.startsWith("\\bord")) {
            const m = tag.match(/^\\bord([0-9.]+)/);
            if (m) cur.outline = Number(m[1]);
          } else if (tag.startsWith("\\shad")) {
            const m = tag.match(/^\\shad([0-9.]+)/);
            if (m) cur.shadow = Number(m[1]);
          } else if (tag.startsWith("\\blur") || tag.startsWith("\\be")) {
            const m = tag.match(/^\\(?:blur|be)([0-9.]+)/);
            if (m) blurPx = Number(m[1]) * scale;
          } else if (tag.startsWith("\\1c") || tag.startsWith("\\c&")) {
            const m = tag.match(/^\\1?c(&H[0-9A-Fa-f]+&?)/);
            if (m) cur.primaryColor = parseAssColor(m[1]);
          } else if (tag.startsWith("\\2c")) {
            const m = tag.match(/^\\2c(&H[0-9A-Fa-f]+&?)/);
            if (m) cur.secondaryColor = parseAssColor(m[1]);
          } else if (tag.startsWith("\\3c")) {
            const m = tag.match(/^\\3c(&H[0-9A-Fa-f]+&?)/);
            if (m) cur.outlineColor = parseAssColor(m[1]);
          } else if (tag.startsWith("\\alpha") || tag.startsWith("\\1a")) {
            const m = tag.match(/^\\(?:alpha|1a)(&H[0-9A-Fa-f]+&?)/);
            if (m) {
              const av = parseAssAlpha(m[1]);
              cur.primaryColor = applyAlphaToRgba(cur.primaryColor, av);
              if (tag.startsWith("\\alpha")) {
                cur.outlineColor = applyAlphaToRgba(cur.outlineColor, av);
              }
            }
          } else if (tag === "\\b1" || tag.startsWith("\\b7") || tag.startsWith("\\b8") || tag.startsWith("\\b9")) {
            cur.bold = true;
          } else if (tag === "\\b0" || tag.startsWith("\\b4")) {
            cur.bold = false;
          } else if (tag === "\\i1") {
            cur.italic = true;
          } else if (tag === "\\i0") {
            cur.italic = false;
          } else if (tag === "\\u1") {
            cur.underline = true;
          } else if (tag === "\\u0") {
            cur.underline = false;
          } else if (tag === "\\s1") {
            cur.strikeOut = true;
          } else if (tag === "\\s0") {
            cur.strikeOut = false;
          } else if (tag.startsWith("\\r")) {
            const targetName = tag.slice(2).trim();
            const resetStyle = (targetName && doc.styles[targetName]) || baseStyle;
            cur = makeSpanState(resetStyle);
          } else if (/^\\(?:kf|ko|K|k)\d+/.test(tag)) {
            const m = tag.match(/^\\(?:kf|ko|K|k)(\d+)/);
            if (m) {
              const durMs = Number(m[1]) * 10;
              cur.karaokeStartMs = karaokeCursorMs;
              cur.karaokeDurMs = Math.max(1, durMs);
              karaokeCursorMs += durMs;
            }
          }
        }
      };

      let match: RegExpExecArray | null;
      while ((match = tokenRe.exec(ev.text)) !== null) {
        if (match.index > lastIdx) {
          pushChunk(ev.text.slice(lastIdx, match.index));
        }
        const tok = match[0];
        if (tok === "\\N" || tok === "\\n") {
          lines.push([]);
        } else if (tok === "\\h") {
          pushChunk("\u00A0");
        } else if (tok.startsWith("{")) {
          applyTagBlock(tok);
        }
        lastIdx = tokenRe.lastIndex;
      }
      if (lastIdx < ev.text.length) {
        pushChunk(ev.text.slice(lastIdx));
      }

      const textLines = lines.map((ln) => ln.map((sp) => sp.text).join(""));
      const marginVPx = (ev.marginV > 0 ? ev.marginV : baseStyle.marginV) / doc.playResY;

      return {
        key: `${ev.start}-${ev.end}-${idx}`,
        layer: ev.layer,
        textLines,
        lines,
        color: cur.primaryColor,
        outlineColor: cur.outlineColor,
        fontFamily: fontStack(baseStyle.fontName),
        fontSizePx: Math.max(12, Math.round(baseStyle.fontSize * scale * 0.78 * fontScale)),
        bold: baseStyle.bold,
        italic: baseStyle.italic,
        outline: Math.max(1, baseStyle.outline * scale),
        shadow: Math.max(0, baseStyle.shadow * scale),
        alignment,
        posXPct,
        posYPct,
        marginVPct: Math.max(2, Math.min(40, marginVPx * 100)),
        opacity: Math.max(0, Math.min(1, opacity)),
        rotateDeg,
        scaleX,
        scaleY,
        blurPx,
      };
    })
    .filter((c) => {
      const joined = c.textLines.join("").trim();
      return joined.length > 0 && !joined.startsWith("m ");
    });
}

export function parseVttCues(vtt: string): SubtitleCueSimple[] {
  const lines = vtt
    .replace(/^\uFEFF/, "")
    .replace(/\r\n/g, "\n")
    .replace(/\r/g, "\n")
    .split("\n");
  const cues: SubtitleCueSimple[] = [];
  const timeRe = /^(\d{1,2}:\d{2}(?::\d{2})?[.,]\d{1,3})\s*-->\s*(\d{1,2}:\d{2}(?::\d{2})?[.,]\d{1,3})/;

  const toSec = (s: string) => {
    const clean = s.replace(",", ".");
    const p = clean.split(":").map(Number);
    if (p.length === 3) return p[0] * 3600 + p[1] * 60 + p[2];
    if (p.length === 2) return p[0] * 60 + p[1];
    return 0;
  };

  let i = 0;
  while (i < lines.length) {
    const m = lines[i].match(timeRe);
    if (m) {
      const start = toSec(m[1]);
      const end = toSec(m[2]);
      i++;
      const body: string[] = [];
      while (i < lines.length && lines[i].trim() !== "") {
        body.push(lines[i].replace(/<[^>]+>/g, ""));
        i++;
      }
      if (body.length > 0 && end > start) {
        cues.push({ start, end, text: body.join("\n") });
      }
    } else {
      i++;
    }
  }
  return cues;
}
