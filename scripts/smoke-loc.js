'use strict';
// 在真实程序里走一遍「模组汉化」：读设置文件 → AI 翻译 → 看内容、改一条 → 连同 F12 中文插件一起安装 → 停用、启用 → 模组更新后补译 → 卸载、撤销，
// 再走一遍「查找现成的中文」和「按模组导入」：认出写在程序里的窗口、查 GitHub 和网上、装独立插件、替换本体再换回来、导入译文，
// 每一步都核对磁盘上的文件。界面预览用的是模拟后端，查不出前后端参数对不上的问题，这个脚本专门补上这一块。
//
//   npx tauri build --debug --no-bundle --config '{"identifier":"spt.smoke.test"}'
//   node scripts/smoke-loc.js [程序路径]
//
// 换了标识的程序和正在用的管理器互不影响，不用关。游戏目录、数据目录、浏览器目录都建在系统临时目录里，
// AI 服务和 GitHub 换成本机的假接口，不联网，不需要 API Key，结束后全部删掉。游戏目录通过交接点访问，顺便检查链接目录。
const fs = require('fs');
const http = require('http');
const os = require('os');
const path = require('path');
const zlib = require('zlib');
const { spawn, execFileSync } = require('child_process');

const exe = path.resolve(process.argv[2] || path.join(__dirname, '..', 'src-tauri', 'target', 'debug', 'spt-mod-manager.exe'));
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'spt-smoke-loc-'));
const at = (...p) => path.join(root, ...p), game = (...p) => at('game', 'BepInEx', ...p);
const sleep = ms => new Promise(r => setTimeout(r, ms));
const results = [];
const ok = (name, pass, detail = '') => { results.push(!!pass); console.log(`${pass ? '通过' : '!! 没通过'}  ${name}${detail && !pass ? '：' + detail : ''}`); };
const KEY = 'sk-smoke-0123456789-ZZZZ', PRIVATE = 'my-private-value-42';

// ---------------- 假的游戏目录 ----------------
function put(file, data) { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, data); }
/** 只有特性数据的假插件；attr 是 [GUID, 名称, 版本] */
const dll = (attr, extra = 'ConfigEntry') => Buffer.concat([Buffer.from(`MZ....BSJB....BepInEx....BepInPlugin....UnityEngine....${extra}....`), Buffer.from([1, 0]), ...attr.map(t => Buffer.concat([Buffer.from([t.length]), Buffer.from(t)])), Buffer.alloc(18)]);
/** 写在程序里的文字（`#US` 堆），和 mod_loc/own.rs 测试里的一样 */
function heap(texts) {
  const us = Buffer.concat([Buffer.from([0]), ...texts.map(t => { const b = Buffer.from(t, 'utf16le'), n = b.length + 1; return Buffer.concat([Buffer.from(n < 0x80 ? [n] : [0x80 | n >> 8, n & 0xff]), b, Buffer.from([0])]); })]);
  const u32 = n => { const b = Buffer.alloc(4); b.writeUInt32LE(n); return b; };
  return Buffer.concat([Buffer.from('BSJB\x01\0\x01\0\0\0\0\0\x04\0\0\0v4.0\0\0\x01\0', 'latin1'), u32(36), u32(us.length), Buffer.from('#US\0'), us]);
}
/** 只有特性数据的插件，带上依赖和文字 */
const plugin = (attr, dep, texts) => { const s = t => Buffer.concat([Buffer.from([Buffer.byteLength(t)]), Buffer.from(t)]); return Buffer.concat([Buffer.from('MZ....BepInPlugin....ConfigEntry....OnGUI\0GUILayout\0Window\0Toggle\0....' + (dep ? 'BepInDependency' : '')), Buffer.from([1, 0]), ...attr.map(s), Buffer.alloc(16), ...(dep ? [Buffer.from([1, 0]), s(dep), Buffer.from([1, 0, 0, 0, 0, 0])] : []), heap(texts)]); };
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
const CFG = `## Settings file was created by plugin Demo Mod v1.0.0
## Plugin GUID: com.demo.mod

[1. General]

## Shows the panel for {0} seconds.
# Setting type: Boolean
# Default value: true
Enabled = true

## Where the panel goes.
# Setting type: PanelAnchor
# Default value: TopLeft
# Acceptable values: TopLeft, BottomRight
Anchor = TopLeft

[2. Keys]

# Setting type: String
# Default value:
Server Token = ${PRIVATE}
`;
const FRONT = 'ConfigurationManager.zh-cn', RUNTIMES = ['Mono-SPT4x', 'IL2CPP-SPT5'], asset = t => `${FRONT}-2.14.2-${t}-zh-CN.zip`;
function prepare() {
  put(at('game', 'SPT_Runtime', 'SPT.Server.exe'), '');
  put(at('game', 'SPT_Runtime', 'SPT_Data', 'configs', 'core.json'), '{"sptVersion":"4.1.5"}');
  put(game('plugins', 'DemoMod', 'Demo.dll'), dll(['com.demo.mod', 'Demo Mod', '1.0.0']));
  put(game('plugins', 'Fresh.dll'), dll(['com.demo.fresh', 'Fresh', '1.0.0']));
  put(game('plugins', 'Plain.dll'), dll(['com.demo.plain', 'Plain', '1.0.0'], 'nothing'));
  put(game('config', 'com.demo.mod.cfg'), CFG);
  // 放在下载目录里，后面登记成已经下载过的，就不会联网。第二个是另一种运行时用的，装错了就看不到中文
  for (const t of RUNTIMES) zip(at('downloads', asset(t)), [
    [`BepInEx/plugins/${FRONT}.dll`, dll(['com.bepis.bepinex.configurationmanager', 'Configuration Manager', '2.14.2'], t)],
    ['BepInEx/plugins/zh-cn/translations/com.other_Manual.jsonc', Buffer.from('{}')],
  ]);
  fs.symlinkSync(at('game'), at('link'), 'junction');
  put(at('data', 'config.json'), JSON.stringify({ mainPath: at('link'), archiveDir: at('downloads'), downloadProxy: 'direct' }));
}
const API = game('plugins', 'zh-cn', 'translations', 'com.demo.mod_API.jsonc');
const read = file => { try { return fs.readFileSync(file, 'utf8'); } catch { return ''; } };
const json = file => { try { return JSON.parse(read(file)); } catch { return null; } };
const files = dir => fs.existsSync(dir) ? fs.readdirSync(dir, { withFileTypes: true }).flatMap(e => e.isDirectory() ? files(path.join(dir, e.name)) : [path.join(dir, e.name)]) : [];
const snapshot = () => files(game()).map(f => f + ':' + fs.readFileSync(f, 'latin1').length).sort().join('\n');

