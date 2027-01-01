'use strict';
// 在真实程序里走一遍「关联 Forge → 更新（带前置）→ 更新 SPT：检查、换成补丁、退回 → 安装时关联 → 自动更新」，以及
// 「关联 GitHub 项目 → 更新 → 确认没写适配版本的新版 → 粘贴项目地址安装」→「存档：检查、修复、换回、从旧目录带过来、分清哪个在用、两端同步、删除和回收站、不再使用 Fika 端」→「启动页的个人记录」，再核对磁盘上的结果。
// 界面预览（scripts/ui-preview）用的是模拟后端，查不出前后端参数对不上的问题，这个脚本专门补上这一块。
//
//   npm run build:debug -- --no-bundle
//   node scripts/smoke-updates.js [程序路径]
//
// 游戏目录、数据目录、浏览器目录都建在系统临时目录里，Forge 和 GitHub 换成本机的假接口，不联网，结束后全部删掉。
// 管理器同时只能开一个。正在用的不想关，构建时换一个标识就互不影响：
//   npx tauri build --debug --no-bundle --config '{"identifier":"spt.smoke.test"}'
const crypto = require('crypto');
const fs = require('fs');
const http = require('http');
const os = require('os');
const path = require('path');
const zlib = require('zlib');
const { spawn, execFileSync } = require('child_process');

const exe = path.resolve(process.argv[2] || path.join(__dirname, '..', 'src-tauri', 'target', 'debug', 'spt-mod-manager.exe'));
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'spt-smoke-updates-'));
const at = (...p) => path.join(root, ...p);
const sleep = ms => new Promise(r => setTimeout(r, ms));
const results = [];
const ok = (name, pass, detail = '') => { results.push(!!pass); console.log(`${pass ? '通过' : '!! 没通过'}  ${name}${detail && !pass ? '：' + detail : ''}`); };

// ---------------- 假的游戏目录、压缩包 ----------------
const dll = text => Buffer.from(`MZ....BSJB....BepInEx....UnityEngine....${text}`);
function put(file, data) { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, data); }
/** 只存储不压缩的 zip */
function zip(file, entries) {
  const parts = [], dir = []; let offset = 0;
  for (const [name, data] of entries) {
    const n = Buffer.from(name), h = Buffer.alloc(30), c = Buffer.alloc(46), crc = zlib.crc32(data);
    h.writeUInt32LE(0x04034b50, 0); h.writeUInt16LE(20, 4); h.writeUInt16LE(0x5a21, 12); h.writeUInt32LE(crc, 14); h.writeUInt32LE(data.length, 18); h.writeUInt32LE(data.length, 22); h.writeUInt16LE(n.length, 26);
    c.writeUInt32LE(0x02014b50, 0); c.writeUInt16LE(20, 4); c.writeUInt16LE(20, 6); c.writeUInt16LE(0x5a21, 14); c.writeUInt32LE(crc, 16); c.writeUInt32LE(data.length, 20); c.writeUInt32LE(data.length, 24); c.writeUInt16LE(n.length, 28); c.writeUInt32LE(offset, 42);
    parts.push(h, n, data); dir.push(c, n); offset += 30 + n.length + data.length;
  }
  const size = dir.reduce((s, b) => s + b.length, 0), end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(entries.length, 8); end.writeUInt16LE(entries.length, 10); end.writeUInt32LE(size, 12); end.writeUInt32LE(offset, 16);
  put(file, Buffer.concat([...parts, ...dir, end]));
}
const SAVE = '6a0000000000000000000a01', SAVE2 = '6b02d3f18a4e7c9912ab30de', PISTOL = '5448bd6b4bdc2dfc2f8b4569', MOD_ITEM = 'aaaaaaaaaaaaaaaaaaaaaaa1';
const saveFile = (dir, id) => text(at(dir, 'SPT_Runtime', 'user', 'profiles', id + '.json'));
function prepare() {
  put(at('game', 'SPT_Runtime', 'SPT.Server.exe'), '');
  put(at('game', 'SPT_Runtime', 'SPT_Data', 'configs', 'core.json'), '{"sptVersion":"4.1.5"}');
  put(at('game', 'BepInEx', 'plugins', 'Demo.dll'), dll('demo 1.0.0'));
  zip(at('downloads', 'Demo-1.1.0.zip'), [['BepInEx/plugins/Demo.dll', dll('demo 1.1.0')]]);
  zip(at('downloads', 'HelperLib-2.0.0.zip'), [['BepInEx/plugins/HelperLib.dll', dll('helper 2.0.0')]]);
  zip(at('downloads', 'Other-1.2.0.zip'), [['BepInEx/plugins/Other/Other.dll', dll('other 1.2.0')]]);
  put(at('game', 'BepInEx', 'plugins', 'GhMod.dll'), dll('gh 1.0.0 https://github.com/somebody/GhMod'));
  for (const v of ['1.1.0', '1.2.0']) zip(at('downloads', `GhMod-${v}.zip`), [['BepInEx/plugins/GhMod.dll', dll('gh ' + v)]]);
  zip(at('inbox', 'Other-1.0.0.zip'), [['BepInEx/plugins/Other/Other.dll', dll('other 1.0.0')]]);
  // 存档：一件找不到箱子的物品、一件没安装的模组物品；旧目录里另有一个
  for (const [dir, ver, save] of [['game', '4.1.5', SAVE], ['old', '4.0.13', SAVE2]]) {
    const db = at(dir, 'SPT_Runtime', 'SPT_Data', 'database'), n = i => i.toString(16).padStart(24, '0');
    put(path.join(db, 'templates', 'items.json'), JSON.stringify(Object.fromEntries(['55d7217a4bdc2d86028b456d', '566abbc34bdc2d92178b4576', PISTOL].map(k => [k, {}]))));
    put(path.join(db, 'templates', 'quests.json'), '{}'); put(path.join(db, 'templates', 'customization.json'), '{}');
    put(path.join(db, 'traders', '54cb50c76803fa8b248b4571', 'base.json'), '{"loyaltyLevels":[1,2,3,4]}');
    if (dir === 'old') { put(at(dir, 'SPT_Runtime', 'SPT.Server.exe'), ''); put(at(dir, 'SPT_Runtime', 'SPT_Data', 'configs', 'core.json'), '{"sptVersion":"4.0.13"}'); }
    put(at(dir, 'SPT_Runtime', 'user', 'profiles', save + '.json'), JSON.stringify({ info: { id: save, username: 'secret-account', edition: 'Standard' }, spt: { version: ver, migrations: {} }, characters: { scav: {}, pmc: {
      Info: { Nickname: dir === 'game' ? 'Kestrel' : 'Marlow', Side: 'Usec', Level: 9, Experience: 100 }, TradersInfo: {}, Quests: [], Hideout: { Areas: [] },
      Inventory: { equipment: n(1), stash: n(2), items: [{ _id: n(1), _tpl: '55d7217a4bdc2d86028b456d' }, { _id: n(2), _tpl: '566abbc34bdc2d92178b4576' },
        ...(dir === 'game' ? [{ _id: n(3), _tpl: MOD_ITEM, parentId: n(2), slotId: 'hideout' }, { _id: n(4), _tpl: PISTOL, parentId: n(3), slotId: 'main' }, { _id: n(5), _tpl: PISTOL, parentId: n(99), slotId: 'main' }] : [])] } } } }));
  }
  // SPT 4.1.7 的发布包和版本列表：列表写成刚读过的样子，管理器就不联网
  put(at('game', 'SPT_Runtime', 'SPT_Data', 'configs', 'http.json'), '{"ip":"0.0.0.0","port":7000,"backendIp":"127.0.0.1","backendPort":7000}');
  zip(at('inbox', 'SPT-4.1.7.zip'), [['SPT_Runtime/SPT.Server.exe', Buffer.from('new server')], ['SPT_Runtime/SPT_Data/configs/core.json', Buffer.from('{"sptVersion":"4.1.7","compatibleTarkovVersion":"0.16.9.40743"}')],
    ['SPT_Runtime/SPT_Data/configs/http.json', Buffer.from('{"ip":"127.0.0.1","port":6969,"backendIp":"127.0.0.1","backendPort":6969,"added":true}')], ['SPT_Runtime/new-in-417.txt', Buffer.from('new')]]);
  const pack = fs.readFileSync(at('inbox', 'SPT-4.1.7.zip'));
  const release = (version, gameVersion, o) => ({ version, name: 'SPT ' + version, gameVersion, checkedAt: '2026-12-18', url: 'https://localhost/SPT.zip', fileName: 'SPT.zip', bytes: pack.length, source: '', runtimeChannel: '10.0', runtimes: [], origins: ['official'], channel: 'stable', ...o });
  put(at('data', 'spt-releases-cache.json'), JSON.stringify({ fetchedAt: Date.now(), sources: {}, releases: [release('5.0.0', '1.3.5.1.48982', { series: '5.0' }), release('4.1.7', '0.16.9.5.40743', { series: '4.1', md5: crypto.createHash('md5').update(pack).digest('base64') })] }));
  put(at('data', 'config.json'), JSON.stringify({ mainPath: at('game'), archiveDir: at('downloads'), downloadProxy: 'direct' }));
}

