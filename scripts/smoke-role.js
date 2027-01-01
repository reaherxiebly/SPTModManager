'use strict';
// 在真实程序里走一遍「服务器在另一台电脑上」：测试连接的每种结果 → 启动时先连接 → 共享文件夹不能当游戏目录 →
// 换成只当服务器（安装清单、来源关联、档案备份跟着目录走）→ 有程序在运行时不能换 → 换回玩游戏，再核对磁盘上的结果 →
// 自己玩又开服：给朋友的地址、本机自己的连接不算朋友 → 模组网页：启动前从 DLL 里读，就绪后问服务端，4.0 没有接口时用读到的。
// 界面预览用的是模拟后端，查不出前后端参数对不上的问题，这个脚本专门补上这一块。约 20 秒。
//
//   npm run build:debug -- --no-bundle
//   node scripts/smoke-role.js [程序路径]
//
// 目录都建在系统临时目录里，「别的电脑上的服务端」是本机的假接口，结束后全部删掉。
// 管理器同时只能开一个。正在用的不想关，构建时换一个标识就互不影响：
//   npx tauri build --debug --no-bundle --config '{"identifier":"spt.smoke.test"}'
const fs = require('fs'), http = require('http'), https = require('https'), net = require('net'), os = require('os'), path = require('path');
const { spawn, execFileSync } = require('child_process');

const exe = path.resolve(process.argv[2] || path.join(__dirname, '..', 'src-tauri', 'target', 'debug', 'spt-mod-manager.exe'));
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'spt-smoke-role-')), at = (...p) => path.join(root, ...p), sleep = ms => new Promise(r => setTimeout(r, ms));
const results = [], ok = (name, pass, detail = '') => { results.push(!!pass); console.log(`${pass ? '通过' : '!! 没通过'}  ${name}${detail && !pass ? '：' + detail : ''}`); };
const put = (file, data = '') => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, data); };
const read = file => { try { return JSON.parse(fs.readFileSync(file, 'utf8')); } catch { return {}; } };
const dll = text => Buffer.from(`MZ....BSJB....BepInEx....UnityEngine....${text}`), S = JSON.stringify;

function spt(name, fika) {
  put(at(name, 'EscapeFromTarkov.exe'));
  put(at(name, 'SPT_Runtime', 'SPT.Server.exe')); put(at(name, 'SPT_Runtime', 'SPT.Launcher.exe'));
  put(at(name, 'SPT_Runtime', 'SPT_Data', 'configs', 'core.json'), '{"sptVersion":"4.1.5"}');
  put(at(name, 'SPT_Runtime', 'user', 'profiles', '6a0000000000000000000a01.json'), S({ info: { id: '6a0000000000000000000a01', username: 'x', edition: 'Standard' }, spt: { version: '4.1.5' }, characters: { scav: {}, pmc: { Info: { Nickname: name, Side: 'Usec', Level: 5, Experience: 9000 }, Inventory: { items: [] } } } }));
  put(at(name, 'SPT_Runtime', 'user', 'mods', 'Hand', 'Hand.dll'), dll('hand')); put(at(name, 'BepInEx', 'plugins', 'Demo.dll'), dll('demo'));
  if (fika) { put(at(name, 'SPT_Runtime', 'user', 'mods', 'fika-server', 'FikaServer.dll'), dll('fika')); put(at(name, 'BepInEx', 'plugins', 'Fika', 'Fika.Headless.dll'), dll('headless')); }
}
/** 刚换过的程序马上启动，系统有时还没放开，会报 EPERM，等一下再试 */
async function start(...a) { for (let i = 0; ; i++) { try { return spawn(...a); } catch (e) { if (e.code !== 'EPERM' || i > 30) throw e; await sleep(200); } } }
/** 安装清单：主端和 Fika 端各一份，另有一份是早就不用的目录留下的 */
const manifest = (end, id, dir) => put(at('data', 'manifests', end, id + '.json'), S({ id, name: id, installedAt: '2026-12-01T00:00:00Z', projectPath: dir, components: { client: ['Demo.dll'] }, files: [] }));
const ids = end => { try { return fs.readdirSync(at('data', 'manifests', end)).filter(f => f.endsWith('.json')).map(f => f.slice(0, -5)).sort().join(); } catch { return ''; } };
const config = () => read(at('data', 'config.json'));
const linkEnds = () => (read(at('data', 'library', 'mod-links.json')).mods || []).map(x => x.project).join();
const backups = end => { try { return fs.readdirSync(at('data', 'profile-backups', end)).length; } catch { return 0; } };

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
    const expression = `(async () => { const until = async (f, ms = 15000) => { const t = Date.now(); while (Date.now() - t < ms) { try { const v = f(); if (v) return v; } catch {} await new Promise(r => setTimeout(r, 40)); } throw new Error('等不到：' + f + '｜日志：' + LOGS.slice(-6).map(l => l.m).join(' / ')); }; const text = s => $(s)?.textContent.replace(/\\s+/g, ' ').trim() || '', fails = async f => { try { await f(); return ''; } catch (e) { return e.message; } }; ${body} })()`;
    const m = await new Promise(r => { wait.set(++id, r); ws.send(S({ id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } })); });
    const bad = m.result?.exceptionDetails; if (bad) throw new Error(bad.exception?.description?.split('\n')[0] || bad.text);
    return m.result?.result?.value;
  };
}

