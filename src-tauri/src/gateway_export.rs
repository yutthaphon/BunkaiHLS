use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GatewayExportConfig {
    pub s3_base_url: String,
    pub allowed_origins: String,
    pub gateway_secret: String,
    #[serde(default = "default_ttl")]
    pub token_ttl_sec: u32,
    #[serde(default = "default_worker_name")]
    pub worker_name: String,
    #[serde(default)]
    pub vault_bucket_name: Option<String>,
    #[serde(default)]
    pub ticket_header: Option<String>,
}

fn default_ttl() -> u32 {
    90
}

fn default_worker_name() -> String {
    "bunkaihls-key-gateway".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GatewayBundlePreview {
    pub cloudflare_worker_ts: String,
    pub cloudflare_wrangler_toml: String,
    pub bun_server_ts: String,
    pub bun_dockerfile: String,
    pub env_example: String,
}

fn parse_origins(raw: &str) -> Vec<String> {
    let list: Vec<String> = raw
        .split(|c| c == ',' || c == '\n' || c == ';')
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if list.is_empty() {
        vec![
            "http://127.0.0.1:4173".to_string(),
            "http://localhost:4173".to_string(),
        ]
    } else {
        list
    }
}

pub fn build_gateway_bundle(cfg: &GatewayExportConfig) -> GatewayBundlePreview {
    let origins = parse_origins(&cfg.allowed_origins);
    let origins_csv = origins.join(", ");
    let origins_csv_tight = origins.join(",");
    let s3_clean = cfg.s3_base_url.trim().trim_end_matches('/');
    let ttl = cfg.token_ttl_sec.clamp(30, 3600);
    let worker_name = if cfg.worker_name.trim().is_empty() {
        "bunkaihls-key-gateway"
    } else {
        cfg.worker_name.trim()
    };
    let vault_bucket = cfg
        .vault_bucket_name
        .as_deref()
        .map(str::trim)
        .unwrap_or("");
    let ticket_hdr = cfg
        .ticket_header
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("X-Bunkai-Ticket");

    let r2_binding_block = if vault_bucket.is_empty() {
        "# Recommended for Stealth v2 zero public exposure:\n# [[r2_buckets]]\n# binding = \"R2_BUCKET\"\n# bucket_name = \"bunkai-vault-private\"\n".to_string()
    } else {
        format!(
            "[[r2_buckets]]\nbinding = \"R2_BUCKET\"\nbucket_name = \"{vault_bucket}\"\n"
        )
    };

    let cloudflare_worker_ts = format!(
        r#"// BunkaiHLS Production Key Gateway v3 (Cloudflare Worker)
// - Supports private R2 Bucket Binding (`R2_BUCKET`) OR authenticated `x-bunkai-internal` fetch
// - Supports ECDH P-256 `POST /api/session` sealing (`BUNKAI_SESSION_V3`, never returns plaintext ep_key)
// - Unwraps BNKK1 v2 (`0x02`) server-side and returns 115-byte `BNKW3\x01` ECDH-wrapped AES-128 key
// - Enforces Origin lock, bounded rate limiting, constant-time HMAC verification, and nonce replay cap

export interface R2ObjectBodyLike {{
  arrayBuffer(): Promise<ArrayBuffer>;
}}

export interface R2BucketLike {{
  get(key: string): Promise<R2ObjectBodyLike | null>;
}}

export interface Env {{
  BUNKAI_S3_BASE: string;
  BUNKAI_GATEWAY_SECRET: string;
  BUNKAI_INTERNAL_R2_SECRET?: string;
  BUNKAI_ALLOWED_ORIGINS: string; // comma-separated exact origins
  BUNKAI_TICKET_HEADER?: string;
  TOKEN_TTL_SEC?: string;
  R2_BUCKET?: R2BucketLike; // private R2 binding (recommended for zero public key/vault exposure)
}}

const ENC = new TextEncoder();
const RATE_BUCKETS = new Map<string, number[]>();
const NONCE_USES = new Map<string, {{ uses: number; exp: number }}>();

function checkRate(bucket: string, ip: string, limit: number, windowMs: number): boolean {{
  const now = Date.now();
  if (RATE_BUCKETS.size > 4000) {{
    for (const [k, list] of RATE_BUCKETS) {{
      const fresh = list.filter((t) => now - t < windowMs);
      if (fresh.length === 0) RATE_BUCKETS.delete(k);
      else RATE_BUCKETS.set(k, fresh);
    }}
  }}
  const key = `${{bucket}}:${{ip}}`;
  const list = (RATE_BUCKETS.get(key) || []).filter((t) => now - t < windowMs);
  if (list.length >= limit) {{
    RATE_BUCKETS.set(key, list);
    return false;
  }}
  list.push(now);
  RATE_BUCKETS.set(key, list);
  return true;
}}

function consumeNonce(nonce: string, maxUses: number, expSec: number): boolean {{
  const nowSec = Math.floor(Date.now() / 1000);
  if (NONCE_USES.size > 4000) {{
    for (const [k, v] of NONCE_USES) if (v.exp < nowSec) NONCE_USES.delete(k);
  }}
  const cur = NONCE_USES.get(nonce) || {{ uses: 0, exp: expSec }};
  if (cur.uses >= maxUses) return false;
  cur.uses += 1;
  NONCE_USES.set(nonce, cur);
  return true;
}}

function timingSafeEqualStr(a: string, b: string): boolean {{
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}}

function toHex(buf: ArrayBuffer | Uint8Array): string {{
  const b = buf instanceof Uint8Array ? buf : new Uint8Array(buf);
  return Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
}}

function hexToBytes(hex: string): Uint8Array {{
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return out;
}}

function bytesToB64url(bytes: Uint8Array): string {{
  let bin = "";
  for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}}

function b64urlToBytes(b64u: string): Uint8Array {{
  const padded = b64u.replace(/-/g, "+").replace(/_/g, "/") + "===".slice((b64u.length + 3) % 4);
  const bin = atob(padded);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}}

function concatBytes(...parts: Uint8Array[]): Uint8Array {{
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let pos = 0;
  for (const p of parts) {{ out.set(p, pos); pos += p.length; }}
  return out;
}}

async function sha256(bytes: Uint8Array): Promise<Uint8Array> {{
  return new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
}}

async function hmacHex(secret: string, msg: string): Promise<string> {{
  const key = await crypto.subtle.importKey("raw", ENC.encode(secret), {{ name: "HMAC", hash: "SHA-256" }}, false, ["sign"]);
  return toHex(await crypto.subtle.sign("HMAC", key, ENC.encode(msg)));
}}

function matchOrigin(req: Request, allowRaw: string): string | null {{
  const raw = req.headers.get("Origin") || req.headers.get("Referer") || "";
  if (!raw) return null;
  try {{
    const u = new URL(raw);
    const origin = `${{u.protocol}}//${{u.host}}`;
    const list = allowRaw.split(",").map((s) => s.trim().replace(/\/+$/, "")).filter(Boolean);
    return list.includes(origin) ? origin : null;
  }} catch {{
    return null;
  }}
}}

async function fetchPrivateObject(env: Env, key: string): Promise<ArrayBuffer | null> {{
  if (env.R2_BUCKET) {{
    const obj = await env.R2_BUCKET.get(key);
    return obj ? obj.arrayBuffer() : null;
  }}
  const s3Base = env.BUNKAI_S3_BASE.replace(/\/+$/, "");
  const headers: Record<string, string> = {{}};
  if (env.BUNKAI_INTERNAL_R2_SECRET) headers["x-bunkai-internal"] = env.BUNKAI_INTERNAL_R2_SECRET;
  const r = await fetch(`${{s3Base}}/${{key}}`, {{ headers, cf: {{ cacheTtl: 0 }} }} as RequestInit);
  return r.ok ? r.arrayBuffer() : null;
}}

async function unsealVault(buf: ArrayBuffer, gatewaySecret: string): Promise<string | null> {{
  if (buf.byteLength !== 64) return null;
  const b = new Uint8Array(buf);
  if (String.fromCharCode(...b.slice(0, 6)) !== "BNKV2\x01") return null;
  const salt16 = b.slice(8, 24);
  const gwHash = await sha256(ENC.encode(gatewaySecret));
  const mask = await sha256(concatBytes(gwHash, ENC.encode("VAULTWRAP"), salt16));
  const epSecret = new Uint8Array(32);
  for (let i = 0; i < 32; i++) epSecret[i] = b[24 + i] ^ mask[i];
  const mac = (await sha256(concatBytes(gwHash, ENC.encode("VAULTMAC"), salt16, epSecret))).slice(0, 8);
  for (let i = 0; i < 8; i++) if (b[56 + i] !== mac[i]) return null;
  return toHex(epSecret);
}}

async function unwrapBnkk2(buf: ArrayBuffer, epKeyHex?: string): Promise<Uint8Array | null> {{
  if (buf.byteLength !== 48) return null;
  const b = new Uint8Array(buf);
  if (String.fromCharCode(...b.slice(0, 5)) !== "BNKK1" || b[5] !== 0x02) return null;
  if (!epKeyHex || epKeyHex.length !== 64) return null;
  const keyBytes = hexToBytes(epKeyHex);
  const salt16 = b.slice(8, 24);
  const mask16 = (await sha256(concatBytes(keyBytes, ENC.encode("KEYWRAP"), salt16))).slice(0, 16);
  const cek = new Uint8Array(16);
  for (let i = 0; i < 16; i++) cek[i] = b[24 + i] ^ mask16[i];
  const tag = (await sha256(concatBytes(keyBytes, ENC.encode("KEYMAC"), salt16, cek))).slice(0, 8);
  for (let i = 0; i < 8; i++) if (b[40 + i] !== tag[i]) return null;
  return cek;
}}

async function sealForClient(clientPubB64: string, prefix: string, infoTag: string, pt: Uint8Array) {{
  const srv = await crypto.subtle.generateKey({{ name: "ECDH", namedCurve: "P-256" }}, true, ["deriveBits"]);
  const cliKey = await crypto.subtle.importKey("raw", b64urlToBytes(clientPubB64), {{ name: "ECDH", namedCurve: "P-256" }}, false, []);
  const shared = new Uint8Array(await crypto.subtle.deriveBits({{ name: "ECDH", public: cliKey }}, srv.privateKey, 256));
  const keyMat = await sha256(concatBytes(shared, ENC.encode(`${{infoTag}}:${{prefix}}`)));
  shared.fill(0);
  const aes = await crypto.subtle.importKey("raw", keyMat, {{ name: "AES-GCM" }}, false, ["encrypt"]);
  keyMat.fill(0);
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const ct = new Uint8Array(await crypto.subtle.encrypt({{ name: "AES-GCM", iv }}, aes, pt));
  const srvPub = new Uint8Array(await crypto.subtle.exportKey("raw", srv.publicKey));
  return {{ srvPub, iv, ct }};
}}

function jsonResp(body: unknown, status: number, origin: string | null): Response {{
  const headers: Record<string, string> = {{
    "Content-Type": "application/json; charset=utf-8",
    "Cache-Control": "no-store",
  }};
  if (origin) headers["Access-Control-Allow-Origin"] = origin;
  return new Response(JSON.stringify(body), {{ status, headers }});
}}

export default {{
  async fetch(req: Request, env: Env): Promise<Response> {{
    const url = new URL(req.url);
    const ttl = Number(env.TOKEN_TTL_SEC || "{ttl}") || {ttl};
    const ticketHeader = (env.BUNKAI_TICKET_HEADER || "{ticket_hdr}").trim();
    const origin = matchOrigin(req, env.BUNKAI_ALLOWED_ORIGINS);
    const ip = req.headers.get("CF-Connecting-IP") || "unknown";

    if (req.method === "OPTIONS") {{
      if (!origin) return new Response("Forbidden", {{ status: 403 }});
      return new Response(null, {{
        status: 204,
        headers: {{
          "Access-Control-Allow-Origin": origin,
          "Access-Control-Allow-Methods": "GET, POST, OPTIONS",
          "Access-Control-Allow-Headers": `Content-Type, Authorization, X-Bunkai-Pub, ${{ticketHeader}}`,
          "Cache-Control": "no-store",
        }},
      }});
    }}

    if (!origin) {{
      return jsonResp({{ error: "Forbidden: Domain Locked" }}, 403, null);
    }}

    if (url.pathname === "/api/session") {{
      if (req.method !== "POST") {{
        return jsonResp({{ error: "Use POST ECDH session handshake" }}, 403, origin);
      }}
      if (!checkRate("sess", ip, 25, 60_000)) {{
        return jsonResp({{ error: "Too many requests" }}, 429, origin);
      }}
      const bodyIn = (await req.json().catch(() => ({{}}))) as {{ prefix?: string; client_pub?: string }};
      const prefix = String(bodyIn.prefix || "").replace(/^\/+|\/+$/g, "");
      const clientPub = String(bodyIn.client_pub || "");
      if (!prefix || prefix.includes("..") || !clientPub) {{
        return jsonResp({{ error: "Invalid handshake payload" }}, 400, origin);
      }}
      const exp = Math.floor(Date.now() / 1000) + ttl;
      const nonce = toHex(crypto.getRandomValues(new Uint8Array(8)));
      const pubThumb = toHex((await sha256(b64urlToBytes(clientPub))).slice(0, 8));
      const uaHash = toHex((await sha256(ENC.encode(req.headers.get("User-Agent") || ""))).slice(0, 8));
      const sig = await hmacHex(env.BUNKAI_GATEWAY_SECRET, `${{prefix}}:${{exp}}:${{nonce}}:${{ip}}:${{uaHash}}:${{pubThumb}}`);

      let epKey: string | undefined;
      const vBuf = await fetchPrivateObject(env, `${{prefix}}/vault.bin`);
      if (vBuf) epKey = (await unsealVault(vBuf, env.BUNKAI_GATEWAY_SECRET)) || undefined;
      const sealed = await sealForClient(clientPub, prefix, "BUNKAI_SESSION_V3", ENC.encode(JSON.stringify({{ ep_key: epKey }})));

      return jsonResp(
        {{
          v: 3,
          server_pub: bytesToB64url(sealed.srvPub),
          iv: bytesToB64url(sealed.iv),
          sealed: bytesToB64url(sealed.ct),
          token: `${{exp}}.${{nonce}}.${{sig}}`,
          expires_in: ttl,
          key_gateway: `${{url.origin}}/api/key`,
        }},
        200,
        origin
      );
    }}

    if (url.pathname === "/api/key") {{
      if (!checkRate("key", ip, 40, 60_000)) {{
        return new Response("Too many requests", {{ status: 429, headers: {{ "Access-Control-Allow-Origin": origin, "Cache-Control": "no-store" }} }});
      }}
      const prefix = (url.searchParams.get("prefix") || "").replace(/^\/+|\/+$/g, "");
      const token = url.searchParams.get("token") || "";
      const clientPub = url.searchParams.get("pub") || req.headers.get("X-Bunkai-Pub") || "";
      const parts = token.split(".");
      const exp = Number(parts[0]);
      if (!prefix || prefix.includes("..") || parts.length !== 3 || !clientPub || !Number.isFinite(exp) || exp < Math.floor(Date.now() / 1000)) {{
        return new Response("Forbidden: Expired or invalid token", {{ status: 403, headers: {{ "Access-Control-Allow-Origin": origin, "Cache-Control": "no-store" }} }});
      }}
      const nonce = parts[1];
      const pubThumb = toHex((await sha256(b64urlToBytes(clientPub))).slice(0, 8));
      const uaHash = toHex((await sha256(ENC.encode(req.headers.get("User-Agent") || ""))).slice(0, 8));
      const expected = await hmacHex(env.BUNKAI_GATEWAY_SECRET, `${{prefix}}:${{exp}}:${{nonce}}:${{ip}}:${{uaHash}}:${{pubThumb}}`);
      if (!timingSafeEqualStr(parts[2], expected) || !consumeNonce(nonce, 6, exp)) {{
        return new Response("Forbidden: Invalid signature or replay", {{ status: 403, headers: {{ "Access-Control-Allow-Origin": origin, "Cache-Control": "no-store" }} }});
      }}

      const kBuf = await fetchPrivateObject(env, `${{prefix}}/key.bin`);
      if (!kBuf) return new Response("Key not found", {{ status: 404, headers: {{ "Access-Control-Allow-Origin": origin, "Cache-Control": "no-store" }} }});
      const vBuf = await fetchPrivateObject(env, `${{prefix}}/vault.bin`);
      const epKey = vBuf ? (await unsealVault(vBuf, env.BUNKAI_GATEWAY_SECRET)) || undefined : undefined;
      const cek = await unwrapBnkk2(kBuf, epKey);
      if (!cek) return new Response("Key unwrap failed (Stealth v2 vault required)", {{ status: 500, headers: {{ "Access-Control-Allow-Origin": origin, "Cache-Control": "no-store" }} }});
      const sealed = await sealForClient(clientPub, prefix, "BUNKAI_CEK_V3", cek);
      cek.fill(0);
      const out = concatBytes(ENC.encode("BNKW3\x01"), sealed.srvPub, sealed.iv, sealed.ct);
      return new Response(out, {{
        status: 200,
        headers: {{ "Content-Type": "application/octet-stream", "Access-Control-Allow-Origin": origin, "Cache-Control": "no-store" }},
      }});
    }}

    return new Response("Not found", {{ status: 404, headers: {{ "Access-Control-Allow-Origin": origin }} }});
  }},
}};
"#
    );

    let cloudflare_wrangler_toml = format!(
        r#"name = "{worker_name}"
main = "worker.ts"
compatibility_date = "2026-01-01"

[vars]
BUNKAI_S3_BASE = "{s3_clean}"
BUNKAI_ALLOWED_ORIGINS = "{origins_csv}"
BUNKAI_TICKET_HEADER = "{ticket_hdr}"
TOKEN_TTL_SEC = "{ttl}"

{r2_binding_block}
# Set secrets via:
#   wrangler secret put BUNKAI_GATEWAY_SECRET
#   wrangler secret put BUNKAI_INTERNAL_R2_SECRET   # only if not using R2_BUCKET binding
"#
    );

    let bun_server_ts = format!(
        r#"// BunkaiHLS Production Key Gateway v3 (Bun Standalone / Docker)
// - ECDH P-256 `POST /api/session` sealing (`BUNKAI_SESSION_V3`, never returns plaintext ep_key)
// - Server-side BNKK1 v2 (`0x02`) unwrap -> 115-byte `BNKW3\x01` ECDH-wrapped AES-128 key
// - Supports Private S3/R2/MinIO Vault via AWS SigV4 OR authenticated `x-bunkai-internal` fetch
// - Bounded rate limiter, TRUST_PROXY IP handling, constant-time HMAC verification, nonce replay cap

import {{ createHash, createHmac, randomBytes, timingSafeEqual }} from "node:crypto";

const PORT = Number(process.env.PORT || 8787);
const S3_BASE = (process.env.BUNKAI_S3_BASE || "{s3_clean}").replace(/\/+$/, "");
const SECRET = process.env.BUNKAI_GATEWAY_SECRET || "";
const INTERNAL_R2_SECRET = process.env.BUNKAI_INTERNAL_R2_SECRET || "";
const TICKET_HEADER = (process.env.BUNKAI_TICKET_HEADER || "{ticket_hdr}").trim();
const TRUST_PROXY = process.env.TRUST_PROXY === "1" || process.env.TRUST_PROXY === "true";

// Optional AWS SigV4 private vault bucket config (recommended for SeaweedFS / MinIO / R2 / S3)
const VAULT_ENDPOINT = (process.env.BUNKAI_VAULT_S3_ENDPOINT || "").replace(/\/+$/, "");
const VAULT_BUCKET = (process.env.BUNKAI_VAULT_BUCKET || "{vault_bucket}").trim();
const VAULT_REGION = (process.env.BUNKAI_VAULT_REGION || "auto").trim();
const VAULT_ACCESS_KEY = (process.env.BUNKAI_VAULT_ACCESS_KEY || "").trim();
const VAULT_SECRET_KEY = (process.env.BUNKAI_VAULT_SECRET_KEY || "").trim();
const VAULT_PATH_STYLE = process.env.BUNKAI_VAULT_PATH_STYLE !== "false";

if (!S3_BASE && !VAULT_BUCKET) throw new Error("BUNKAI_S3_BASE or BUNKAI_VAULT_BUCKET is required");
if (!SECRET) throw new Error("BUNKAI_GATEWAY_SECRET is required");

const ALLOWED_ORIGINS: string[] = (process.env.BUNKAI_ALLOWED_ORIGINS || "{origins_csv_tight}")
  .split(",")
  .map((s) => s.trim().replace(/\/+$/, ""))
  .filter(Boolean);
const TTL_SEC = Number(process.env.TOKEN_TTL_SEC || {ttl});

const ENC = new TextEncoder();
const RATE_BUCKETS = new Map<string, number[]>();
const NONCE_USES = new Map<string, {{ uses: number; exp: number }}>();

const sha256 = (b: Uint8Array) => new Uint8Array(createHash("sha256").update(b).digest());
const sha256Hex = (s: string | Uint8Array) => createHash("sha256").update(s).digest("hex");
const hmacBuf = (key: string | Buffer, msg: string) => createHmac("sha256", key).update(msg).digest();
const cat = (...p: Uint8Array[]) => {{
  const o = new Uint8Array(p.reduce((n, x) => n + x.length, 0));
  let i = 0;
  for (const x of p) {{ o.set(x, i); i += x.length; }}
  return o;
}};
const b64urlToBytes = (s: string) => new Uint8Array(Buffer.from(s, "base64url"));
const bytesToB64url = (b: Uint8Array) => Buffer.from(b).toString("base64url");
const signBound = (prefix: string, exp: number, nonce: string, ip: string, uaHash: string, pubThumb: string) =>
  createHmac("sha256", SECRET).update(`${{prefix}}:${{exp}}:${{nonce}}:${{ip}}:${{uaHash}}:${{pubThumb}}`).digest("hex");

function checkRate(bucket: string, ip: string, limit: number, windowMs: number): boolean {{
  const now = Date.now();
  if (RATE_BUCKETS.size > 4000) {{
    for (const [k, list] of RATE_BUCKETS) {{
      const fresh = list.filter((t) => now - t < windowMs);
      if (fresh.length === 0) RATE_BUCKETS.delete(k);
      else RATE_BUCKETS.set(k, fresh);
    }}
  }}
  const key = `${{bucket}}:${{ip}}`;
  const list = (RATE_BUCKETS.get(key) || []).filter((t) => now - t < windowMs);
  if (list.length >= limit) {{ RATE_BUCKETS.set(key, list); return false; }}
  list.push(now);
  RATE_BUCKETS.set(key, list);
  return true;
}}

function consumeNonce(nonce: string, maxUses: number, expSec: number): boolean {{
  const nowSec = Math.floor(Date.now() / 1000);
  if (NONCE_USES.size > 4000) for (const [k, v] of NONCE_USES) if (v.exp < nowSec) NONCE_USES.delete(k);
  const cur = NONCE_USES.get(nonce) || {{ uses: 0, exp: expSec }};
  if (cur.uses >= maxUses) return false;
  cur.uses += 1;
  NONCE_USES.set(nonce, cur);
  return true;
}}

function unsealVault(buf: ArrayBuffer): string | null {{
  if (buf.byteLength !== 64) return null;
  const b = new Uint8Array(buf);
  if (b[0] !== 0x42 || b[1] !== 0x4e || b[2] !== 0x4b || b[3] !== 0x56 || b[4] !== 0x32 || b[5] !== 0x01) return null;
  const salt16 = b.slice(8, 24);
  const gw = sha256(Buffer.from(SECRET, "utf8"));
  const mask = sha256(cat(gw, Buffer.from("VAULTWRAP"), salt16));
  const ep = new Uint8Array(32);
  for (let i = 0; i < 32; i++) ep[i] = b[24 + i] ^ mask[i];
  const mac = sha256(cat(gw, Buffer.from("VAULTMAC"), salt16, ep)).slice(0, 8);
  for (let i = 0; i < 8; i++) if (b[56 + i] !== mac[i]) return null;
  return Buffer.from(ep).toString("hex");
}}

function unwrapBnkk2(buf: ArrayBuffer, epKeyHex?: string): Uint8Array | null {{
  if (buf.byteLength !== 48) return null;
  const b = new Uint8Array(buf);
  if (b[0] !== 0x42 || b[1] !== 0x4e || b[2] !== 0x4b || b[3] !== 0x4b || b[4] !== 0x31 || b[5] !== 0x02) return null;
  if (!epKeyHex || epKeyHex.length !== 64) return null;
  const keyBytes = Buffer.from(epKeyHex, "hex");
  const salt16 = b.slice(8, 24);
  const mask16 = sha256(cat(keyBytes, Buffer.from("KEYWRAP"), salt16)).slice(0, 16);
  const cek = new Uint8Array(16);
  for (let i = 0; i < 16; i++) cek[i] = b[24 + i] ^ mask16[i];
  const tag = sha256(cat(keyBytes, Buffer.from("KEYMAC"), salt16, cek)).slice(0, 8);
  for (let i = 0; i < 8; i++) if (b[40 + i] !== tag[i]) return null;
  return cek;
}}

async function sealForClient(clientPubB64: string, prefix: string, infoTag: string, pt: Uint8Array) {{
  const srv = await crypto.subtle.generateKey({{ name: "ECDH", namedCurve: "P-256" }}, true, ["deriveBits"]);
  const cliKey = await crypto.subtle.importKey("raw", b64urlToBytes(clientPubB64), {{ name: "ECDH", namedCurve: "P-256" }}, false, []);
  const shared = new Uint8Array(await crypto.subtle.deriveBits({{ name: "ECDH", public: cliKey }}, srv.privateKey, 256));
  const keyMat = sha256(cat(shared, ENC.encode(`${{infoTag}}:${{prefix}}`)));
  shared.fill(0);
  const aes = await crypto.subtle.importKey("raw", keyMat, {{ name: "AES-GCM" }}, false, ["encrypt"]);
  keyMat.fill(0);
  const iv = randomBytes(12);
  const ct = new Uint8Array(await crypto.subtle.encrypt({{ name: "AES-GCM", iv }}, aes, pt));
  const srvPub = new Uint8Array(await crypto.subtle.exportKey("raw", srv.publicKey));
  return {{ srvPub, iv, ct }};
}}

function sigv4EncodePath(p: string): string {{
  return p.split("/").map((seg) => encodeURIComponent(seg).replace(/[!'()*]/g, (c) => `%${{c.charCodeAt(0).toString(16).toUpperCase()}}`)).join("/");
}}

async function fetchPrivateObject(key: string): Promise<ArrayBuffer | null> {{
  if (VAULT_BUCKET && VAULT_ACCESS_KEY && VAULT_SECRET_KEY) {{
    const ep = VAULT_ENDPOINT || `https://s3.${{VAULT_REGION}}.amazonaws.com`;
    const base = new URL(ep);
    const encKey = sigv4EncodePath(key.replace(/^\/+/, ""));
    const url = VAULT_PATH_STYLE
      ? `${{base.protocol}}//${{base.host}}/${{VAULT_BUCKET}}/${{encKey}}`
      : `${{base.protocol}}//${{VAULT_BUCKET}}.${{base.host}}/${{encKey}}`;
    const u = new URL(url);
    const amzDate = new Date().toISOString().replace(/[:-]|\.\d{{3}}/g, "");
    const dateStamp = amzDate.slice(0, 8);
    const payloadHash = sha256Hex("");
    const canonical = `GET\n${{u.pathname}}\n\nhost:${{u.host}}\nx-amz-content-sha256:${{payloadHash}}\nx-amz-date:${{amzDate}}\n\nhost;x-amz-content-sha256;x-amz-date\n${{payloadHash}}`;
    const scope = `${{dateStamp}}/${{VAULT_REGION}}/s3/aws4_request`;
    const stringToSign = `AWS4-HMAC-SHA256\n${{amzDate}}\n${{scope}}\n${{sha256Hex(canonical)}}`;
    const kDate = hmacBuf(`AWS4${{VAULT_SECRET_KEY}}`, dateStamp);
    const kRegion = hmacBuf(kDate, VAULT_REGION);
    const kService = hmacBuf(kRegion, "s3");
    const kSigning = hmacBuf(kService, "aws4_request");
    const signature = createHmac("sha256", kSigning).update(stringToSign).digest("hex");
    const r = await fetch(url, {{
      headers: {{
        "x-amz-date": amzDate,
        "x-amz-content-sha256": payloadHash,
        Authorization: `AWS4-HMAC-SHA256 Credential=${{VAULT_ACCESS_KEY}}/${{scope}}, SignedHeaders=host;x-amz-content-sha256;x-amz-date, Signature=${{signature}}`,
      }},
      cache: "no-store",
    }});
    return r.ok ? r.arrayBuffer() : null;
  }}
  const headers: Record<string, string> = INTERNAL_R2_SECRET ? {{ "x-bunkai-internal": INTERNAL_R2_SECRET }} : {{}};
  const r = await fetch(`${{S3_BASE}}/${{key}}`, {{ headers, cache: "no-store" }});
  return r.ok ? r.arrayBuffer() : null;
}}

function matchOrigin(req: Request): string | null {{
  const raw = req.headers.get("origin") || req.headers.get("referer") || "";
  if (!raw) return null;
  try {{
    const u = new URL(raw);
    const o = `${{u.protocol}}//${{u.host}}`;
    return ALLOWED_ORIGINS.includes(o) ? o : null;
  }} catch {{
    return null;
  }}
}}

function getClientIp(req: Request, srv: {{ requestIP?: (r: Request) => {{ address: string }} | null }}): string {{
  if (TRUST_PROXY) {{
    const cf = req.headers.get("cf-connecting-ip");
    if (cf) return cf.trim();
    const xff = req.headers.get("x-forwarded-for");
    if (xff) return xff.split(",")[0].trim();
  }}
  return srv.requestIP?.(req)?.address || "unknown";
}}

function jsonResp(body: unknown, status: number, origin: string | null): Response {{
  const headers: Record<string, string> = {{
    "Content-Type": "application/json; charset=utf-8",
    "Cache-Control": "no-store",
  }};
  if (origin) headers["Access-Control-Allow-Origin"] = origin;
  return new Response(JSON.stringify(body), {{ status, headers }});
}}

Bun.serve({{
  hostname: "0.0.0.0",
  port: PORT,
  async fetch(req, server) {{
    const url = new URL(req.url);
    const origin = matchOrigin(req);
    const ip = getClientIp(req, server);

    if (req.method === "OPTIONS") {{
      if (!origin) return new Response("Forbidden", {{ status: 403 }});
      return new Response(null, {{
        status: 204,
        headers: {{
          "Access-Control-Allow-Origin": origin,
          "Access-Control-Allow-Methods": "GET, POST, OPTIONS",
          "Access-Control-Allow-Headers": `Content-Type, Authorization, X-Bunkai-Pub, ${{TICKET_HEADER}}`,
          "Cache-Control": "no-store",
        }},
      }});
    }}
    if (!origin) {{
      return jsonResp({{ error: "Forbidden: Domain Locked" }}, 403, null);
    }}

    if (url.pathname === "/api/session") {{
      if (req.method !== "POST") return jsonResp({{ error: "Use POST ECDH session handshake" }}, 403, origin);
      if (!checkRate("sess", ip, 25, 60_000)) return jsonResp({{ error: "Too many requests" }}, 429, origin);
      const bodyIn = (await req.json().catch(() => ({{}}))) as {{ prefix?: string; client_pub?: string }};
      const prefix = String(bodyIn.prefix || "").replace(/^\/+|\/+$/g, "");
      const clientPub = String(bodyIn.client_pub || "");
      if (!prefix || prefix.includes("..") || !clientPub) return jsonResp({{ error: "Invalid handshake payload" }}, 400, origin);
      const exp = Math.floor(Date.now() / 1000) + TTL_SEC;
      const nonce = randomBytes(8).toString("hex");
      const pubThumb = Buffer.from(sha256(b64urlToBytes(clientPub))).subarray(0, 8).toString("hex");
      const uaHash = Buffer.from(sha256(ENC.encode(req.headers.get("user-agent") || ""))).subarray(0, 8).toString("hex");
      const sig = signBound(prefix, exp, nonce, ip, uaHash, pubThumb);

      const vBuf = await fetchPrivateObject(`${{prefix}}/vault.bin`).catch(() => null);
      const epKey = vBuf ? unsealVault(vBuf) || undefined : undefined;
      const sealed = await sealForClient(clientPub, prefix, "BUNKAI_SESSION_V3", ENC.encode(JSON.stringify({{ ep_key: epKey }})));

      return jsonResp(
        {{
          v: 3,
          server_pub: bytesToB64url(sealed.srvPub),
          iv: bytesToB64url(sealed.iv),
          sealed: bytesToB64url(sealed.ct),
          token: `${{exp}}.${{nonce}}.${{sig}}`,
          expires_in: TTL_SEC,
          key_gateway: `${{url.origin}}/api/key`,
        }},
        200,
        origin
      );
    }}

    if (url.pathname === "/api/key") {{
      if (!checkRate("key", ip, 40, 60_000)) {{
        return new Response("Too many requests", {{ status: 429, headers: {{ "Access-Control-Allow-Origin": origin, "Cache-Control": "no-store" }} }});
      }}
      const prefix = (url.searchParams.get("prefix") || "").replace(/^\/+|\/+$/g, "");
      const token = url.searchParams.get("token") || "";
      const clientPub = url.searchParams.get("pub") || req.headers.get("x-bunkai-pub") || "";
      const parts = token.split(".");
      const exp = Number(parts[0]);
      if (!prefix || prefix.includes("..") || parts.length !== 3 || !clientPub || !Number.isFinite(exp) || exp < Math.floor(Date.now() / 1000)) {{
        return new Response("Forbidden: Invalid token", {{ status: 403, headers: {{ "Access-Control-Allow-Origin": origin, "Cache-Control": "no-store" }} }});
      }}
      const nonce = parts[1];
      const pubThumb = Buffer.from(sha256(b64urlToBytes(clientPub))).subarray(0, 8).toString("hex");
      const uaHash = Buffer.from(sha256(ENC.encode(req.headers.get("user-agent") || ""))).subarray(0, 8).toString("hex");
      const expected = Buffer.from(signBound(prefix, exp, nonce, ip, uaHash, pubThumb), "utf8");
      const actual = Buffer.from(parts[2], "utf8");
      if (expected.length !== actual.length || !timingSafeEqual(expected, actual) || !consumeNonce(nonce, 6, exp)) {{
        return new Response("Forbidden: Invalid signature or replay", {{ status: 403, headers: {{ "Access-Control-Allow-Origin": origin, "Cache-Control": "no-store" }} }});
      }}
      const kBuf = await fetchPrivateObject(`${{prefix}}/key.bin`);
      if (!kBuf) return new Response("Key not found", {{ status: 404, headers: {{ "Access-Control-Allow-Origin": origin, "Cache-Control": "no-store" }} }});
      const vBuf = await fetchPrivateObject(`${{prefix}}/vault.bin`).catch(() => null);
      const epKey = vBuf ? unsealVault(vBuf) || undefined : undefined;
      const cek = unwrapBnkk2(kBuf, epKey);
      if (!cek) return new Response("Key unwrap failed (Stealth v2 vault required)", {{ status: 500, headers: {{ "Access-Control-Allow-Origin": origin, "Cache-Control": "no-store" }} }});
      const sealed = await sealForClient(clientPub, prefix, "BUNKAI_CEK_V3", cek);
      cek.fill(0);
      return new Response(cat(ENC.encode("BNKW3\x01"), sealed.srvPub, sealed.iv, sealed.ct), {{
        headers: {{ "Content-Type": "application/octet-stream", "Access-Control-Allow-Origin": origin, "Cache-Control": "no-store" }},
      }});
    }}
    return new Response("Not found", {{ status: 404, headers: {{ "Access-Control-Allow-Origin": origin }} }});
  }},
}});

console.log(`BunkaiHLS Key Gateway v3 listening on :${{PORT}}`);
"#
    );

    let bun_dockerfile = r#"FROM oven/bun:1-alpine
WORKDIR /app
COPY server.ts ./
EXPOSE 8787
CMD ["bun", "run", "server.ts"]
"#
    .to_string();

    let env_example = format!(
        "BUNKAI_S3_BASE={s3_clean}\nBUNKAI_GATEWAY_SECRET={}\nBUNKAI_ALLOWED_ORIGINS={origins_csv_tight}\nBUNKAI_TICKET_HEADER={ticket_hdr}\nTOKEN_TTL_SEC={ttl}\nTRUST_PROXY=false\nPORT=8787\n\n# Optional Private Vault S3/R2 SigV4 credentials (recommended for Stealth v2)\nBUNKAI_VAULT_S3_ENDPOINT=\nBUNKAI_VAULT_BUCKET={vault_bucket}\nBUNKAI_VAULT_REGION=auto\nBUNKAI_VAULT_ACCESS_KEY=\nBUNKAI_VAULT_SECRET_KEY=\nBUNKAI_VAULT_PATH_STYLE=true\n# Or upstream shared header when proxying private HTTP origin\nBUNKAI_INTERNAL_R2_SECRET=\n",
        cfg.gateway_secret.trim(),
    );

    GatewayBundlePreview {
        cloudflare_worker_ts,
        cloudflare_wrangler_toml,
        bun_server_ts,
        bun_dockerfile,
        env_example,
    }
}

#[tauri::command]
pub fn generate_key_gateway_bundle(config: GatewayExportConfig) -> Result<GatewayBundlePreview, String> {
    Ok(build_gateway_bundle(&config))
}

#[tauri::command]
pub fn export_key_gateway_files(export_dir: String, config: GatewayExportConfig) -> Result<Vec<String>, String> {
    let base = PathBuf::from(export_dir.trim());
    let cf_dir = base.join("cloudflare-worker");
    let bun_dir = base.join("bun-docker");
    std::fs::create_dir_all(&cf_dir).map_err(|e| format!("Failed creating {}: {e}", cf_dir.display()))?;
    std::fs::create_dir_all(&bun_dir).map_err(|e| format!("Failed creating {}: {e}", bun_dir.display()))?;

    let b = build_gateway_bundle(&config);
    let files = [
        (cf_dir.join("worker.ts"), b.cloudflare_worker_ts),
        (cf_dir.join("wrangler.toml"), b.cloudflare_wrangler_toml),
        (bun_dir.join("server.ts"), b.bun_server_ts),
        (bun_dir.join("Dockerfile"), b.bun_dockerfile),
        (bun_dir.join(".env.example"), b.env_example),
    ];
    let mut written = Vec::with_capacity(files.len());
    for (p, content) in files {
        std::fs::write(&p, content).map_err(|e| format!("Failed writing {}: {e}", p.display()))?;
        written.push(p.to_string_lossy().to_string());
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_hardened_v3_gateway_without_legacy_leaks() {
        let cfg = GatewayExportConfig {
            s3_base_url: "https://cdn.example.com".to_string(),
            allowed_origins: "https://watch.example.com".to_string(),
            gateway_secret: "test-secret".to_string(),
            token_ttl_sec: 90,
            worker_name: "test-gw".to_string(),
            vault_bucket_name: Some("vod-vault-priv".to_string()),
            ticket_header: None,
        };
        let b = build_gateway_bundle(&cfg);
        for (name, txt) in [
            ("worker", &b.cloudflare_worker_ts),
            ("wrangler", &b.cloudflare_wrangler_toml),
            ("bun", &b.bun_server_ts),
            ("env", &b.env_example),
        ] {
            assert!(
                !txt.to_ascii_lowercase().contains("shinka"),
                "{name} contains forbidden site reference"
            );
            assert!(
                !txt.contains("BunkaiHLS_Stealth_Shield_2026_v1"),
                "{name} contains retired v1 master key"
            );
        }
        assert!(b.cloudflare_worker_ts.contains("BUNKAI_SESSION_V3"));
        assert!(b.cloudflare_worker_ts.contains("BNKW3"));
        assert!(b.cloudflare_worker_ts.contains("req.method !== \"POST\""));
        assert!(b.cloudflare_wrangler_toml.contains("bucket_name = \"vod-vault-priv\""));
        assert!(b.bun_server_ts.contains("BUNKAI_SESSION_V3"));
        assert!(b.bun_server_ts.contains("BNKW3"));
        assert!(b.env_example.contains("BUNKAI_VAULT_BUCKET=vod-vault-priv"));
    }
}
