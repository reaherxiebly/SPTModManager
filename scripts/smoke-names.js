'use strict';
// 在真实程序里走一遍「AI 命名与整理目录」：四种接口格式各起一次名（自带联网搜索的要带上搜索）→ 服务商不支持搜索时自动去掉 →
// 给压缩包改名、撤销、改名后重装 → 已安装的模组改显示名称 → 整理目录（规则能认的、要 AI 安排的）、撤销 → 拖进来装不上的整理后安装，再核对磁盘上的结果。
//
//   npm run build:debug -- --no-bundle
//   node scripts/smoke-names.js [程序路径]
//
// 游戏目录、数据目录、浏览器目录都建在系统临时目录里，AI、Forge 和 GitHub 换成本机的假接口，不联网，结束后全部删掉。
// 管理器同时只能开一个。正在用的不想关，构建时换一个标识就互不影响：
//   npx tauri build --debug --no-bundle --config '{"identifier":"spt.smoke.test"}'
const fs = require('fs');
const http = require('http');
const os = require('os');
const path = require('path');
const zlib = require('zlib');
const { spawn, execFileSync } = require('child_process');

const exe = path.resolve(process.argv[2] || path.join(__dirname, '..', 'src-tauri', 'target', 'debug', 'spt-mod-manager.exe'));
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'spt-smoke-names-'));
const at = (...p) => path.join(root, ...p);
const sleep = ms => new Promise(r => setTimeout(r, ms));
const results = [];
const ok = (name, pass, detail = '') => { results.push(!!pass); console.log(`${pass ? '通过' : '!! 没通过'}  ${name}${detail && !pass ? '：' + detail : ''}`); };
const KEY = 'sk-smoke-0123456789-ZZZZ';

// ---------------- 假的游戏目录、压缩包 ----------------
const dll = text => Buffer.from(`MZ....BSJB....BepInEx....UnityEngine....${text}`);
function put(file, data) { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, data); }
/** 只存储不压缩的 zip */
function zip(file, entries) {
  const parts = [], dir = []; let offset = 0;
  for (const [name, data] of entries) {
    const n = Buffer.from(name), h = Buffer.alloc(30), c = Buffer.alloc(46), crc = zlib.crc32(data);
    h.writeUInt32LE(0x04034b50, 0); h.writeUInt16LE(20, 4); h.writeUInt16LE(0x0800, 6); h.writeUInt16LE(0x5a21, 12); h.writeUInt32LE(crc, 14); h.writeUInt32LE(data.length, 18); h.writeUInt32LE(data.length, 22); h.writeUInt16LE(n.length, 26);
    c.writeUInt32LE(0x02014b50, 0); c.writeUInt16LE(20, 4); c.writeUInt16LE(20, 6); c.writeUInt16LE(0x0800, 8); c.writeUInt16LE(0x5a21, 14); c.writeUInt32LE(crc, 16); c.writeUInt32LE(data.length, 20); c.writeUInt32LE(data.length, 24); c.writeUInt16LE(n.length, 28); c.writeUInt32LE(offset, 42);
    parts.push(h, n, data); dir.push(c, n); offset += 30 + n.length + data.length;
  }
  const size = dir.reduce((s, b) => s + b.length, 0), end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(entries.length, 8); end.writeUInt16LE(entries.length, 10); end.writeUInt32LE(size, 12); end.writeUInt32LE(offset, 16);
  put(file, Buffer.concat([...parts, ...dir, end]));
}
/** zip 里的文件名，按目录表读 */
function names(file) {
  const b = fs.readFileSync(file), end = b.lastIndexOf(Buffer.from([0x50, 0x4b, 5, 6])), out = [];
  for (let p = b.readUInt32LE(end + 16), n = b.readUInt16LE(end + 10); n > 0; n--) { const l = b.readUInt16LE(p + 28); out.push(b.toString('utf8', p + 46, p + 46 + l)); p += 46 + l + b.readUInt16LE(p + 30) + b.readUInt16LE(p + 32); }
  return out.filter(x => !x.endsWith('/')).sort();
}
const PACK = v => [['Pack-main/Low/BepInEx/plugins/V.dll', dll('v low ' + v)], ['Pack-main/High/BepInEx/plugins/V.dll', dll('v high ' + v)], ['Pack-main/High/BepInEx/plugins/tex/1.png', Buffer.from('x')], ['Pack-main/LICENSE', Buffer.from('x')]];
function prepare() {
  put(at('game', 'SPT_Runtime', 'SPT.Server.exe'), '');
  put(at('game', 'SPT_Runtime', 'SPT_Data', 'configs', 'core.json'), '{"sptVersion":"4.1.5"}');
  zip(at('downloads', 'Demo-1.1.0.zip'), [['BepInEx/plugins/Demo.dll', dll('demo 1.1.0')]]);
  zip(at('downloads', 'Loose_v2.0.0 (SPT 4.1).zip'), [['Loose.dll', dll('loose 2.0.0')], ['data.json', Buffer.from('{}')]]);
  zip(at('downloads', 'Wrapped-1.0.0.zip'), [['Wrapped-1.0.0/plugins/Wrapped.dll', dll('wrapped 1.0.0')]]);
  zip(at('downloads', 'Pack-main.zip'), PACK('one'));
  zip(at('downloads', '动态地图-Dynamic Maps v1.0.6.zip'), [['BepInEx/plugins/DynamicMaps.dll', dll('maps 1.0.6')]]);
  zip(at('inbox', 'Pack-main.zip'), PACK('two'));
  put(at('data', 'config.json'), JSON.stringify({ mainPath: at('game'), archiveDir: at('downloads'), downloadProxy: 'direct' }));
}

