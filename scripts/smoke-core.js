'use strict';
// 实机 Debug 冒烟验证：在隔离临时目录中启动真实 Tauri 程序，验证：
//   1. SPT 5.0 的 sptushonka-prepatch.dll 自动识别为核心组件，强制打上不可更改的「核心」标签、禁止关闭与卸载；
//   2. 禁止用户新建名为「核心」的自定义标签；
//   3. 安装会顶替 sptushonka-prepatch.dll 的混合模组时触发核心文件冲突确认，覆盖后按模组替换处理：
//      备份原版、核心标签与保护保留、列表与详情正常显示替换模组与被顶替提示、替换模组自身独立可卸载；
//   4. 卸载混合替换模组时绝不删除核心文件，而是自动把原版 sptushonka-prepatch.dll 还原到磁盘；
//   5. 安装纯核心补丁替换 sptushonka-prepatch.dll 后，在界面点击「恢复原版」可一键还原原版并清理替换提示。
//
//   npm run build:debug -- --no-bundle
//   node scripts/smoke-core.js [程序路径]

const fs = require('fs');
const os = require('os');
const path = require('path');
const zlib = require('zlib');
const { spawn, execFileSync } = require('child_process');

const exe = path.resolve(process.argv[2] || path.join(__dirname, '..', 'src-tauri', 'target', 'debug', 'spt-mod-manager.exe'));
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'spt-smoke-core-'));
const at = (...p) => path.join(root, ...p);
const sleep = ms => new Promise(r => setTimeout(r, ms));
const results = [];
const ok = (name, pass, detail = '') => {
  results.push(!!pass);
  console.log(`${pass ? '通过' : '!! 没通过'}  ${name}${detail && !pass ? '：' + detail : ''}`);
};

const dll = text => Buffer.from(`MZ....BSJB....BepInEx....UnityEngine....${text}`);
const patcherDll = text => Buffer.from(`MZ....BSJB....TargetDLLs....Mono.Cecil....${text}`);
function put(file, data) { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, data); }
function zip(file, entries) {
  const parts = [], dir = []; let offset = 0;
  for (const [name, data] of entries) {
    const n = Buffer.from(name), h = Buffer.alloc(30), c = Buffer.alloc(46), crc = zlib.crc32(data);
    h.writeUInt32LE(0x04034b50, 0); h.writeUInt16LE(20, 4); h.writeUInt32LE(crc, 14); h.writeUInt32LE(data.length, 18); h.writeUInt32LE(data.length, 22); h.writeUInt16LE(n.length, 26);
    c.writeUInt32LE(0x02014b50, 0); c.writeUInt16LE(20, 4); c.writeUInt16LE(20, 6); c.writeUInt32LE(crc, 16); c.writeUInt32LE(data.length, 20); c.writeUInt32LE(data.length, 24); c.writeUInt16LE(n.length, 28); c.writeUInt32LE(offset, 42);
    parts.push(h, n, data); dir.push(c, n); offset += 30 + n.length + data.length;
  }
  const cd = Buffer.concat(dir), end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(entries.length, 8); end.writeUInt16LE(entries.length, 10); end.writeUInt32LE(cd.length, 12); end.writeUInt32LE(offset, 16);
  put(file, Buffer.concat([...parts, cd, end]));
}

const ORIG_PREPATCH = patcherDll('ORIGINAL_SPTUSHONKA_5_0_PREPATCH');
const HYBRID_PREPATCH = patcherDll('HYBRID_MOD_REPLACED_PREPATCH');
const PURE_PREPATCH = patcherDll('PURE_PATCH_REPLACED_PREPATCH');

