'use strict';
// 在真实程序里走一遍 AI 功能：接入服务 → 读取模型 → 四种接口格式各对话一次并真的改动模组文件 → 翻译 → 标签 → 停止。
// 专门查前后端参数对不上、请求格式不对这类单测和浏览器里看不出来的问题。
//
//   cargo build --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol
//   node scripts/smoke-ai.js [程序路径]
//
// AI 服务和 Forge 都换成本机的假接口，不联网，不需要任何 API Key。游戏目录、数据目录、浏览器目录都建在系统临时目录里，结束后删掉。
// 管理器同时只能开一个：运行前先关掉正在用的管理器。
const fs = require('fs');
const http = require('http');
const os = require('os');
const path = require('path');
const { spawn, execFileSync } = require('child_process');

const exe = path.resolve(process.argv[2] || path.join(__dirname, '..', 'src-tauri', 'target', 'debug', 'spt-mod-manager.exe'));
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'spt-smoke-ai-'));
const at = (...p) => path.join(root, ...p);
const sleep = ms => new Promise(r => setTimeout(r, ms));
const results = [];
const ok = (name, pass, detail = '') => { results.push(!!pass); console.log(`${pass ? '通过' : '!! 没通过'}  ${name}${detail && !pass ? '：' + detail : ''}`); };
const KEY = 'sk-smoke-0123456789-ZZZZ';

// ---------------- 假的游戏目录 ----------------
function put(file, data) { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, data); }
function prepare() {
  put(at('game', 'SPT_Runtime', 'SPT.Server.exe'), '');
  put(at('game', 'SPT_Runtime', 'SPT_Data', 'configs', 'core.json'), '{"sptVersion":"4.1.5"}');
  put(at('game', 'BepInEx', 'plugins', 'Demo.dll'), 'MZ....BSJB....BepInEx....UnityEngine....demo');
  put(at('game', 'BepInEx', 'LogOutput.log'), '[Info   : BepInEx] ok\r\n[Error  : Demo] at C:\\Users\\SomeoneReal\\Desktop\\x.cs\r\n');
  fs.mkdirSync(at('downloads'), { recursive: true });
  put(at('data', 'config.json'), JSON.stringify({ mainPath: at('game'), archiveDir: at('downloads'), downloadProxy: 'direct' }));
}
const isOn = () => fs.existsSync(at('game', 'BepInEx', 'plugins', 'Demo.dll'));

// ---------------- 假的 Forge ----------------
function forge(url) {
  const u = new URL(url, 'http://x'), p = u.pathname, v = { id: 1, version: '1.0.0', spt_version_constraint: '~4.1.0', content_length: 10, description: '', fika_compatibility: 'compatible', published_at: '2026-10-01T00:00:00Z', link: '' };
  const card = { id: 77, name: 'Demo Mod', teaser: 'Shows a demo.', description: '<p>Press <code>F6</code> to open. <a href="https://example.com/a?b=1">Docs</a></p>', owner: { name: 'somebody' }, downloads: 1, detail_url: '', versions: [v] };
  const list = data => ({ success: true, data, meta: { current_page: 1, last_page: 1 } });
  if (/^\/mod\/\d+\/versions$/.test(p)) return list([v]);
  if (/^\/mod\/\d+$/.test(p)) return { success: true, data: card };
  if (p === '/mods') return list([card]);
  if (p === '/spt/versions') return list([{ id: 1, version: '4.1.5' }]);
  return list([]);
}

