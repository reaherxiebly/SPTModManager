'use strict';
// 验证 v2.9.0 的修复在当前界面（v2.21.0 起）依然成立：
//   1) 服务端模组名称不再统一显示为 "server"：名称取 package.json → 服务器日志 → 文件夹名，
//      日志里泛化的名称（Fika 把自己注册成 "server"）回退到文件夹名
//   2) 压缩包的操作集中到选中后出现的批量操作栏，行内没有按钮；表头复选框全选 / 全不选 / 半选，
//      点击行空白处可勾选；勾选多少个，操作栏都不会挤掉列表或跑出视口
//   3) Forge 缩略图经后端代理，不直接请求图床
//
// 只用合成数据：脚本在 .work\verify-2.9.0\env 下生成两个游戏目录和 10 个模组压缩包，
// 把应用配置指向它们，结束时恢复原配置。截图保存在 .work\verify-2.9.0。
// 应用必须用独立的 SPT_MM_DATA_DIR 和 WEBVIEW2_USER_DATA_FOLDER 启动，数据目录是默认位置时脚本直接退出。
// 启动方法见 docs/DEVELOPMENT.md「测试环境」。退出码：0 全部通过，1 有检查未通过，2 脚本出错。
const fs = require('fs');
const path = require('path');
const { sleep, openApp, consoleErrors, requireTestDataDir, saveConfig, reloadApp } = require('./cdp');

const WORK = path.resolve(__dirname, '..', '.work', 'verify-2.9.0');
const ENV = path.join(WORK, 'env');
const ARCHIVES = 10;
const VIEW = { width: 1460, height: 950, deviceScaleFactor: 1, mobile: false };

