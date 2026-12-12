'use strict';
// 用真实夹具驱动界面桥接，验证配置 / 模组扫描 / 压缩包分析安装 / 启停 / 卸载。
const http = require('http');
const crypto = require('crypto');
const net = require('net');
const fs = require('fs');
const path = require('path');

const ROOT = path.resolve(__dirname, '..', '.work', 'smoke');
const GAME = path.join(ROOT, 'game');
const ZIP = 'SmokeMod-spt4.1.5.zip';

function getJson(p) {
  return new Promise((resolve, reject) => {
    http.get({ host: '127.0.0.1', port: 9222, path: p }, res => {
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
      if (!/101/.test(handshake.split('\r\n')[0])) return reject(new Error('WS handshake failed'));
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
function createReader(socket, initial) {
  let buffer = initial;
  const messages = [];
  const waiters = [];
  const tryParse = () => {
    while (buffer.length >= 2) {
      const opcode = buffer[0] & 0x0f;
      let length = buffer[1] & 0x7f, offset = 2;
      if (length === 126) { if (buffer.length < 4) return; length = buffer.readUInt16BE(2); offset = 4; }
      else if (length === 127) { if (buffer.length < 10) return; length = Number(buffer.readBigUInt64BE(2)); offset = 10; }
      if (buffer.length < offset + length) return;
      const payload = buffer.slice(offset, offset + length);
      buffer = buffer.slice(offset + length);
      if (opcode === 0x1) {
        const text = payload.toString('utf8');
        if (waiters.length) waiters.shift()(text); else messages.push(text);
      } else if (opcode === 0x8) { socket.end(); return; }
    }
  };
  socket.on('data', chunk => { buffer = Buffer.concat([buffer, chunk]); tryParse(); });
  tryParse();
  return { next: () => (messages.length ? Promise.resolve(messages.shift()) : new Promise(res => waiters.push(res))) };
}

const results = [];
const check = (label, ok, detail) => {
  results.push({ label, ok: !!ok, detail });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${label}${detail ? '  → ' + detail : ''}`);
};

(async () => {
  const targets = await getJson('/json/list');
  const page = targets.find(t => t.type === 'page');
  const { socket, rest } = await connect(page.webSocketDebuggerUrl);
  const reader = createReader(socket, rest);
  let id = 0;
  const pending = new Map();
  (async () => { for (;;) { const raw = await reader.next(); const msg = JSON.parse(raw); if (msg.id && pending.has(msg.id)) { pending.get(msg.id)(msg); pending.delete(msg.id); } } })().catch(() => { });
  const send = (method, params) => new Promise(resolve => { const callId = ++id; pending.set(callId, resolve); socket.write(encodeFrame(JSON.stringify({ id: callId, method, params: params || {} }))); });
  await send('Runtime.enable');
  const evaluate = async expression => {
    const r = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (r.result && r.result.exceptionDetails) return { __error: JSON.stringify(r.result.exceptionDetails.exception) };
    return r.result && r.result.result ? r.result.result.value : null;
  };
  const call = async (js) => {
    const raw = await evaluate(`(async () => { try { return { ok: true, value: await (${js}) }; } catch (e) { return { ok: false, error: e.message, status: e.status, mismatches: e.mismatches, topEntries: e.topEntries }; } })()`);
    return raw;
  };
  const api = async (expr) => {
    const r = await call(expr);
    if (!r || !r.ok) return { __error: (r && r.error) || '调用失败' };
    return r.value;
  };

  // 1. 设置主端目录
  const saved = await api(`window.api('/api/config', { method: 'POST', body: JSON.stringify({ mainPath: ${JSON.stringify(GAME)} }) })`);
  check('保存主端目录', saved && saved.ok === true, JSON.stringify(saved));

  // 2. 状态识别
  const state = await api(`window.api('/api/state')`);
  check('识别 SPT 版本 4.1.5', state && state.main && state.main.detected.sptVersion === '4.1.5', state && state.main && JSON.stringify(state.main.detected.hints));
  check('服务端目标=主端', state && state.serverTarget && state.serverTarget.which === 'main', state && state.serverTarget && state.serverTarget.exe);

  // 3. 模组扫描
  const mods = await api(`window.api('/api/mods?project=main')`);
  const serverKeys = (mods.server || []).map(m => m.key);
  const clientKeys = (mods.client || []).map(m => m.key);
  check('扫描到服务端模组 testmod', serverKeys.includes('testmod'), JSON.stringify(serverKeys));
  check('扫描到客户端插件 SmokePlugin.dll', clientKeys.includes('SmokePlugin.dll'), JSON.stringify(clientKeys));
  check('服务端模组读取 package.json 版本', (mods.server || []).some(m => m.key === 'testmod' && m.version === '1.0.0'), JSON.stringify((mods.server || [])[0]));

  // 4. 压缩包分析
  const analyzed = await api(`window.api('/api/archives/analyze', { method: 'POST', body: JSON.stringify({ name: ${JSON.stringify(ZIP)} }) })`);
  check('压缩包分析出服务端+客户端组件',
    analyzed && analyzed.analysis && analyzed.analysis.serverKeys.includes('smoke-server') && analyzed.analysis.clientKeys.includes('SmokeMod'),
    analyzed && analyzed.analysis && JSON.stringify({ s: analyzed.analysis.serverKeys, c: analyzed.analysis.clientKeys, compat: analyzed.analysis.compat && analyzed.analysis.compat.label }));
  check('压缩包兼容版本识别为 4.1.x', analyzed && analyzed.analysis && analyzed.analysis.compat && analyzed.analysis.compat.label === '4.1.x', analyzed && analyzed.analysis && analyzed.analysis.compat && analyzed.analysis.compat.source);

  // 5. 安装
  const installed = await api(`window.api('/api/archives/install', { method: 'POST', body: JSON.stringify({ names: [${JSON.stringify(ZIP)}], targets: ['main'] }) })`);
  const installOk = installed && installed.results && installed.results[0] && installed.results[0].ok === true;
  check('安装压缩包到主端', installOk, JSON.stringify(installed && installed.results && installed.results[0]));
  check('服务端文件已落地', fs.existsSync(path.join(GAME, 'SPT_Runtime', 'user', 'mods', 'smoke-server', 'package.json')));
  check('客户端文件已落地', fs.existsSync(path.join(GAME, 'BepInEx', 'plugins', 'SmokeMod', 'SmokeMod.dll')));

  // 6. 安装记录
  const after = await api(`window.api('/api/mods?project=main')`);
  check('安装记录写入清单', (after.manifests || []).some(m => m.name === 'Smoke Server'), JSON.stringify((after.manifests || []).map(m => m.name)));
  check('新模组出现在列表', (after.server || []).some(m => m.key === 'smoke-server' && m.managed === true), JSON.stringify((after.server || []).map(m => m.key)));

  // 7. 禁用
  const toggled = await api(`window.api('/api/mods/toggle', { method: 'POST', body: JSON.stringify({ project: 'main', component: 'server', key: 'smoke-server', enable: false }) })`);
  check('禁用服务端模组移动到 dis_mods', toggled && /dis_mods/i.test(toggled.to || ''), JSON.stringify(toggled));
  check('禁用后启用目录已无该模组', !fs.existsSync(path.join(GAME, 'SPT_Runtime', 'user', 'mods', 'smoke-server')));
  check('禁用目录存在该模组', fs.existsSync(path.join(GAME, 'SPT_Runtime', 'user', 'dis_mods', 'smoke-server')));

  // 8. 卸载（按清单精确删除）
  const uninstalled = await api(`window.api('/api/mods/uninstall', { method: 'POST', body: JSON.stringify({ project: 'main', component: 'server', key: 'smoke-server' }) })`);
  check('按清单卸载', uninstalled && Array.isArray(uninstalled.removed) && uninstalled.removed.length > 0, JSON.stringify(uninstalled));
  check('卸载后禁用目录已清空', !fs.existsSync(path.join(GAME, 'SPT_Runtime', 'user', 'dis_mods', 'smoke-server')));
  check('卸载后客户端文件一并清理', !fs.existsSync(path.join(GAME, 'BepInEx', 'plugins', 'SmokeMod')));

  // 9. 保护核心组件
  const protectedTry = await call(`window.api('/api/mods/uninstall', { method: 'POST', body: JSON.stringify({ project: 'main', component: 'client', key: 'spt' }) })`);
  check('SPT 核心插件受保护', protectedTry && protectedTry.ok === false, protectedTry && protectedTry.error);

  // 10. 版本不兼容拦截
  const mismatch = await call(`window.api('/api/archives/install', { method: 'POST', body: JSON.stringify({ names: [${JSON.stringify(ZIP)}], targets: ['main'], force: false }) })`);
  check('重复安装仍可完成（已存在覆盖）', mismatch && mismatch.ok === true, JSON.stringify(mismatch && mismatch.value && mismatch.value.results && mismatch.value.results[0]));

  // 11. 恢复配置
  await api(`window.api('/api/config', { method: 'POST', body: JSON.stringify({ mainPath: '' }) })`);
  const cleared = await api(`window.api('/api/state')`);
  check('清空主端目录', cleared && cleared.mainPath === '', cleared && cleared.mainPath);

  const failed = results.filter(r => !r.ok);
  console.log(`\n=== ${results.length - failed.length}/${results.length} 通过 ===`);
  if (failed.length) { console.log('失败项: ' + failed.map(f => f.label).join(' | ')); process.exitCode = 1; }
  socket.end();
})().catch(err => { console.error('SMOKE FAILED:', err.message); process.exit(1); });