const BOT = '6a0000000000000000000b02', fika0 = {};
/** Fika 端：照主端的样子建。一个存档是玩家的（进度更多、打过一局），一个是 Headless 客户端的 */
function prepareFika() {
  const base = at('fika', 'SPT_Runtime');
  fs.cpSync(at('game', 'SPT_Runtime', 'SPT_Data'), path.join(base, 'SPT_Data'), { recursive: true });
  put(path.join(base, 'SPT.Server.exe'), ''); put(path.join(base, 'user', 'mods', 'fika-server', 'FikaServer.dll'), dll('fika'));
  const at0 = Math.floor(Date.now() / 1000) - 3600, me = JSON.parse(saveFile('game', SAVE)), bot = JSON.parse(saveFile('game', SAVE)), n = (Key, Value) => ({ Key, Value });
  Object.assign(me.characters.pmc.Info, { Level: 21, Experience: 300000 });
  me.characters.pmc.Stats = { Eft: { LastSessionDate: at0, TotalInGameTime: 1800, OverallCounters: { Items: [n(['Sessions', 'Pmc'], 1), n(['ExitStatus', 'Survived', 'Pmc'], 1), n(['Kills'], 3), n(['LifeTime', 'Pmc'], 1800)] } } };
  bot.info.id = BOT; bot.info.username = 'headless_' + BOT;
  Object.assign(bot.characters.pmc.Info, { Nickname: 'headless_' + BOT, Level: 1, Experience: 0, MemberCategory: 128 });
  for (const [id, data] of [[SAVE, me], [BOT, bot]]) { fika0[id] = JSON.stringify(data); put(path.join(base, 'user', 'profiles', id + '.json'), fika0[id]); }
}

