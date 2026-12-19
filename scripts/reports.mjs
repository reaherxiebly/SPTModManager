#!/usr/bin/env node
// SPT 模组管理器问题上报同步、汇总与 GitHub Issue 提交工具（零外部依赖）。
// 子命令：
//   pull    [--keep-remote]                   从 Cloudflare KV 拉取新上报、校验 SHA-256、解压落盘、刷新汇总
//   summary                                   重新生成 ISSUES-SUMMARY.md 问题清单
//   submit  --id <id> | --all-pending [--dry-run] [--repo owner/repo]  提交到 GitHub Issues
//   ignore  --id <id> [--reason "..."]        标记忽略某条上报并刷新汇总

import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import crypto from "node:crypto";
import os from "node:os";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, "..");
const DEFAULT_REPO = "reaherxiebly/SPTModManager";

function parseArgs(argv) {
  const cmd = argv[2] || "summary";
  const flags = {};
  for (let i = 3; i < argv.length; i++) {
    const a = argv[i];
    if (a.startsWith("--")) {
      const key = a.slice(2);
      const next = argv[i + 1];
      if (next && !next.startsWith("--")) {
        flags[key] = next;
        i++;
      } else {
        flags[key] = true;
      }
    }
  }
  return { cmd, flags };
}

function loadEnvFile(filePath) {
  const out = {};
  if (!fs.existsSync(filePath)) return out;
  const text = fs.readFileSync(filePath, "utf8");
  for (const rawLine of text.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) continue;
    const eq = line.indexOf("=");
    if (eq <= 0) continue;
    const k = line.slice(0, eq).trim();
    let v = line.slice(eq + 1).trim();
    if ((v.startsWith('"') && v.endsWith('"')) || (v.startsWith("'") && v.endsWith("'"))) {
      v = v.slice(1, -1);
    }
    out[k] = v;
  }
  return out;
}

function loadConfig() {
  const candidates = [
    path.join(REPO_ROOT, ".env.report"),
    path.join(process.cwd(), ".env.report"),
  ];
  let fileEnv = {};
  for (const p of candidates) {
    if (fs.existsSync(p)) {
      fileEnv = { ...loadEnvFile(p), ...fileEnv };
    }
  }
  const workerUrl = (process.env.REPORT_WORKER_URL || fileEnv.REPORT_WORKER_URL || "").replace(/\/+$/, "");
  const adminToken = process.env.REPORT_ADMIN_TOKEN || fileEnv.REPORT_ADMIN_TOKEN || "";
  const defaultOut = fs.existsSync("E:\\Games\\Mods\\SPTModManager")
    ? "E:\\Games\\Mods\\SPTModManager\\reports"
    : path.join(REPO_ROOT, "reports");
  const outDir = process.env.REPORT_OUT_DIR || fileEnv.REPORT_OUT_DIR || defaultOut;
  return { workerUrl, adminToken, outDir };
}

function ensureDir(dir) {
  fs.mkdirSync(dir, { recursive: true });
}

function readIndex(outDir) {
  const p = path.join(outDir, "index.json");
  if (!fs.existsSync(p)) return [];
  try {
    const data = JSON.parse(fs.readFileSync(p, "utf8"));
    return Array.isArray(data) ? data : [];
  } catch {
    return [];
  }
}

function writeIndex(outDir, items) {
  ensureDir(outDir);
  const p = path.join(outDir, "index.json");
  const tmp = p + ".tmp";
  fs.writeFileSync(tmp, JSON.stringify(items, null, 2) + "\n", "utf8");
  fs.renameSync(tmp, p);
}

// 安全纯 Node ZIP 解压（支持 Store/Deflate，拦截路径穿越）。
function safeZipTarget(baseDir, entryName) {
  const normalized = entryName.replace(/\\/g, "/");
  if (!normalized || normalized.startsWith("/") || /^[A-Za-z]:/.test(normalized) || normalized.includes("\0")) {
    throw new Error(`拒绝不安全的 ZIP 路径: ${entryName}`);
  }
  const parts = normalized.split("/").filter(Boolean);
  if (parts.some((seg) => seg === ".." || seg === ".")) {
    throw new Error(`拒绝包含越级段的 ZIP 路径: ${entryName}`);
  }
  const target = path.resolve(baseDir, ...parts);
  const baseResolved = path.resolve(baseDir) + path.sep;
  if (!target.startsWith(baseResolved)) {
    throw new Error(`拒绝越出目标目录的 ZIP 路径: ${entryName}`);
  }
  return target;
}