// ---------------- 假的 GitHub 和 Forge ----------------
function web(url) {
  const p = decodeURIComponent(new URL(url, 'http://x').pathname), repo = '/repos/volcanovvv/configurationmanager.zh-cn';
  if (p.toLowerCase() === repo) return { description: '示例' };
  if (p.toLowerCase() === repo + '/releases') return [{
    tag_name: 'v2.14.2', name: '', body: 'SPT 4.1', draft: false, prerelease: false, published_at: '2026-10-20T00:00:00Z', html_url: 'https://github.com/VolcanoVVV/ConfigurationManager.zh-cn/releases/tag/v2.14.2',
    assets: [...RUNTIMES].reverse().map(t => ({ name: asset(t), size: fs.statSync(at('downloads', asset(t))).size, digest: '', browser_download_url: `https://github.com/VolcanoVVV/ConfigurationManager.zh-cn/releases/download/v2.14.2/${asset(t)}` })),
  }];
  // 两个演示仓库：window 在 1.1.0 加了中文，plain 一直没有
  const [, , owner, name, what, ...rest] = p.split('/');
  if (p.startsWith('/repos/demo/')) {
    const rel = (v, body, day) => ({ tag_name: 'v' + v, name: '', body, draft: false, prerelease: false, published_at: `2026-10-${day}T00:00:00Z`, html_url: `https://github.com/demo/${name}/releases/tag/v${v}`, assets: [{ name: `${name}-${v}.zip`, size: 10, digest: '', browser_download_url: `https://github.com/demo/${name}/releases/download/v${v}/${name}-${v}.zip` }] });
    if (!what) return { description: '示例' };
    if (what === 'releases') return name === 'window' ? [rel('1.1.0', 'SPT 4.1\n- Added Chinese localization', '20'), rel('1.0.0', 'SPT 4.1\n- First release', '10')] : [rel('1.0.0', 'SPT 4.1\n- First release', '10')];
    if (what === 'git') return { tree: [{ path: 'README.md', type: 'blob' }, ...(name === 'window' && !/v1\.0\.0/.test(rest.join('/')) ? [{ path: 'locales/zh-cn.json', type: 'blob' }] : [])] };
  }
  if (p.startsWith('/repos/')) return null;
  if (p === '/spt/versions') return { success: true, data: [{ id: 1, version: '4.1.5' }], meta: { current_page: 1, last_page: 1 } };
  return { success: true, data: [], meta: { current_page: 1, last_page: 1 } };
}