// ---------------- 假的 Forge 和 GitHub ----------------
const asked = [];
function forge(url) {
  const u = new URL(url, 'http://x'), p = u.pathname, v = { id: 1, version: '1.1.0', spt_version_constraint: '~4.1.0', content_length: 10, description: '', fika_compatibility: 'compatible', published_at: '2026-10-01T00:00:00Z', link: '' };
  const card = { id: 77, name: 'Demo Mod', teaser: 'Shows a demo.', description: '', owner: { name: 'somebody' }, downloads: 1, detail_url: '', versions: [v] };
  const list = data => ({ success: true, data, meta: { current_page: 1, last_page: 1 } });
  if (p === '/search/repositories') { asked.push(u.searchParams.get('q')); return { items: [{ full_name: 'somebody/Loose', description: 'Loose items for SPT', stargazers_count: 3 }] }; }
  if (/^\/mod\/\d+\/versions$/.test(p)) return list([v]);
  if (/^\/mod\/\d+$/.test(p)) return { success: true, data: card };
  if (p === '/mods') return list(/demo/i.test(u.searchParams.get('query') || '') ? [card] : []);
  if (p === '/spt/versions') return list([{ id: 1, version: '4.1.5' }]);
  return list([]);
}

// ---------------- 假的 AI 服务 ----------------
const seen = [];
const sse = list => list.map(e => `data: ${JSON.stringify(e)}\n\n`).join('');
const NAMES = [[/demo/i, '演示模组', 'Demo Mod', 'forge'], [/loose/i, '散件整理', 'Loose', 'github'], [/wrapped/i, '套娃示例', 'Wrapped', 'guess'], [/pack|"V"/i, '画质包', 'V Pack', 'web'], [/dynamic/i, '动态地图', 'Dynamic Maps', 'web']];
function brain(body, system, user) {
  if (/安排到规范的安装位置/.test(system)) {
    const input = JSON.parse(user); // 第一次故意放错，看会不会带着原因再来一次
    return JSON.stringify({ moves: input.problem ? [{ from: 'Pack-main/High/BepInEx/plugins', to: 'BepInEx/plugins/V' }, { from: 'Pack-main/Low', to: '' }] : [{ from: 'Pack-main/High', to: 'BepInEx' }], zh: '画质包', en: 'V Pack', version: '' });
  }
  const input = JSON.parse(user), out = {};
  for (const i of input.items) { const n = NAMES.find(x => x[0].test(i.name)) || [0, '未知', i.name, 'guess']; out[i.id] = { zh: n[1], en: n[2], version: i.versions?.[0] || '', source: n[3] }; }
  return '好的。\n```json\n' + JSON.stringify({ join: '-', ver: ' v', names: out }) + '\n```';
}
/** 各家的回答，自带搜索的把搜索过程也夹在里面 */
const wireOut = {
  openai: t => sse([{ choices: [{ delta: { content: t }, finish_reason: 'stop' }] }]) + 'data: [DONE]\n\n',
  responses: t => sse([{ type: 'response.output_item.done', item: { type: 'web_search_call', id: 'ws', status: 'completed', action: { type: 'search', query: 'x' } } }, { type: 'response.output_text.delta', delta: t }, { type: 'response.output_item.done', item: { type: 'message', id: 'm', role: 'assistant', content: [{ type: 'output_text', text: t }] } }, { type: 'response.completed', response: { usage: { input_tokens: 1, output_tokens: 1 } } }]),
  claude: t => sse([{ type: 'message_start', message: { usage: { input_tokens: 1 } } }, { type: 'content_block_start', index: 0, content_block: { type: 'server_tool_use', id: 's1', name: 'web_search', input: {} } }, { type: 'content_block_delta', index: 0, delta: { type: 'input_json_delta', partial_json: '{"query":"x"}' } }, { type: 'content_block_start', index: 1, content_block: { type: 'web_search_tool_result', tool_use_id: 's1', content: [] } }, { type: 'content_block_start', index: 2, content_block: { type: 'text', text: '' } }, { type: 'content_block_delta', index: 2, delta: { type: 'text_delta', text: t } }, { type: 'message_delta', delta: { stop_reason: 'end_turn' }, usage: { output_tokens: 1 } }, { type: 'message_stop' }]),
  gemini: t => sse([{ candidates: [{ content: { role: 'model', parts: [{ text: t }] }, finishReason: 'STOP', groundingMetadata: { webSearchQueries: ['x'] } }] }]),
};
const isWeb = body => (body.tools || []).some(t => /^web_search/.test(t.type || '') || t.google_search);
function ai(req, res) {
  const site = req.url.split('/')[1].replace('ai-', ''), format = site === 'old' ? 'claude' : site;
  let raw = ''; req.on('data', c => { raw += c; });
  req.on('end', () => {
    const body = JSON.parse(raw), send = (code, type, text) => { res.writeHead(code, { 'Content-Type': type }); res.end(text); };
    const system = JSON.stringify(body.system || body.instructions || body.systemInstruction || body.system_instruction || body.messages?.[0]?.content || ''), last = (body.messages || body.input || body.contents).at(-1), part = last.parts?.[0] || last.content?.[0], user = typeof last.content === 'string' ? last.content : part.text;
    seen.push({ site, web: isWeb(body), system, user });
    if (site === 'old' && isWeb(body)) return send(400, 'application/json', JSON.stringify({ error: { type: 'invalid_request_error', message: 'web_search is not supported on this model' } }));
    return send(200, 'text/event-stream', wireOut[format](brain(body, system, user)));
  });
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
  const evaluate = params => new Promise(r => { wait.set(++id, r); ws.send(JSON.stringify({ id, method: 'Runtime.evaluate', params })); });
  for (let i = 0; i < 100; i++) { if ((await evaluate({ expression: "typeof nmOpen === 'function' && document.readyState === 'complete' && !!D.state && !!AI.cfg", returnByValue: true })).result?.result?.value) break; await sleep(100); }
  return async body => {
    const expression = `(async () => {
      const until = async (f, ms = 15000) => { const t = Date.now(); while (Date.now() - t < ms) { try { const v = f(); if (v) return v; } catch {} await new Promise(r => setTimeout(r, 40)); } throw new Error('等不到：' + f + '｜日志：' + LOGS.slice(-6).map(l => l.m).join(' / ') + '｜窗口：' + ($('.dlg')?.textContent || '').slice(0, 300)); };
      const type = (el, v) => { el.value = v; el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true })); };
      const press = async s => { const b = await until(() => { const b = $(s); return b && !b.disabled && b; }); b.click(); };
      const vals = () => Object.fromEntries($$('.nmr').map(r => [r.dataset.key, $('.fld', r).value]));
      const undo = async () => { (await until(() => $$('.toasts .ta').findLast(b => b.textContent === '撤销'))).click(); };
      ${body} })()`;
    const m = await evaluate({ expression, awaitPromise: true, returnByValue: true });
    if (m.error) throw new Error(m.error.message);
    const bad = m.result?.exceptionDetails; if (bad) throw new Error(bad.exception?.description?.split('\n')[0] || bad.text);
    return m.result?.result?.value;
  };
}

