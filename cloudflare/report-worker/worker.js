// SPT 模组管理器问题日志收件 Worker（纯 Worker + KV，24 小时在线收件）
// 公开上传端点：POST /api/v1/reports（需 X-Report-Key，限流 + ZIP 魔数与大小校验）
// 管理拉取端点：GET /api/admin/reports、GET/DELETE /api/admin/reports/:id（需 Bearer ADMIN_TOKEN）

const MAX_UPLOAD_BYTES = 8 * 1024 * 1024;
const MIN_UPLOAD_BYTES = 64;
const MAX_META_HEADER_BYTES = 4096;
const MAX_KV_META_BYTES = 900;
const REPORT_TTL_SECONDS = 90 * 24 * 60 * 60; // 90 天
const RATE_WINDOW_SECONDS = 600; // 10 分钟
const RATE_MAX_UPLOADS = 6;
const REPORT_ID_RE = /^[A-Za-z0-9_-]{8,64}$/;

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder("utf-8", { fatal: false });

function json(data, status = 200, extraHeaders = {}) {
  return new Response(JSON.stringify(data), {
    status,
    headers: {
      "Content-Type": "application/json; charset=utf-8",
      "Cache-Control": "no-store",
      ...extraHeaders,
    },
  });
}

function logEvent(event, fields = {}) {
  console.log(JSON.stringify({ ts: new Date().toISOString(), event, ...fields }));
}

function toHex(buffer) {
  const bytes = new Uint8Array(buffer);
  let out = "";
  for (let i = 0; i < bytes.length; i++) {
    out += bytes[i].toString(16).padStart(2, "0");
  }
  return out;
}

async function sha256Hex(input) {
  const bytes = typeof input === "string" ? textEncoder.encode(input) : input;
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return toHex(digest);
}

// 双方先求定长 SHA-256 摘要，再用 timingSafeEqual 常量时间比对，避免长度差异抛异常或泄露长度。
async function timingSafeMatch(a, b) {
  if (typeof a !== "string" || typeof b !== "string" || a.length === 0 || b.length === 0) {
    return false;
  }
  const [da, db] = await Promise.all([
    crypto.subtle.digest("SHA-256", textEncoder.encode(a)),
    crypto.subtle.digest("SHA-256", textEncoder.encode(b)),
  ]);
  return crypto.subtle.timingSafeEqual(new Uint8Array(da), new Uint8Array(db));
}

function generateReportId(now = new Date()) {
  const pad = (n, len = 2) => String(n).padStart(len, "0");
  const stamp =
    `${now.getUTCFullYear()}${pad(now.getUTCMonth() + 1)}${pad(now.getUTCDate())}` +
    `-${pad(now.getUTCHours())}${pad(now.getUTCMinutes())}${pad(now.getUTCSeconds())}`;
  const rand = new Uint8Array(4);
  crypto.getRandomValues(rand);
  return `${stamp}-${toHex(rand)}`;
}

function clipText(val, maxLen) {
  if (typeof val !== "string") return "";
  return val.replace(/[\r\n\t]+/g, " ").trim().slice(0, maxLen);
}