function extractZipBuffer(buf, destDir) {
  ensureDir(destDir);
  // 查找 End of Central Directory (0x06054b50)
  let eocdOffset = -1;
  const minOffset = Math.max(0, buf.length - 65557);
  for (let i = buf.length - 22; i >= minOffset; i--) {
    if (buf.readUInt32LE(i) === 0x06054b50) {
      eocdOffset = i;
      break;
    }
  }
  if (eocdOffset < 0) throw new Error("无效的 ZIP 文件：找不到中央目录结尾");

  const entryCount = buf.readUInt16LE(eocdOffset + 10);
  const cdOffset = buf.readUInt32LE(eocdOffset + 16);
  let pos = cdOffset;
  const extracted = [];

  for (let idx = 0; idx < entryCount; idx++) {
    if (buf.readUInt32LE(pos) !== 0x02014b50) {
      throw new Error(`无效的 ZIP 中央目录头 (index=${idx})`);
    }
    const method = buf.readUInt16LE(pos + 10);
    const compSize = buf.readUInt32LE(pos + 20);
    const nameLen = buf.readUInt16LE(pos + 28);
    const extraLen = buf.readUInt16LE(pos + 30);
    const commentLen = buf.readUInt16LE(pos + 32);
    const localHeaderOffset = buf.readUInt32LE(pos + 42);
    const entryName = buf.subarray(pos + 46, pos + 46 + nameLen).toString("utf8");
    pos += 46 + nameLen + extraLen + commentLen;

    if (entryName.endsWith("/")) {
      ensureDir(safeZipTarget(destDir, entryName));
      continue;
    }
    if (buf.readUInt32LE(localHeaderOffset) !== 0x04034b50) {
      throw new Error(`无效的 ZIP 本地文件头: ${entryName}`);
    }
    const lhNameLen = buf.readUInt16LE(localHeaderOffset + 26);
    const lhExtraLen = buf.readUInt16LE(localHeaderOffset + 28);
    const dataStart = localHeaderOffset + 30 + lhNameLen + lhExtraLen;
    const rawSlice = buf.subarray(dataStart, dataStart + compSize);

    let data;
    if (method === 0) {
      data = rawSlice;
    } else if (method === 8) {
      data = zlib.inflateRawSync(rawSlice);
    } else {
      throw new Error(`不支持的 ZIP 压缩方式 (${method}): ${entryName}`);
    }

    const outPath = safeZipTarget(destDir, entryName);
    ensureDir(path.dirname(outPath));
    fs.writeFileSync(outPath, data);
    extracted.push(entryName);
  }
  return extracted;
}

function redactText(text) {
  return String(text || "")
    .replace(/([A-Za-z]:\\Users\\)[^\\/:*?<>"|\r\n]+/gi, "$1<USER>")
    .replace(/([A-Za-z]:\/Users\/)[^\\/:*?<>"|\r\n]+/gi, "$1<USER>")
    .replace(/(https?|socks5h?):\/\/([^:@\s/]+):([^@\s/]+)@/gi, "$1://<REDACTED>@")
    .replace(/(Authorization\s*:\s*Bearer\s+)[^\s,;\]}]+/gi, "$1<REDACTED>")
    .replace(/((?:X-Report-Key|X-Api-Key|Api-Key|Cookie|Set-Cookie)\s*:\s*)[^\s,;\]}\r\n]+/gi, "$1<REDACTED>")
    .replace(/([?&](?:token|api_?key|key|access_token|secret|password|sig|signature|PHPSESSID)=)[^&\s\r\n]+/gi, "$1<REDACTED>");
}

const ERR_LINE_RE = /\[(ERR|ERROR|FATAL)\]|Exception\b|Traceback|panic|FATAL|未捕获|失败|拒绝|错误:/i;

function extractErrorLines(filesDir) {
  const found = [];
  const seen = new Set();
  function walk(dir) {
    if (!fs.existsSync(dir)) return;
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(full);
      else if (/\.(log|txt)$/i.test(entry.name)) {
        const rel = path.relative(filesDir, full).replace(/\\/g, "/");
        let text = "";
        try {
          text = fs.readFileSync(full, "utf8");
        } catch {
          continue;
        }
        for (const rawLine of text.split(/\r?\n/)) {
          const line = rawLine.trim();
          if (!line || line.length < 6) continue;
          if (!ERR_LINE_RE.test(line)) continue;
          const clean = redactText(line).slice(0, 240);
          const norm = clean
            .replace(/\[\d{4}-\d{2}-\d{2}[ T]\d{2}:\d{2}:\d{2}[^\]]*\]/g, "")
            .replace(/\[\d{2}:\d{2}:\d{2}\]/g, "")
            .replace(/0x[0-9a-f]+/gi, "0x*")
            .replace(/\d{4,}/g, "#")
            .trim();
          if (!norm || seen.has(norm)) continue;
          seen.add(norm);
          found.push({ file: rel, line: clean, norm });
          if (found.length >= 12) return;
        }
      }
    }
  }
  walk(filesDir);
  return found;
}