const files = dir => fs.existsSync(dir) ? fs.readdirSync(dir, { withFileTypes: true }).flatMap(e => e.isDirectory() ? files(path.join(dir, e.name)) : [path.join(dir, e.name)]) : [];
const text = file => { try { return fs.readFileSync(file, 'latin1'); } catch { return ''; } };
const plugins = () => files(at('game', 'BepInEx', 'plugins')).map(f => path.relative(at('game', 'BepInEx', 'plugins'), f)).sort();
const manifests = () => files(at('data', 'manifests')).filter(f => f.endsWith('.json')).map(f => JSON.parse(fs.readFileSync(f, 'utf8')));
const has = name => fs.existsSync(at('downloads', name));

async function run(js, base) {
  await js(`go('set'); (await until(() => $('[data-act=ai-on]'))).click(); await until(() => AI.cfg.enabled);`);
  const use = site => js(`const m = { id: 'fake', name: 'Fake', context: 100000, maxOutput: 8000, input: ['text'], output: ['text'], effort: '', efforts: [], thinking: [], tools: true };
    let p = AI.cfg.providers.find(x => x.name === '${site}'); if (!p) { takeAi(await post('/api/ai/provider', { name: '${site}', format: '${site === 'old' ? 'claude' : site}', baseUrl: '${base}/ai-${site}${site === 'gemini' ? '/v1beta' : '/v1'}', key: '${KEY}', models: [m] })); p = AI.cfg.providers.find(x => x.name === '${site}'); }
    await saveAi({ chat: { provider: p.id, model: 'fake' } }); return nmCanWeb();`);

  // 先装两个，改名以后要看安装记录跟没跟上
  await js(`MU.sub = 'arc'; go('mods'); rerender('mods'); await until(() => $$('[data-act=arc-row]').length === 5); await until(() => ['Demo-1.1.0.zip', 'Loose_v2.0.0 (SPT 4.1).zip'].every(n => D.analysis[n]?.analysis));
    for (const n of ['Demo-1.1.0.zip', 'Loose_v2.0.0 (SPT 4.1).zip']) pickArc(n, true); await press('[data-act=arc-install]'); await press('.dlg .df .pri'); await until(() => !MU.installing && D.unified.filter(x => x.anyInstalled).length === 2, 30000);`);
  const first = plugins();
  ok('装上两个模组', first.length >= 2 && first.some(f => /Loose\.dll$/.test(f)), first.join('、'));

  // 四种格式各起一次名
  const want = { 'Demo-1.1.0.zip': '演示模组-Demo Mod v1.1.0', 'Loose_v2.0.0 (SPT 4.1).zip': '散件整理-Loose v2.0.0', 'Wrapped-1.0.0.zip': '套娃示例-Wrapped v1.0.0', 'Pack-main.zip': '画质包-V Pack' };
  for (const site of ['openai', 'responses', 'gemini', 'old', 'claude']) {
    const can = await use(site), n = seen.length;
    const r = await js(`MU.sub = 'arc'; go('mods'); rerender('mods'); await press('.head [data-act=nm-arc]'); await press('[data-act=nm-run]'); await until(() => nmTop().st === '' && nmTop().items.some(i => i.st === 'ok') || nmTop().err, 30000); await until(() => !$('[data-act=nm-go]').disabled || nmTop().err); const out = { v: vals(), err: nmTop().err, by: Object.fromEntries(nmTop().items.map(i => [i.id, i.by])) }; closeDlg(); await until(() => !DLG.length); return out;`);
    ok(`${site}：起好名字，已经命名的不列出来`, JSON.stringify(Object.entries(r.v).sort()) === JSON.stringify(Object.entries(want).sort()) && !r.err, JSON.stringify(r));
    const sent = seen.slice(n);
    ok(`${site}：${{ openai: '没有自带搜索，只给资料', old: '不支持搜索时去掉再试' }[site] || '带着联网搜索'}`, { openai: !can && !sent.some(s => s.web), old: can && sent.map(s => s.web).join() === 'true,false' }[site] ?? (can && sent.length === 1 && sent[0].web), JSON.stringify(sent.map(s => s.web)));
  }
  const facts = JSON.parse(seen.at(-1).user), of = n => facts.items.find(i => i.name === n);
  ok('资料里有模组库、GitHub 和已有名称', JSON.stringify(of('Demo-1.1.0.zip')).includes('Shows a demo.') && of('Loose_v2.0.0 (SPT 4.1).zip').github?.[0].name === 'somebody/Loose' && facts.examples.includes('动态地图-Dynamic Maps v1.0.6'), seen.at(-1).user);
  ok('SPT 的版本号不当成模组的版本', !of('Loose_v2.0.0 (SPT 4.1).zip').versions.includes('4.1'), JSON.stringify(facts.items));
  ok('搜 GitHub 时只带模组名称', asked.length && asked.every(q => /spt in:name|^repo:/.test(q) && !/downloads|Users|[A-Z]:\\/.test(q)), asked.join('｜'));

  // 改名
  await js(`await press('.head [data-act=nm-arc]'); await press('[data-act=nm-run]'); await until(() => nmTop().st === '' && nmTop().items.every(i => i.st === 'ok' || i.old), 30000); await press('[data-act=nm-go]'); await until(() => !DLG.length);`);
  ok('文件改成新名称', has('演示模组-Demo Mod v1.1.0.zip') && has('散件整理-Loose v2.0.0.zip') && has('画质包-V Pack.zip') && !has('Demo-1.1.0.zip'), fs.readdirSync(at('downloads')).join('、'));
  const m = manifests().map(x => x.archive);
  ok('安装记录跟着改', m.includes('演示模组-Demo Mod v1.1.0.zip') && m.includes('散件整理-Loose v2.0.0.zip'), JSON.stringify(manifests()));
  const linked = await js(`return D.unified.filter(x => x.anyInstalled).map(x => x.archive?.name || '').sort();`);
  ok('模组仍然认得自己的压缩包', linked.every(Boolean), JSON.stringify(linked));

  // 用改过名的压缩包重装：装回原来的位置，不会多出一份
  await js(`pickArc('散件整理-Loose v2.0.0.zip', true); await press('[data-act=arc-install]'); await press('.dlg .df .pri'); await until(() => !MU.installing && !MU.asel.size, 30000);`);
  ok('改名后重装，还是装在原来的位置', plugins().join() === first.join(), plugins().join('、') + ' ← ' + first.join('、'));

  // 换个名称再撤销
  await js(`pickArc('套娃示例-Wrapped v1.0.0.zip', true); await press('.act [data-act=nm-arc]'); const i = await until(() => $('.nmr .fld')); type(i, '临时名称'); await press('[data-act=nm-go]'); await until(() => !DLG.length); await until(() => D.archives.some(f => f.name === '临时名称.zip')); await undo(); await until(() => D.archives.some(f => f.name === '套娃示例-Wrapped v1.0.0.zip'));`);
  ok('撤销后恢复', has('套娃示例-Wrapped v1.0.0.zip') && !has('临时名称.zip'));
  const clash = await js(`return (await post('/api/archives/rename', { items: [{ from: '画质包-V Pack.zip', to: '演示模组-Demo Mod v1.1.0.zip' }, { from: '画质包-V Pack.zip', to: '..\\\\x.zip' }, { from: '画质包-V Pack.zip', to: 'x.exe' }] }));`);
  ok('重名、越界、换扩展名都不改', clash.failed.length === 3 && !clash.renamed.length && has('画质包-V Pack.zip') && !fs.existsSync(at('x.zip')), JSON.stringify(clash));

  // 已安装的模组：只改显示的名称
  await js(`MU.sub = 'inst'; go('mods'); rerender('mods'); await press('[data-act=nm-mod]'); await until(() => $$('.nmr').length === 2); await press('[data-act=nm-run]'); await until(() => nmTop().st === '' && nmTop().items.every(i => i.st === 'ok'), 30000); await press('[data-act=nm-go]'); await until(() => !DLG.length); await until(() => $$('.mods .tn').some(x => x.textContent === '演示模组-Demo Mod'));`);
  const meta = fs.readFileSync(at('data', 'library', 'mod-meta.json'), 'utf8');
  ok('显示名称存下来了，磁盘上的模组没有动', meta.includes('演示模组-Demo Mod') && plugins().join() === first.join(), meta);
  await js(`location.reload();`).catch(() => {}); await sleep(1500);
  const again = await js(`await until(() => D.state && D.unified.some(x => x.anyInstalled)); await until(() => D.unified.some(x => x.name === '演示模组-Demo Mod')); return D.unified.filter(x => x.anyInstalled).map(x => [x.name, x.rawName]);`);
  ok('重新打开后还在，原名也留着', again.every(x => /[\u4e00-\u9fff]/.test(x[0]) && x[0] !== x[1]), JSON.stringify(again));
  await js(`await until(() => AI.cfg?.enabled); go('mods'); await until(() => $('.mods .tn')); await renameMods([{ it: D.unified.find(x => x.name === '演示模组-Demo Mod'), to: '' }]);`);
  ok('能恢复原名', !fs.readFileSync(at('data', 'library', 'mod-meta.json'), 'utf8').includes('演示模组-Demo Mod'));

  // 整理目录
  const pre = names(at('downloads', '画质包-V Pack.zip')), n = seen.length;
  const td = await js(`MU.sub = 'arc'; rerender('mods'); await press('.head [data-act=nm-arc]'); await press('[data-act=nm-only][data-v=all]'); await press('[data-change=nm-tidy]'); await press('[data-change=nm-all]'); await until(() => nmTop().items.every(i => i.td && i.td.state !== 'run'), 30000); const out = Object.fromEntries(nmTop().items.map(i => [i.id, i.td.state + (i.td.msg || '')])); await press('[data-act=nm-go]'); await until(() => !DLG.length, 30000); return out;`);
  ok('看得出哪些要整理', /^ok/.test(td['演示模组-Demo Mod v1.1.0.zip']) && td['画质包-V Pack.zip'] === 'fix' && td['套娃示例-Wrapped v1.0.0.zip'] === 'fix', JSON.stringify(td));
  ok('AI 安排得不对时带着原因再来一次', seen.slice(n).length === 2 && /"problem":/.test(seen.at(-1).user) && !seen.at(-1).web, JSON.stringify(seen.slice(n).map(s => s.user)));
  const packed = names(at('downloads', '画质包-V Pack.zip'));
  ok('按安装规范重新打包', packed.includes('BepInEx/plugins/V/V.dll') && packed.includes('BepInEx/plugins/V/tex/1.png') && !packed.some(f => f.startsWith('Pack-main')), packed.join('、'));
  ok('原来的压缩包还在', names(at('downloads', '整理前的压缩包', '画质包-V Pack.zip')).join() === pre.join());
  ok('规则能认的也整理好了', names(at('downloads', '套娃示例-Wrapped v1.0.0.zip')).some(f => /^BepInEx\/plugins\/.*Wrapped\.dll$/.test(f)), names(at('downloads', '套娃示例-Wrapped v1.0.0.zip')).join('、'));
  await js(`await undo(); await until(() => LOGS.some(l => /已恢复原来的名称/.test(l.m)) && !$$('.toasts .ta').length, 20000).catch(() => {});`);
  for (let i = 0; i < 50 && names(at('downloads', '画质包-V Pack.zip')).join() !== pre.join(); i++) await sleep(100);
  ok('撤销整理，换回原来的', names(at('downloads', '画质包-V Pack.zip')).join() === pre.join(), names(at('downloads', '画质包-V Pack.zip')).join('、'));

  // 拖进来装不上：整理后接着安装
  const box = await js(`handleFiles([${JSON.stringify(at('inbox', 'Pack-main.zip'))}]); await press('[data-act=td-open]'); const i = await until(() => $('.dlg .nmf .fld'), 30000); type(i, '拖进来的画质包'); const t = $('.dlg').textContent; await press('[data-act=td-go]'); await press('.dlg [data-act=inst-go]'); await until(() => !DLG.length, 30000); return t;`);
  ok('拖进来装不上的，整理后装好了', /要调整/.test(box) && plugins().includes(path.join('V', 'V.dll')) && text(at('game', 'BepInEx', 'plugins', 'V', 'V.dll')).includes('v high two') && has('拖进来的画质包.zip'), plugins().join('、'));
  ok('拖进来的原文件没有动', names(at('inbox', 'Pack-main.zip')).length === 4);

  await js(`flushClientLogs(); await new Promise(r => setTimeout(r, 400));`);
  const left = files(at('data')).filter(f => /upload|tidy/i.test(path.relative(at('data'), f)));
  ok('没有留下临时文件', !left.length, left.join('、'));
  const errors = await js(`return LOGS.filter(l => l.c === 'err').map(l => l.m).join('\\n');`);
  ok('没有意外的错误日志', !errors.split('\n').filter(l => l && !/分析失败|识别失败|无法识别|多个可选版本/.test(l)).length, errors);
}