// ---------------- 假的 AI 服务：照词表翻译，第一次故意丢掉占位符 ----------------
const asked = [], looks = [];
const WORDS = {
  '1. General': '1. 常规', '2. Keys': '2. 按键', Enabled: '启用面板', 'Shows the panel for {0} seconds.': '显示面板 {0} 秒。', Anchor: '面板位置', 'Where the panel goes.': '面板放在哪里。',
  'Server Token': '服务器令牌', TopLeft: '左上角', BottomRight: '右下角', 'Fade Time': '淡出时间', 'Seconds.': '单位为秒。',
};
function ai(req, res) {
  let raw = ''; req.on('data', c => { raw += c; });
  req.on('end', () => {
    if (!raw) { res.writeHead(200, { 'Content-Type': 'application/json' }); return res.end(JSON.stringify({ data: [{ id: 'fake' }] })); }
    const body = JSON.parse(raw), last = body.messages.at(-1).content, q = JSON.parse(typeof last === 'string' ? last : last.find(x => x.text).text);
    // 查找现成的中文：能上网搜索的（Claude 格式）回答搜到的网页，另外编一个没搜到过的
    if (q.clues) {
      looks.push({ q, tools: body.tools || [] });
      const clues = q.clues.map(() => true), sse = list => list.map(x => `data: ${JSON.stringify(x)}\n\n`).join('');
      res.writeHead(200, { 'Content-Type': 'text/event-stream' });
      if (!body.tools) return res.end(`data: ${JSON.stringify({ choices: [{ delta: { content: JSON.stringify({ clues }) }, finish_reason: 'stop' }] })}\n\ndata: [DONE]\n\n`);
      const url = looks.length === 3 ? 'https://example.com/made-up' : 'https://example.com/plain-zh';
      return res.end(sse([
        { type: 'content_block_start', index: 0, content_block: { type: 'server_tool_use', id: 's1', name: 'web_search', input: {} } },
        { type: 'content_block_delta', index: 0, delta: { type: 'input_json_delta', partial_json: '{"query":"Demo Mod 汉化"}' } },
        { type: 'content_block_start', index: 1, content_block: { type: 'web_search_tool_result', tool_use_id: 's1', content: [{ type: 'web_search_result', url: 'https://example.com/plain-zh', title: '演示汉化', encrypted_content: 'E' }] } },
        { type: 'content_block_start', index: 2, content_block: { type: 'text', text: '' } },
        { type: 'content_block_delta', index: 2, delta: { type: 'text_delta', text: JSON.stringify({ clues, own: null, pack: { name: '演示汉化 v2', url, version: '1.0.0', date: '2026-12-07', how: 'plugin' } }) } },
        { type: 'message_delta', delta: { stop_reason: 'end_turn' } }, { type: 'message_stop' }]));
    }
    asked.push(q);
    const zh = s => { const t = WORDS[s] || ''; return asked.length === 1 ? t.replace(' {0} ', '') : t; };
    const out = Object.fromEntries(Object.entries(q.items).map(([k, v]) => [k, { ...(v.name && { name: zh(v.name) }), ...(v.about && { about: zh(v.about) }) }]));
    res.writeHead(200, { 'Content-Type': 'text/event-stream' });
    return res.end(`data: ${JSON.stringify({ choices: [{ delta: { content: '```json\n' + JSON.stringify(out) + '\n```' }, finish_reason: 'stop' }] })}\n\ndata: [DONE]\n\n`);
  });
}

// ---------------- 连上程序的界面 ----------------
async function connect(port) {
  let page;
  for (let i = 0; i < 150 && !page; i++) {
    try { page = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find(t => t.type === 'page' && /tauri|index/.test(t.url)); } catch { /* 还没启动好 */ }
    if (!page) await sleep(200);
  }
  if (!page) throw new Error('程序没有打开调试端口。是不是已经有一个同样标识的程序在运行？');
  const ws = new WebSocket(page.webSocketDebuggerUrl), wait = new Map(); let id = 0;
  await new Promise((res, rej) => { ws.onopen = res; ws.onerror = () => rej(new Error('连不上调试端口')); });
  ws.onmessage = e => { const m = JSON.parse(e.data); wait.get(m.id)?.(m); wait.delete(m.id); };
  const evaluate = params => new Promise(r => { wait.set(++id, r); ws.send(JSON.stringify({ id, method: 'Runtime.evaluate', params })); });
  // 刚启动时页面可能还会再加载一次，等脚本都就位
  for (let i = 0; i < 150; i++) { if ((await evaluate({ expression: "document.readyState === 'complete' && typeof LZ === 'object' && !!D.state && !!AI.cfg && D.unified.length > 0" })).result?.result?.value) break; await sleep(100); }
  return async body => {
    const expression = `(async () => {
      const until = async (f, ms = 15000) => { const t = Date.now(); while (Date.now() - t < ms) { try { const v = f(); if (v) return v; } catch {} await new Promise(r => setTimeout(r, 40)); } throw new Error('等不到：' + f + '｜日志：' + LOGS.slice(-6).map(l => l.m).join(' / ')); };
      const row = n => $$('#scr-lang .lzt tbody tr').find(r => $('.tn', r).textContent === n), cell = n => row(n)?.children[3].textContent.replace(/\\s+/g, ' ').trim(), dlg = s => $(s, topDlg()?.box), set = (el, v) => { el.value = v; el.dispatchEvent(new Event('input', { bubbles: true })); };
      const items = async () => (await post('/api/mod-loc/content', { project: 'main', guid: 'com.demo.mod' })).items;
      ${body} })()`;
    const m = await evaluate({ expression, awaitPromise: true, returnByValue: true });
    if (m.error) throw new Error(m.error.message);
    const bad = m.result?.exceptionDetails; if (bad) throw new Error(bad.exception?.description?.split('\n')[0] || bad.text);
    return m.result?.result?.value;
  };
}