function prepare() {
  put(at('game', 'SPT_Runtime', 'SPT.Server.exe'), '');
  put(at('game', 'SPT_Runtime', 'SPT_Data', 'configs', 'core.json'), '{"sptVersion":"5.0.0"}');
  put(at('game', 'BepInEx', 'plugins', 'sptushonka', 'SPTushonka.Core.dll'), dll('sptushonka core'));
  put(at('game', 'BepInEx', 'patchers', 'sptushonka-prepatch.dll'), ORIG_PREPATCH);
  zip(at('downloads', 'ChinesePrePatchFix-1.0.0.zip'), [
    ['BepInEx/plugins/ChinesePrePatchFix/Helper.dll', dll('chinese prepatch helper')],
    ['BepInEx/patchers/sptushonka-prepatch.dll', HYBRID_PREPATCH],
  ]);
  zip(at('downloads', 'PureCorePatch-1.0.0.zip'), [
    ['BepInEx/patchers/sptushonka-prepatch.dll', PURE_PREPATCH],
  ]);
  put(at('data', 'spt-releases-cache.json'), JSON.stringify({ fetchedAt: Date.now(), sources: {}, releases: [] }));
  put(at('data', 'config.json'), JSON.stringify({ mainPath: at('game'), archiveDir: at('downloads'), downloadProxy: 'direct' }));
}

async function connect(port) {
  let page;
  for (let i = 0; i < 150 && !page; i++) {
    try { page = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find(t => t.type === 'page' && /tauri|index/.test(t.url)); } catch { /* 启动中 */ }
    if (!page) await sleep(200);
  }
  if (!page) throw new Error('程序没有打开调试端口。请确认没有其他管理器正在运行。');
  const ws = new WebSocket(page.webSocketDebuggerUrl), wait = new Map(); let id = 0;
  await new Promise((res, rej) => { ws.onopen = res; ws.onerror = () => rej(new Error('连不上调试端口')); });
  ws.onmessage = e => { const m = JSON.parse(e.data); wait.get(m.id)?.(m); wait.delete(m.id); };
  return async body => {
    const expression = `(async () => { const until = async (f, ms = 15000) => { const t = Date.now(); while (Date.now() - t < ms) { try { const v = f(); if (v) return v; } catch {} await new Promise(r => setTimeout(r, 40)); } throw new Error('等不到：' + f + '｜窗口：' + (DLG.map(d => d.box.textContent.replace(/\\s+/g, ' ').slice(0, 160)).join('、') || '没有') + '｜日志：' + LOGS.slice(-6).map(l => l.m).join(' / ')); }; ${body} })()`;
    const m = await new Promise(r => { wait.set(++id, r); ws.send(JSON.stringify({ id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } })); });
    if (m.error) throw new Error(m.error.message);
    const bad = m.result?.exceptionDetails; if (bad) throw new Error(bad.exception?.description?.split('\n')[0] || bad.text);
    return m.result?.result?.value;
  };
}

const coreDisk = () => fs.readFileSync(at('game', 'BepInEx', 'patchers', 'sptushonka-prepatch.dll'));

