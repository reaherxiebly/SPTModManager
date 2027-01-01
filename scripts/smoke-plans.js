'use strict';
// 在真实程序里走一遍「批量开关 → 存成方案、换方案、撤销 → 全部关闭、恢复 → GitHub 访问令牌：填错、存好、清除、撤销、失效 →
// 以前的日志 → 上报问题、留下编号」，每一步都核对磁盘上的文件和真正发出去的请求。
// 界面预览用的是模拟后端，查不出前后端参数对不上的问题，这个脚本专门补上这一块。约 20 秒。
//
//   npx tauri build --debug --no-bundle --config '{"identifier":"spt.smoke.test"}'
//   node scripts/smoke-plans.js [程序路径]
//
// 换了标识的程序和正在用的管理器互不影响，不用关。目录都建在系统临时目录里，
// Forge、GitHub 和上报地址都换成本机的假接口，不联网，不会真的上报，结束后全部删掉。
const fs = require('fs'), http = require('http'), os = require('os'), path = require('path');
const { spawn, execFileSync } = require('child_process');

const exe = path.resolve(process.argv[2] || path.join(__dirname, '..', 'src-tauri', 'target', 'debug', 'spt-mod-manager.exe'));
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'spt-smoke-plans-')), at = (...p) => path.join(root, ...p), sleep = ms => new Promise(r => setTimeout(r, ms));
const results = [], ok = (name, pass, detail = '') => { results.push(!!pass); console.log(`${pass ? '通过' : '!! 没通过'}  ${name}${detail && !pass ? '：' + detail : ''}`); };
const put = (file, data = '') => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, data); };
const dll = text => Buffer.from(`MZ....BSJB....BepInEx....UnityEngine....${text}`), S = JSON.stringify;
const TOKEN = 'github_pat_11SMOKE0123456789_abcdefghijklmnop', WRONG = 'github_pat_11WRONG0123456789_abcdefghijklmnop';

const [play, fika] = [at('Play'), at('Fika')], CLIENT = ['Alpha', 'Beta', 'Gamma'];
function spt(dir, headless) {
  put(path.join(dir, 'EscapeFromTarkov.exe'));
  put(path.join(dir, 'SPT_Runtime', 'SPT.Server.exe')); put(path.join(dir, 'SPT_Runtime', 'SPT.Launcher.exe'));
  put(path.join(dir, 'SPT_Runtime', 'SPT_Data', 'configs', 'core.json'), '{"sptVersion":"4.1.5"}');
  put(path.join(dir, 'SPT_Runtime', 'user', 'mods', 'Hand', 'Hand.dll'), dll('hand'));
  for (const n of CLIENT) put(path.join(dir, 'BepInEx', 'plugins', n + '.dll'), dll(n));
  put(path.join(dir, 'BepInEx', 'plugins', 'spt', 'spt-core.dll'), dll('core'));
  if (headless) { put(path.join(dir, 'SPT_Runtime', 'user', 'mods', 'fika-server', 'FikaServer.dll'), dll('fika')); put(path.join(dir, 'BepInEx', 'plugins', 'Fika', 'Fika.Headless.dll'), dll('headless')); }
}
/** 一端现在开着哪些：只看磁盘 */
const onDisk = dir => [...CLIENT.filter(n => fs.existsSync(path.join(dir, 'BepInEx', 'plugins', n + '.dll'))), ...(fs.existsSync(path.join(dir, 'SPT_Runtime', 'user', 'mods', 'Hand', 'Hand.dll')) ? ['Hand'] : [])].join();
const safe = dir => fs.existsSync(path.join(dir, 'BepInEx', 'plugins', 'spt', 'spt-core.dll')) && (dir !== fika || fs.existsSync(path.join(dir, 'BepInEx', 'plugins', 'Fika', 'Fika.Headless.dll')) && fs.existsSync(path.join(dir, 'SPT_Runtime', 'user', 'mods', 'fika-server', 'FikaServer.dll')));
const book = () => { try { return Object.values(JSON.parse(fs.readFileSync(at('data', 'mod-plans.json'), 'utf8')).sets)[0]; } catch { return null; } };
const files = dir => fs.existsSync(dir) ? fs.readdirSync(dir, { withFileTypes: true }).flatMap(e => e.isDirectory() ? files(path.join(dir, e.name)) : [path.join(dir, e.name)]) : [];
/** 数据目录里哪些文件写着这段文字 */
const holds = text => files(at('data')).filter(f => { try { return fs.readFileSync(f).includes(text); } catch { return false; } }).map(f => path.basename(f)).join();

