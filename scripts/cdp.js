'use strict';
// 界面脚本（smoke-ui、smoke-flows、verify-2.9.0、capture-screenshots）共用：通过 WebView2 远程调试端口（CDP）连接管理器页面。
// 端口默认 9222，可用环境变量 SPT_MM_CDP_PORT 改成别的（9222 常被开了远程调试的 Chrome 占用）。
// 只连接地址是 tauri.localhost 的页面；会改配置的脚本还要先调用 requireTestDataDir，确认应用用的是独立的测试数据目录。
const http = require('http');
const crypto = require('crypto');
const net = require('net');
const path = require('path');

const PORT = Number(process.env.SPT_MM_CDP_PORT) || 9222;
const sleep = ms => new Promise(r => setTimeout(r, ms));

function getJson(p) {
  return new Promise((resolve, reject) => {
    http.get({ host: '127.0.0.1', port: PORT, path: p }, res => {
      let body = '';
      res.on('data', c => (body += c));
      res.on('end', () => { try { resolve(JSON.parse(body)); } catch (e) { reject(e); } });
    }).on('error', reject);
  });
}
function connect(wsUrl) {
  return new Promise((resolve, reject) => {
    const url = new URL(wsUrl);
    const key = crypto.randomBytes(16).toString('base64');
    const socket = net.connect(Number(url.port), url.hostname, () => {
      socket.write(`GET ${url.pathname}${url.search} HTTP/1.1\r\nHost: ${url.host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: ${key}\r\nSec-WebSocket-Version: 13\r\n\r\n`);
    });
    let handshake = '';
    const onData = chunk => {
      handshake += chunk.toString('latin1');
      if (!handshake.includes('\r\n\r\n')) return;
      socket.removeListener('data', onData);
      if (!/101/.test(handshake.split('\r\n')[0])) return reject(new Error('WebSocket 握手失败: ' + handshake.split('\r\n')[0]));
      resolve({ socket, rest: Buffer.from(handshake.slice(handshake.indexOf('\r\n\r\n') + 4), 'latin1') });
    };
    socket.on('data', onData);
    socket.on('error', reject);
  });
}
function encodeFrame(text) {
  const payload = Buffer.from(text, 'utf8');
  const mask = crypto.randomBytes(4);
  const len = payload.length;
  let header;
  if (len < 126) header = Buffer.from([0x81, 0x80 | len]);
  else if (len < 65536) { header = Buffer.alloc(4); header[0] = 0x81; header[1] = 0xfe; header.writeUInt16BE(len, 2); }
  else { header = Buffer.alloc(10); header[0] = 0x81; header[1] = 0xff; header.writeBigUInt64BE(BigInt(len), 2); }
  const masked = Buffer.alloc(payload.length);
  for (let i = 0; i < payload.length; i++) masked[i] = payload[i] ^ mask[i % 4];
  return Buffer.concat([header, mask, masked]);
}
function createReader(socket, initial, onMessage) {
  let buffer = initial;
  const tryParse = () => {
    while (buffer.length >= 2) {
      const opcode = buffer[0] & 0x0f;
      let length = buffer[1] & 0x7f, offset = 2;
      if (length === 126) { if (buffer.length < 4) return; length = buffer.readUInt16BE(2); offset = 4; }
      else if (length === 127) { if (buffer.length < 10) return; length = Number(buffer.readBigUInt64BE(2)); offset = 10; }
      if (buffer.length < offset + length) return;
      const payload = buffer.subarray(offset, offset + length);
      buffer = buffer.subarray(offset + length);
      if (opcode === 0x1) onMessage(payload.toString('utf8'));
      else if (opcode === 0x8) { socket.end(); return; }
    }
  };
  socket.on('data', chunk => { buffer = Buffer.concat([buffer, chunk]); tryParse(); });
  tryParse();
}

