'use strict';
// 验证 v2.9.0 两项修复 (选择器已按 v2.12.0 统一模组管理页与其后的界面整理更新):
//   1) 「本地压缩包」页 (原「模组安装」) 的操作入口集中到选中操作栏, 行内不再重复按钮;
//      表头复选框全选 / 全不选, 点击行空白处可勾选
//   2) 服务端模组名称不再统一显示为 "server"
// 用法: 先以 --remote-debugging-port=9222 启动应用, 再运行本脚本。
const http = require('http');
const crypto = require('crypto');
const net = require('net');
const fs = require('fs');
const path = require('path');

const SHOT_DIR = path.join(__dirname, '..', '.work', 'verify-2.9.0');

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

const results = [];
function check(label, ok, detail) {
  results.push({ label, ok: !!ok, detail });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${label}${detail ? '  — ' + String(detail).replace(/\s+/g, ' ').slice(0, 220) : ''}`);
}

(async () => {
  fs.mkdirSync(SHOT_DIR, { recursive: true });
  const targets = await getJson('/json/list');
  const page = targets.find(t => t.type === 'page');
  const { socket, rest } = await connect(page.webSocketDebuggerUrl);
  const reader = createReader(socket, rest);
  let id = 0;
  const pending = new Map();
  const events = [];
  (async () => {
    for (;;) {
      const raw = await reader.next();
      const msg = JSON.parse(raw);
      if (msg.id && pending.has(msg.id)) { pending.get(msg.id)(msg); pending.delete(msg.id); }
      else if (msg.method) events.push(msg);
    }
  })().catch(() => { });
  const send = (method, params) => new Promise(resolve => { const callId = ++id; pending.set(callId, resolve); socket.write(encodeFrame(JSON.stringify({ id: callId, method, params: params || {} }))); });
  await send('Page.enable');
  await send('Runtime.enable');
  await send('Log.enable');
  const evaluate = async expression => {
    const r = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (r.result && r.result.exceptionDetails) return { __error: JSON.stringify(r.result.exceptionDetails.exception).slice(0, 400) };
    return r.result && r.result.result ? r.result.result.value : null;
  };
  const shot = async name => {
    const r = await send('Page.captureScreenshot', { format: 'png' });
    const data = r.result && r.result.data;
    if (data) fs.writeFileSync(path.join(SHOT_DIR, name + '.png'), Buffer.from(data, 'base64'));
    return !!data;
  };

  console.log('=== 后端: 服务端模组名称解析 ===');
  const mods = await evaluate(`window.api('/api/mods?project=main').then(r=>r.server.map(m=>({key:m.key,name:m.name,version:m.version,author:m.author}))).catch(e=>({__error:e.message}))`);
  if (mods && mods.__error) { check('读取服务端模组列表', false, mods.__error); }
  else {
    console.log('  主端服务端模组:');
    for (const m of mods) console.log(`    ${m.key.padEnd(34)} name=${JSON.stringify(m.name).padEnd(28)} v${m.version} / ${m.author}`);
    const names = mods.map(m => m.name);
    const dupes = names.filter((n, i) => names.indexOf(n) !== i);
    check('模组名称无重复 ("server" 泛滥)', dupes.length === 0, dupes.length ? '重复: ' + [...new Set(dupes)].join(', ') : `${mods.length} 项名称唯一`);
    check('fika-server 显示可区分名称', names.includes('fika-server'), '名称: ' + JSON.stringify(mods.find(m => m.key === 'fika-server')?.name));
    // 日志里的模组名必须落到列表上；若该包没有安装清单(全新便携 data\)，
    // 名称会回退为文件夹名——依然唯一可辨，同样满足要求。
    const logged = ['SAIN', 'UI Fixes', 'Dynamic Maps', 'Haavk.Server', 'WTT-ContentBackport'];
    const missing = logged.filter(n => !names.includes(n));
    check('日志声明的模组名已正确显示', missing.length === 0, missing.length ? '缺失: ' + missing.join(', ') : logged.join(', '));
    const lootnet = mods.find(m => m.key === 'LootNetServer');
    check('日志名与文件夹名均可区分 (LootNet)', !lootnet || ['LootNet', 'LootNetServer'].includes(lootnet.name), 'LootNetServer → ' + (lootnet ? lootnet.name : '未列出'));
    const haavk = mods.find(m => m.key === 'Haavk.Server');
    check('Haavk.Server 未误配到 Fika 条目', !haavk || haavk.author === 'Leo3306', haavk ? `author=${haavk.author} v${haavk.version}` : '未列出');
    // 回归: 任何模组都不能显示为泛化的 "server"
    const generic = mods.filter(m => /^(server|client|mod|core)$/i.test(m.name.trim()));
    check('无模组显示为泛化名称 "server"', generic.length === 0, generic.length ? generic.map(m => m.key + '→' + m.name).join(', ') : '全部为具体名称');
  }
  const hmods = await evaluate(`window.api('/api/mods?project=headless').then(r=>r.server.map(m=>({key:m.key,name:m.name}))).catch(e=>({__error:e.message}))`);
  if (Array.isArray(hmods)) {
    const hnames = hmods.map(m => m.name);
    const hdupes = hnames.filter((n, i) => hnames.indexOf(n) !== i);
    check('Headless 端名称无重复', hdupes.length === 0, hdupes.length ? [...new Set(hdupes)].join(', ') : `${hmods.length} 项: ` + hnames.slice(0, 5).join(' / '));
  }

  console.log('\n=== 前端: 本地压缩包页操作栏 ===');
  // 表头复选框 (#archiveCheckAll) 取代了原来的「全选 / 全不选」按钮
  const setAll = on => `(() => {
    const all = document.querySelector('#archiveCheckAll');
    if (!all) return 'missing';
    all.checked = ${on};
    all.dispatchEvent(new Event('change', { bubbles: true }));
    return 'ok';
  })()`;
  await evaluate(`document.querySelector('#nav [data-page="install"]').click()`);
  await sleep(2500);
  const layout = await evaluate(`(() => {
    const heads = [...document.querySelectorAll('#archiveList thead th')].map(t => t.textContent.trim());
    const rowBtns = [...document.querySelectorAll('#archiveList tbody button')].map(b => b.textContent.trim());
    const bar = document.querySelector('#archiveActionBar');
    return {
      heads, rowBtnCount: rowBtns.length, rowBtns,
      barExists: !!bar,
      barText: bar ? bar.innerText.replace(/\\s+/g, ' ').trim() : null,
      barBtns: bar ? [...bar.querySelectorAll('button')].map(b => b.textContent.trim()) : [],
      selCount: document.querySelector('#archiveSelCount')?.textContent.trim(),
      installDisabled: document.querySelector('#btnInstallChecked')?.disabled,
    };
  })()`);
  check('列表列头已移除「操作」列', !layout.heads.includes('操作'), '列头: ' + layout.heads.join(' | '));
  check('数据行内不再有按钮', layout.rowBtnCount === 0, `行内按钮数=${layout.rowBtnCount}${layout.rowBtns.length ? ' → ' + layout.rowBtns.join(', ') : ''}`);
  check('顶部操作栏存在', layout.barExists, layout.barText);
  check('操作栏包含安装/分析/查询Forge/删除', ['安装选中', '重新分析', '查询 Forge', '删除'].every(t => layout.barBtns.includes(t)), '按钮: ' + layout.barBtns.join(', '));
  check('未选择时操作按钮禁用', layout.installDisabled === true, 'installDisabled=' + layout.installDisabled);
  await shot('01-install-no-selection');

  // 勾选前两行 → 操作栏应启用并显示数量
  const afterCheck = await evaluate(`(() => {
    const boxes = [...document.querySelectorAll('#archiveList tbody input[data-name]')].slice(0, 2);
    boxes.forEach(b => { b.checked = true; b.dispatchEvent(new Event('change', { bubbles: true })); });
    const bar = document.querySelector('#archiveActionBar');
    return {
      n: boxes.length,
      selCount: document.querySelector('#archiveSelCount')?.textContent.trim(),
      installDisabled: document.querySelector('#btnInstallChecked')?.disabled,
      uninstallText: document.querySelector('#archiveUninstallRow')?.innerText.replace(/\\s+/g, ' ').trim() || '',
      checked: boxes.map(b => b.dataset.name),
      headIndeterminate: document.querySelector('#archiveCheckAll')?.indeterminate,
      total: document.querySelectorAll('#archiveList tbody input[data-name]').length,
    };
  })()`);
  check('勾选后操作按钮启用', afterCheck.installDisabled === false, 'selCount=' + afterCheck.selCount);
  check('操作栏显示已选数量', new RegExp('已选\\s*' + afterCheck.n).test(afterCheck.selCount || ''), afterCheck.selCount);
  // 只选了部分行时表头复选框为半选状态 (列表只有 1~2 行时全部选中, 不检查)
  if (afterCheck.total > afterCheck.n) check('部分勾选时表头复选框为半选', afterCheck.headIndeterminate === true, 'indeterminate=' + afterCheck.headIndeterminate);
  console.log('  选中:', afterCheck.checked.join(' , '));
  console.log('  卸载入口:', afterCheck.uninstallText || '(所选包无已安装组件)');
  await shot('02-install-selected');

  // 表头复选框全选 / 全不选 应联动操作栏
  const afterAll = await evaluate(`(() => {
    const read = () => ({
      count: document.querySelector('#archiveSelCount').textContent.trim(),
      dis: document.querySelector('#btnInstallChecked').disabled,
      boxes: [...document.querySelectorAll('#archiveList tbody input[data-name]')].map(b => b.checked),
    });
    const all = document.querySelector('#archiveCheckAll');
    if (!all) return { __error: '缺少表头复选框 #archiveCheckAll' };
    all.checked = true; all.dispatchEvent(new Event('change', { bubbles: true }));
    const on = read();
    all.checked = false; all.dispatchEvent(new Event('change', { bubbles: true }));
    const off = read();
    return { on, off };
  })()`);
  if (afterAll && afterAll.__error) check('表头复选框全选', false, afterAll.__error);
  else {
    check('表头复选框全选联动操作栏', afterAll.on.dis === false && afterAll.on.boxes.every(Boolean), afterAll.on.count);
    check('表头复选框全不选联动操作栏', afterAll.off.dis === true && !afterAll.off.boxes.some(Boolean), afterAll.off.count);
  }

  // 点击行内空白处 (压缩包名称单元格) 切换该行勾选
  const rowClick = await evaluate(`(() => {
    const tr = document.querySelector('#archiveList tbody tr[data-archive]');
    if (!tr) return { __error: '列表为空' };
    const box = tr.querySelector('input[data-name]');
    const before = box.checked;
    tr.querySelector('td:nth-child(2)').click();
    const after = box.checked;
    tr.querySelector('td:nth-child(2)').click();
    return { before, after, restored: box.checked === before };
  })()`);
  check('点击行空白处可勾选', rowClick && !rowClick.__error && rowClick.after !== rowClick.before && rowClick.restored, JSON.stringify(rowClick));

  // 布局回归: 操作栏随选中数量变高, 列表不得被挤出视口 (矩阵校验)
  console.log('\n=== 前端: 安装页布局 ===');
  const probe = `(() => {
    const list = document.querySelector('#archiveList');
    const bar = document.querySelector('#archiveActionBar');
    const r = list.getBoundingClientRect(), b = bar.getBoundingClientRect();
    return { barH: Math.round(b.height), listBottom: Math.round(r.bottom), vh: window.innerHeight, overflow: Math.round(r.bottom - window.innerHeight) };
  })()`;
  for (const n of [0, 1, 3, 5, 8, 22]) {
    await evaluate(setAll(false));
    if (n > 0) await evaluate(`(() => {
      const boxes = [...document.querySelectorAll('#archiveList tbody input[data-name]')];
      boxes.slice(0, ${n}).forEach(b => { b.checked = true; b.dispatchEvent(new Event('change', { bubbles: true })); });
    })()`);
    await sleep(600);
    const m = await evaluate(probe);
    check(`勾选 ${n} 个时列表未被挤出视口`, m.overflow <= 0, `barH=${m.barH} listBottom=${m.listBottom} vh=${m.vh} overflow=${m.overflow}`);
  }
  const capped = await evaluate(`(() => { const row = document.querySelector('#archiveUninstallRow'); const cs = getComputedStyle(row); return { maxH: cs.maxHeight, ovf: cs.overflowY, h: Math.round(row.getBoundingClientRect().height) }; })()`);
  check('卸载行高度受限 (多选时不撑破布局)', capped.maxH === '96px' && capped.ovf === 'auto' && capped.h <= 96, JSON.stringify(capped));
  await evaluate(setAll(false));

  // 模组管理页名称显示 (先等 loadState 完成, 否则页面会先渲染"请先设置主端目录")
  // v2.13 起模组管理只有一张总表（每个端 / 侧一列），不再有顶部的「主端 · 服务端」等标签
  console.log('\n=== 前端: 模组管理页名称 ===');
  for (let i = 0; i < 20; i++) {
    const ready = await evaluate(`!!(window.state && state.mainPath)`);
    if (ready === true) break;
    await sleep(500);
  }
  await evaluate(`document.querySelector('#nav [data-page="mods"]').click()`);
  await sleep(4000);
  const tabs = await evaluate(`(() => {
    const tabs = [...document.querySelectorAll('#modsTabs [role="tab"]')];
    return tabs.map(tab => {
      tab.click();
      return tab.getAttribute('aria-selected') === 'true' &&
        document.querySelector('#modsPanel').getAttribute('aria-labelledby') === tab.id ? tab.dataset.tab : '';
    }).join(',');
  })()`);
  check('四个模组目录可独立切换', tabs === 'main-server,main-client,headless-server,headless-client', String(tabs));
  const tableInfo = await evaluate(`(() => {
    window.uiShell.selectTab('mods', 'main-server');
    document.querySelector('[data-mod-state="installed"]').click();
    const rows = [...document.querySelectorAll('#modTable .mods-list tbody tr')];
    return rows.map(tr => ({ key: tr.querySelector('.keyline')?.textContent.trim().split(' · ')[0], name: tr.querySelector('.mod-name b')?.textContent.trim() }));
  })()`);
  if (Array.isArray(tableInfo)) {
    console.log('  模组管理页 (主端·服务端):');
    for (const r of tableInfo) console.log(`    ${String(r.key).padEnd(34)} → ${r.name}`);
    const tnames = tableInfo.map(r => r.name);
    const tdupes = tnames.filter((n, i) => tnames.indexOf(n) !== i);
    check('模组管理页名称唯一', tableInfo.length > 0 && tdupes.length === 0, tdupes.length ? '重复: ' + [...new Set(tdupes)].join(', ') : `${tableInfo.length} 行`);
  } else check('读取模组管理表格', false, JSON.stringify(tableInfo));
  await shot('03-mods-main-server');

  // Forge 图标: 远程缩略图必须先经后端代理, 不得直接对图床发起(必然 403 的)请求
  console.log('\n=== 前端: Forge 图标代理 ===');
  await evaluate(`document.querySelector('#nav [data-page="forge"]').click()`);
  await sleep(9000);
  const thumbs = await evaluate(`(() => {
    const imgs = [...document.querySelectorAll('#forgeResults img')];
    return {
      total: imgs.length,
      directRemote: imgs.filter(i => /^https?:\\/\\//.test(i.getAttribute('src') || '')).map(i => i.getAttribute('src')).slice(0, 5),
      viaProxy: imgs.filter(i => i.dataset.forgeIcon === 'done').length,
      resolved: imgs.filter(i => (i.getAttribute('src') || '').startsWith('data:')).length,
    };
  })()`);
  check('缩略图未经由直连图床加载', thumbs.directRemote.length === 0, thumbs.directRemote.length ? thumbs.directRemote.join(', ') : `共 ${thumbs.total} 张, 均走代理`);
  check('缩略图已由后端解析为 data URL', thumbs.total === 0 || thumbs.resolved > 0, `total=${thumbs.total} viaProxy=${thumbs.viaProxy} resolved=${thumbs.resolved}`);

  const errors = events
    .filter(e => e.method === 'Runtime.exceptionThrown' || (e.method === 'Log.entryAdded' && e.params.entry.level === 'error') || (e.method === 'Runtime.consoleAPICalled' && e.params.type === 'error'))
    .map(e => JSON.stringify(e.params).slice(0, 300));
  check('控制台无 JS 错误', errors.length === 0, errors.length ? errors.join(' || ') : '(无)');

  const failed = results.filter(r => !r.ok);
  console.log(`\n=== 结果: ${results.length - failed.length}/${results.length} 通过 ===`);
  console.log('截图目录:', SHOT_DIR);
  socket.end();
  process.exit(failed.length ? 1 : 0);
})().catch(err => { console.error('验证脚本失败:', err.message); process.exit(2); });