// ---------------- 假的 Forge ----------------
const version = (v, constraint, day) => ({ id: day, version: v, spt_version_constraint: constraint, content_length: 1234, description: '', fika_compatibility: 'compatible', published_at: `2026-10-${String(day).padStart(2, '0')}T00:00:00Z`, link: '' });
const MODS = {
  77: { name: 'Demo Mod', versions: [version('2.0.0', '~5.0.0', 9), version('1.1.0', '~4.1.0', 5), version('1.0.0', '~4.1.0', 1)] },
  6: { name: 'Helper Lib', versions: [version('2.0.0', '~4.1.0', 3)] },
  88: { name: 'Other Mod', versions: [version('1.2.0', '~4.1.0', 6), version('1.0.0', '~4.1.0', 2)] },
  2326: { name: 'Project Fika', versions: [version('3.0.0', '~5.0.0', 9), version('2.4.7', '~4.1.7', 8), version('2.4.6', '~4.1.3', 7)] },
};
/** 前置。没有冲突写 false、没有适配的版本写 null，和真的 Forge 一样 */
const dependency = (id, name, latest) => ({ id, name, latest_compatible_version: latest, conflict: false, dependencies: [] });
/** GitHub 上的发布：1.1.0 写明适配 4.1，1.2.0 没写 */
const release = (v, body, day) => ({
  tag_name: 'v' + v, name: '', body, draft: false, prerelease: false, published_at: `2026-10-${String(day).padStart(2, '0')}T00:00:00Z`,
  html_url: `https://github.com/somebody/GhMod/releases/tag/v${v}`,
  assets: [{ name: `GhMod-${v}.zip`, size: 200, digest: '', browser_download_url: `https://github.com/somebody/GhMod/releases/download/v${v}/GhMod-${v}.zip` }],
});
/** Fika 的组件：最新的发布只给 SPT 5.0 用。下载地址指向本机，会被管理器拦下，不会真的下载 */
const part = (tag, file, body, day) => ({ ...release('0', body, day), tag_name: tag, assets: [{ name: file, size: 200, digest: '', browser_download_url: 'https://localhost/' + file }] });
function github(p) {
  if (/^\/repos\/project-fika\/fika-plugin\/releases$/i.test(p)) return ['3.0.0', '2.4.7', '2.4.6'].map((v, i) => part('v' + v, `Fika.Release.${v}.zip`, '', 9 - i));
  if (/^\/repos\/project-fika\/fika-headless\/releases$/i.test(p)) return [part('v2.0.0', 'Fika.Headless.2.0.0.zip', '- Updated to SPT 5.0.0', 9)];
  if (/^\/repos\/somebody\/ghmod\/releases$/i.test(p)) return [release('1.2.0', '- 新功能', 20), release('1.1.0', 'For SPT 4.1', 9), release('1.0.0', 'For SPT 4.1', 1)];
  return /^\/repos\/somebody\/ghmod$/i.test(p) ? { description: '示例项目' } : null;
}
function forge(url) {
  const u = new URL(url, 'http://x'), p = u.pathname, card = id => ({ id: Number(id), name: MODS[id].name, owner: { name: 'somebody' }, downloads: 100, detail_url: '', versions: MODS[id].versions });
  const list = data => ({ success: true, data, meta: { current_page: 1, last_page: 1 } });
  let m;
  if (p.startsWith('/repos/')) return github(p);
  if ((m = /^\/mod\/(\d+)\/versions$/.exec(p))) return list(MODS[m[1]]?.versions || []);
  if ((m = /^\/mod\/(\d+)$/.exec(p))) return MODS[m[1]] ? { success: true, data: card(m[1]) } : null;
  if (p === '/mods/dependencies') return { success: true, data: { [u.searchParams.get('mods')]: u.searchParams.get('mods') === '77:1.1.0' ? [dependency(6, 'Helper Lib', MODS[6].versions[0]), dependency(9, 'Gone Lib', null)] : [] } };
  if (p === '/mods') {
    const ids = u.searchParams.get('filter[id]'), q = (u.searchParams.get('query') || '').toLowerCase().split(/\s+/)[0];
    return list(Object.keys(MODS).filter(id => ids ? ids.split(',').includes(id) : MODS[id].name.toLowerCase().includes(q)).map(card));
  }
  if (p === '/spt/versions') return list(['4.1.5', '4.1.0', '4.0.13'].map((v, i) => ({ id: i + 1, version: v })));
  return list([]);
}

// ---------------- 连上程序的界面 ----------------
async function connect(port) {
  let page;
  for (let i = 0; i < 150 && !page; i++) {
    try { page = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find(t => t.type === 'page' && /tauri|index/.test(t.url)); } catch { /* 还没启动好 */ }
    if (!page) await sleep(200);
  }
  if (!page) throw new Error('程序没有打开调试端口。是不是已经有一个管理器在运行？');
  const ws = new WebSocket(page.webSocketDebuggerUrl), wait = new Map(); let id = 0;
  await new Promise((res, rej) => { ws.onopen = res; ws.onerror = () => rej(new Error('连不上调试端口')); });
  ws.onmessage = e => { const m = JSON.parse(e.data); wait.get(m.id)?.(m); wait.delete(m.id); };
  return async body => {
    const expression = `(async () => { const until = async (f, ms = 15000) => { const t = Date.now(); while (Date.now() - t < ms) { try { const v = f(); if (v) return v; } catch {} await new Promise(r => setTimeout(r, 40)); } throw new Error('等不到：' + f + '｜开着的窗口：' + (DLG.map(d => d.box.textContent.replace(/\\s+/g, ' ').slice(0, 160)).join('、') || '没有') + '｜日志：' + LOGS.slice(-6).map(l => l.m).join(' / ')); }; ${body} })()`;
    const m = await new Promise(r => { wait.set(++id, r); ws.send(JSON.stringify({ id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } })); });
    if (m.error) throw new Error(m.error.message);
    const bad = m.result?.exceptionDetails; if (bad) throw new Error(bad.exception?.description?.split('\n')[0] || bad.text);
    return m.result?.result?.value;
  };
}

const text = file => { try { return fs.readFileSync(file, 'latin1'); } catch { return ''; } };
const plugin = (...p) => text(at('game', 'BepInEx', 'plugins', ...p));
function manifests() {
  const out = [], walk = d => { for (const e of fs.existsSync(d) ? fs.readdirSync(d, { withFileTypes: true }) : []) e.isDirectory() ? walk(path.join(d, e.name)) : e.name.endsWith('.json') && out.push(JSON.parse(fs.readFileSync(path.join(d, e.name), 'utf8'))); };
  walk(at('data', 'manifests'));
  return out;
}
const manifestOf = id => manifests().find(m => m.forgeId === id);