const results = [];
function check(label, ok, detail) {
  results.push({ label, ok: !!ok, detail });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${label}${detail ? '  — ' + String(detail).replace(/\s+/g, ' ').slice(0, 220) : ''}`);
}

// ---------------- 合成夹具 ----------------
const CRC = (() => { const t = new Uint32Array(256); for (let n = 0; n < 256; n++) { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; t[n] = c >>> 0; } return t; })();
const crc32 = buf => { let c = 0xffffffff; for (const b of buf) c = CRC[(c ^ b) & 0xff] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
/** 写一个不压缩的 ZIP（UTF-8 文件名），entries = [[路径, 内容]] */
function writeZip(file, entries) {
  const parts = [], central = [];
  let offset = 0;
  for (const [name, content] of entries) {
    const nb = Buffer.from(name, 'utf8'), data = Buffer.from(content), crc = crc32(data);
    const lh = Buffer.alloc(30);
    lh.writeUInt32LE(0x04034b50, 0); lh.writeUInt16LE(20, 4); lh.writeUInt16LE(0x0800, 6); lh.writeUInt16LE(0x21, 12);
    lh.writeUInt32LE(crc, 14); lh.writeUInt32LE(data.length, 18); lh.writeUInt32LE(data.length, 22); lh.writeUInt16LE(nb.length, 26);
    const ch = Buffer.alloc(46);
    ch.writeUInt32LE(0x02014b50, 0); ch.writeUInt16LE(20, 4); ch.writeUInt16LE(20, 6); ch.writeUInt16LE(0x0800, 8); ch.writeUInt16LE(0x21, 14);
    ch.writeUInt32LE(crc, 16); ch.writeUInt32LE(data.length, 20); ch.writeUInt32LE(data.length, 24); ch.writeUInt16LE(nb.length, 28); ch.writeUInt32LE(offset, 42);
    parts.push(lh, nb, data); central.push(ch, nb);
    offset += lh.length + nb.length + data.length;
  }
  const cd = Buffer.concat(central), end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(entries.length, 8); end.writeUInt16LE(entries.length, 10); end.writeUInt32LE(cd.length, 12); end.writeUInt32LE(offset, 16);
  fs.writeFileSync(file, Buffer.concat([...parts, cd, end]));
}
const put = (file, content) => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, content); };

// 取自真实服务器日志格式的模组行：Fika 在日志里注册成泛化的 "server"
const LOG_MODS = [
  ['LootNet', '1.1.2', 'com.20fpsguy.LootNet', '20fpsguy'],
  ['Haavk.Server', '0.1.3', 'com.haavk.server', 'Leo3306'],
  ['Dynamic Maps', '1.2.1', 'com.mpstark.dynamicmaps', 'mpstark'],
  ['UI Fixes', '6.0.2', 'com.tyfon.uifixes', 'Tyfon'],
  ['WTT-ServerCommonLib', '3.0.6', 'com.wtt.commonlib', 'GrooveypenguinX'],
  ['server', '2.4.0', 'Fika', 'Fika'],
  ['SAIN', '4.5.1', 'me.sol.sain', 'Solarint'],
];
// 服务端模组文件夹都没有 package.json，名称只能来自日志或文件夹名
const MAIN_SERVER_MODS = ['fika-server', 'Haavk.Server', 'LootNetServer', 'SAIN', 'mpstark-dynamicmaps', 'Tyfon.UIFixes.Server', 'WTT-ServerCommonLib'];
const HEADLESS_SERVER_MODS = ['fika-server', 'Haavk.Server', 'SAIN'];

function gameTree(base, serverMods) {
  put(path.join(base, 'EscapeFromTarkov.exe'), '');
  fs.mkdirSync(path.join(base, 'EscapeFromTarkov_Data'), { recursive: true });
  fs.mkdirSync(path.join(base, 'BepInEx', 'plugins'), { recursive: true });
  put(path.join(base, 'BepInEx', 'config', 'BepInEx.cfg'), '[Logging]');
  const rt = path.join(base, 'SPT_Runtime');
  put(path.join(rt, 'SPT.Server.exe'), 'stub');
  put(path.join(rt, 'SPT.Launcher.exe'), 'stub');
  put(path.join(rt, 'SPT.Server.deps.json'), '{"libraries":{"SPT.Server/4.1.5":{"type":"package"}}}');
  put(path.join(rt, 'user', 'configs', 'http.json'), '{ "ip": "127.0.0.1", "port": 6969 }');
  for (const m of serverMods) put(path.join(rt, 'user', 'mods', m, m.replace(/[^\w.-]/g, '') + '.dll'), 'x'.repeat(2048));
  const log = ['[Info] Loading server mods...', ...LOG_MODS.map(([n, v, g, a]) => `模组：${n} 版本${v} (GUID: ${g} | targets SPT: ~4.1.0) 作者：${a} 已加载`), '[Info] Server started, happy playing!'].join('\r\n');
  put(path.join(rt, 'user', 'logs', 'server.log'), log);
}
const arcName = i => `VerifyMod${String(i).padStart(2, '0')}-spt4.1.5.zip`;
function makeFixture() {
  fs.rmSync(ENV, { recursive: true, force: true });
  gameTree(path.join(ENV, 'main'), MAIN_SERVER_MODS);
  gameTree(path.join(ENV, 'headless'), HEADLESS_SERVER_MODS);
  const dl = path.join(ENV, 'downloads');
  fs.mkdirSync(dl, { recursive: true });
  for (let i = 1; i <= ARCHIVES; i++) {
    const n = `VerifyMod${String(i).padStart(2, '0')}`;
    const entries = [[`BepInEx/plugins/${n}/${n}.dll`, 'x'.repeat(4096 + i * 512)]];
    if (i % 2 === 0) entries.push([`SPT_Runtime/user/mods/${n.toLowerCase()}/package.json`, JSON.stringify({ name: `Verify Mod ${i}`, version: `1.0.${i}`, sptVersion: '~4.1.0', author: 'Verify' })]);
    writeZip(path.join(dl, arcName(i)), entries);
  }
}

(async () => {
  fs.mkdirSync(WORK, { recursive: true });
  const app = await openApp();
  const { evaluate, waitFor, settle, send } = app;
  const paths = await requireTestDataDir(app);
  console.log('应用数据目录:', paths.dataDir);
  const shot = async name => {
    const r = await send('Page.captureScreenshot', { format: 'png' });
    if (r.result && r.result.data) fs.writeFileSync(path.join(WORK, name + '.png'), Buffer.from(r.result.data, 'base64'));
  };

  makeFixture();
  console.log('合成夹具:', ENV);
  const before = await evaluate(`window.api('/api/state').then(s => ({ mainPath: s.mainPath, headlessPath: s.headlessPath, headlessEnabled: s.headlessEnabled, archiveDir: s.archiveDir }))`);
  if (!before || before.__error) throw new Error('读取原配置失败：' + (before && before.__error));
  const targetsPref = await evaluate(`localStorage.getItem('spt-mm.targets')`);

  try {
    const saved = await saveConfig(app, { mainPath: path.join(ENV, 'main'), headlessPath: path.join(ENV, 'headless'), headlessEnabled: false, archiveDir: path.join(ENV, 'downloads') });
    if (saved !== true) throw new Error('写入测试配置失败：' + saved);
    // 先装一个压缩包到主端：卸载入口要有已安装的组件才可用
    const inst = await evaluate(`window.api('/api/archives/install', { method: 'POST', body: JSON.stringify({ names: [${JSON.stringify(arcName(2))}], targets: ['main'] }) }).then(r => r.results[0].ok || r.results[0].error)`);
    if (inst !== true) throw new Error('安装测试压缩包失败：' + JSON.stringify(inst));
    // 「安装到」固定为主端；关闭动画、视口固定为窗口默认尺寸，布局检查结果才稳定
    await evaluate(`localStorage.setItem('spt-mm.targets', '{"main":true,"headless":false}')`);
    await send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
    await send('Emulation.setDeviceMetricsOverride', VIEW);
    if (!await reloadApp(app, `D.state.mainPath && D.state.headlessPath`)) throw new Error('刷新后没有在 30 秒内读完状态');

    console.log('=== 后端: 服务端模组名称解析 ===');
    const mods = await evaluate(`window.api('/api/mods?project=main').then(r => r.server.map(m => ({ key: m.key, name: m.name, source: m.nameSource, version: m.version, author: m.author })))`);
    if (!Array.isArray(mods)) check('读取主端服务端模组列表', false, JSON.stringify(mods));
    else {
      for (const m of mods) console.log(`    ${m.key.padEnd(24)} name=${JSON.stringify(m.name).padEnd(24)} (${m.source}) v${m.version} / ${m.author}`);
      const names = mods.map(m => m.name);
      const dupes = names.filter((n, i) => names.indexOf(n) !== i);
      const absent = MAIN_SERVER_MODS.filter(k => !mods.some(m => m.key === k));
      check('主端模组名称无重复（"server" 泛滥）', dupes.length === 0 && !absent.length, dupes.length ? '重复: ' + [...new Set(dupes)].join(', ') : absent.length ? '没有列出: ' + absent.join(', ') : `${mods.length} 项名称唯一`);
      const fika = mods.find(m => m.key === 'fika-server');
      check('fika-server 回退到文件夹名（日志名 "server" 太泛化）', fika && fika.name === 'fika-server' && fika.source === 'folder', fika ? `${fika.name} (${fika.source})` : '未列出');
      const logged = ['SAIN', 'UI Fixes', 'Dynamic Maps', 'Haavk.Server', 'LootNet', 'WTT-ServerCommonLib'];
      const missing = logged.filter(n => !names.includes(n));
      check('日志声明的模组名已正确显示', missing.length === 0, missing.length ? '缺失: ' + missing.join(', ') : logged.join(', '));
      const lootnet = mods.find(m => m.key === 'LootNetServer');
      check('文件夹名包含日志名时能对上（LootNetServer → LootNet）', lootnet && lootnet.name === 'LootNet', lootnet ? lootnet.name : '未列出');
      const haavk = mods.find(m => m.key === 'Haavk.Server');
      check('Haavk.Server 没有误配到 Fika 的 "server" 条目', haavk && haavk.author === 'Leo3306', haavk ? `author=${haavk.author} v${haavk.version}` : '未列出');
      const generic = mods.filter(m => /^(server|client|mod|core)$/i.test(m.name.trim()));
      check('没有模组显示为泛化名称', generic.length === 0, generic.length ? generic.map(m => m.key + '→' + m.name).join(', ') : '全部为具体名称');
    }
    const hmods = await evaluate(`window.api('/api/mods?project=headless').then(r => r.server.map(m => m.name))`);
    if (!Array.isArray(hmods)) check('读取 Fika 端服务端模组列表', false, JSON.stringify(hmods));
    else {
      const hd = hmods.filter((n, i) => hmods.indexOf(n) !== i);
      check('Fika 端名称无重复', hd.length === 0 && hmods.length === HEADLESS_SERVER_MODS.length, hd.length ? [...new Set(hd)].join(', ') : `${hmods.length} 项: ${hmods.join(' / ')}`);
    }

    console.log('\n=== 前端: 模组 → 压缩包 ===');
    await evaluate(`document.querySelector('#nav [data-go="mods"]').click()`);
    await settle();
    await evaluate(`document.querySelector('#scr-mods [data-act="mods-sub"][data-v="arc"]').click()`);
    const analyzed = await waitFor(`MU.sub === 'arc' && !autoAnalyzing && D.archives.length === ${ARCHIVES} && D.archives.every(f => D.analysis[f.name])`, 90000);
    check('压缩包全部分析完成', analyzed, await evaluate(`D.archives.filter(f => D.analysis[f.name] && D.analysis[f.name] !== 'error').length + ' / ' + D.archives.length + ' 个已识别'`));
    await settle();
    const rowSel = `#scr-mods table.arcs tbody tr[data-act="arc-row"]`;
    const pick = (n, on) => evaluate(`(() => {
      const boxes = [...document.querySelectorAll('${rowSel} input[data-change="arc-pick"]')].slice(0, ${n});
      boxes.forEach(b => { b.checked = ${on}; b.dispatchEvent(new Event('change', { bubbles: true })); });
      return boxes.length;
    })()`);
    const clearSel = async () => { await evaluate(`MU.asel.clear(); rerender('mods')`); await settle(); };
    const barInfo = () => evaluate(`(() => {
      const bar = document.querySelector('#scr-mods section.act');
      if (!bar) return { bar: false };
      const btns = [...bar.querySelectorAll('button')];
      const inst = bar.querySelector('[data-act="arc-install"]');
      return { bar: true, text: bar.innerText.replace(/\\s+/g, ' ').trim(), btns: btns.map(b => b.textContent.trim()), acts: btns.map(b => b.dataset.act), installDisabled: inst ? inst.disabled : null,
        mixed: document.querySelector('#scr-mods table.arcs thead input[data-change="arc-all"]')?.indeterminate };
    })()`);

    await clearSel();
    const layout = await evaluate(`(() => ({
      heads: [...document.querySelectorAll('#scr-mods table.arcs thead th')].map(t => t.textContent.trim()),
      rows: document.querySelectorAll('${rowSel}').length,
      rowBtns: [...document.querySelectorAll('${rowSel} button')].map(b => b.textContent.trim()),
      headBox: !!document.querySelector('#scr-mods table.arcs thead input[data-change="arc-all"]'),
    }))()`);
    check(`列表列出全部 ${ARCHIVES} 个压缩包`, layout.rows === ARCHIVES, `行数=${layout.rows}`);
    check('列头没有「操作」列', !layout.heads.includes('操作'), '列头: ' + layout.heads.filter(Boolean).join(' | '));
    check('数据行内没有按钮', layout.rowBtns.length === 0, `行内按钮数=${layout.rowBtns.length}${layout.rowBtns.length ? ' → ' + layout.rowBtns.join(', ') : ''}`);
    check('表头有全选复选框', layout.headBox, '');
    const none = await barInfo();
    check('未选择时不显示批量操作栏', !none.bar, none.bar ? none.text : '');
    await shot('01-archives-no-selection');

    await pick(2, true);
    await settle();
    const two = await barInfo();
    check('勾选后出现批量操作栏', two.bar, two.text);
    check('操作栏显示已选数量', /已选\s*2\s*个/.test(two.text || ''), two.text);
    check('操作栏包含删除 / 卸载 / 查询 Forge / 重新分析 / 安装', ['arc-del', 'arc-un', 'arc-enrich', 'arc-analyze', 'arc-install'].every(a => (two.acts || []).includes(a)), '按钮: ' + (two.btns || []).join(', '));
    check('勾选后安装按钮可用', two.installDisabled === false, 'installDisabled=' + two.installDisabled);
    check('部分勾选时表头复选框为半选', two.mixed === true, 'indeterminate=' + two.mixed);
    await shot('02-archives-selected');

    // 卸载入口：选中已安装的压缩包后打开卸载确认，列出组件；取消后什么都不改
    await clearSel();
    await evaluate(`MU.asel.add(${JSON.stringify(arcName(2))}); rerender('mods')`);
    await settle();
    const unBtn = await evaluate(`(() => { const b = document.querySelector('#scr-mods section.act [data-act="arc-un"]'); return b ? !b.disabled : null; })()`);
    check('选中已安装的压缩包时「卸载…」可用', unBtn === true, 'enabled=' + unBtn);
    await evaluate(`document.querySelector('#scr-mods section.act [data-act="arc-un"]')?.click()`);
    await waitFor(`document.querySelector('#dlgRoot .dlg')`, 5000);
    await settle();
    const dlg = await evaluate(`(() => { const d = document.querySelector('#dlgRoot .dlg'); return d ? { title: d.querySelector('h2')?.textContent.trim(), rows: d.querySelectorAll('input[data-change="rm-pick"]').length, text: d.innerText.replace(/\\s+/g, ' ').slice(0, 160) } : null; })()`);
    check('卸载确认弹窗列出要卸载的组件', dlg && dlg.rows > 0, dlg ? `${dlg.title} · ${dlg.rows} 个组件` : '没有弹窗');
    await shot('03-archives-uninstall-dialog');
    await evaluate(`document.querySelector('#dlgRoot [data-act="dlg-x"]')?.click()`);
    await sleep(400);
    const still = await evaluate(`!document.querySelector('#dlgRoot .dlg') && window.api('/api/mods?project=main').then(r => r.client.some(m => /VerifyMod02/i.test(m.key)))`);
    check('取消卸载后弹窗关闭、组件仍在', still === true, String(still));

    // 表头复选框：全选 / 全不选
    await clearSel();
    const toggleAll = on => evaluate(`(() => { const a = document.querySelector('#scr-mods table.arcs thead input[data-change="arc-all"]'); a.checked = ${on}; a.dispatchEvent(new Event('change', { bubbles: true })); })()`);
    const rowsChecked = () => evaluate(`[...document.querySelectorAll('${rowSel} input[data-change="arc-pick"]')].map(b => b.checked)`);
    await toggleAll(true); await settle();
    const allOn = await barInfo(), boxesOn = await rowsChecked();
    check('表头复选框全选', boxesOn.length === ARCHIVES && boxesOn.every(Boolean) && new RegExp(`已选\\s*${ARCHIVES}\\s*个`).test(allOn.text || ''), allOn.text);
    await toggleAll(false); await settle();
    const allOff = await barInfo(), boxesOff = await rowsChecked();
    check('表头复选框全不选', !boxesOff.some(Boolean) && !allOff.bar, allOff.bar ? allOff.text : '操作栏已收起');

    // 点击行空白处（大小单元格）切换勾选
    const rowClick = await evaluate(`(async () => {
      const name = document.querySelector('${rowSel}').dataset.n;
      const cell = () => document.querySelector('${rowSel}[data-n="' + CSS.escape(name) + '"] td.r');
      const has = () => MU.asel.has(name);
      const tick = () => new Promise(r => setTimeout(r, 50)); // data-act 的处理函数在微任务里执行
      const before = has();
      cell().click(); await tick();
      const after = has();
      cell().click(); await tick();
      return { before, after, restored: has() === before };
    })()`);
    check('点击行空白处可勾选', rowClick && rowClick.after !== rowClick.before && rowClick.restored, JSON.stringify(rowClick));

    console.log('\n=== 前端: 压缩包页布局 ===');
    // 操作栏贴在列表底部（sticky），勾选再多也只显示数量：按钮要在视口里可点，列表要露在操作栏上方
    const probe = `(() => {
      const view = document.querySelector('#scr-mods .view'), foot = document.querySelector('#foot');
      const v = view.getBoundingClientRect(), f = foot.getBoundingClientRect();
      const bottom = Math.min(v.bottom, f.top, window.innerHeight);
      const bar = document.querySelector('#scr-mods section.act');
      const row = document.querySelector('${rowSel}').getBoundingClientRect();
      if (!bar) return { bar: false, rowTop: Math.round(row.top), rowVisible: row.top >= v.top && row.bottom <= bottom };
      const b = bar.getBoundingClientRect(), btns = [...bar.querySelectorAll('button')].map(x => x.getBoundingClientRect());
      return { bar: true, barH: Math.round(b.height), barTop: Math.round(b.top), bottom: Math.round(bottom), rowTop: Math.round(row.top),
        btnsVisible: btns.every(r => r.top >= v.top && r.bottom <= bottom + 0.5), rowAbove: row.bottom <= b.top };
    })()`;
    let firstH = 0;
    for (const n of [0, 1, 3, 5, 8, ARCHIVES]) {
      await clearSel();
      await evaluate(`document.querySelector('#scr-mods .view').scrollTop = 0`);
      if (n) await pick(n, true);
      await settle();
      const m = await evaluate(probe);
      if (!n) { check('不勾选时列表在视口内', !m.bar && m.rowVisible, `首行 top=${m.rowTop}`); continue; }
      firstH = firstH || m.barH;
      check(`勾选 ${n} 个时操作栏按钮在视口内、列表没被挤出`, m.bar && m.btnsVisible && m.rowAbove && m.barH <= firstH * 1.5, `barH=${m.barH} barTop=${m.barTop} 可视底部=${m.bottom} 首行top=${m.rowTop}`);
    }
    await shot('04-archives-all-selected');
    await clearSel();

    console.log('\n=== 前端: 模组 → 已安装 ===');
    await evaluate(`document.querySelector('#scr-mods [data-act="mods-sub"][data-v="inst"]').click()`);
    await waitFor(`MU.sub === 'inst' && !MODQ.running && D.unified.length > 0`, 20000);
    await settle();
    const table = await evaluate(`(() => {
      const heads = [...document.querySelectorAll('#scr-mods table.mods thead th')].map(t => t.textContent.trim());
      const rows = [...document.querySelectorAll('#scr-mods table.mods tbody tr')].map(tr => ({ name: tr.querySelector('th .tn')?.textContent.trim(), ends: tr.querySelectorAll('td.c').length }));
      return { heads, rows };
    })()`);
    if (!table || table.__error) check('读取模组表格', false, JSON.stringify(table));
    else {
      for (const r of table.rows) console.log(`    ${r.name}`);
      check('表格按端分列（主端 / Fika 端）', table.heads.includes('主端') && table.heads.includes('Fika 端') && table.rows.every(r => r.ends === 2), '列头: ' + table.heads.join(' | '));
      const tn = table.rows.map(r => r.name);
      const td = tn.filter((n, i) => tn.indexOf(n) !== i);
      check('模组页名称唯一', tn.length > 0 && td.length === 0, td.length ? '重复: ' + [...new Set(td)].join(', ') : `${tn.length} 行`);
      const generic = tn.filter(n => /^(server|client|mod|core)$/i.test(String(n).trim()));
      check('模组页没有显示为 "server" 的行', generic.length === 0, generic.join(', ') || '无');
    }
    await shot('05-mods-installed');

    console.log('\n=== 前端: Forge 缩略图代理 ===');
    await evaluate(`document.querySelector('#nav [data-go="lib"]').click()`);
    const libOk = await waitFor(`!LB.load && (LB.res || LB.err)`, 45000);
    await waitFor(`[...document.querySelectorAll('#scr-lib img.thumb')].every(i => (i.getAttribute('src') || '').startsWith('data:'))`, 15000);
    const thumbs = await evaluate(`(() => {
      const imgs = [...document.querySelectorAll('#scr-lib img')];
      return {
        err: LB.err, offline: LB.offline,
        total: imgs.length,
        directRemote: imgs.filter(i => /^https?:\\/\\//.test(i.getAttribute('src') || '')).map(i => i.getAttribute('src')).slice(0, 5),
        viaProxy: imgs.filter(i => i.dataset.forgeIcon === 'done').length,
        resolved: imgs.filter(i => (i.getAttribute('src') || '').startsWith('data:')).length,
      };
    })()`);
    if (!libOk || thumbs.err) console.log('  提示：没有读到 Forge 列表（' + (thumbs.err || '超时') + '），缩略图检查只覆盖已显示的部分');
    check('缩略图没有直接请求图床', thumbs.directRemote.length === 0, thumbs.directRemote.length ? thumbs.directRemote.join(', ') : `共 ${thumbs.total} 张, 都走代理`);
    check('缩略图已由后端转成 data URL', thumbs.total === 0 || thumbs.resolved > 0, `total=${thumbs.total} viaProxy=${thumbs.viaProxy} resolved=${thumbs.resolved}`);
    await shot('06-library');

    const errors = consoleErrors(app.events);
    check('控制台没有 JS 错误', errors.length === 0, errors.length ? errors.join(' || ') : '(无)');
  } finally {
    const restored = await saveConfig(app, before);
    if (restored !== true) console.log('恢复原配置失败：' + restored);
    await evaluate(targetsPref === null ? `localStorage.removeItem('spt-mm.targets')` : `localStorage.setItem('spt-mm.targets', ${JSON.stringify(targetsPref)})`);
    await send('Emulation.clearDeviceMetricsOverride');
    await send('Emulation.setEmulatedMedia', { features: [] });
    await reloadApp(app, 'true', 15000);
    app.close();
  }

  const failed = results.filter(r => !r.ok);
  console.log(`\n=== 结果: ${results.length - failed.length}/${results.length} 通过 ===`);
  console.log('截图目录:', WORK);
  process.exit(failed.length ? 1 : 0);
})().catch(err => { console.error('验证脚本出错:', err.message); process.exit(2); });