async function run(js, base) {
  const before = snapshot();
  const first = await js(`go('lang'); await until(() => row('Demo Mod') || $$('.lzt .tn').length); const m = lzMods('main').map(x => [x.name, lzText(lzState(x)), lzState(x).n]); return { m, front: LZ.data.main.front, plain: LZ.data.main.plain.length, pick: !!$('[data-act=lz-pick]') };`);
  const names = Object.fromEntries(first.m.map(([n, t, c]) => [n, t + c])), demo = first.m.find(x => x[1] === '没有中文')?.[0];
  ok('读出设置界面，没生成设置文件的和没有设置的分开', demo && names[demo] === '没有中文7' && Object.values(names).includes('还没有设置文件0') && first.plain === 1, JSON.stringify(first));
  ok('没装插件、没接入 AI 都看得出来', first.front.state === 'none' && first.front.want === 'Mono' && !first.pick, JSON.stringify(first.front));

  // 翻译：只存在管理器里，不动游戏目录
  await js(`await post('/api/ai/provider', { name: '演示', format: 'openai', baseUrl: '${base}/v1', key: '${KEY}', models: [{ id: 'fake', input: ['text'] }] }).then(takeAi); await saveAi({ enabled: true, chat: { provider: AI.cfg.providers[0].id, model: 'fake' } });`);
  const done = await js(`go('lang'); (await until(() => $('[data-act=lz-pick].pri'))).click(); (await until(() => { const b = dlg('[data-act=lz-go]'); return b && !b.disabled && b; })).click(); await until(() => /译好了，还没有安装/.test(topDlg().box.textContent)); const t = topDlg().box.textContent.replace(/\\s+/g, ' '); closeDlg(); return { t, items: await items() };`);
  const by = id => done.items.find(i => i.id === id);
  ok('译文存进管理器，占位符还在', by('s:[1. General]Enabled')?.dz === '显示面板 {0} 秒。' && by('o:PanelAnchor.TopLeft')?.z === '左上角' && done.items.filter(i => i.need).every(i => i.ok), JSON.stringify(done.items));
  ok('丢了占位符的只补问那一条', asked.length === 2 && Object.keys(asked[1].items).length === 1 && asked[1].items[1].about.includes('{0}'), JSON.stringify(asked));
  ok('不发送用户设的数值', !JSON.stringify(asked).includes(PRIVATE));
  ok('翻译没有动游戏目录', snapshot() === before && files(at('data', 'library', 'mod-loc')).length === 1);

  const linked = await js(`const r = await api('/api/github/project?url=' + encodeURIComponent(LZ_REPO)), out = []; for (const f of r.releases[0].files) out.push((await post('/api/forge/link-archive', { id: f.id, version: f.version, name: f.name, modName: r.repo, file: f.name, force: true })).ok); return out;`);
  if (linked.join() !== 'true,true') throw new Error('压缩包没有登记成已下载，停在这里，免得真的去下载：' + JSON.stringify(linked));

  // 看内容、改一条，再从这个窗口安装；插件没装，一起装
  const seen = await js(`row(${JSON.stringify(demo)}).click(); (await until(() => $('#scr-lang .side .lzc~[data-act=lz-view]'))).click(); await until(() => LZ.V?.rows && dlg('.lzg')); const t = dlg('.lzl').textContent.replace(/\\s+/g, ' ');
    $$('[data-act=lz-ed]', topDlg().box).find(b => /Anchor/.test(b.ariaLabel)).click(); set(await until(() => dlg('.lze input')), '显示位置'); dlg('.lze input').dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })); await until(() => /显示位置/.test(dlg('.lzl').textContent) && !dlg('.lze')); return t;`);
  ok('安装前能看到全部原文和译文', ['Enabled', '启用面板', 'Shows the panel for {0} seconds.', '显示面板 {0} 秒。', '左上角'].every(t => seen.includes(t)), seen);
  ok('改译文也不动游戏目录', snapshot() === before);
  const asks = await js(`dlg('[data-act=lz-ins],[data-act=lz-v-ins]').click(); await until(() => /先安装 F12 中文插件/.test(topDlg().box.textContent)); const t = topDlg().box.textContent; dlg('[data-act=dlg-ok]').click(); await until(() => !LZ.busy && lzMods('main').some(m => lzState(m).at), 30000); while (DLG.length) closeDlg(); await until(() => cell(${JSON.stringify(demo)}) === '已汉化'); return { t, front: LZ.data.main.front };`);
  ok('连同插件一起装，选的是这个 SPT 能用的那份', asks.front.state === 'ok' && read(game('plugins', FRONT + '.dll')).includes('Mono-SPT4x'), JSON.stringify(asks));
  const doc = json(API)?.AI, e = doc?.ConfigEntries;
  ok('写成插件认得的格式', e?.['[1. General]Enabled']?.DispName === '启用面板' && e['[1. General]Enabled'].Category === '1. 常规' && e['[1. General]Enabled'].Description === '显示面板 {0} 秒。' && doc.Enum.PanelAnchor.BottomRight === '右下角', read(API));
  ok('装的是自己改过的那条', e?.['[1. General]Anchor']?.DispName === '显示位置', read(API));
  ok('插件自带的译文没动', read(game('plugins', 'zh-cn', 'translations', 'com.other_Manual.jsonc')) === '{}');

  // 停用、启用
  const installed = read(API);
  await js(`$('.sw', row(${JSON.stringify(demo)})).click(); await until(() => cell(${JSON.stringify(demo)}) === '已停用' && !LZ.busy);`);
  ok('停用只改名', !fs.existsSync(API) && read(API + '.disabled') === installed);
  await js(`$('.sw', row(${JSON.stringify(demo)})).click(); await until(() => cell(${JSON.stringify(demo)}) === '已汉化' && !LZ.busy);`);
  ok('启用后一字不差', read(API) === installed && !fs.existsSync(API + '.disabled'));

  // 模组更新后多了一个设置，只补译这一条，自己改过的不变
  put(game('config', 'com.demo.mod.cfg'), CFG + '\n## Seconds.\n# Setting type: Single\n# Default value: 1\nFade Time = 1\n'); const count = asked.length;
  await js(`await loadLoc('main'); await until(() => cell(${JSON.stringify(demo)}) === '1 条新内容'); await lzRun([lzMods('main').find(m => m.name === ${JSON.stringify(demo)}).id]); await until(() => !LZ.run); await lzInstall([lzMods('main').find(m => m.name === ${JSON.stringify(demo)}).id]); await until(() => cell(${JSON.stringify(demo)}) === '已汉化');`);
  const more = json(API)?.AI.ConfigEntries;
  ok('更新后只补译新的一条', asked.length === count + 1 && Object.keys(asked.at(-1).items).length === 1 && more?.['[2. Keys]Fade Time']?.DispName === '淡出时间' && more['[1. General]Anchor'].DispName === '显示位置', read(API));

  // 卸载，再从安装记录里撤销
  const full = read(API);
  await js(`row(${JSON.stringify(demo)}).click(); (await until(() => $('#scr-lang .side [data-act=lz-del]'))).click(); (await until(() => dlg('[data-act=dlg-ok]'))).click(); await until(() => cell(${JSON.stringify(demo)}) === '还没有安装' && !LZ.busy);`);
  ok('卸载后文件没了，译文还在管理器里', !fs.existsSync(API) && files(at('data', 'library', 'mod-loc')).length === 1);
  await js(`$('[data-act=lz-tab][data-v=his]').click(); (await until(() => $('[data-act=lt-undo]'))).click(); (await until(() => dlg('[data-act=dlg-ok]'))).click(); await until(() => /已撤销/.test($('#scr-lang tbody tr').textContent)); $('[data-act=lz-tab][data-v=mods]').click(); await until(() => cell(${JSON.stringify(demo)}) === '已汉化');`);
  ok('撤销卸载后一字不差', read(API) === full);

  // 插件整个关闭：译文跟着移走，仍然看得到；再开回来
  const off = await js(`await post('/api/mods/toggle', { project: 'main', component: 'client', key: '${FRONT}.dll', enable: false }); await post('/api/mods/toggle', { project: 'main', component: 'client', key: 'zh-cn', enable: false }); await refreshMods?.(); await loadLoc('main'); const s = LZ.data.main.front.state, at = !!lzState(lzMods('main').find(m => m.name === ${JSON.stringify(demo)})).at; const back = await lzPlug('main'); return { s, at, back, now: LZ.data.main.front.state };`);
  ok('关闭插件后看得出来，一键开回来', off.s === 'off' && off.at && off.back && off.now === 'ok' && read(API) === full, JSON.stringify(off));

  // AI 助手的工具走同一套命令
  const tools = await js(`const t = n => AIT.get(n), a = await t('list_mod_translations').run({}), c = await t('read_mod_translation').run({ mod: ${JSON.stringify(demo)}, query: 'fade' }), q = { mod: ${JSON.stringify(demo)}, items: [{ key: c.d.rows[0].key, zh: '淡出用时' }] }; await t('edit_mod_translation').run(q, await t('edit_mod_translation').plan(q)); const i = { action: 'install', mods: [${JSON.stringify(demo)}] }; await t('manage_mod_translations').run(i, await t('manage_mod_translations').plan(i)); return [a.s, c.s];`);
  ok('AI 助手能看、能改、能装', json(API)?.AI.ConfigEntries['[2. Keys]Fade Time'].DispName === '淡出用时', JSON.stringify(tools));

  await finds(js, base, demo);
  await imports(js);

  ok('设置文件和模组文件都没有动过', read(game('config', 'com.demo.mod.cfg')).includes(PRIVATE) && read(game('plugins', 'DemoMod', 'Demo.dll')).includes('com.demo.mod'));
  const errors = await js(`flushClientLogs(); await new Promise(r => setTimeout(r, 400)); return LOGS.filter(l => l.c === 'err').map(l => l.m).join('\\n');`);
  ok('没有错误日志', !errors, errors);
  const leak = files(at('data')).filter(f => fs.readFileSync(f, 'latin1').includes(KEY));
  ok('数据目录里没有明文 Key', !leak.length, leak.join('、'));
}