function computeFingerprint(category, title, extractedErrors) {
  const keyText =
    extractedErrors.length > 0
      ? `${category}|${extractedErrors.slice(0, 3).map((e) => e.norm).join("|")}`
      : `${category}|${String(title || "").toLowerCase().trim()}`;
  return crypto.createHash("sha256").update(keyText).digest("hex").slice(0, 12);
}

function generateSummary(outDir) {
  const items = readIndex(outDir);
  const pending = items.filter((x) => x.status === "pending");
  const submitted = items.filter((x) => x.status === "submitted");
  const ignored = items.filter((x) => x.status === "ignored");

  const clusters = new Map();
  for (const item of pending) {
    const fp = item.fingerprint || "unknown";
    if (!clusters.has(fp)) clusters.set(fp, []);
    clusters.get(fp).push(item);
  }

  const lines = [
    "# SPT 模组管理器 — 用户问题上报汇总清单",
    "",
    `> 更新时间：${new Date().toISOString()}`,
    `> 本地目录：\`${outDir}\``,
    "",
    "## 统计概览",
    "",
    `- 上报总数：**${items.length}**`,
    `- 待审核/待提交 GitHub Issue：**${pending.length}**（归类为 **${clusters.size}** 个问题指纹）`,
    `- 已提交 GitHub Issue：**${submitted.length}**`,
    `- 已忽略：**${ignored.length}**`,
    "",
  ];

  lines.push("## 待提交问题清单", "");
  if (pending.length === 0) {
    lines.push("暂无待处理上报。", "");
  } else {
    lines.push("| 编号 | 时间 | 分类 | 问题简述 | 版本 | 关键错误摘要 | 本地目录 | 提交命令 |");
    lines.push("|---|---|---|---|---|---|---|---|");
    for (const item of pending) {
      const escCell = (s) => String(s || "").replace(/\|/g, "\\|").replace(/\r?\n/g, " ").slice(0, 80);
      const errBrief = item.extractedErrors?.[0]?.line || "—";
      const ver = [item.appVersion ? `app ${item.appVersion}` : "", item.sptVersion ? `SPT ${item.sptVersion}` : ""]
        .filter(Boolean)
        .join(" / ");
      lines.push(
        `| \`${item.reportId}\` | ${escCell(item.receivedAt?.slice(0, 19).replace("T", " "))} | ${escCell(item.category)} | ${escCell(item.title)} | ${escCell(ver)} | ${escCell(errBrief)} | \`${escCell(item.localDir)}\` | \`npm run reports:submit -- --id ${item.reportId}\` |`
      );
    }
    lines.push("");

    if (clusters.size > 0) {
      lines.push("### 按问题指纹聚类", "");
      for (const [fp, group] of clusters.entries()) {
        lines.push(`- **指纹 \`${fp}\`**（${group.length} 条）：${group.map((g) => `\`${g.reportId}\` ${g.title}`).join("；")}`);
      }
      lines.push("");
    }
  }

  lines.push("## 已提交 GitHub Issues", "");
  if (submitted.length === 0) {
    lines.push("暂无已提交记录。", "");
  } else {
    for (const item of submitted) {
      lines.push(`- \`${item.reportId}\` — ${item.title} → ${item.issueUrl || "(无链接)"}`);
    }
    lines.push("");
  }

  if (ignored.length > 0) {
    lines.push("## 已忽略上报", "");
    for (const item of ignored) {
      lines.push(`- \`${item.reportId}\` — ${item.title}${item.ignoreReason ? `（${item.ignoreReason}）` : ""}`);
    }
    lines.push("");
  }

  ensureDir(outDir);
  const summaryPath = path.join(outDir, "ISSUES-SUMMARY.md");
  fs.writeFileSync(summaryPath, lines.join("\n"), "utf8");
  return summaryPath;
}