/** 假的服务端：4.0 回答对象，4.1 起回答文字；和真的一样，没写请求头就压缩内容。证书也是自己签的 */
async function servers() {
  const all = [], listen = s => new Promise(r => { s.listen(0, '127.0.0.1', () => { all.push(s); r('127.0.0.1:' + s.address().port); }); });
  const spt = response => (req, res) => { const body = Buffer.from(S({ response })); if (req.url !== '/launcher/v2/version') { res.writeHead(404); return res.end(); } res.end(req.headers.responsecompressed === '0' ? body : require('zlib').deflateSync(body)); };
  let tls = null;
  try { execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2', '-subj', '/CN=spt', '-keyout', at('key.pem'), '-out', at('cert.pem')], { stdio: 'ignore', env: { ...process.env, MSYS_NO_PATHCONV: '1' } }); tls = { key: fs.readFileSync(at('key.pem')), cert: fs.readFileSync(at('cert.pem')) }; } catch { console.log('没有找到 openssl，假服务端只用 http'); }
  const make = f => tls ? https.createServer(tls, f) : http.createServer(f);
  const same = await listen(make(spt('4.1.5'))), newer = await listen(make(spt('4.1.6'))), old = await listen(http.createServer(spt({ sptVersion: '4.0.13', eftVersion: '0.16.9' }))), other = await listen(http.createServer((q, r) => r.end('<h1>router</h1>')));
  const gone = net.createServer(), down = await new Promise(r => gone.listen(0, '127.0.0.1', () => { const a = '127.0.0.1:' + gone.address().port; gone.close(() => r(a)); }));
  return { same, newer, old, other, down, tls: !!tls, close: () => all.forEach(s => { s.close(); s.closeAllConnections?.(); }) };
}

/** 冒充服务端的程序：在给它的端口上回答。list 是模组网页的列表，没有就是 4.0，不认识这个接口 */
const FAKE = list => `const S = JSON.stringify, list = ${S(list)}; require('http').createServer((q, r) => { const a = q.url === '/launcher/v2/version' ? ${list ? "'4.1.5'" : "{ sptVersion: '4.0.13' }"} : q.url === '/launcher/v2/mod-pages' && list; if (!a) { r.writeHead(404); return r.end(); } const b = Buffer.from(S({ response: a })); r.end(q.headers.responsecompressed === '0' ? b : require('zlib').deflateSync(b)); }).listen(+process.argv[1], '127.0.0.1', () => console.log('ok'))`;
const freePort = () => new Promise(r => { const s = net.createServer(); s.listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => r(port)); }); });