async function run(js) {
  // 刚启动时页面可能还会再加载一次，等它真的就绪
  for (let i = 0; ; i++) { try { if (await js(`return document.readyState === 'complete' && !!D.state;`)) break; } catch (e) { if (i > 100) throw e; } await sleep(150); }
  await js(`await until(() => D.state && D.unified.length); go('mods'); await until(() => $('.mods .tn'));`);

  // 两个来源编号写法都要认：数字和字符串
  for (const [id, v, name] of [['77', '1.1.0', 'Demo-1.1.0.zip'], ['"6"', '2.0.0', 'HelperLib-2.0.0.zip'], ['88', '1.2.0', 'Other-1.2.0.zip']]) {
    const r = await js(`return (await post('/api/forge/link-archive', { id: ${id}, version: '${v}', name: '${name}', modName: '', force: true })).ok;`);
    ok(`压缩包 ${name} 关联到 Forge`, r === true, JSON.stringify(r));
  }

  // 手动拷进去的模组：在界面里关联
  await js(`$$('.mods .tn').find(x => /Demo/.test(x.textContent)).click(); (await until(() => $('.ub.q [data-act=up-quick]'))).click();
    await until(() => DLG.length === 1 && LK.vs); const s = $('#lk-v'); s.value = '1.0.0'; s.dispatchEvent(new Event('input', { bubbles: true })); s.dispatchEvent(new Event('change', { bubbles: true }));
    (await until(() => { const b = $('[data-act=lk-ok]'); return !b.disabled && b; })).click(); await until(() => !DLG.length);`);
  const links = JSON.parse(text(at('data', 'library', 'mod-links.json')) || '{}');
  ok('手动装的模组关联后有记录', links.mods?.some(x => x.forgeId === 77 && x.version === '1.0.0'), JSON.stringify(links));

  // 更新，并一起装上缺的前置
  const asked = await js(`(await until(() => $('.ub [data-act=up-one]'))).click(); const b = await until(() => $('.dlg [data-v=with]')); const t = $('.dlg').textContent; b.click(); await until(() => UP.run); await until(() => !UP.run, 30000); return t;`);
  ok('更新前询问缺少的前置', /Helper Lib/.test(asked), asked);
  ok('能装的前置没有标成冲突，没有适配版本的写明', /一起安装前置（1\/2）/.test(asked) && !/版本冲突/.test(asked) && /Gone Lib.*没有适配版本/.test(asked), asked);
  ok('模组文件换成新版', plugin('Demo.dll').includes('demo 1.1.0'), plugin('Demo.dll'));
  ok('前置已装上', plugin('HelperLib.dll').includes('helper 2.0.0'));
  ok('更新后有安装清单和来源', manifestOf(77)?.forgeVersion === '1.1.0', JSON.stringify(manifestOf(77)));
  ok('前置记着是谁需要的', String(manifestOf(6)?.depFor?.id) === '77', JSON.stringify(manifestOf(6)?.depFor));

  // 兼容性检查拿能用的最新版来比：Demo Mod 最新的 2.0.0 只给 5.0，4.1 能用的是 1.1.0
  const fit = await js(`const r = (await api('/api/forge/compat-check')).results.find(x => x.forge?.id === 77); return [r.forge.latestVersion, r.forge.constraint, r.forge.level].join();`);
  ok('兼容性检查列的是能用的最新版，不误报跨系列', fit === '1.1.0,~4.1.0,exact', fit);
  const by = await js(`await refreshMods(); return D.unified.find(x => /Demo/.test(x.name)).author;`);
  ok('模组自己没写作者时，用来源上的', by === 'somebody', by);

  // Fika 组件按 SPT 版本选：现在是 4.1.5，最新的发布给 5.0，次新的要 4.1.7
  const component = id => js(`const j = await post('/api/prep/install-item', { id: '${id}', targets: ['main'], targetDir: '', launch: false, install: true }); let t = ''; const e = await watchJob(j.jobId, x => { t = x; }).then(() => '', e => e.message); return t + ' | ' + e;`);
  const fitting = await component('fika-plugin'), none = await component('fika-headless');
  ok('Fika 插件选了适配 4.1.5 的版本，不是最新的', /SPT 4\.1\.5 用的是「Fika 客户端插件」v2\.4\.6/.test(fitting), fitting);
  ok('没有适配版本的组件不装，并写明原因', /「Fika Headless 插件」还没有适配 SPT 4\.1\.5 的版本/.test(none), none);

  // 更新 SPT 前的检查：只看，不动文件
  const before = plugin('Demo.dll') + plugin('HelperLib.dll') + plugin('GhMod.dll');
  const up = await js(`if (!releaseList().length) await loadReleases(); await until(() => newerSpts().length === 2); verOpen('5.0.0'); const s = () => sgOf('5.0.0'); await until(() => ['ok', 'err'].includes(s().st)); if (s().st === 'err') throw new Error(s().err); await until(() => $('#scr-spt .sgr'));
    await until(() => ['ok', 'err'].includes(VP.chk['5.0.0']?.st)); const c = VP.chk['5.0.0'];
    const r = Object.fromEntries(sgRows('5.0.0').map(x => [x.it.name, [x.k, x.m.why, x.m.target?.version || '']])); const plan = readPlan(); PLAN.save(null); return { r, target: plan.target, n: plan.items?.length, kind: c.r?.kind, dir: c.r?.dir, err: c.err };`);
  const fate = name => Object.entries(up.r).find(([k]) => k.includes(name))?.[1].join();
  ok('更新前检查：有适配新系列的版本', fate('Demo') === 'up,written,2.0.0', JSON.stringify(up));
  ok('更新前检查：来源上只有旧系列的版本', fate('Helper') === 'no,other,', JSON.stringify(up));
  ok('更新前检查：没关联的说不准', fate('GhMod') === 'ask,unlinked,', JSON.stringify(up));
  ok('大版本要另外装一套', up.kind === 'big' && up.dir === at('SPT-5.0.0'), JSON.stringify(up));
  ok('检查后存下清单，文件没有变', up.target === '5.0.0' && up.n === 3 && before === plugin('Demo.dll') + plugin('HelperLib.dll') + plugin('GhMod.dll'), JSON.stringify(up));

  // 补丁直接更新，再退回去
  const rt = f => text(at('game', 'SPT_Runtime', f)), kept417 = rt('user/profiles/' + SAVE + '.json');
  const fix = await js(`verOpen('4.1.7'); await until(() => ['ok', 'err'].includes(VP.chk['4.1.7']?.st)); if (VP.chk['4.1.7'].err) throw new Error(VP.chk['4.1.7'].err); const kind = VP.chk['4.1.7'].r.kind;
    await until(() => !UP.run && !anyRunning()); await fixRun(${JSON.stringify(at('inbox', 'SPT-4.1.7.zip'))}); await until(() => !VP.job && VP.ov?.backups.length); return { kind, err: VP.err, v: targetVer('main'), backs: VP.ov.backups, run: curRun()?.on, t: $('#scr-spt .st').textContent };`);
  ok('补丁直接更新现在的目录', fix.kind === 'fix' && !fix.err && fix.v === '4.1.7' && fix.run === '4.1.7' && /4\.1\.7/.test(rt('SPT_Data/configs/core.json')) && rt('SPT.Server.exe') === 'new server' && rt('new-in-417.txt') === 'new', JSON.stringify(fix));
  const net417 = JSON.parse(rt('SPT_Data/configs/http.json') || '{}');
  ok('改过的端口带过去，新版加的字段也在', net417.port === 7000 && net417.ip === '0.0.0.0' && net417.added === true, JSON.stringify(net417));
  ok('存档和模组没有动', rt('user/profiles/' + SAVE + '.json') === kept417 && before === plugin('Demo.dll') + plugin('HelperLib.dll') + plugin('GhMod.dll'));
  const undone = await js(`(await until(() => { const b = $('#scr-spt .st [data-act=ver-back]'); return b && !b.disabled && b; })).click(); (await until(() => $('.dlg [data-act=sk-go]'))).click(); await until(() => targetVer('main') === '4.1.5' && !DLG.length && !VP.busy, 20000); await until(() => !VP.ov.backups.length); return { run: RUN.read(), see: VP.see };`);
  ok('退回更新前的版本', !undone.run && !undone.see && /4\.1\.5/.test(rt('SPT_Data/configs/core.json')) && rt('SPT.Server.exe') === '' && !rt('new-in-417.txt') && JSON.parse(rt('SPT_Data/configs/http.json')).port === 7000, JSON.stringify(undone));
  await js(`PLAN.save(null); go('mods');`);

  // 拖入压缩包，在安装确认里关联并打开自动更新
  await js(`handleFiles([${JSON.stringify(at('inbox', 'Other-1.0.0.zip'))}]); (await until(() => $('.dlg [data-act=inst-link]'))).click(); await until(() => DLG.length === 2 && !LK.load);
    if (!LK.pick) { const i = $('[data-bind="LK.q"]', topDlg().box); i.value = 'Other'; i.dispatchEvent(new Event('input', { bubbles: true })); (await until(() => !LK.load && $('.lkl input'))).click(); }
    await until(() => LK.vs); await until(() => LK.ver === '1.0.0'); $('[data-change=lk-auto]').click(); await until(() => LK.auto);
    (await until(() => { const b = $('[data-act=lk-ok]'); return !b.disabled && b; })).click(); await until(() => DLG.length === 1);
    (await until(() => { const b = $('.dlg [data-act=inst-go]'); return !b.disabled && b; })).click(); await until(() => !DLG.length);`);
  const other = manifestOf(88);
  ok('安装确认里选的关联写进了清单', other?.forgeVersion === '1.0.0' && other.forgeName === 'Other Mod', JSON.stringify(manifests().map(m => [m.name, m.forgeId, m.forgeVersion])));
  ok('自动更新开关已保存', JSON.parse(text(at('data', 'library', 'mod-links.json')) || '{}').auto?.includes(88));

  // 再检查一次更新：开了自动更新的直接装好
  await js(`await checkUpdates(); await until(() => LOGS.some(l => /Other.*已从 1\\.0\\.0 更新到 1\\.2\\.0/.test(l.m)), 30000); await until(() => !UP.run);`);
  ok('自动更新装好了新版', plugin('Other', 'Other.dll').includes('other 1.2.0'), plugin('Other', 'Other.dll'));
  ok('只支持 5.0 的新版没有装上', plugin('Demo.dll').includes('demo 1.1.0'));

  // 再拖入同一个模组的旧版：版本对得上，沿用原来的关联
  const kept = await js(`await until(() => D.unified.some(x => x.link?.id === 88 && x.link.version === '1.2.0')); handleFiles([${JSON.stringify(at('inbox', 'Other-1.0.0.zip'))}]); await until(() => topDlg()?.I?.link); const t = $('.dlg .dl').textContent.replace(/\\s+/g, ' ');
    (await until(() => { const b = $('.dlg [data-act=inst-go]'); return !b.disabled && b; })).click(); await until(() => !DLG.length); return t;`);
  ok('重装已关联的模组时沿用关联', /Other Mod 1\.0\.0/.test(kept) && manifestOf(88)?.forgeVersion === '1.0.0', kept);

  // 取消关联
  await js(`await until(() => D.unified.some(x => /Demo/.test(x.name) && x.link)); await unlinkItem(D.unified.find(x => /Demo/.test(x.name) && x.link)); await until(() => D.unified.some(x => /Demo/.test(x.name) && !x.link));`);
  ok('取消关联后不动文件', plugin('Demo.dll').includes('demo 1.1.0') && !manifests().some(m => m.forgeId === 77 && m.forgeVersion));

  // GitHub 来源：文件里写着项目地址，点「关联」后选现在的版本
  const gh = 'github:somebody/ghmod#ghmod', ghManifest = () => manifests().find(m => m.githubId === gh);
  for (const v of ['1.1.0', '1.2.0']) {
    const r = await js(`return (await post('/api/forge/link-archive', { id: '${gh}', version: '${v}', name: 'GhMod-${v}.zip', modName: 'somebody/GhMod', file: 'GhMod-*.zip', force: true })).ok;`);
    ok(`压缩包 GhMod-${v}.zip 关联到 GitHub`, r === true, JSON.stringify(r));
  }
  const hint = await js(`MU.sub = 'inst'; MU.q = ''; rerender('mods'); (await until(() => $$('.mods .tn').find(x => /GhMod/.test(x.textContent)))).click(); await until(() => /GitHub 项目/.test($('.ub.q')?.textContent)); const t = $('.ub.q').textContent; $('.ub.q [data-act=up-quick]').click();
    await until(() => DLG.length === 1 && LK.g.st === 'ok'); const s = $('#lk-v'); s.value = '1.0.0'; s.dispatchEvent(new Event('input', { bubbles: true })); s.dispatchEvent(new Event('change', { bubbles: true }));
    (await until(() => { const b = $('[data-act=lk-ok]'); return !b.disabled && b; })).click(); await until(() => !DLG.length); return t;`);
  ok('找到写在模组文件里的项目地址', /somebody\/GhMod/.test(hint), hint);
  const saved = JSON.parse(text(at('data', 'library', 'mod-links.json')) || '{}');
  ok('关联到 GitHub 后有记录', saved.mods?.some(x => x.githubId === gh && x.version === '1.0.0'), JSON.stringify(saved));
  await js(`(await until(() => $('.ub [data-act=up-one]'))).click(); await until(() => UP.run); await until(() => !UP.run, 30000);`);
  ok('更新到写明适配的版本', plugin('GhMod.dll').includes('gh 1.1.0') && ghManifest()?.githubVersion === '1.1.0', JSON.stringify(ghManifest()));
  const sure = await js(`(await until(() => $('.ub [data-act=up-sure]'))).click(); await until(() => DLG.length === 1); const t = $('.dlg').textContent; $('.dlg .btn.pri').click(); await until(() => UP.run); await until(() => !UP.run, 30000); return t;`);
  ok('没写适配版本的先问一句，确认后才装', /没有写 1\.2\.0 适配哪个 SPT/.test(sure) && plugin('GhMod.dll').includes('gh 1.2.0'), sure);
  await js(`MU.url = 'https://github.com/somebody/GhMod/releases/tag/v1.1.0'; await runUrl(true); await until(() => GT.g.st === 'ok'); if (getRel().tag !== 'v1.1.0') throw new Error('没有选中链接里的版本'); $('[data-act=gt-go]').click(); await until(() => LOGS.some(l => /GhMod.* 1\\.1\\.0 下载并安装完成/.test(l.m)), 30000);`);
  ok('粘贴发布页地址，装上选中的版本', plugin('GhMod.dll').includes('gh 1.1.0') && ghManifest()?.githubVersion === '1.1.0', JSON.stringify(ghManifest()));
  // 存档：读取、检查、修复、换回修改前、从旧目录带过来
  const save0 = saveFile('game', SAVE), old0 = saveFile('old', SAVE2);
  const seen = await js(`go('save'); await until(() => /2 处需要处理/.test($('.svv')?.textContent)); return $('#scr-save').textContent.replace(/\\s+/g, ' ');`);
  ok('读到存档并查出问题', /Kestrel/.test(seen) && /1 件物品找不到所在的箱子/.test(seen) && /来源不明的模组 留下的内容/.test(seen), seen);
  ok('界面上没有账号名', !/secret-account/.test(seen));
  const fixed = await js(`$('[data-act=sv-fix]').click(); (await until(() => { const b = $('.dlg [data-act=fx-go]'); return b && !b.disabled && b; })).click(); await until(() => FX.err || /修好了/.test($('.dlg').textContent)); return FX.err || $('.dlg').textContent;`);
  const after = JSON.parse(saveFile('game', SAVE) || '{}');
  ok('修好以后写回存档', /修好了/.test(fixed) && !JSON.stringify(after).includes(MOD_ITEM) && after.dialogues?.['59e7125688a45068a6249071']?.messages[0].items.data.length === 2, fixed);
  await js(`$('.dlg [data-act=fx-undo]').click(); await until(() => !DLG.length && /2 处需要处理/.test($('.svv')?.textContent));`);
  ok('换回修改前，和原来一字不差', saveFile('game', SAVE) === save0);
  const moved = await js(`openBring('dir'); BR.dir = ${JSON.stringify(at('old'))}; brList(); (await until(() => { const b = $('.dlg [data-act=br-go]'); return BR.chk && !b.disabled && b; })).click(); const pick = await until(() => BR.err || $('.dlg [data-change=br-same]')), asked = $('.dlg').textContent, off = $('.dlg [data-act=br-go]').disabled; pick.value = 'ren'; pick.dispatchEvent(new Event('change', { bubbles: true })); (await until(() => { const b = $('.dlg [data-act=br-go]'); return !b.disabled && b; })).click(); await until(() => BR.err || /已经带过来/.test($('.dlg').textContent)); const t = BR.err || (off && /已经有一个同名存档/.test(asked) ? '' : '没有问同名：') + $('.dlg').textContent; closeDlg(); await until(() => SV.list.length === 2 && svCur().moved); return t;`);
  ok('从旧目录带过来，旧存档没有变', /Marlow 已经带过来/.test(moved) && saveFile('game', SAVE2).includes('Marlow') && saveFile('old', SAVE2) === old0, moved);
  const login = (dir, id) => JSON.parse(saveFile(dir, id) || '{}').info?.username;
  ok('登录名相同的先问，两份都留下来，名字不再一样', !/没有问同名/.test(moved) && login('game', SAVE2) && login('game', SAVE) && login('game', SAVE2) !== login('game', SAVE), moved);
  const ai = await js(`const a = { save: 'Kestrel', why: '试试', ops: [{ op: 'set', path: '/characters/pmc/Info/Level', value: 10 }] }, t = AIT.get('edit_save'), p = await t.plan(a), d = (await AIT.get('read_save').run({ save: 'Kestrel', path: '/info' })).d; await t.run(a, p); return JSON.stringify([p.list, d]);`);
  ok('AI 能读能改，看不到账号名', /9 → 10/.test(ai) && !/secret-account/.test(ai) && JSON.parse(saveFile('game', SAVE)).characters.pmc.Info.Level === 10, ai);
  // 存档归属：加上 Fika 端，那边有同一个编号、进度更多的存档，还有 Headless 客户端的
  prepareFika();
  const comps = await js(`await post('/api/config', { headlessPath: ${JSON.stringify(at('fika'))} }); const r = await api('/api/prep/catalog'); return { srv: r.items.find(x => x.id === 'fika-server').local, plug: r.items.find(x => x.id === 'fika-plugin').local, gh: r.github };`);
  ok('联机组件分别说明装在哪一端', comps.srv.headless.on && !comps.srv.main.on && !comps.plug.main.on && !comps.plug.headless.on && comps.gh.checkedAt > 0, JSON.stringify(comps));
  const who = await js(`await loadState(); go('save'); await loadSaves(); const rows = () => $$('#scr-save .sva').map(x => x.textContent.replace(/\\s+/g, ' ')), flip = async n => { for (const k of ['bot', 'idle']) $('[data-act=sv-show][data-k=' + k + ']').click(); await until(() => rows().length === n, 3000).catch(() => {}); return rows().join('|'); };
    const shown = rows().join('|'), all = await flip(3); await flip(1); return { active: SV.active, roles: SV.list.map(s => [s.end, s.id, s.role, s.summary?.level].join()).sort(), shown, all };`);
  ok('分清正在用的、没在用的和 Headless 的存档', who.active === 'headless' && who.roles.join(' ') === ['headless,' + SAVE + ',user,21', 'headless,' + BOT + ',bot,1', 'main,' + SAVE + ',idle,10', 'main,' + SAVE2 + ',idle,9'].sort().join(' '), JSON.stringify(who));
  ok('默认只列正在用的，展开后都能看到', /Kestrel.*21 级/.test(who.shown) && !/Marlow|只读/.test(who.shown) && /Marlow/.test(who.all) && /只读/.test(who.all), JSON.stringify(who));
  ok('列存档不改动文件', saveFile('fika', BOT) === fika0[BOT] && saveFile('fika', SAVE) === fika0[SAVE]);
  const rec = await js(`const r = await api('/api/raid-records'); go('launch'); const t = () => $('#scr-launch').textContent.replace(/\\s+/g, ' '); await until(() => /Kestrel/.test(t()), 4000).catch(() => {}); return { state: r.state, list: r.profiles.map(p => p.key + ',' + p.role), text: t() };`);
  ok('启动页的个人记录用的是正在用的存档', rec.state === 'ok' && rec.list[0] === 'headless/' + SAVE + ',user' && !rec.list.some(x => x.includes(BOT)) && /21/.test(rec.text), JSON.stringify(rec));
  // 两端同步：Fika 端打过一局，更新；存档里有主端没装的模组物品，要先决定怎么处理。
  // 这台电脑的游戏里还没有登录过它，可能是朋友的，不会自己同步
  // 主端 9 级是编号 1，上面让 AI 改成 10 级是编号 2，所以 Fika 端是 3
  const game1 = saveFile('game', SAVE), btn = act => `(await until(() => { const b = $('.dlg [data-act=${act}]'); return b && !b.disabled && b; })).click()`, flat = s => s.replace(/\s+/g, ' ');
  const ends = await js(`go('save'); await loadSaves(true); return (await until(() => $('#scr-save [data-key=ends]'))).textContent;`);
  ok('两端的进度有编号，知道哪边最新', /Fika 端正在用21 级 · 1 局.*最新编号 3.*主端10 级 · 0 局.*编号 2/.test(flat(ends)), flat(ends));
  await new Promise(r => setTimeout(r, 4500)); // 后台每 3 秒看一次
  ok('不认识的存档不自动同步', /可能是朋友的，不自动同步/.test(flat(ends)) && saveFile('game', SAVE) === game1, flat(ends));
  // 游戏日志里有了它的登录记录，就是自己的
  put(at('game', 'Logs', 'log_2026.12.24_10-00-00_4.1.5', '2026.12.24_10-00-00_4.1.5 application.log'), `2026-12-24 10:00:00.000|Info|application|SelectProfile ProfileId:${SAVE} AccountId:1\n`);
  const asks = await js(`const r = await syAuto(); await loadSaves(true); return { asks: r.asks.map(x => x.why), text: (await until(() => $('#scr-save [data-key=ends] .wn'))).textContent, todo: syncTodo()?.d };`);
  ok('自己的会自动同步，缺模组就停下来问', asks.asks.join() === 'mods' && /主端没有装 .*存档里有它的内容.*去处理/.test(asks.text) && saveFile('game', SAVE) === game1, JSON.stringify(asks));
  const synced = await js(`$('[data-act=sy-open]').click(); await until(() => SY.v && SY.d); const asked = $('.dlg').textContent, off = $('.dlg [data-act=sy-go]').disabled; const s = $('.dlg [data-change=sy-how]'); s.value = 'out'; s.dispatchEvent(new Event('change', { bubbles: true })); ${btn('sy-go')}; await until(() => SY.err || SY.st === 'done'); return { asked, off, end: SY.err || $('.dlg').textContent };`);
  const main2 = JSON.parse(saveFile('game', SAVE) || '{}');
  ok('缺的模组要先决定，才能同步', synced.off && /来源不明的模组/.test(synced.asked), JSON.stringify(synced));
  ok('同步到主端，模组物品没有带过去', /已经同步到主端.*进度编号 3.*以后每次玩完会自动同步/.test(flat(synced.end)) && main2.characters?.pmc.Info.Level === 21 && !JSON.stringify(main2).includes(MOD_ITEM), synced.end);
  ok('Fika 端的存档没有改动', saveFile('fika', SAVE) === fika0[SAVE] && saveFile('fika', BOT) === fika0[BOT]);
  await js(`${btn('sy-undo')}; await until(() => !DLG.length && /编号 2/.test($('#scr-save [data-key=ends]')?.textContent));`);
  await new Promise(r => setTimeout(r, 4500));
  ok('换回同步前，和原来一字不差，也不会马上又同步过去', saveFile('game', SAVE) === game1 && /你换回过同步前的存档，自动同步先停了/.test(await js(`return $('#scr-save [data-key=ends]').textContent;`)));
  // 删除：先放回收站，撤销、恢复、彻底删除
  const bins = () => { try { return fs.readdirSync(at('data', 'save-bin')).length; } catch { return 0; } };
  const gone = await js(`$('#scr-save [data-act=sv-del]').click(); await until(() => DLG.length); const t = $('.dlg').textContent; ${btn('sx-go')}; await until(() => SX.err || (!DLG.length && SV.bin.length === 1)); return SX.err || t;`);
  ok('删除 Fika 端的，主端的还在，回收站里有一份', !saveFile('fika', SAVE) && saveFile('game', SAVE) === game1 && bins() === 1 && /只剩编号 2 的旧进度/.test(gone), gone);
  await js(`$$('.toast .ta').at(-1).click(); await until(() => !SV.bin.length && svLink(svCur())?.state === 'ahead');`);
  ok('撤销删除，和原来一字不差', saveFile('fika', SAVE) === fika0[SAVE] && bins() === 0);
  await js(`$('#scr-save [data-act=sv-del]').click(); await until(() => DLG.length); ${btn('sx-go')}; await until(() => !DLG.length && SV.bin.length === 1); SV.show = { bin: true }; SV.cur = svKey(SV.bin[0]); rerender('save'); (await until(() => $('[data-act=bin-back]:not([disabled])'))).click(); await until(() => !SV.bin.length);`);
  ok('从回收站恢复', saveFile('fika', SAVE) === fika0[SAVE]);
  const no = await js(`const out = []; for (const [a, b] of [['remove', { id: '${BOT}', ends: ['headless'] }], ['sync', { id: '${BOT}', from: 'headless', to: 'main' }], ['fix', { id: '${BOT}', end: 'headless', out: [''] }], ['edit', { id: '${BOT}', end: 'headless', ops: [{ op: 'set', path: '/characters/pmc/Info/Level', value: 9 }] }]]) out.push(await saves(a, b).then(() => '改了', e => e.message)); return out;`);
  ok('Headless 的存档改不了、删不掉', no.every(x => /Headless/.test(x)) && saveFile('fika', BOT) === fika0[BOT], JSON.stringify(no));
  // 刚恢复过一端，两端又不一样：打开自动同步要先选接着哪份玩。上次选过移出的照着做；之后在 Fika 端又打了一局，后台自己同步过去
  const pick = await js(`(await until(() => $('#scr-save [data-act=sy-auto]'))).click(); (await until(() => $('.dlg [data-change=sy-pick][data-v=headless]'))).click(); const t = $('.dlg').textContent; ${btn('sy-go')}; await until(() => SY.err || SY.st === 'done'); if (SY.err) throw new Error(SY.err); closeDlg(); return t;`);
  ok('恢复过一端，打开自动同步前先选', /你恢复或修改过一端的存档，两端不一样了/.test(pick), flat(pick));
  await js(`await until(() => /两端一样，从哪边启动都能接着玩/.test($('#scr-save [data-key=ends]')?.textContent)).catch(() => { throw new Error('没有同步：' + $('#scr-save [data-key=ends] .syf')?.textContent + JSON.stringify(SV.links)); });`);
  ok('打开自动同步，照上次的选择做', JSON.parse(saveFile('game', SAVE)).characters.pmc.Info.Level === 21 && !saveFile('game', SAVE).includes(MOD_ITEM) && saveFile('fika', SAVE) === fika0[SAVE]);
  const again = JSON.parse(fika0[SAVE]), eft = again.characters.pmc.Stats.Eft; Object.assign(again.characters.pmc.Info, { Level: 22, Experience: 330000 }); eft.LastSessionDate += 2400; eft.TotalInGameTime += 1500;
  for (const x of eft.OverallCounters.Items) if (/Sessions|Survived/.test(x.Key.join())) x.Value = 2; else if (x.Key[0] === 'LifeTime') x.Value += 1500;
  await js(`await until(() => !$$('.toast').some(x => /Kestrel/.test(x.textContent)), 20000);`); // 等上一次的提示消失
  const played = JSON.stringify(again); put(at('fika', 'SPT_Runtime', 'user', 'profiles', SAVE + '.json'), played);
  const toast = await js(`return (await until(() => $$('.toast').find(x => /Kestrel 已同步到主端/.test(x.textContent)), 20000)).textContent;`).catch(e => e.message);
  const main3 = saveFile('game', SAVE), page = await js(`return (await until(() => /编号 4.*编号 4/.test($('#scr-save [data-key=ends]')?.textContent.replace(/\\s+/g, ' ')) && $('#scr-save [data-key=ends]'))).textContent;`).catch(e => e.message);
  ok('又打了一局，后台自动同步，页面和提示都跟着变', JSON.parse(main3).characters.pmc.Info.Level === 22 && !main3.includes(MOD_ITEM) && saveFile('fika', SAVE) === played && /已同步到主端/.test(toast) && /两端一样/.test(page), JSON.stringify({ toast, page }));
  // 不再使用 Fika 端：已经同步过，直接清掉
  const stop = await js(`go('fika'); (await until(() => $('[data-act=fk-off]'))).click(); await until(() => FO.d); const t = $('.dlg').textContent; ${btn('fo-go')}; await until(() => !hasFika() && !DLG.length); go('save'); await loadSaves(true); return t;`);
  ok('清掉前写明主端已经有最新的进度', /Kestrel主端也是编号 4，清掉以后接着玩/.test(flat(stop)) && !/headless_/.test(stop), stop);
  const solo = await js(`return { list: SV.list.map(s => s.end + ',' + s.role + ',' + s.summary?.level), links: Object.keys(SV.links).length, text: $('#scr-save').textContent };`);
  ok('只剩主端，接着 22 级玩，不再出现 Fika 端', solo.list[0] !== undefined && solo.list.includes('main,user,22') && !/正在用的 Fika/.test(solo.text), JSON.stringify(solo.list));
  const copies = (() => { try { return fs.readdirSync(at('data', 'save-copies')).flatMap(d => fs.readdirSync(at('data', 'save-copies', d, 'profiles'))); } catch { return []; } })();
  ok('管理器留着 Fika 端存档的副本，不含 Headless 的', copies.join() === SAVE + '.json', copies.join());
  const errors = await js(`return LOGS.filter(l => l.c === 'err').map(l => l.m).join('\\n');`);
  // 切换过渡：这台电脑的 WebView2 支持就要真的用上；不支持时直接换
  const soft = await js(`wake(); go('mods'); await until(() => !$('#scr-mods').hidden && !$('[data-vt]')); const out = []; for (const p of ['set', 'lib', 'save', 'mods']) { const t0 = performance.now(); go(p); const nav = $('#nav [aria-current]').dataset.go === p, vt = await until(() => $('#stage[data-vt=page]') || !APP.startViewTransition); await until(() => !$('.screen[data-page=' + p + ']').hidden); out.push([nav, !!vt, Math.round(performance.now() - t0)]); await until(() => !$('[data-vt]')); } return { can: !!APP.startViewTransition, ver: navigator.userAgent.match(/Edg\\/([\\d.]+)/)?.[1], out };`);
  ok(`切换页面${soft.can ? '有过渡' : '直接换（WebView2 不支持过渡）'}，选中条马上跟上，最慢 ${Math.max(...soft.out.map(x => x[2]))} 毫秒换上新页面（WebView2 ${soft.ver}）`, soft.out.every(x => x[0] && x[1] && x[2] < 250), JSON.stringify(soft));
  ok('没有错误日志', !errors, errors);
}