// ---------------- 查找现成的中文 ----------------
const WIN = 'WindowMod', WIN_CFG = `## Settings file was created by plugin WindowMod v1.0.0
## Plugin GUID: com.demo.window

[General]

## Opens the editor window.
# Setting type: KeyboardShortcut
# Default value: F6
Open Editor = F6

# Setting type: Boolean
# Default value: true
Smart Bots = true
`;
const winDll = game('plugins', 'WindowMod', 'Window.dll'), lines = (n, t) => Array.from({ length: n }, (_, i) => t + ' ' + i);
/** 汉化页里选中一个模组，右侧详情的文字 */
const SIDE = `const side = () => $('#scr-lang .side').textContent.replace(/\\s+/g, ' '), pick = async n => { LZ.f = 'all'; LZ.q = ''; rerender('lang'); (await until(() => row(n))).click(); await until(() => $('#scr-lang .side h2').textContent === n); }, W = ${JSON.stringify(WIN)};`;
async function finds(js, base, demo) {
  put(winDll, plugin(['com.demo.window', WIN, '1.0.0'], '', lines(60, 'Window option number')));
  put(game('config', 'com.demo.window.cfg'), WIN_CFG);
  const before = snapshot();
  const win = await js(`${SIDE} await refreshMods(); await loadLoc('main'); await until(() => row(W)); await pick(W); return { side: side(), x: lzState(lzMods('main').find(m => m.name === W)) };`);
  ok('认出按快捷键打开的英文窗口', win.x.win === '按 F6 打开的窗口' && win.x.key && /还是英文/.test(win.side), JSON.stringify(win));

  const alone = await js(`${SIDE} await pick(W); $('.side [data-act=lz-look]').click(); await until(() => !LZ.look && /没查成/.test(side())); return { side: side(), link: !!$('.side [data-act=lz-link]') };`);
  ok('没有关联就不乱查，让用户先关联', alone.link && !looks.length && /没有关联 Forge 或 GitHub/.test(alone.side), JSON.stringify(alone));

  const news = await js(`${SIDE} const it = lzMods('main').find(m => m.name === W).it; await linkItem(it, { id: 'github:demo/window#window', name: 'demo/window', file: 'window-*.zip' }, '1.0.0', false); await loadLoc('main'); await pick(W); $('.side [data-act=lz-look]').click(); await until(() => !LZ.look && /起自带中文/.test(side())); return { side: side(), find: lzMods('main').find(m => m.name === W).parts[0].find };`);
  ok('查出新版才有中文，说清楚从哪个版本起', news.find.kind === 'new' && news.find.since === '1.1.0' && news.find.mode === 'ai' && /更新到 1\.1\.0…/.test(news.side), JSON.stringify(news.find));
  ok('关键词找到的句子交给模型确认，没有别的信息', looks.length === 1 && !looks[0].tools.length && looks[0].q.clues.length > 0 && !JSON.stringify(looks).includes(path.basename(root)) && !JSON.stringify(looks).includes(PRIVATE), JSON.stringify(looks));

  // 换成能上网搜索的模型
  const pack = await js(`${SIDE} await post('/api/ai/provider', { name: '会搜索', format: 'claude', baseUrl: '${base}', key: '${KEY}', models: [{ id: 'web', input: ['text'] }] }).then(takeAi); await saveAi({ enabled: true, chat: { provider: AI.cfg.providers.at(-1).id, model: 'web' } });
    const n = ${JSON.stringify(demo)}, it = lzMods('main').find(m => m.name === n).it; await linkItem(it, { id: 'github:demo/plain#plain', name: 'demo/plain', file: 'plain-*.zip' }, '1.0.0', false); await loadLoc('main'); go('lang'); await pick(n); $('.side [data-act=lz-look]').click(); const steps = await until(() => $$('.side .lzs li').length); await until(() => !LZ.look && /有社区汉化/.test(side())); return { mode: lzMode(), steps, url: $('.side [data-act=ext]').dataset.url, find: lzMods('main').find(m => m.name === n).parts[0].find };`);
  ok('能上网的模型查到社区汉化，网页是搜索结果里的', pack.mode === 'web' && pack.steps === 4 && pack.url === 'https://example.com/plain-zh' && pack.find.title === '演示汉化 v2' && looks[1].tools.some(t => /web_search/.test(t.type)), JSON.stringify(pack));
  const fake = await js(`${SIDE} const n = ${JSON.stringify(demo)}; await pick(n); $('.side [data-act=lz-look]').click(); await until(() => !LZ.look && /没查到/.test(side())); return lzMods('main').find(m => m.name === n).parts[0].find;`);
  ok('模型编的网页不采用', fake.kind === 'none' && !fake.url, JSON.stringify(fake));
  const kept = await js(`${SIDE} await loadLoc('main'); await pick(W); return side();`);
  ok('结果存下来，重新读取还在；查找不动游戏目录', /1\.1\.0 起自带中文/.test(kept) && snapshot() === before);
  const tool = await js(`return await AIT.get('find_mod_chinese').run({ mods: [${JSON.stringify(WIN)}] });`);
  ok('AI 助手也能查', tool.s === '1.1.0 起自带中文' && tool.list.length === 4 && tool.d.searched_web, JSON.stringify(tool));
}