async function run(js) {
  for (let i = 0; ; i++) { try { if (await js(`return document.readyState === 'complete' && !!D.state;`)) break; } catch (e) { if (i > 100) throw e; } await sleep(150); }
  await js(`await until(() => D.state && D.unified.length); go('mods'); await until(() => $('.mods .tn'));`);

  // 1. 初始识别：sptushonka-prepatch 带强制「核心」标签、不可关闭、不可卸载
  const init = await js(`
    const row = $$('#scr-mods tbody tr').find(r => r.textContent.includes('sptushonka-prepatch'));
    row.click(); await until(() => $('.side h2')?.textContent === 'sptushonka-prepatch');
    return {
      hasRow: !!row,
      rowCoreTag: !!row.querySelector('.utag.core'),
      rowSwitch: !!row.querySelector('.sw'),
      rowLockText: row.querySelector('.lk')?.textContent?.trim() || '',
      sideCoreTag: !!$('.side .utag.core'),
      hasUninstall: !!$('.side [data-act=mod-rm]'),
      sideText: $('.side').textContent.replace(/\\s+/g, ' '),
    };
  `);
  ok('初始识别为核心组件且带强制核心标签与锁标', init.hasRow && init.rowCoreTag && !init.rowSwitch && init.rowLockText === '核心' && init.sideCoreTag && !init.hasUninstall && /SPT 核心组件，不能在这里关闭或卸载/.test(init.sideText), JSON.stringify(init));

  // 2. 后端直接拦截关闭、卸载与新建同名「核心」标签
  const blocked = await js(`
    const errOf = p => p.then(() => '', e => e.message);
    return {
      toggle: await errOf(post('/api/mods/toggle', { project: 'main', component: 'patcher', key: 'sptushonka-prepatch.dll', enable: false })),
      uninstall: await errOf(post('/api/mods/uninstall', { project: 'main', component: 'patcher', key: 'sptushonka-prepatch.dll' })),
      tag: await errOf(post('/api/tags/apply', { op: 'create', name: '核心' })),
    };
  `);
  ok('后端拒绝关闭与卸载核心预补丁', /核心预补丁/.test(blocked.toggle) && /核心预补丁/.test(blocked.uninstall), JSON.stringify(blocked));
  ok('后端拒绝新建名为「核心」的自定义标签', /核心/.test(blocked.tag) && /强制/.test(blocked.tag), JSON.stringify(blocked));

  // 3. 安装混合替换模组：先触发核心文件冲突，确认覆盖后按模组替换处理
  const clash = await js(`
    return await post('/api/archives/install', { names: ['ChinesePrePatchFix-1.0.0.zip'], targets: ['main'], force: true });
  `);
  ok('安装混合替换模组前返回核心文件冲突且未改动磁盘', clash.conflicts?.length === 1 && clash.conflicts[0].isCore === true && /sptushonka-prepatch\.dll/.test(clash.conflicts[0].owner) && coreDisk().equals(ORIG_PREPATCH), JSON.stringify(clash));

  await js(`
    await post('/api/archives/install', { names: ['ChinesePrePatchFix-1.0.0.zip'], targets: ['main'], force: true, onConflict: 'overwrite' });
    await refreshMods();
    await until(() => $$('#scr-mods tbody tr').some(r => r.textContent.includes('ChinesePrePatchFix')) && $$('#scr-mods tbody tr').some(r => r.textContent.includes('sptushonka-prepatch') && r.textContent.includes('替换')));
  `);
  ok('覆盖安装后核心文件写入新版本并保留原版备份', coreDisk().equals(HYBRID_PREPATCH));
  const afterHybrid = await js(`
    const coreRow = $$('#scr-mods tbody tr').find(r => r.textContent.includes('sptushonka-prepatch'));
    const modRow = $$('#scr-mods tbody tr').find(r => r.textContent.includes('ChinesePrePatchFix'));
    coreRow.click(); await until(() => $('.side h2')?.textContent === 'sptushonka-prepatch');
    const coreSide = $('.side').textContent.replace(/\\s+/g, ' ');
    const canRestore = !!$('.side [data-act=core-restore]');
    modRow.click(); await until(() => $('.side h2')?.textContent === 'ChinesePrePatchFix');
    const modSide = $('.side').textContent.replace(/\\s+/g, ' ');
    return {
      coreKeepsTag: !!coreRow.querySelector('.utag.core') && !coreRow.querySelector('.sw'),
      coreShowsRep: /已被 .*ChinesePrePatchFix.* 替换/.test(coreRow.textContent),
      modNormal: !!modRow && !modRow.querySelector('.utag.core') && !!modRow.querySelector('.sw'),
      canRestore,
      coreSide,
      modSide,
    };
  `);
  ok('被顶替后核心标签与保护不变，并正常显示被顶替模组与恢复按钮', afterHybrid.coreKeepsTag && afterHybrid.coreShowsRep && afterHybrid.canRestore && /已被「.*ChinesePrePatchFix.*」替换/.test(afterHybrid.coreSide), JSON.stringify(afterHybrid));
  ok('混合替换模组独立正常显示且详情标明替换核心文件', afterHybrid.modNormal && /替换核心/.test(afterHybrid.modSide) && /sptushonka-prepatch\.dll/.test(afterHybrid.modSide), JSON.stringify(afterHybrid));

  // 4. 卸载混合替换模组：删除模组插件且自动恢复原版核心文件
  await js(`
    await post('/api/mods/uninstall', { project: 'main', component: 'client', key: 'ChinesePrePatchFix' });
    await refreshMods();
    await until(() => !$$('#scr-mods tbody tr').some(r => r.textContent.includes('ChinesePrePatchFix')));
  `);
  ok('卸载替换模组后原版核心文件自动还原且不被删除', coreDisk().equals(ORIG_PREPATCH) && !fs.existsSync(at('game', 'BepInEx', 'plugins', 'ChinesePrePatchFix', 'Helper.dll')));

  // 5. 安装纯核心补丁，通过界面点击「恢复原版」还原
  await js(`
    await post('/api/archives/install', { names: ['PureCorePatch-1.0.0.zip'], targets: ['main'], force: true, onConflict: 'overwrite' });
    await refreshMods();
    await until(() => $$('#scr-mods tbody tr').some(r => r.textContent.includes('sptushonka-prepatch') && r.textContent.includes('PureCorePatch')));
  `);
  ok('纯核心替换补丁写入成功且核心行显示被顶替来源', coreDisk().equals(PURE_PREPATCH));
  await js(`
    const coreRow = $$('#scr-mods tbody tr').find(r => r.textContent.includes('sptushonka-prepatch'));
    coreRow.click(); await until(() => $('.side [data-act=core-restore]'));
    $('.side [data-act=core-restore]').click();
    await until(() => DLG.length === 1);
    $('[data-act=dlg-ok]', topDlg().box).click();
    await until(() => !DLG.length && !$('.side [data-act=core-restore]'));
  `);
  ok('界面点击恢复原版后磁盘还原为原版且核心标签保护不变', coreDisk().equals(ORIG_PREPATCH));

  // 6. 分类页置顶系统强制核心分类
  const tagTab = await js(`
    $('[data-act=mods-sub][data-v=tag]').click();
    await until(() => $('.cats'));
    return { nav: $('.cats').textContent.replace(/\\s+/g, ' '), view: $('#scr-mods .view').textContent.replace(/\\s+/g, ' '), edit: !!$('[data-act=tag-edit]'), del: !!$('[data-act=tag-del]') };
  `);
  ok('分类页展示系统强制核心分类且不可编辑或删除', /核心/.test(tagTab.nav) && /系统强制/.test(tagTab.view) && /sptushonka-prepatch/.test(tagTab.view) && !tagTab.edit && !tagTab.del, JSON.stringify(tagTab));
}

(async () => {
  if (!fs.existsSync(exe)) throw new Error('找不到程序：' + exe + '。请先运行 npm run build:debug -- --no-bundle');
  prepare();
  const port = 22000 + Math.floor(Math.random() * 18000);
  const app = spawn(exe, [], {
    stdio: 'ignore',
    env: {
      ...process.env,
      SPT_MM_DATA_DIR: at('data'),
      WEBVIEW2_USER_DATA_FOLDER: at('webview'),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
    },
  });
  try { await run(await connect(port)); }
  catch (e) { ok('实机流程走完', false, e.message); }
  finally {
    try { execFileSync('taskkill', ['/PID', String(app.pid), '/T', '/F'], { stdio: 'ignore' }); } catch { /* 已退出 */ }
    await sleep(800);
    try { fs.rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 }); } catch (e) { console.log('临时目录没删干净：' + root + '（' + e.code + '）'); }
  }
  const bad = results.filter(x => !x).length;
  console.log(bad ? `有 ${bad} 项没通过` : `全部 ${results.length} 项通过`);
  process.exit(bad ? 1 : 0);
})().catch(e => { console.error(e.message); process.exit(1); });
