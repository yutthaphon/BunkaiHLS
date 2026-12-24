export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let val = bytes;
  let idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx++;
  }
  return `${val.toFixed(idx === 0 ? 0 : val >= 100 ? 0 : 1)} ${units[idx]}`;
}

export function formatDuration(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "00:00";
  const total = Math.floor(seconds);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) {
    return `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  }
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

export function formatDurationPrecise(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "00:00.00";
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = seconds % 60;
  const ss = s.toFixed(2).padStart(5, "0");
  if (h > 0) {
    return `${h}:${String(m).padStart(2, "0")}:${ss}`;
  }
  return `${String(m).padStart(2, "0")}:${ss}`;
}

export function defaultOutputDirForMkv(inputPath: string): string {
  const normalized = inputPath.replace(/\//g, "\\");
  const lastSlash = normalized.lastIndexOf("\\");
  const dir = lastSlash >= 0 ? normalized.slice(0, lastSlash) : "";
  const file = lastSlash >= 0 ? normalized.slice(lastSlash + 1) : normalized;
  const dot = file.lastIndexOf(".");
  const stem = dot > 0 ? file.slice(0, dot) : file;
  const safeStem = stem.replace(/[<>:"/\\|?*]+/g, "_");
  return dir ? `${dir}\\${safeStem}_hls` : `${safeStem}_hls`;
}

export function langBadge(lang: string): string {
  const l = (lang || "und").toLowerCase();
  const map: Record<string, string> = {
    tha: "TH",
    th: "TH",
    eng: "EN",
    en: "EN",
    jpn: "JA",
    ja: "JA",
    jp: "JA",
    ara: "AR",
    ar: "AR",
    bul: "BG",
    bg: "BG",
    dan: "DA",
    da: "DA",
    deu: "DE",
    ger: "DE",
    de: "DE",
    ell: "EL",
    gre: "EL",
    el: "EL",
    fra: "FR",
    fre: "FR",
    fr: "FR",
    heb: "HE",
    he: "HE",
    hin: "HI",
    hi: "HI",
    hun: "HU",
    hu: "HU",
    ind: "ID",
    id: "ID",
    ita: "IT",
    it: "IT",
    kor: "KO",
    ko: "KO",
    nld: "NL",
    dut: "NL",
    nl: "NL",
    pol: "PL",
    pl: "PL",
    por: "PT",
    pt: "PT",
    ron: "RO",
    rum: "RO",
    ro: "RO",
    rus: "RU",
    ru: "RU",
    spa: "ES",
    es: "ES",
    srp: "SR",
    sr: "SR",
    tgl: "TL",
    tl: "TL",
    tur: "TR",
    tr: "TR",
    ukr: "UK",
    uk: "UK",
    vie: "VI",
    vi: "VI",
    zho: "ZH",
    chi: "ZH",
    zh: "ZH",
    und: "UND",
  };
  return map[l] ?? l.slice(0, 3).toUpperCase();
}

export function channelLabel(ch: number): string {
  if (ch >= 8) return "7.1";
  if (ch >= 6) return "5.1";
  if (ch === 1) return "1.0";
  return "2.0";
}

export function codecNeedsBrowserBridge(codec: string): boolean {
  const c = codec.toLowerCase();
  return (
    c.includes("ac-3") ||
    c.includes("ac3") ||
    c.includes("ec-3") ||
    c.includes("eac3") ||
    c.includes("dts") ||
    c.includes("dca") ||
    c.includes("truehd") ||
    c.includes("thd") ||
    c.includes("wma") ||
    c.includes("alac")
  );
}