/** 连接管理器页面，返回 { send, evaluate, waitFor, settle, events, close } */
async function openApp() {
  let targets;
  try { targets = await getJson('/json/list'); }
  catch (e) { throw new Error(`连不上 127.0.0.1:${PORT} 的远程调试端口（${e.message}）。先按 docs/DEVELOPMENT.md「测试环境」启动应用`); }
  const page = targets.find(t => t.type === 'page' && /^(https?:\/\/tauri\.localhost|tauri:\/\/localhost)(?=[:/]|$)/i.test(t.url || ''));
  if (!page) throw new Error(`端口 ${PORT} 上没有管理器页面（tauri.localhost），只找到：${targets.map(t => t.url).join(', ').slice(0, 300) || '(无)'}`);
  const { socket, rest } = await connect(page.webSocketDebuggerUrl);
  let id = 0;
  const pending = new Map();
  const events = [];
  createReader(socket, rest, raw => {
    const msg = JSON.parse(raw);
    if (msg.id && pending.has(msg.id)) { pending.get(msg.id).resolve(msg); pending.delete(msg.id); }
    else if (msg.method) events.push(msg);
  });
  // 应用中途退出时让等待中的调用报错；否则 Node 会因为没有待办事件而以退出码 0 结束，看起来像通过
  let closed = false;
  const lost = () => new Error('与管理器页面的连接已断开，应用可能已退出');
  socket.on('close', () => { closed = true; for (const p of pending.values()) p.reject(lost()); pending.clear(); });
  const send = (method, params) => new Promise((resolve, reject) => {
    if (closed) return reject(lost());
    const callId = ++id;
    pending.set(callId, { resolve, reject });
    socket.write(encodeFrame(JSON.stringify({ id: callId, method, params: params || {} })));
  });
  /** 在页面全局作用域求值（能读到各模块顶层的 const，如 D、MU、LB）；异常时返回 { __error } */
  const evaluate = async expression => {
    const r = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (r.error) return { __error: r.error.message };
    if (r.result && r.result.exceptionDetails) {
      const ex = r.result.exceptionDetails;
      return { __error: (ex.exception && (ex.exception.description || ex.exception.value)) || ex.text || '页面脚本异常' };
    }
    return r.result && r.result.result ? r.result.result.value : null;
  };
  /** 反复求值直到为真（页面刷新中求值报错视为假），超时返回 false */
  const waitFor = async (expression, timeout = 15000, interval = 250) => {
    const end = Date.now() + timeout;
    for (;;) {
      const v = await evaluate(`(() => { try { return !!(${expression}); } catch { return false; } })()`);
      if (v === true) return true;
      if (Date.now() > end) return false;
      await sleep(interval);
    }
  };
  /** 等界面把排队的重绘画完：先等两帧，窗口被遮挡导致不出帧时直接执行排队的重绘 */
  const settle = () => evaluate(`new Promise(res => {
    let done = false;
    const fin = () => { if (done) return; done = true; if (typeof frame !== 'undefined' && frame) { cancelAnimationFrame(frame); flush(); } res(true); };
    requestAnimationFrame(() => requestAnimationFrame(fin));
    setTimeout(fin, 300);
  })`);
  await send('Page.enable');
  await send('Runtime.enable');
  await send('Log.enable');
  return { send, evaluate, waitFor, settle, events, url: page.url, close: () => socket.end() };
}

/** 页面里收集到的 JS 错误（未捕获异常、console.error、错误级别的浏览器日志） */
function consoleErrors(events) {
  return events
    .filter(e => e.method === 'Runtime.exceptionThrown' || (e.method === 'Log.entryAdded' && e.params.entry.level === 'error') || (e.method === 'Runtime.consoleAPICalled' && e.params.type === 'error'))
    .map(e => JSON.stringify(e.params).slice(0, 300));
}

const normDir = p => path.resolve(String(p || '')).replace(/[\\/]+$/, '').toLowerCase();
/**
 * 拒绝在个人数据上运行：应用必须用 SPT_MM_DATA_DIR 指定的独立数据目录启动。
 * 数据目录是默认的 %APPDATA%\com.sptmodmanager.desktop 或 exe 旁的 data\（便携模式）时直接报错退出。
 */
async function requireTestDataDir(app) {
  const ok = await app.waitFor(`typeof window.api === 'function'`, 10000);
  if (!ok) throw new Error('页面上没有 window.api，可能连到了别的页面');
  const p = await app.evaluate(`window.api('/api/app-paths')`);
  if (!p || p.__error) throw new Error('读取应用数据目录失败：' + (p && p.__error));
  const data = normDir(p.dataDir);
  const personal = [path.join(p.appDir, 'data')];
  if (process.env.APPDATA) personal.push(path.join(process.env.APPDATA, 'com.sptmodmanager.desktop'));
  if (personal.some(d => normDir(d) === data)) {
    throw new Error(`应用正在使用默认数据目录 ${p.dataDir}。请设置独立的 SPT_MM_DATA_DIR 和 WEBVIEW2_USER_DATA_FOLDER 后重新启动应用（见 docs/DEVELOPMENT.md「测试环境」）`);
  }
  return p;
}

/** 写入应用配置；返回 true / 错误文字 */
async function saveConfig(app, patch) {
  const r = await app.evaluate(`window.api('/api/config', { method: 'POST', body: ${JSON.stringify(JSON.stringify(patch))} }).then(() => true)`);
  return r === true ? true : (r && r.__error) || String(r);
}

/** 刷新页面并等启动流程读完状态 */
async function reloadApp(app, ready = 'true', timeout = 30000) {
  await app.send('Page.reload', { ignoreCache: true });
  await sleep(800);
  return app.waitFor(`typeof D !== 'undefined' && D.state && typeof PS !== 'undefined' && PS.p && (${ready})`, timeout);
}

module.exports = { PORT, sleep, openApp, consoleErrors, requireTestDataDir, saveConfig, reloadApp };