// ---------------- 按模组导入 ----------------
async function imports(js) {
  const zh = lines(45, '窗口里的中文第'), before = snapshot(), body = fs.readFileSync(winDll), mine = game('plugins', 'Window.ZhCN'), off = path.join(mine, 'Window.ZhCN.dll');
  zip(at('inbox', 'Window.ZhCN-2.0.0.zip'), [['BepInEx/plugins/Window.ZhCN/Window.ZhCN.dll', plugin(['com.demo.window.zhcn', 'Window ZhCN', '2.0.0'], 'com.demo.window', zh)], ['BepInEx/plugins/Window.ZhCN/zh-cn.tsv', Buffer.from('a\t甲')], ['说明.txt', Buffer.from('说明')]]);
  const cn = plugin(['com.demo.window', WIN, '0.9.0'], '', zh);
  zip(at('inbox', 'WindowMod-汉化版.zip'), [['BepInEx/plugins/WindowMod/Window.dll', cn]]);
  put(at('inbox', 'com.demo.window_Manual.jsonc'), '{\n  // 留着注释\n  "ConfigEntries": { "[General]Smart Bots": { "DispName": "更聪明的 AI" } }\n}');
  const IMP = `${SIDE} const imp = async f => { go('lang'); LZ.tab = 'mods'; rerender('lang'); await pick(W); await until(() => !LZ.busy && !DLG.length); $('.side [data-act=lz-imp]').click(); set(await until(() => dlg('[data-bind="LZ.M.url"]')), f); (await until(() => { const b = dlg('[data-act=lz-mgo]'); return !b.disabled && b; })).click(); await until(() => LZ.M && !LZ.M.ld && (LZ.M.r || LZ.M.err)); return topDlg().box.textContent.replace(/\\s+/g, ' '); }, put = async () => { (await until(() => { const b = dlg('[data-act=lz-mput]'); return b && !b.disabled && b; })).click(); await until(() => !DLG.length && !LZ.busy, 30000); }, plug = () => lzState(lzMods('main').find(m => m.name === W)).plug, back = async t => { (await until(() => $$('#toasts .toast').find(x => x.textContent.includes(t))?.querySelector('.ta'))).click(); };`;

  const seen = await js(`${IMP} const t = await imp(${JSON.stringify(at('inbox', 'Window.ZhCN-2.0.0.zip'))}); return t;`);
  ok('认出独立的汉化插件，先不装', /独立的汉化插件，给 WindowMod 用/.test(seen) && /新增 Window\.ZhCN\.dll/.test(seen) && !/说明\.txt/.test(seen) && snapshot() === before, seen);
  const added = await js(`${IMP} await put(); await until(() => plug()?.on); return { p: plug(), side: side() };`);
  ok('装上插件，窗口不再提示英文', fs.existsSync(off) && read(path.join(mine, 'zh-cn.tsv')) === 'a\t甲' && /已经是中文/.test(added.side) && !/还是英文 ?文字写在程序里/.test(added.side), JSON.stringify(added));
  await js(`${IMP} $('.side [data-act=lz-plug-sw]').click(); await until(() => !LZ.busy && plug() && !plug().on);`);
  ok('停用只改名', !fs.existsSync(off) && fs.existsSync(off + '.disabled'));
  await js(`${IMP} (await until(() => { const b = $('.side [data-act=lz-plug-sw]'); return !b.disabled && b; })).click(); await until(() => !LZ.busy && plug()?.on);`);
  ok('启用再改回来', fs.existsSync(off) && !fs.existsSync(off + '.disabled'));
  const full = snapshot();
  await js(`${IMP} (await until(() => { const b = $('.side [data-act=lz-plug-x]'); return !b.disabled && b; })).click(); (await until(() => dlg('[data-act=dlg-ok]'))).click(); await until(() => !LZ.busy && !plug());`);
  ok('卸载后和原来一样，空文件夹也清掉', snapshot() === before && !fs.existsSync(mine));
  await js(`${IMP} await back('已卸载 Window ZhCN'); await until(() => plug()?.on);`);
  ok('撤销卸载', snapshot() === full);
  await js(`${IMP} $('[data-act=lz-tab][data-v=his]').click(); (await until(() => $$('#scr-lang tbody tr').find(r => /独立的汉化插件/.test(r.textContent))?.querySelector('[data-act=lt-undo]'))).click(); (await until(() => dlg('[data-act=dlg-ok]'))).click(); await until(() => !plug());`);
  ok('从安装记录里撤销安装', snapshot() === before);

  const warn = await js(`${IMP} const t = await imp(${JSON.stringify(at('inbox', 'WindowMod-汉化版.zip'))}); return { t, off: dlg('[data-act=lz-mput]').disabled };`);
  ok('替换本体要先确认，版本不一致说清楚', warn.off && /会替换模组本体/.test(warn.t) && /汉化版是 0\.9\.0，已安装的是 1\.0\.0/.test(warn.t) && fs.readFileSync(winDll).equals(body), JSON.stringify(warn));
  await js(`${IMP} dlg('[data-change=lz-mok]').click(); await put(); await until(() => plug()?.swap);`);
  ok('换成汉化版', fs.readFileSync(winDll).equals(cn));
  await js(`${IMP} (await until(() => { const b = $('.side [data-act=lz-plug-x]'); return b && !b.disabled && b; })).click(); (await until(() => dlg('[data-act=dlg-ok]'))).click(); await until(() => !LZ.busy && !plug());`);
  ok('换回原版一字不差', fs.readFileSync(winDll).equals(body));
  await js(`${IMP} await back('已换回原版'); await until(() => plug()?.swap);`);
  ok('撤销就是再换上汉化版', fs.readFileSync(winDll).equals(cn));
  await js(`${IMP} (await until(() => { const b = $('.side [data-act=lz-plug-x]'); return b && !b.disabled && b; })).click(); (await until(() => dlg('[data-act=dlg-ok]'))).click(); await until(() => !LZ.busy && !plug());`);

  const manual = game('plugins', 'zh-cn', 'translations', 'com.demo.window_Manual.jsonc');
  const text = await js(`${IMP} const t = await imp(${JSON.stringify(at('inbox', 'com.demo.window_Manual.jsonc'))}); await put(); await until(() => lzState(lzMods('main').find(m => m.name === W)).by.includes('pack')); return { t, side: side() };`);
  ok('导入 F12 译文，原样保存', /对上 1 \/ 3 条，另外 2 条文件里没有/.test(text.t) && read(manual) === read(at('inbox', 'com.demo.window_Manual.jsonc')) && /正在使用社区汉化/.test(text.side), JSON.stringify(text));
  await js(`${IMP} await back('F12 译文'); await until(() => !lzState(lzMods('main').find(m => m.name === W)).at);`);
  ok('撤销导入', snapshot() === before);

  const add = await js(`${IMP} $('[data-act=lz-tab][data-v=add]').click(); set(await until(() => $('[data-bind="LT.url"]')), ${JSON.stringify(at('inbox', 'Window.ZhCN-2.0.0.zip'))}); (await until(() => { const b = $('[data-act=lt-go]'); return !b.disabled && b; })).click(); (await until(() => $('[data-act=lt-dll]'))).click(); await until(() => LZ.M); const t = topDlg().box.textContent; closeDlg(); $('[data-act=lz-tab][data-v=mods]').click(); return t;`);
  ok('添加汉化页也走同一个窗口，不当文本包装', /独立的汉化插件，给 WindowMod 用/.test(add) && snapshot() === before, add);
}