function base64ToUtf8(b64) {
  const binary = atob(b64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return textDecoder.decode(bytes);
}

function utf8ToBase64(text) {
  const bytes = textEncoder.encode(text);
  let binary = "";
  for (let i = 0; i < bytes.length; i++) {
    binary += String.fromCharCode(bytes[i]);
  }
  return btoa(binary);
}

function parseReportMeta(headerVal) {
  const empty = {
    title: "",
    category: "other",
    appVersion: "",
    sptVersion: "",
    osVersion: "",
    fileCount: 0,
  };
  if (!headerVal || headerVal.length > MAX_META_HEADER_BYTES) return empty;
  try {
    const raw = JSON.parse(base64ToUtf8(headerVal.trim()));
    if (!raw || typeof raw !== "object") return empty;
    return {
      title: clipText(raw.title, 120),
      category: clipText(raw.category, 40) || "other",
      appVersion: clipText(raw.appVersion, 32),
      sptVersion: clipText(raw.sptVersion, 64),
      osVersion: clipText(raw.osVersion, 64),
      fileCount: Number.isFinite(Number(raw.fileCount)) ? Math.max(0, Math.min(200, Math.floor(Number(raw.fileCount)))) : 0,
    };
  } catch {
    return empty;
  }
}

function fitKvMetadata(meta) {
  const candidate = { ...meta };
  const enc = () => textEncoder.encode(JSON.stringify(candidate)).byteLength;
  if (enc() <= MAX_KV_META_BYTES) return candidate;
  candidate.title = clipText(candidate.title, 60);
  if (enc() <= MAX_KV_META_BYTES) return candidate;
  candidate.sptVersion = clipText(candidate.sptVersion, 32);
  candidate.osVersion = clipText(candidate.osVersion, 32);
  if (enc() <= MAX_KV_META_BYTES) return candidate;
  candidate.title = clipText(candidate.title, 24);
  return candidate;
}

function isZipMagic(buf) {
  if (buf.byteLength < 4) return false;
  const b = new Uint8Array(buf, 0, 4);
  return b[0] === 0x50 && b[1] === 0x4b && b[2] === 0x03 && b[3] === 0x04;
}

async function checkRateLimit(env, request) {
  const ip = request.headers.get("CF-Connecting-IP") || "unknown";
  const hash = (await sha256Hex(ip)).slice(0, 16);
  const key = `rl:${hash}`;
  const currentRaw = await env.REPORTS_KV.get(key);
  const current = currentRaw ? Number.parseInt(currentRaw, 10) : 0;
  const count = Number.isFinite(current) && current > 0 ? current : 0;
  if (count >= RATE_MAX_UPLOADS) {
    return { allowed: false, hash, count };
  }
  await env.REPORTS_KV.put(key, String(count + 1), { expirationTtl: RATE_WINDOW_SECONDS });
  return { allowed: true, hash, count: count + 1 };
}

async function requireAdmin(request, env) {
  const auth = request.headers.get("Authorization") || "";
  const token = auth.startsWith("Bearer ") ? auth.slice(7).trim() : "";
  const ok = await timingSafeMatch(token, env.ADMIN_TOKEN || "");
  if (!ok) {
    logEvent("admin_auth_failed", { path: new URL(request.url).pathname });
    return json({ ok: false, error: "unauthorized" }, 401);
  }
  return null;
}

async function handleUpload(request, env) {
  const reportKey = request.headers.get("X-Report-Key") || "";
  const keyOk = await timingSafeMatch(reportKey, env.UPLOAD_KEY || "");
  if (!keyOk) {
    logEvent("upload_auth_failed");
    return json({ ok: false, error: "forbidden" }, 403);
  }

  const contentType = (request.headers.get("Content-Type") || "").toLowerCase();
  if (!contentType.startsWith("application/zip")) {
    return json({ ok: false, error: "content_type_must_be_zip" }, 400);
  }

  const contentLenHeader = request.headers.get("Content-Length");
  if (contentLenHeader) {
    const declared = Number.parseInt(contentLenHeader, 10);
    if (Number.isFinite(declared) && declared > MAX_UPLOAD_BYTES) {
      return json({ ok: false, error: "payload_too_large", maxBytes: MAX_UPLOAD_BYTES }, 413);
    }
  }

  const rl = await checkRateLimit(env, request);
  if (!rl.allowed) {
    logEvent("upload_rate_limited", { ipHash: rl.hash, count: rl.count });
    return json(
      { ok: false, error: "rate_limited", retryAfter: RATE_WINDOW_SECONDS },
      429,
      { "Retry-After": String(RATE_WINDOW_SECONDS) }
    );
  }

  const bodyBuf = await request.arrayBuffer();
  if (bodyBuf.byteLength > MAX_UPLOAD_BYTES) {
    return json({ ok: false, error: "payload_too_large", maxBytes: MAX_UPLOAD_BYTES }, 413);
  }
  if (bodyBuf.byteLength < MIN_UPLOAD_BYTES || !isZipMagic(bodyBuf)) {
    logEvent("upload_invalid_zip", { size: bodyBuf.byteLength });
    return json({ ok: false, error: "invalid_zip_archive" }, 400);
  }

  const now = new Date();
  const receivedAt = now.toISOString();
  const reportId = generateReportId(now);
  const sha256 = await sha256Hex(bodyBuf);
  const parsed = parseReportMeta(request.headers.get("X-Report-Meta"));
  const metadata = fitKvMetadata({
    ...parsed,
    reportId,
    receivedAt,
    size: bodyBuf.byteLength,
    sha256,
  });

  await env.REPORTS_KV.put(`bundle:${reportId}`, bodyBuf, {
    expirationTtl: REPORT_TTL_SECONDS,
    metadata,
  });

  logEvent("upload_accepted", {
    reportId,
    size: bodyBuf.byteLength,
    category: metadata.category,
    appVersion: metadata.appVersion,
    fileCount: metadata.fileCount,
  });

  return json(
    { ok: true, reportId, receivedAt, size: bodyBuf.byteLength, sha256 },
    201
  );
}

async function handleAdminList(url, env) {
  const cursor = url.searchParams.get("cursor") || undefined;
  const rawLimit = Number.parseInt(url.searchParams.get("limit") || "100", 10);
  const limit = Number.isFinite(rawLimit) ? Math.max(1, Math.min(1000, rawLimit)) : 100;
  const listed = await env.REPORTS_KV.list({ prefix: "bundle:", cursor, limit });
  const reports = listed.keys.map((k) => ({
    key: k.name,
    id: k.name.slice(7),
    expiration: k.expiration ?? null,
    metadata: k.metadata ?? {},
  }));
  logEvent("admin_list", { count: reports.length, listComplete: listed.list_complete });
  return json({
    ok: true,
    reports,
    cursor: listed.cursor ?? null,
    list_complete: listed.list_complete,
  });
}

async function handleAdminGet(id, env) {
  if (!REPORT_ID_RE.test(id)) {
    return json({ ok: false, error: "invalid_report_id" }, 400);
  }
  const { value, metadata } = await env.REPORTS_KV.getWithMetadata(`bundle:${id}`, "arrayBuffer");
  if (!value) {
    return json({ ok: false, error: "not_found" }, 404);
  }
  const meta = metadata && typeof metadata === "object" ? metadata : {};
  const headers = {
    "Content-Type": "application/zip",
    "Cache-Control": "no-store",
    "X-Report-Id": id,
    "X-Report-Sha256": typeof meta.sha256 === "string" ? meta.sha256 : "",
    "X-Report-Meta": utf8ToBase64(JSON.stringify(meta)),
    "Content-Disposition": `attachment; filename="${id}.zip"`,
  };
  logEvent("admin_get", { reportId: id, size: value.byteLength });
  return new Response(value, { status: 200, headers });
}

async function handleAdminDelete(id, env) {
  if (!REPORT_ID_RE.test(id)) {
    return json({ ok: false, error: "invalid_report_id" }, 400);
  }
  await env.REPORTS_KV.delete(`bundle:${id}`);
  logEvent("admin_delete", { reportId: id });
  return json({ ok: true, deleted: id });
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const { pathname } = url;
    const method = request.method.toUpperCase();

    try {
      if (method === "GET" && pathname === "/health") {
        return json({ ok: true, service: "spt-report-worker", now: new Date().toISOString() });
      }

      if (method === "POST" && pathname === "/api/v1/reports") {
        return await handleUpload(request, env);
      }

      if (pathname === "/api/admin/reports" && method === "GET") {
        const denied = await requireAdmin(request, env);
        if (denied) return denied;
        return await handleAdminList(url, env);
      }

      if (pathname.startsWith("/api/admin/reports/")) {
        const denied = await requireAdmin(request, env);
        if (denied) return denied;
        const id = pathname.slice("/api/admin/reports/".length);
        if (method === "GET") return await handleAdminGet(id, env);
        if (method === "DELETE") return await handleAdminDelete(id, env);
      }

      return json({ ok: false, error: "not_found" }, 404);
    } catch (err) {
      logEvent("unhandled_error", {
        method,
        path: pathname,
        message: err instanceof Error ? err.message : String(err),
      });
      return json({ ok: false, error: "internal_error" }, 500);
    }
  },
};