/** 假的 Forge、GitHub 和上报地址。asks 记下收到的每个请求带没带令牌 */
const NET = { asks: [], dead: false, limited: false, reports: [] };
function serve(req, res) {
  const auth = req.headers.authorization || '', p = req.url.split('?')[0], reset = Math.floor(Date.now() / 1000) + 1800, chunks = [];
  const send = (code, data, head = {}) => { res.writeHead(code, { 'Content-Type': 'application/json', ...head }); res.end(S(data)); };
  req.on('data', c => chunks.push(c)).on('end', () => {
    if (req.method === 'POST' && p === '/report') { NET.reports.push({ meta: Buffer.from(req.headers['x-report-meta'] || '', 'base64').toString(), size: Buffer.concat(chunks).length }); return send(200, { reportId: '20270101-120000-abcd1234' }); }
    if (!/^\/(repos|rate_limit|search)/.test(p)) { if (auth) NET.asks.push(['别处 ' + p, auth]); return send(200, { success: true, data: [], meta: { current_page: 1, last_page: 1 } }); }
    NET.asks.push([p, auth]);
    const mine = auth === 'Bearer ' + TOKEN && !NET.dead, limit = mine ? 5000 : 60, left = NET.limited && !mine ? 0 : limit - 1, head = { 'x-ratelimit-limit': limit, 'x-ratelimit-remaining': left, 'x-ratelimit-reset': reset, 'x-ratelimit-resource': 'core' };
    if (auth && !mine) return send(401, { message: 'Bad credentials' });
    if (p === '/rate_limit') return send(200, { resources: { core: { limit, remaining: left, reset } } });
    if (!left) return send(403, { message: 'API rate limit exceeded' }, head);
    send(200, p.endsWith('/latest') ? { tag_name: 'v1.0.0', published_at: '2026-12-01T00:00:00Z', assets: ['zip', 'exe'].map(x => ({ name: 'Tool.' + x, size: 9, browser_download_url: 'https://github.com/x/y/releases/download/v1.0.0/Tool.' + x })) } : [], head);
  });
}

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
    const expression = `(async () => {
      const until = async (f, ms = 15000) => { const t = Date.now(); while (Date.now() - t < ms) { try { const v = f(); if (v) return v; } catch {} await new Promise(r => setTimeout(r, 40)); } throw new Error('等不到：' + f + '｜日志：' + LOGS.slice(-6).map(l => l.m).join(' / ')); };
      const text = s => $(s)?.textContent.replace(/\\s+/g, ' ').trim() || '', idle = () => until(() => !MODQ.ops.length), type = (el, v) => { el.value = v; el.dispatchEvent(new Event('input', { bubbles: true })); };
      const press = async s => (await until(() => { const b = (topDlg()?.box || document).querySelector(s); return b && !b.disabled && b; })).click();
      const undo = async word => { (await until(() => $$('.toasts .ta').findLast(b => b.textContent === '撤销' && b.parentElement.textContent.includes(word)))).click(); };
      const id = n => D.unified.find(x => x.anyInstalled && new RegExp(n, 'i').test(x.name)).id; ${body} })()`;
    const m = await new Promise(r => { wait.set(++id, r); ws.send(S({ id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } })); });
    const bad = m.result?.exceptionDetails; if (bad) throw new Error(bad.exception?.description?.split('\n')[0] || bad.text);
    return m.result?.result?.value;
  };
}