async function run(js, far) {
  for (let i = 0; ; i++) { try { if (await js(`return document.readyState === 'complete' && !!D.state;`)) break; } catch (e) { if (i > 100) throw e; } await sleep(150); }
  await js(`await until(() => D.state && D.unified.length && PS.p);`);
  const [play, fika] = [at('Play'), at('Fika')];

  // 测试连接
  const test = a => js(`return await post('/api/far/test', { address: ${S(a)} });`), seen = r => [r.state, r.version, r.same].join();
  ok(`连得上、版本一致${far.tls ? '（自己签的证书）' : ''}`, seen(await test(far.same)) === 'ok,4.1.5,true', S(await test(far.same)));
  ok('版本不同', seen(await test('https://' + far.newer + '/')) === 'ok,4.1.6,false', S(await test(far.newer)));
  ok('4.0 的回答也认得', seen(await test(far.old)) === 'ok,4.0.13,false', S(await test(far.old)));
  ok('有回应但不是 SPT', (await test(far.other)).state === 'other'); ok('没有回应', (await test(far.down)).state === 'down');
  ok('地址写法不对时说明', /地址写法不对/.test(await js(`return await fails(() => post('/api/far/test', { address: '192.168.1' }));`)));

  // 启动时先连接：连不上就停下，也不能启动本机的服务端
  const bad = await js(`go('fika'); (await until(() => $('[data-act=far-set][data-v=far]'))).click(); await until(() => farOn()); const i = $('#far-a'); i.value = ${S(far.down)}; i.dispatchEvent(new Event('input', { bubbles: true })); i.dispatchEvent(new Event('change', { bubbles: true })); await until(() => farAddr() === ${S(far.down)});
    go('launch'); (await until(() => { const b = $('#scr-launch [data-act=launch-all]'); return b && !b.disabled && b; })).click(); await until(() => LN.farBad && !LN.running && /连不上服务器/.test(text('#scr-launch .go'))); return { text: text('#scr-launch .go'), run: anyRunning(), deny: await fails(() => post('/api/launch', { target: 'server' })), target: PS.p.serverTarget.remote };`);
  ok('连不上时停下并说明', /连不上服务器/.test(bad.text) && /没有回应/.test(bad.text) && !bad.run, S(bad)); ok('连别的电脑时不启动本机服务端', !!bad.deny, S(bad));
  ok('设置存下来了', config().remoteServer === true && config().remoteAddress === far.down, S([config().remoteServer, config().remoteAddress]));
  const good = await js(`go('fika'); const i = await until(() => $('#far-a')); i.value = ${S('https://' + far.same + '/')}; i.dispatchEvent(new Event('input', { bubbles: true })); i.dispatchEvent(new Event('change', { bubbles: true })); $('[data-act=far-test]').click(); await until(() => FAR.st === 'ok' && !/正在连接/.test(text('.farr'))); return { text: text('.farr'), value: $('#far-a').value, why: await farConnect(), conn: FAR.conn };`);
  ok('改地址后连上', /已连上，SPT 4\.1\.5，和这台电脑的版本一致/.test(good.text) && good.value === far.same && good.why === '' && good.conn === 'ok', S(good));
  await js(`$('[data-act=far-set][data-v=here]').click(); await until(() => !farOn());`); ok('改回这台电脑后不再说连不上', await js(`go('launch'); await until(() => /可以启动/.test(text('#scr-launch .go'))); return true;`)); ok('改回这台电脑，地址还留着', config().remoteServer === false && config().remoteAddress === far.same);

  // 共享文件夹
  const share = await js(`const c = async p => (await api('/api/check-folder?path=' + encodeURIComponent(p))).share; return { far: await c('\\\\\\\\no-such-pc\\\\Games\\\\SPT'), here: await c(${S(play)}), mine: await c('\\\\\\\\localhost\\\\C$\\\\Windows'), save: await fails(() => post('/api/config', { mainPath: '\\\\\\\\no-such-pc\\\\Games\\\\SPT' })), role: await fails(() => post('/api/role', { role: 'server', path: '\\\\\\\\no-such-pc\\\\Games\\\\SPT' })) };`);
  ok('认出别的电脑上的文件夹，本机的不算', /no-such-pc/.test(share.far) && !share.here && !share.mine, S(share)); ok('不能设为游戏目录或服务器', !!share.save && !!share.role && config().mainPath === play, S(share));

  // 换成只当服务器
  await js(`await post('/api/links', { items: [{ project: 'headless', component: 'server', key: 'Hand' }], id: 7, name: 'Hand Mod', version: '1.0.0' }); await post('/api/saves/backup', { end: 'headless' });`);
  ok('换之前：关联和备份都记在 Fika 端', linkEnds() === 'headless' && backups('headless') === 1 && !backups('main'), `${linkEnds()} ${backups('headless')}`);
  const look = await js(`return await api('/api/role/inspect?path=' + encodeURIComponent(${S(fika)}));`);
  ok('看得出目录里有什么', look.sptVersion === '4.1.5' && !look.problem && look.fika != null && look.headless != null, S(look));
  ok('没有服务端的目录会说明', !!(await js(`return (await api('/api/role/inspect?path=' + encodeURIComponent(${S(at('empty'))}))).problem;`)));
  const srv = await js(`const done = await setRole('server', ${S(fika)}); go('launch'); await until(() => $$('#scr-launch .seq li').length === 2 && /启动服务器/.test(text('#scr-launch .go'))); await until(() => ADR.list); return { done, steps: $$('#scr-launch .seq li').map(x => x.dataset.key).join(), title: text('#scr-launch .go'), main: D.state.mainPath, head: D.state.headlessPath, mods: D.unified.map(x => x.name), urls: ADR.list.every(x => /^https:\\/\\/[\\d.]+:\\d+$/.test(x.url) && !/127\\.0\\.0\\.1/.test(x.url)), target: D.state.serverTarget?.which };`);
  ok('换成只当服务器', srv.done && srv.steps === 'server,headless' && srv.main === fika && !srv.head && /启动服务器/.test(srv.title), S({ ...srv, urls: undefined }));
  ok('安装清单跟着目录走，别的目录的不动', ids('main') === 'f1,m1' && ids('headless') === 'gone', `主端 ${ids('main')}；Fika 端 ${ids('headless')}`);
  ok('来源关联和档案备份也跟着走', linkEnds() === 'main' && backups('main') === 1 && !backups('headless'), `${linkEnds()} ${backups('main')}`);
  ok('界面上仍然认得关联', await js(`return D.unified.some(x => x.link?.id === 7 && x.link.version === '1.0.0');`)); ok('给朋友的地址写法正确', srv.urls);
  ok('存档算在服务器上', await js(`go('save'); await loadSaves(); return SV.active === 'main' && SV.list.length === 1 && SV.list[0].end === 'main' && SV.list[0].summary.nickname === 'Fika';`));

  // 有程序在运行：用系统自带的 ping 冒充服务端
  const fake = at('Fika', 'SPT_Runtime', 'SPT.Server.exe'); fs.copyFileSync(path.join(process.env.SystemRoot, 'System32', 'PING.EXE'), fake);
  const proc = await start(fake, ['-n', '60', '127.0.0.1'], { stdio: 'ignore' }), over = new Promise(r => proc.on('exit', r));
  try {
    const live = await js(`go('launch'); await until(() => grp('server').running); return { deny: await fails(() => post('/api/role', { role: 'play', path: ${S(play)} })), text: text('#scr-launch .seq') };`);
    ok('认出正在运行的服务端', /运行中/.test(live.text), live.text); ok('运行时不能换用途', /请先停止/.test(live.deny) && config().serverOnly === true, live.deny);
    await js(`$('#scr-launch [data-act=proc][data-t=server][data-a=stop]').click(); const d = await until(() => topDlg()?.box); if (!/停止服务器/.test(d.textContent)) throw new Error('没有先问'); $('[data-act=dlg-ok]', d).click(); await until(() => !grp('server').running);`);
    ok('先问再停止，服务端停下', await Promise.race([over.then(() => true), sleep(5000)]));
  } finally { proc.kill(); }

  // 换回玩游戏
  const back = await js(`const done = await setRole('play', ${S(play)}); return { done, main: D.state.mainPath, head: D.state.headlessPath, side: sideLabel('main'), srv: srvOnly() };`);
  ok('换回玩游戏，服务器目录改作 Fika 端', back.done && back.main === play && back.head === fika && back.side === '主端' && !back.srv, S(back));
  ok('安装清单、关联、备份也回到 Fika 端', ids('main') === 'm1' && ids('headless') === 'f1,gone' && linkEnds() === 'headless' && backups('headless') === 1, `主端 ${ids('main')}；Fika 端 ${ids('headless')}`);
  ok('游戏目录里的文件没有变', fs.readFileSync(at('Fika', 'SPT_Runtime', 'user', 'mods', 'Hand', 'Hand.dll')).equals(dll('hand')) && fs.readFileSync(at('Play', 'BepInEx', 'plugins', 'Demo.dll')).equals(dll('demo')));

  // 自己玩又开服：用 node 冒充服务端并监听端口，再从本机连上去，和 Headless、本机的游戏一样
  const adr = await js(`go('fika'); await until(() => $('#h-adr')?.offsetWidth && ADR.list); return ADR.list.map(x => x.url).join();`);
  ok('自己玩又开服时也有给朋友的地址', adr === '' || adr.split(',').every(x => /^https?:\/\/[\d.]+:\d+$/.test(x)), adr);
  fs.copyFileSync(process.execPath, fake);
  const host = await start(fake, ['-e', "const s = require('net').createServer(() => {}); s.listen(0, '127.0.0.1', () => console.log(s.address().port))"], { stdio: ['ignore', 'pipe', 'ignore'] }), ended = new Promise(r => host.on('exit', r));
  let friend;
  try {
    const listening = await new Promise((r, no) => { host.stdout.once('data', d => r(+d)); setTimeout(() => no(new Error('假服务端没有启动')), 8000); });
    friend = net.connect(listening, '127.0.0.1'); friend.on('error', () => {}); await new Promise(r => friend.once('connect', r));
    const own = await js(`go('launch'); await until(() => grp('server').running); const p = await api('/api/procs'); return { guests: p.guests, ask: stopHurts('all'), text: text('#scr-launch .go') };`);
    ok('本机自己的连接不算朋友', own.guests === false && own.ask === false && !/朋友/.test(own.text), S(own));
    await js(`$('#scr-launch [data-act=proc][data-t=server][data-a=stop]').click(); await until(() => topDlg() || !grp('server').running); if (topDlg()) throw new Error('没有朋友也问了');`);
    ok('没有朋友时直接停止', await Promise.race([ended.then(() => true), sleep(5000)]));
  } finally { friend?.destroy(); host.kill(); }
  // 模组网页
  const mods = (...p) => at('Fika', 'SPT_Runtime', 'user', 'mods', ...p), fx = n => fs.readFileSync(path.join(__dirname, '..', 'src-tauri', 'src', 'fixtures', n)), web = await freePort();
  put(mods('DemoPages', 'Demo.dll'), fx('pages-41.dll')); put(mods('OldPages', 'Old.dll'), fx('pages-40.dll')); put(at('Fika', 'SPT_Runtime', 'SPT_Data', 'configs', 'http.json'), S({ ip: '0.0.0.0', port: web }));
  const seenPages = `({ on: MP.ready, off: $$('.mpg .btn').filter(b => b.disabled).length, rows: $$('.mpg li').map(x => x.querySelector('b').textContent + '=' + x.querySelector('small').textContent) })`, url = p => `127.0.0.1:${web}${p}`;
  const idle = await js(`await refreshMods(); go('mods'); await new Promise(r => setTimeout(r, 200)); go('launch'); await until(() => $$('.mpg li').length === 2); return ${seenPages};`);
  ok('没启动时从模组文件里读出网页，不能打开', !idle.on && idle.off === 2 && S(idle.rows) === S(['DemoPages=https://' + url('/demopages'), 'OldPages=https://' + url('/oldpages')]), S(idle));
  for (const [name, list, want] of [
    ['4.1：以服务端给的列表为准，对得上是哪个模组', [{ name: 'Demo by Someone', homePage: '/demopages', description: 'Configure Demo' }, { name: 'Bad', homePage: '//evil.example', description: null }], ['DemoPages=http://' + url('/demopages')]],
    ['4.0：没有列表时用模组文件里读到的', null, ['DemoPages=http://' + url('/demopages'), 'OldPages=http://' + url('/oldpages')]],
  ]) {
    const srvp = await start(fake, ['-e', FAKE(list), String(web)], { stdio: ['ignore', 'pipe', 'ignore'] }), quit = new Promise(r => srvp.on('exit', r));
    try {
      await new Promise((r, no) => { srvp.stdout.once('data', r); setTimeout(() => no(new Error('假服务端没有启动')), 8000); });
      const live = await js(`await until(() => grp('server').running && MP.ready && !$$('.mpg .btn').some(b => b.disabled)); return ${seenPages};`); ok(name, S(live.rows) === S(want), S(live));
    } finally { srvp.kill(); await quit; }
    ok('停止后又不能打开', (await js(`await until(() => !grp('server').running && $$('.mpg .btn').every(b => b.disabled)); return ${seenPages};`)).off > 0);
  }
  const errors = await js(`return LOGS.filter(l => l.c === 'err').map(l => l.m).join('\\n');`); ok('没有意外的错误日志', !errors.split('\n').filter(l => l && !/连不上/.test(l)).length, errors);
}