// ---------------- 假的 AI 服务：四种格式各说各的话 ----------------
const seen = [];
const sse = list => list.map(e => `data: ${JSON.stringify(e)}\n\n`).join('');
/** 根据最后一条消息决定回答：先要求开关模组，拿到结果后说完成 */
function brain(format, body) {
  const all = JSON.stringify(body), dump = JSON.stringify((body.messages || body.input || body.contents).at(-1));
  if (/待翻译的资料/.test(all)) { const src = /"\{\\"77|\{\\\\?"77/.test(dump) ? '{"77":"演示模组。"}' : dump.match(/<p>.*?<\/p>/)?.[0]?.replace(/\\"/g, '"').replace('Press', '按').replace('to open', '打开') || '译文'; return { text: src }; }
  if (/tool_result|function_call_output|functionResponse|"role":"tool"/.test(dump)) return { text: /没有执行|出错/.test(dump) ? '没有完成。' : '已经处理好了。' };
  if (/慢慢说/.test(dump)) return { slow: true };
  return { call: ['set_mods_enabled', { mods: ['Demo'], enabled: !/关闭/.test(dump), end: 'main' }] };
}
const wireOut = {
  openai: r => r.text ? sse([{ choices: [{ delta: { content: r.text }, finish_reason: 'stop' }] }, { choices: [], usage: { prompt_tokens: 100, completion_tokens: 5 } }]) + 'data: [DONE]\n\n'
    : sse([{ choices: [{ delta: { reasoning_content: '想一想' } }] }, { choices: [{ delta: { tool_calls: [{ index: 0, id: 'call_1', type: 'function', function: { name: r.call[0], arguments: '' } }] } }] }, { choices: [{ delta: { tool_calls: [{ index: 0, function: { arguments: JSON.stringify(r.call[1]) } }] }, finish_reason: 'tool_calls' }] }]),
  responses: r => sse([...(r.text ? [{ type: 'response.output_text.delta', delta: r.text }, { type: 'response.output_item.done', item: { type: 'message', id: 'm', role: 'assistant', content: [{ type: 'output_text', text: r.text }] } }]
    : [{ type: 'response.output_item.done', item: { type: 'reasoning', id: 'rs', encrypted_content: 'ENC', summary: [] } }, { type: 'response.output_item.done', item: { type: 'function_call', id: 'f', call_id: 'call_1', name: r.call[0], arguments: JSON.stringify(r.call[1]) } }]), { type: 'response.completed', response: { usage: { input_tokens: 100, output_tokens: 5 } } }]),
  claude: r => sse([{ type: 'message_start', message: { usage: { input_tokens: 100 } } }, ...(r.text ? [{ type: 'content_block_start', index: 0, content_block: { type: 'text', text: '' } }, { type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text: r.text } }]
    : [{ type: 'content_block_start', index: 0, content_block: { type: 'thinking', thinking: '', signature: '' } }, { type: 'content_block_delta', index: 0, delta: { type: 'signature_delta', signature: 'SIG' } }, { type: 'content_block_start', index: 1, content_block: { type: 'tool_use', id: 'toolu_1', name: r.call[0], input: {} } }, { type: 'content_block_delta', index: 1, delta: { type: 'input_json_delta', partial_json: JSON.stringify(r.call[1]) } }]), { type: 'message_delta', delta: { stop_reason: r.text ? 'end_turn' : 'tool_use' }, usage: { output_tokens: 5 } }, { type: 'message_stop' }]),
  gemini: r => sse([{ candidates: [{ content: { role: 'model', parts: [r.text ? { text: r.text } : { functionCall: { name: r.call[0], args: r.call[1] }, thoughtSignature: 'SIG' }] }, finishReason: 'STOP' }], usageMetadata: { promptTokenCount: 100, candidatesTokenCount: 5 } }]),
};
const MODELS = {
  openai: { data: [{ id: 'fake', context_length: 100000, supported_parameters: ['tools', 'reasoning'], architecture: { input_modalities: ['text', 'image'], output_modalities: ['text'] }, top_provider: { max_completion_tokens: 8000 } }] },
  responses: { data: [{ id: 'fake', object: 'model' }] },
  claude: { data: [{ id: 'fake', display_name: 'Fake', max_input_tokens: 200000, max_tokens: 64000, capabilities: { image_input: { supported: true }, pdf_input: { supported: true }, thinking: { supported: true, types: { adaptive: { supported: true } } }, effort: { supported: true, low: { supported: true }, high: { supported: true } } } }], has_more: false },
  gemini: { models: [{ name: 'models/fake', displayName: 'Fake', inputTokenLimit: 1048576, outputTokenLimit: 65536, supportedGenerationMethods: ['generateContent'] }] },
};
function ai(req, res) {
  const [, site, ...rest] = req.url.split('?')[0].split('/'), format = site.replace('ai-', ''), key = req.headers['x-api-key'] || req.headers['x-goog-api-key'] || (req.headers.authorization || '').replace('Bearer ', '');
  let raw = ''; req.on('data', c => { raw += c; });
  req.on('end', () => {
    const body = raw ? JSON.parse(raw) : null;
    seen.push({ format, url: req.url, headers: req.headers, body });
    const send = (code, type, text) => { res.writeHead(code, { 'Content-Type': type }); res.end(text); };
    if (key !== KEY) return send(401, 'application/json', JSON.stringify({ error: { message: 'bad key ' + key } }));
    if (!body) return send(200, 'application/json', JSON.stringify(MODELS[format]));
    if (!/^(v1|v1beta)$/.test(rest[0])) return send(404, 'application/json', '{}');
    const r = brain(format, body);
    if (r.slow) { res.writeHead(200, { 'Content-Type': 'text/event-stream' }); res.write(sse([{ choices: [{ delta: { content: '说到一半' } }] }])); return undefined; } // 不结束，等用户停止
    return send(200, 'text/event-stream', wireOut[format](r));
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
  // 刚启动时页面可能还在加载，等脚本都就位
  for (let i = 0; i < 100; i++) { if ((await evaluate({ expression: "typeof AC === 'object' && document.readyState === 'complete'" })).result?.result?.value) break; await sleep(100); }
  return async body => {
    const expression = `(async () => { const until = async (f, ms = 15000) => { const t = Date.now(); while (Date.now() - t < ms) { try { const v = f(); if (v) return v; } catch {} await new Promise(r => setTimeout(r, 40)); } throw new Error('等不到：' + f + '｜日志：' + LOGS.slice(-6).map(l => l.m).join(' / ') + '｜' + (AC.err || '')); }; const type = (el, v) => { el.value = v; el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true })); }; ${body} })()`;
    const m = await evaluate({ expression, awaitPromise: true, returnByValue: true });
    if (m.error) throw new Error(m.error.message);
    const bad = m.result?.exceptionDetails; if (bad) throw new Error(bad.exception?.description?.split('\n')[0] || bad.text);
    return m.result?.result?.value;
  };
}
const files = dir => fs.existsSync(dir) ? fs.readdirSync(dir, { withFileTypes: true }).flatMap(e => e.isDirectory() ? files(path.join(dir, e.name)) : [path.join(dir, e.name)]) : [];

async function run(js, base) {
  const first = await js(`await until(() => D.state && D.unified.length && AI.cfg); return { hidden: $('#navAi').hidden, on: AI.cfg.enabled, n: AI.cfg.providers.length };`);
  ok('默认关闭，没有预置任何服务', first.hidden && !first.on && first.n === 0, JSON.stringify(first));

  // 在界面里接入第一个服务
  const model = await js(`go('set'); (await until(() => $('[data-act=ai-on]'))).click(); await until(() => AI.cfg.enabled); $('[data-act=ai-add]').click(); await until(() => DLG.length);
    const f = k => topDlg().box.querySelector('[data-k="' + k + '"]'); type(f('name'), 'openai'); type(f('url'), '${base}/ai-openai/v1/chat/completions'); type(f('key'), 'wrong-key-000000'); topDlg().box.querySelector('[data-act=pv-load]').click(); await until(() => /API Key 不对/.test(topDlg().box.textContent)); window.__err = topDlg().P.err;
    type(f('key'), '${KEY}'); topDlg().box.querySelector('[data-act=pv-load]').click(); await until(() => topDlg().P.list.length); (await until(() => topDlg().box.querySelector('.mr .ck'))).click(); (await until(() => { const b = topDlg().box.querySelector('[data-act=pv-test]'); return !b.disabled && b; })).click(); await until(() => topDlg().P.ok || topDlg().P.err); if (topDlg().P.err) throw new Error(topDlg().P.err); topDlg().box.querySelector('[data-act=pv-save]').click(); await until(() => !DLG.length && AI.cfg.providers.length === 1); return { m: AI.cfg.providers[0].models[0], tail: AI.cfg.providers[0].keyTail, url: AI.cfg.providers[0].baseUrl, err: window.__err };`);
  ok('读到上下文、输出和模态', model.m.context === 100000 && model.m.maxOutput === 8000 && model.m.input.join() === 'text,image' && model.m.tools === true, JSON.stringify(model));
  ok('地址整理好，界面只知道 Key 末尾', model.url === `${base}/ai-openai/v1` && model.tail === 'ZZZZ', JSON.stringify(model));
  ok('报错里没有 Key', !model.err.includes('wrong-key-000000'), model.err);

  // 四种格式各走一遍：对话 → 确认 → 真的改文件
  for (const format of ['openai', 'responses', 'claude', 'gemini']) {
    const caps = await js(`const list = (await post('/api/ai/models', { format: '${format}', baseUrl: '${base}/ai-${format}', key: '${KEY}' })).models; if ('${format}' !== 'openai') await post('/api/ai/provider', { name: '${format}', format: '${format}', baseUrl: '${base}/ai-${format}', key: '${KEY}', models: list.map(m => ({ ...m, effort: 'low', input: ['text'] })) }).then(takeAi); const p = AI.cfg.providers.find(x => x.name === '${format}'); await saveAi({ chat: { provider: p.id, model: 'fake' } }); return list[0];`);
    ok(`${format}：读取模型`, caps.id === 'fake', JSON.stringify(caps));
    const before = isOn(), word = before ? '关闭' : '开启';
    const said = await js(`go('ai'); ACT['ac-new'](); sendAi('把 Demo ${word}'); await until(() => AC.ask && $('.mc')); const t = $('.mc').textContent; $('#acYes').click(); await until(() => !AC.run, 20000); return { t, err: AC.err, last: AC.msgs.at(-1).text, state: AC.msgs.find(m => m.role === 'tool').results.map(r => r.state + r.content).join(), use: AC.usage };`);
    ok(`${format}：确认后真的${word}了模组`, isOn() !== before && said.last === '已经处理好了。' && !said.err && said.use === 105, JSON.stringify(said));
    const req = seen.filter(s => s.format === format && s.body).at(-1), text = JSON.stringify(req.body);
    ok(`${format}：第二次请求带着工具结果和原样的推理`, { openai: /"role":"tool","content"|"tool_call_id":"call_1"/.test(text) && text.includes('想一想'), responses: text.includes('"encrypted_content":"ENC"') && text.includes('function_call_output'), claude: text.includes('"signature":"SIG"') && text.includes('"tool_use_id":"toolu_1"'), gemini: text.includes('"thoughtSignature":"SIG"') && text.includes('functionResponse') }[format], text.slice(-900));
    ok(`${format}：Key 不在网址里`, !seen.some(s => s.url.includes(KEY)));
  }
  ok('思考强度按格式发送', seen.some(s => s.format === 'claude' && s.body?.output_config?.effort === 'low') && seen.some(s => s.format === 'responses' && s.body?.reasoning?.effort === 'low') && seen.some(s => s.format === 'gemini' && s.body?.generationConfig?.thinkingConfig?.thinkingLevel === 'low'));

  // 翻译、标签、日志、停止
  const tr = await js(`const m = (await api('/api/forge/mod?id=77')).mod; await translateMod(m); await until(() => trView(m).on && /打开/.test(trView(m).html)); return trView(m);`);
  ok('翻译保留链接和代码', tr.teaser === '演示模组。' && tr.html.includes('href="https://example.com/a?b=1"') && tr.html.includes('<code>F6</code>') && tr.html.includes('打开'), JSON.stringify(tr));
  const tags = await js(`const it = D.unified.find(x => /Demo/i.test(x.name)); await applyTags({ op: 'create', name: '测试标签', items: [tagRef(it)] }); await loadTags(); return tagsOf(it).map(t => t.name).join();`);
  ok('标签写进磁盘再读回来', tags === '测试标签' && fs.readFileSync(at('data', 'library', 'mod-meta.json'), 'utf8').includes('测试标签'), tags);
  const log = await js(`const l = (await api('/api/ai/logs')).logs.find(x => /LogOutput/.test(x.name)); return { l, r: await api('/api/ai/log?' + new URLSearchParams({ id: l.id, lines: 50, find: 'error' })) };`);
  ok('能读日志，用户名已去掉', log.r.text.includes('[Error  : Demo]') && log.r.text.includes('<USER>') && !log.r.text.includes('SomeoneReal'), JSON.stringify(log));
  const stop = await js(`await saveAi({ chat: { provider: AI.cfg.providers.find(x => x.name === 'openai').id, model: 'fake' } }); go('ai'); ACT['ac-new'](); sendAi('慢慢说'); await until(() => /说到一半/.test($('#acLive')?.textContent || '')); const t = Date.now(); $('[data-act=ac-stop]').click(); await until(() => !AC.run); return { ms: Date.now() - t, text: AC.msgs.at(-1).text, err: AC.err };`);
  ok('停止后马上结束，保留已经说的', stop.ms < 1500 && stop.text === '说到一半' && !stop.err, JSON.stringify(stop));
  const hist = await js(`await loadHist(); return AC.hist.length;`);
  ok('对话都存下来了', hist === 5 && files(at('data', 'ai', 'chats')).length === 5, String(hist));
  await js(`flushClientLogs(); await new Promise(r => setTimeout(r, 400));`);
  const leak = files(at('data')).filter(f => fs.readFileSync(f, 'latin1').includes(KEY));
  ok('数据目录和日志里都没有明文 Key', !leak.length, leak.join('、'));
  const errors = await js(`return LOGS.filter(l => l.c === 'err').map(l => l.m).join('\\n');`);
  ok('没有错误日志', !errors, errors);
}

(async () => {
  if (!fs.existsSync(exe)) throw new Error('找不到程序：' + exe + '。先按文件开头的说明编译');
  prepare();
  const forgeServer = http.createServer((req, res) => { res.writeHead(200, { 'Content-Type': 'application/json' }); res.end(JSON.stringify(forge(req.url))); });
  const aiServer = http.createServer(ai);
  for (const s of [forgeServer, aiServer]) await new Promise(r => s.listen(0, '127.0.0.1', r));
  const port = 20000 + Math.floor(Math.random() * 20000);
  const app = spawn(exe, [], {
    stdio: 'ignore',
    env: { ...process.env, SPT_MM_DATA_DIR: at('data'), SPT_MM_FORGE_BASE: `http://127.0.0.1:${forgeServer.address().port}`, WEBVIEW2_USER_DATA_FOLDER: at('webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` },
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
