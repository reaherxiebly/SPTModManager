'use strict';
// 用 CDP 对运行中的应用逐个页面截图，输出到 docs/images（可用环境变量 SPT_MM_SHOT_DIR 改到别处，
// 试跑时避免覆盖文档配图）。注意：脚本会把应用配置改成 .work\demo 演示环境并在结束时清空，
// 请配合独立的 SPT_MM_DATA_DIR 运行，不要对个人配置使用。
const http = require('http');
const crypto = require('crypto');
const net = require('net');
const fs = require('fs');
const path = require('path');

const OUT = process.env.SPT_MM_SHOT_DIR || path.resolve(__dirname, '..', 'docs', 'images');
const DEMO = path.resolve(__dirname, '..', '.work', 'demo');
fs.mkdirSync(OUT, { recursive: true });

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

const sleep = ms => new Promise(r => setTimeout(r, ms));

(async () => {
  const targets = await getJson('/json/list');
  const page = targets.find(t => t.type === 'page');
  const { socket, rest } = await connect(page.webSocketDebuggerUrl);
  const reader = createReader(socket, rest);
  let id = 0;
  const pending = new Map();
  (async () => { for (;;) { const raw = await reader.next(); const msg = JSON.parse(raw); if (msg.id && pending.has(msg.id)) { pending.get(msg.id)(msg); pending.delete(msg.id); } } })().catch(() => { });
  const send = (method, params) => new Promise(resolve => { const callId = ++id; pending.set(callId, resolve); socket.write(encodeFrame(JSON.stringify({ id: callId, method, params: params || {} }))); });
  await send('Page.enable');
  await send('Runtime.enable');
  const evaluate = async expression => {
    const r = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (r.result && r.result.exceptionDetails) return { __error: JSON.stringify(r.result.exceptionDetails.exception) };
    return r.result && r.result.result ? r.result.result.value : null;
  };
  const shot = async name => {
    const r = await send('Page.captureScreenshot', { format: 'png', captureBeyondViewport: false });
    const data = r.result && r.result.data;
    if (!data) { console.log('截图失败:', name); return; }
    fs.writeFileSync(path.join(OUT, name + '.png'), Buffer.from(data, 'base64'));
    console.log('已截图', name, Math.round(Buffer.from(data, 'base64').length / 1024) + ' KB');
  };
  const click = async selector => {
    const r = await evaluate(`(() => { const el = document.querySelector(${JSON.stringify(selector)}); if (!el) return 'missing'; el.click(); return 'ok'; })()`);
    if (r !== 'ok') console.log('  未找到元素:', selector, r && r.__error ? r.__error : '');
    return r;
  };

  // 1. 写入演示配置
  const config = {
    mainPath: path.join(DEMO, 'game'),
    headlessPath: path.join(DEMO, 'headless'),
    headlessEnabled: true,
    archiveDir: path.join(DEMO, 'downloads'),
    headlessOnGameExit: 'stop',
  };
  await evaluate(`window.api('/api/config', { method: 'POST', body: ${JSON.stringify(JSON.stringify(config))} })`);
  await sleep(500);
  // 先真实安装一个模组，让「本地压缩包 / 安装记录 / 模组管理」都有实际内容
  const install = await evaluate(`window.api('/api/archives/install', { method: 'POST', body: JSON.stringify({ names: ['MoreBots-spt4.1.5.zip'], targets: ['main'] }) }).then(r => r.results[0].ok).catch(e => 'ERR: ' + e.message)`);
  console.log('演示安装结果:', install);
  await sleep(500);
  await evaluate('location.reload()');
  await sleep(4500);

  const nav = pageId => `#nav [data-page="${pageId}"]`;
  // 文件名沿用旧版（docs\ODDBA-发帖稿.md 按文件名引用配图）：
  // 03-mod-install 为「模组安装」页；05-localization 为「在线模组库 → 语言与汉化」；06-community-tools 为「安装 SPT → ③ 可选组件」。
  const pages = [
    { page: 'overview', name: '01-overview' },
    { page: 'setup', name: '02-spt-install', tabs: [['setupMethod', 'manual'], ['setupMode', 'online']] },
    { page: 'install', name: '03-mod-install' },
    { page: 'forge', name: '04-forge-library' },
    { page: 'forge', name: '05-localization', tabs: [['forgeMode', 'lang'], ['lang', 'link']] },
    { page: 'setup', name: '06-community-tools', tabs: [['setupMethod', 'installer']], scroll: '#setupExtrasCard' },
    { page: 'history', name: '10-install-history' },
    { page: 'settings', name: '11-settings' },
    { page: 'mods', name: '12-mods-all', tabs: [['mods', 'main-server']] },
    { page: 'mods', name: '13-mods-main-client', tabs: [['mods', 'main-client']] },
    { page: 'mods', name: '14-mods-fika-server', tabs: [['mods', 'headless-server']] },
    { page: 'mods', name: '15-mods-fika-client', tabs: [['mods', 'headless-client']] },
  ];
  // 表头复选框 (#archiveCheckAll) 取代了原来的「全选 / 全不选」按钮
  const setAllArchives = on => evaluate(`(() => {
    const all = document.querySelector('#archiveCheckAll');
    if (!all) return 'missing';
    all.checked = ${on};
    all.dispatchEvent(new Event('change', { bubbles: true }));
    return 'ok';
  })()`);

  for (const { page: pageId, tabs, scroll, name } of pages) {
    // 在线模组库默认停在「模组」，「语言与汉化」截图前再切换
    if (pageId === 'forge' && !(tabs || []).length) await evaluate(`window.uiShell && uiShell.selectTab('forgeMode', 'mods')`);
    await click(nav(pageId));
    await sleep(pageId === 'mods' ? 2700 : 1200);
    // 页内标签会记住上次的选择，截图前固定到默认标签
    for (const [group, value] of tabs || []) await evaluate(`window.uiShell && uiShell.selectTab(${JSON.stringify(group)}, ${JSON.stringify(value)})`);
    // 等按钮边框 / 背景的过渡动画（.15s）结束，否则会拍到切换中的选中态
    if ((tabs || []).length) await sleep(500);
    if (pageId === 'install') {
      // 触发压缩包分析 (操作入口在选中操作栏)
      const sel = await setAllArchives(true);
      const btn = await evaluate(`(() => {
        const b = document.querySelector('#btnAnalyzeChecked');
        if (b && !b.disabled) { b.click(); return b.textContent.trim(); }
        return 'none';
      })()`);
      console.log('  全选:', sel, ' 分析按钮:', btn);
      await sleep(9000);
      await setAllArchives(false);
    }
    if (pageId === 'forge' && !(tabs || []).length) {
      await evaluate(`(() => { const q = document.querySelector('#forgeQuery'); if (q) q.value = 'SAIN'; })()`);
      await click('#btnForgeSearch');
      await sleep(9000);
    }
    if (name === '05-localization') await sleep(9000); // 汉化关键词搜索结果
    if (scroll) await evaluate(`document.querySelector(${JSON.stringify(scroll)})?.scrollIntoView({ block: 'start' })`);
    const dump = await evaluate(`(() => { const el = document.querySelector('.page.active') || document.body; return el.innerText.replace(/\\s+/g, ' ').slice(0, 200); })()`);
    console.log('  页面内容:', dump);
    await shot(name);
  }

  // 2. 横幅（应用图标 + 标题 + 版本 + 出品说明）
  const icon = fs.readFileSync(path.resolve(__dirname, '..', 'src-tauri', 'icons', 'icon.png')).toString('base64');
  await evaluate(`(() => {
    const old = document.querySelector('#doc-banner'); if (old) old.remove();
    const el = document.createElement('div');
    el.id = 'doc-banner';
    el.style.cssText = 'position:fixed;inset:0;z-index:99999;background:#141518;display:flex;align-items:center;gap:34px;padding:0 58px;font-family:"Microsoft YaHei",system-ui,sans-serif;color:#ecedef';
    el.innerHTML = \`
      <img src="data:image/png;base64,${icon}" style="width:150px;height:150px;flex:none">
      <div style="flex:1">
        <div style="font-size:52px;font-weight:700;letter-spacing:2px">SPT 模组管理器</div>
        <div style="font-size:22px;color:#93a196;margin-top:14px;letter-spacing:1px">SPT 4.1.x / 4.0.x · Fika · Headless · 双端模组与汉化</div>
        <div style="margin-top:26px;display:flex;gap:12px;flex-wrap:wrap">
          <span style="border:1px solid #3f5747;background:#1c2720;border-radius:8px;padding:7px 16px;font-size:17px;color:#b8d9c0">v2.14.3 桌面版</span>
          <span style="border:1px solid #3a3d44;border-radius:8px;padding:7px 16px;font-size:17px;color:#c9ccd2">Rust / Tauri 2</span>
          <span style="border:1px solid #3a3d44;border-radius:8px;padding:7px 16px;font-size:17px;color:#c9ccd2">Material Design 3</span>
          <span style="border:1px solid #3a3d44;border-radius:8px;padding:7px 16px;font-size:17px;color:#c9ccd2">免安装 Node</span>
        </div>
        <div style="margin-top:24px;font-size:16px;color:#7d8580">专为 Fika / Headless 无头端打造的双端模组与启动管理工具</div>
      </div>\`;
    document.body.appendChild(el);
  })()`);
  await sleep(900);
  await shot('00-banner');
  await evaluate(`(() => { const el = document.querySelector('#doc-banner'); if (el) el.remove(); })()`);

  // 3. 恢复空配置
  await evaluate(`window.api('/api/config', { method: 'POST', body: JSON.stringify({ mainPath: '', headlessPath: '', headlessEnabled: false }) })`);
  console.log('\n截图输出目录:', OUT);
  socket.end();
})().catch(err => { console.error('截图失败:', err.message); process.exit(1); });