(async () => {
  if (!fs.existsSync(exe)) throw new Error('找不到程序：' + exe + '。先运行 npm run build:debug -- --no-bundle');
  spt('Play', false); spt('Fika', true); fs.mkdirSync(at('empty'));
  put(at('data', 'config.json'), S({ mainPath: at('Play'), headlessPath: at('Fika'), archiveDir: at('downloads'), downloadProxy: 'direct' })); fs.mkdirSync(at('downloads'));
  manifest('main', 'm1', at('Play')); manifest('headless', 'f1', at('Fika')); manifest('headless', 'gone', 'X:\\Old');
  const far = await servers(), web = http.createServer((q, r) => { r.writeHead(200, { 'Content-Type': 'application/json' }); r.end('{"success":true,"data":[],"meta":{"current_page":1,"last_page":1}}'); });
  await new Promise(r => web.listen(0, '127.0.0.1', r));
  const port = 20000 + Math.floor(Math.random() * 20000), base = `http://127.0.0.1:${web.address().port}`;
  const app = spawn(exe, [], { stdio: 'ignore', env: { ...process.env, SPT_MM_DATA_DIR: at('data'), SPT_MM_FORGE_BASE: base, SPT_MM_GITHUB_BASE: base, WEBVIEW2_USER_DATA_FOLDER: at('webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` } });
  try { await run(await connect(port), far); }
  catch (e) { ok('流程走完', false, e.message); }
  finally {
    // 只结束自己启动的这个进程和它的网页子进程
    try { execFileSync('taskkill', ['/PID', String(app.pid), '/T', '/F'], { stdio: 'ignore' }); } catch { /* 已经退出 */ }
    far.close(); web.close(); web.closeAllConnections(); await sleep(800);
    try { fs.rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 }); } catch (e) { console.log('临时目录没删干净：' + root + '（' + e.code + '）'); }
  }
  const bad = results.filter(x => !x).length;
  console.log(bad ? `有 ${bad} 项没通过` : `全部 ${results.length} 项通过`);
  process.exit(bad ? 1 : 0);
})().catch(e => { console.error(e.message); process.exit(1); });