(async () => {
  if (!fs.existsSync(exe)) throw new Error('找不到程序：' + exe + '。先运行 npm run build:debug -- --no-bundle');
  prepare();
  const forgeServer = http.createServer((req, res) => { res.writeHead(200, { 'Content-Type': 'application/json' }); res.end(JSON.stringify(forge(req.url))); }), aiServer = http.createServer(ai);
  for (const s of [forgeServer, aiServer]) await new Promise(r => s.listen(0, '127.0.0.1', r));
  const port = 20000 + Math.floor(Math.random() * 20000), other = `http://127.0.0.1:${forgeServer.address().port}`;
  const app = spawn(exe, [], {
    stdio: 'ignore',
    env: { ...process.env, SPT_MM_DATA_DIR: at('data'), SPT_MM_FORGE_BASE: other, SPT_MM_GITHUB_BASE: other, WEBVIEW2_USER_DATA_FOLDER: at('webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` },
  });
  try { await run(await connect(port), `http://127.0.0.1:${aiServer.address().port}`); }
  catch (e) { ok('流程走完', false, e.message); }
  finally {
    // 只结束自己启动的这个进程和它的网页子进程
    try { execFileSync('taskkill', ['/PID', String(app.pid), '/T', '/F'], { stdio: 'ignore' }); } catch { /* 已经退出 */ }
    for (const s of [forgeServer, aiServer]) { s.close(); s.closeAllConnections(); }
    await sleep(800);
    try { fs.rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 }); } catch (e) { console.log('临时目录没删干净：' + root + '（' + e.code + '）'); }
  }
  const bad = results.filter(x => !x).length;
  console.log(bad ? `有 ${bad} 项没通过` : `全部 ${results.length} 项通过`);
  process.exit(bad ? 1 : 0);
})().catch(e => { console.error(e.message); process.exit(1); });