(async () => {
  if (!fs.existsSync(exe)) throw new Error('找不到程序：' + exe + '。先运行 npm run build:debug -- --no-bundle');
  prepare();
  const server = http.createServer((req, res) => { const data = forge(req.url); res.writeHead(data ? 200 : 404, { 'Content-Type': 'application/json' }); res.end(JSON.stringify(data || {})); });
  await new Promise(r => server.listen(0, '127.0.0.1', r));
  const port = 20000 + Math.floor(Math.random() * 20000);
  const app = spawn(exe, [], {
    stdio: 'ignore',
    env: { ...process.env, SPT_MM_DATA_DIR: at('data'), SPT_MM_FORGE_BASE: `http://127.0.0.1:${server.address().port}`, SPT_MM_GITHUB_BASE: `http://127.0.0.1:${server.address().port}`, WEBVIEW2_USER_DATA_FOLDER: at('webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` },
  });
  try { await run(await connect(port)); }
  catch (e) { ok('流程走完', false, e.message); }
  finally {
    // 只结束自己启动的这个进程和它的网页子进程
    try { execFileSync('taskkill', ['/PID', String(app.pid), '/T', '/F'], { stdio: 'ignore' }); } catch { /* 已经退出 */ }
    server.close(); server.closeAllConnections();
    await sleep(800);
    try { fs.rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 }); } catch (e) { console.log('临时目录没删干净：' + root + '（' + e.code + '）'); }
  }
  const bad = results.filter(x => !x).length;
  console.log(bad ? `有 ${bad} 项没通过` : `全部 ${results.length} 项通过`);
  process.exit(bad ? 1 : 0);
})().catch(e => { console.error(e.message); process.exit(1); });