async function run(js) {
  for (let i = 0; ; i++) { try { if (await js(`return document.readyState === 'complete' && !!D.state;`)) break; } catch (e) { if (i > 100) throw e; } await sleep(150); }
  await js(`await until(() => D.state && PS.p && ENDS().length === 2 && D.unified.filter(x => x.anyInstalled).length >= 5); go('mods'); MU.sub = 'inst'; rerender('mods');`);
  const all = 'Alpha,Beta,Gamma,Hand';
  ok('两端的模组都开着', onDisk(play) === all && onDisk(fika) === all, onDisk(play) + ' | ' + onDisk(fika));

  // 批量开关
  await js(`pickMods([id('alpha'), id('beta'), id('hand')], true); await until(() => $('[data-act=ms-set]')); toggleMany(allParts().filter(p => ['alpha', 'beta', 'hand'].some(n => p.it.name.toLowerCase().includes(n)) && p.mod.enabled).map(p => ({ ...p, to: false })), '正在关闭'); await until(() => !MODQ.ops.length && D.unified.filter(canBatch).filter(isOn).length === 1);`);
  ok('一次关掉三个模组，两端都改了', onDisk(play) === 'Gamma' && onDisk(fika) === 'Gamma', onDisk(play) + ' | ' + onDisk(fika));
  const part = await js(`const r = await post('/api/mods/toggle-many', { items: [{ project: 'main', component: 'client', key: 'Alpha.dll', enable: true }, { project: 'main', component: 'client', key: 'Nope.dll', enable: true }, { project: 'main', component: 'client', key: 'Gamma.dll' }] }); await refreshMods(); return r;`);
  ok('有一个改不成时，其他的照样改好，并说明是哪个', onDisk(play) === 'Alpha,Gamma' && part.failed?.length === 2 && part.failed[0].key === 'Nope.dll' && part.failed.every(f => f.error), S(part));
  const locked = await js(`return post('/api/mods/toggle-many', { items: [{ project: 'main', component: 'client', key: 'spt', enable: false }] }).then(S => JSON.stringify(S), e => e.message);`);
  ok('SPT 核心组件不能跟着一起关', safe(play), locked);

  // 方案
  await js(`MU.sub = 'plan'; rerender('mods'); await until(() => PL.set); await press('[data-act=pl-edit]'); type(await until(() => $('.dlg .fld')), '只开两个'); await press('[data-act=pl-ok]'); await until(() => !DLG.length && PL.set.plans.length === 1);`);
  const first = book();
  ok('现在的状态存成了方案', first?.plans[0].name === '只开两个' && first.cur === first.plans[0].id && Object.keys(first.plans[0].map).length === 8 && Object.values(first.plans[0].map).filter(Boolean).length === 3, S(first));
  await js(`toggleMany(allParts().map(p => ({ ...p, to: true })).filter(p => !p.mod.enabled), '正在开启'); await until(() => !MODQ.ops.length && allParts().every(p => p.mod.enabled));`);
  ok('全部开启', onDisk(play) === all && onDisk(fika) === all, onDisk(play) + ' | ' + onDisk(fika));
  const ask = await js(`await press('[data-act=pl-go]'); const t = await until(() => topDlg() && text('.dlg')); await press('[data-act=dlg-ok]'); await until(() => !DLG.length && !MODQ.ops.length && !planDiff(PL.set.plans[0].map).n); return t;`);
  ok('换方案前列出会变的模组', /关闭 \d 个/.test(ask) && /Alpha/.test(ask) && /Fika 端/.test(ask), ask);
  ok('换过去之后，两端各自和存的时候一样', onDisk(play) === 'Alpha,Gamma' && onDisk(fika) === 'Gamma', onDisk(play) + ' | ' + onDisk(fika));
  await js(`await undo('已换成'); await until(() => !MODQ.ops.length && allParts().every(p => p.mod.enabled));`);
  ok('撤销换方案', onDisk(play) === all && onDisk(fika) === all, onDisk(play) + ' | ' + onDisk(fika));

  // 全部关闭再恢复
  await js(`toggleMany(allParts().filter(p => p.end === 'main' && /beta/i.test(p.mod.key)).map(p => ({ ...p, to: false })), '正在关闭'); await idle(); await press('[data-act=pl-off]'); await press('[data-act=dlg-ok]'); await until(() => !DLG.length && !MODQ.ops.length && planOff());`);
  ok('全部关闭，SPT 和 Fika 的文件不动', onDisk(play) === '' && onDisk(fika) === '' && safe(play) && safe(fika), onDisk(play) + ' | ' + onDisk(fika));
  ok('关闭前的状态记在磁盘上', book()?.off?.count === 4 && book().off.map && Object.values(book().off.map).filter(Boolean).length === 7, S(book()?.off));
  await js(`await press('[data-act=pl-back]'); await until(() => !MODQ.ops.length && !PL.set.off);`);
  ok('恢复成关闭前的样子，本来关着的还是关着', onDisk(play) === 'Alpha,Gamma,Hand' && onDisk(fika) === all && !book().off, onDisk(play) + ' | ' + onDisk(fika));
  await js(`await press('[data-act=pl-del]'); await until(() => !PL.set.plans.length); await undo('已删除方案'); await until(() => PL.set.plans.length === 1);`); await sleep(300);
  ok('删除方案可以撤销，模组不受影响', book()?.plans.length === 1 && onDisk(fika) === all, S(book()));
  const other = await js(`return post('/api/mods/plans', { main: ${S(at('Other'))}, set: { cur: '', plans: [] } }).then(() => '', e => e.message);`);
  ok('主端已经换了的时候不会存到别的目录名下', /主端目录已经换了/.test(other) && book().plans.length === 1, other);

  // GitHub 访问令牌
  const query = `await api('/api/prep/catalog?refresh=1')`;
  NET.asks = []; NET.limited = true;
  const out = await js(`go('set'); const r = ${query}; return { failed: r.github.failed, until: r.github.limitedUntil - Date.now(), t: D.state.githubToken };`);
  ok('没有令牌时不带，次数用完说明几点恢复', NET.asks.length && NET.asks.every(a => !a[1]) && /次数用完了，\d\d:\d\d 恢复/.test(out.failed) && out.until > 6e5 && !out.t?.saved, S(out));
  const wrong = await js(`await press('[data-act=tk-open]'); type(await until(() => $('#tk-v')), ${S(WRONG)}); await press('[data-act=tk-go]'); return until(() => topDlg() && !topDlg().K.busy && text('.dlg .bad'));`);
  ok('填错的令牌不保存', /不认这个令牌/.test(wrong) && !fs.existsSync(at('data', 'github-token.json')), wrong);
  const saved = await js(`type($('#tk-v'), ${S(TOKEN)}); await press('[data-act=tk-go]'); await until(() => !DLG.length); return until(() => /已保存/.test(text('#scr-set')) && text('#scr-set').match(/GitHub 访问令牌.{0,80}/)[0]);`);
  ok('保存后显示每小时 5,000 次和末尾 4 位', /5,000/.test(saved) && saved.includes(TOKEN.slice(-4)), saved);
  ok('磁盘上没有明文的令牌', fs.existsSync(at('data', 'github-token.json')) && !holds(TOKEN) && !holds(WRONG), holds(TOKEN) + holds(WRONG));
  NET.asks = []; const used = await js(`const r = ${query}; return r.github;`);
  ok('存好后马上能查，只有 GitHub 收到令牌', !used.failed && NET.asks.length && NET.asks.every(a => a[1] === 'Bearer ' + TOKEN && !a[0].startsWith('别处')), S([used, NET.asks]));
  await js(`await press('[data-act=tk-x]'); await until(() => !D.state.githubToken.saved);`); const cleared = !fs.existsSync(at('data', 'github-token.json'));
  await js(`await undo('已清除令牌'); await until(() => D.state.githubToken.saved);`);
  ok('清除后文件没了，撤销又放回来', cleared && fs.existsSync(at('data', 'github-token.json')));
  NET.asks = []; NET.dead = true; NET.limited = false; const dead = await js(`const r = ${query}; await tokenState(); await until(() => /已失效/.test(text('#scr-set'))); return { failed: r.github.failed, t: D.state.githubToken, text: text('#scr-set').match(/GitHub 访问令牌.{0,80}/)[0] };`);
  ok('令牌失效后改成不带令牌再查，并标出来', !dead.failed && dead.t.bad && /已失效|不认这个令牌/.test(dead.text) && NET.asks.some(a => !a[1]), S(dead));

  // 以前的日志
  const old = await js(`go('set'); await press('[data-act=log-see]'); await until(() => LG.old && /昨天装好了 Alpha/.test(text('#logBody'))); const t = text('#logBody'), days = LG.days; setLogDay('2026-12-20'); await until(() => LG.old && !/昨天/.test(text('#logBody'))); const u = text('#logBody'); setLogDay(''); return { t, u, days };`);
  ok('翻看以前某一天的日志', old.days.join() === '2026-12-30,2026-12-20' && /没能连上 Forge/.test(old.t) && !/内部细节/.test(old.t), S(old));
  ok('写满后分成两个的日志按时间接起来', /早上.*晚上/.test(old.u), old.u);
  const odd = await js(`return api('/api/logs/day?day=' + encodeURIComponent('../config')).then(() => '', e => e.message);`);
  ok('日期不对的不读', /日期不对/.test(odd), odd);

  // 上报问题
  const sent = await js(`setLogOpen(false); ACT.report({ dataset: {} }); await until(() => RP.items?.length && !RP.scanErr); await until(() => $('.dlg [data-k=title]')); type($('.dlg [data-k=title]'), '冒烟测试用的标题'); await press('[data-act=rp-send]'); await until(() => RP.err || RP.view === 'done'); const t = RP.err || text('.dlg'); if (!RP.err) closeDlg(); return t;`);
  ok('上报后显示编号', /20270101-120000-abcd1234/.test(sent) && NET.reports.length === 1 && NET.reports[0].size > 100, sent);
  const kept = await js(`await until(() => RCP.items.length); go('set'); await press('[data-act=rc-open]'); const t = text('.dlg'); closeDlg(); return t;`);
  ok('编号留在「上报过的问题」里', /冒烟测试用的标题/.test(kept) && /20270101-120000-abcd1234/.test(kept) && /abcd1234/.test(fs.readFileSync(at('data', 'reports.json'), 'utf8')), kept);

  const errors = await js(`return LOGS.filter(l => l.c === 'err').map(l => l.m).join('\\n');`);
  ok('没有意外的错误日志', !errors, errors);
}