(async () => {
  if (!fs.existsSync(exe)) throw new Error('找不到程序：' + exe + '。先按文件开头的说明编译');
  prepare();
  const webServer = http.createServer((req, res) => { const data = web(req.url); res.writeHead(data ? 200 : 404, { 'Content-Type': 'application/json' }); res.end(JSON.stringify(data || {})); }), aiServer = http.createServer(ai);
  for (const s of [webServer, aiServer]) await new Promise(r => s.listen(0, '127.0.0.1', r));
  const port = 20000 + Math.floor(Math.random() * 20000), site = `http://127.0.0.1:${webServer.address().port}`;
  const app = spawn(exe, [], {
    stdio: 'ignore',
    env: { ...process.env, SPT_MM_DATA_DIR: at('data'), SPT_MM_FORGE_BASE: site, SPT_MM_GITHUB_BASE: site, WEBVIEW2_USER_DATA_FOLDER: at('webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` },
  });
  try { await run(await connect(port), `http://127.0.0.1:${aiServer.address().port}`); }
  catch (e) { ok('流程走完', false, e.message); }
  finally {
    // 只结束自己启动的这个进程和它的网页子进程
    try { execFileSync('taskkill', ['/PID', String(app.pid), '/T', '/F'], { stdio: 'ignore' }); } catch { /* 已经退出 */ }
    for (const s of [webServer, aiServer]) { s.close(); s.closeAllConnections(); }
    await sleep(800);
    try { fs.unlinkSync(at('link')); } catch { /* 没建成 */ }
    try { fs.rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 }); } catch (e) { console.log('临时目录没删干净：' + root + '（' + e.code + '）'); }
  }
  const bad = results.filter(x => !x).length;
  console.log(bad ? `有 ${bad} 项没通过` : `全部 ${results.length} 项通过`);
  process.exit(bad ? 1 : 0);
})().catch(e => { console.error(e.message); process.exit(1); });