async function cmdPull(cfg, flags) {
  if (!cfg.workerUrl || !cfg.adminToken) {
    throw new Error("缺少 REPORT_WORKER_URL 或 REPORT_ADMIN_TOKEN（请检查 .env.report）");
  }
  const headers = { Authorization: `Bearer ${cfg.adminToken}` };
  const allReports = [];
  let cursor = null;

  do {
    const qs = new URLSearchParams({ limit: "100" });
    if (cursor) qs.set("cursor", cursor);
    const res = await fetch(`${cfg.workerUrl}/api/admin/reports?${qs}`, { headers });
    if (!res.ok) throw new Error(`拉取列表失败: HTTP ${res.status} ${await res.text()}`);
    const body = await res.json();
    allReports.push(...(body.reports || []));
    cursor = body.list_complete ? null : body.cursor;
  } while (cursor);

  console.log(`云端待拉取上报: ${allReports.length} 条`);
  const index = readIndex(cfg.outDir);
  const existingIds = new Set(index.map((x) => x.reportId));
  let pulled = 0;

  for (const item of allReports) {
    const id = item.id;
    const itemDir = path.join(cfg.outDir, "inbox", id);
    const filesDir = path.join(itemDir, "files");
    if (existingIds.has(id) && fs.existsSync(filesDir)) {
      if (!flags["keep-remote"]) {
        await fetch(`${cfg.workerUrl}/api/admin/reports/${encodeURIComponent(id)}`, { method: "DELETE", headers });
      }
      continue;
    }

    const res = await fetch(`${cfg.workerUrl}/api/admin/reports/${encodeURIComponent(id)}`, { headers });
    if (!res.ok) {
      console.error(`下载 ${id} 失败: HTTP ${res.status}`);
      continue;
    }
    const arrayBuf = await res.arrayBuffer();
    const buf = Buffer.from(arrayBuf);
    const expectedSha = (res.headers.get("X-Report-Sha256") || item.metadata?.sha256 || "").toLowerCase();
    const actualSha = crypto.createHash("sha256").update(buf).digest("hex").toLowerCase();
    if (expectedSha && actualSha !== expectedSha) {
      console.error(`校验失败，跳过 ${id}: expected=${expectedSha} actual=${actualSha}`);
      continue;
    }

    ensureDir(itemDir);
    fs.writeFileSync(path.join(itemDir, "bundle.zip"), buf);
    const extractedFiles = extractZipBuffer(buf, filesDir);

    let reportJson = {};
    const reportPath = path.join(filesDir, "report.json");
    if (fs.existsSync(reportPath)) {
      try {
        reportJson = JSON.parse(fs.readFileSync(reportPath, "utf8"));
      } catch {}
    }
    const extractedErrors = extractErrorLines(filesDir);
    const category = reportJson.category || item.metadata?.category || "other";
    const title = reportJson.title || item.metadata?.title || "未命名问题";
    const sptVersion =
      [reportJson.sptMainVersion, reportJson.sptHeadlessVersion ? `headless:${reportJson.sptHeadlessVersion}` : ""]
        .filter(Boolean)
        .join(" / ") || item.metadata?.sptVersion || "";
    const entry = {
      reportId: id,
      receivedAt: item.metadata?.receivedAt || reportJson.createdAt || new Date().toISOString(),
      category,
      title,
      description: reportJson.description || "",
      contact: reportJson.contact || "",
      appVersion: reportJson.appVersion || item.metadata?.appVersion || "",
      sptVersion,
      osVersion: reportJson.osVersion || item.metadata?.osVersion || "",
      size: buf.length,
      sha256: actualSha,
      fileCount: extractedFiles.length,
      extractedErrors,
      fingerprint: computeFingerprint(category, title, extractedErrors),
      localDir: itemDir,
      status: "pending",
    };
    index.unshift(entry);
    existingIds.add(id);
    writeIndex(cfg.outDir, index);
    pulled++;
    console.log(`✔ 已写入本地: ${itemDir}（${extractedFiles.length} 个文件，${extractedErrors.length} 条错误线索）`);

    if (!flags["keep-remote"]) {
      const delRes = await fetch(`${cfg.workerUrl}/api/admin/reports/${encodeURIComponent(id)}`, {
        method: "DELETE",
        headers,
      });
      if (!delRes.ok) {
        console.warn(`⚠ 云端删除 ${id} 失败: HTTP ${delRes.status}`);
      }
    }
  }

  const summaryPath = generateSummary(cfg.outDir);
  console.log(`本次拉取 ${pulled} 条；已刷新汇总: ${summaryPath}`);
}