(async () => {
  if (!fs.existsSync(exe)) throw new Error('找不到程序：' + exe + '。先运行开头写的构建命令');
  spt(play, false); spt(fika, true); fs.mkdirSync(at('downloads'));
  put(at('data', 'config.json'), S({ mainPath: play, headlessPath: fika, archiveDir: at('downloads'), downloadProxy: 'direct' }));
  const line = (day, time, level, source, text) => `[${day} ${time}.000] [${level}] [${source}] ${text}\n`;
  put(at('data', 'logs', 'app-2026-12-30.log'), line('2026-12-30', '20:01:02', 'OK', 'ui', '昨天装好了 Alpha') + line('2026-12-30', '20:01:03', 'INFO', 'github', '内部细节') + line('2026-12-30', '20:02:00', 'ERROR', 'ui', '没能连上 Forge'));
  put(at('data', 'logs', 'app-2026-12-20.120000.log'), line('2026-12-20', '08:00:00', 'OK', 'ui', '早上的')); put(at('data', 'logs', 'app-2026-12-20.log'), line('2026-12-20', '22:00:00', 'OK', 'ui', '晚上的'));
  const web = http.createServer(serve); await new Promise(r => web.listen(0, '127.0.0.1', r));
  const port = 20000 + Math.floor(Math.random() * 20000), base = `http://127.0.0.1:${web.address().port}`;
  const app = spawn(exe, [], { stdio: 'ignore', env: { ...process.env, SPT_MM_DATA_DIR: at('data'), SPT_MM_FORGE_BASE: base, SPT_MM_GITHUB_BASE: base, SPTMM_REPORT_ENDPOINT: base + '/report', WEBVIEW2_USER_DATA_FOLDER: at('webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` } });
  try { await run(await connect(port)); }
  catch (e) { ok('流程走完', false, e.message); }
  finally {
    // 只结束自己启动的这个进程和它的网页子进程
    try { execFileSync('taskkill', ['/PID', String(app.pid), '/T', '/F'], { stdio: 'ignore' }); } catch { /* 已经退出 */ }
    web.close(); web.closeAllConnections(); await sleep(800);
    try { fs.rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 }); } catch (e) { console.log('临时目录没删干净：' + root + '（' + e.code + '）'); }
  }
  const bad = results.filter(x => !x).length;
  console.log(bad ? `有 ${bad} 项没通过` : `全部 ${results.length} 项通过`);
  process.exit(bad ? 1 : 0);
})().catch(e => { console.error(e.message); process.exit(1); });