function formatIssueBody(item) {
  const errBlock =
    item.extractedErrors && item.extractedErrors.length > 0
      ? item.extractedErrors
          .slice(0, 8)
          .map((e) => `[${e.file}] ${redactText(e.line)}`)
          .join("\n")
      : "（未自动提取到错误行，请查看本地诊断包）";
  const body = `## 遇到了什么问题

${redactText(item.title)}

${item.description ? redactText(item.description) : "（用户未填写额外说明）"}

## 复现步骤

1. 参见上方问题描述与日志片段。

## 运行环境

- 上报编号：\`${item.reportId}\`
- 问题分类：\`${item.category}\`
- 问题指纹：\`${item.fingerprint}\`
- 管理器版本：${item.appVersion || "未知"}
- Windows 版本：${item.osVersion || "未知"}
- SPT 版本：${item.sptVersion || "未知"}
- 上报时间：${item.receivedAt || "未知"}

## 相关日志或截图

\`\`\`text
${errBlock}
\`\`\`

> 本 Issue 由 \`scripts/reports.mjs\` 从脱敏用户上报汇总生成（本地完整诊断包位于开发者本机归档目录）。`;
  return redactText(body);
}

function cmdSubmit(cfg, flags) {
  const index = readIndex(cfg.outDir);
  const repo = typeof flags.repo === "string" ? flags.repo : DEFAULT_REPO;
  const dryRun = !!flags["dry-run"];
  let targets = [];

  if (typeof flags.id === "string") {
    const found = index.find((x) => x.reportId === flags.id);
    if (!found) throw new Error(`未找到上报编号: ${flags.id}`);
    targets = [found];
  } else if (flags["all-pending"]) {
    targets = index.filter((x) => x.status === "pending");
  } else {
    throw new Error("请指定 --id <reportId> 或 --all-pending");
  }

  if (targets.length === 0) {
    console.log("没有需要提交的上报。");
    return;
  }

  for (const item of targets) {
    const title = `[问题] ${redactText(item.title).slice(0, 100)}`;
    const body = formatIssueBody(item);
    if (dryRun) {
      console.log("========================================");
      console.log(`仓库: ${repo}`);
      console.log(`标题: ${title}`);
      console.log("----------------------------------------");
      console.log(body);
      console.log("========================================");
      continue;
    }

    const tmpFile = path.join(os.tmpdir(), `spt-issue-${item.reportId}.md`);
    fs.writeFileSync(tmpFile, body, "utf8");
    try {
      const res = spawnSync(
        "gh",
        ["issue", "create", "--repo", repo, "--title", title, "--body-file", tmpFile],
        { encoding: "utf8" }
      );
      if (res.status !== 0) {
        throw new Error(`gh issue create 失败: ${res.stderr || res.stdout}`);
      }
      const url = (res.stdout || "").trim().split(/\r?\n/).pop() || "";
      item.status = "submitted";
      item.issueUrl = url;
      item.submittedAt = new Date().toISOString();
      writeIndex(cfg.outDir, index);
      console.log(`✔ 已创建 GitHub Issue: ${url}`);
    } finally {
      try {
        fs.unlinkSync(tmpFile);
      } catch {}
    }
  }
  generateSummary(cfg.outDir);
}

function cmdIgnore(cfg, flags) {
  if (typeof flags.id !== "string") throw new Error("请指定 --id <reportId>");
  const index = readIndex(cfg.outDir);
  const found = index.find((x) => x.reportId === flags.id);
  if (!found) throw new Error(`未找到上报编号: ${flags.id}`);
  found.status = "ignored";
  found.ignoreReason = typeof flags.reason === "string" ? flags.reason : "";
  writeIndex(cfg.outDir, index);
  const summaryPath = generateSummary(cfg.outDir);
  console.log(`已忽略 ${flags.id}，汇总已更新: ${summaryPath}`);
}

const { cmd, flags } = parseArgs(process.argv);
const cfg = loadConfig();

switch (cmd) {
  case "pull":
    await cmdPull(cfg, flags);
    break;
  case "summary": {
    const p = generateSummary(cfg.outDir);
    console.log(`已生成汇总清单: ${p}`);
    break;
  }
  case "submit":
    cmdSubmit(cfg, flags);
    break;
  case "ignore":
    cmdIgnore(cfg, flags);
    break;
  default:
    console.error(`未知子命令: ${cmd}（支持 pull | summary | submit | ignore）`);
    process.exit(1);
}
