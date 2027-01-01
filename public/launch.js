'use strict';
/* 启动页与侧栏运行状态：进程轮询、一键启动（服务端 → Headless → 启动器）、单独启停、暂停恢复、旧服务端占用、建议处理 */
const PS = { p: null, busy: false, polling: false, failed: false, seen: new Set() };
const LN = { seq: 0, own: 0, running: false, step: '', fail: '', stopping: false, addr: '', relShown: false, farBad: false };
const PSTAT = { stopped: '未运行', running: '运行中', paused: '已暂停', mixed: '部分暂停' };
const STEPS = ['server', 'headless', 'launcher', 'game'];
const grp = k => PS.p?.groups?.[k] || { status: 'stopped', running: false, count: 0, pausedCount: 0, processes: [] };
const serverLabel = () => farOn() ? '服务端' : PS.p?.serverTarget?.label || D.state?.serverTarget?.label || '服务端';
const stepName = k => ({ server: serverLabel(), headless: 'Headless', launcher: '启动器', game: '游戏' })[k];
/** 步骤名。「Fika 端服务端」只有「服务端」三个字和导航栏里的对应，前半截留在原处 */
const stepHtml = k => { const n = stepName(k), i = k === 'server' ? Math.max(0, n.lastIndexOf('服务端')) : 0; return `${esc(n.slice(0, i))}<span class="fxn">${esc(n.slice(i))}</span>`; };
const anyRunning = () => !!PS.p && ['server', 'headless', 'launcher', 'game'].some(k => grp(k).running);
/** Fika 端的服务端、Headless 还在运行。目录清掉或换掉以后，管理器就认不出它们，也停不掉了 */
const fkLive = () => hasFika() && !!PS.p && !!(PS.p.headlessServer || PS.p.headlessManager || PS.p.headlessGame);
const headlessOn = () => (srvOnly() ? hasHl() : hasFika() && !farOn()) && !!D.state?.headlessEnabled;
/** 启动页和导航栏列哪几步 */
const stepKeys = () => srvOnly() ? ['server', ...(hasHl() ? ['headless'] : [])] : farOn() ? ['server', 'launcher', 'game'] : STEPS.filter(k => k !== 'headless' || hasFika());
/** 某一步的运行情况。服务端在别的电脑上时，看的是连没连上，不是本机的进程 */
const FARST = { ok: '已连接', wait: '连接中', bad: '连不上' };
const stepGrp = k => farOn() && k === 'server' ? { status: 'stopped', running: FAR.conn === 'ok', count: 0, pausedCount: 0, processes: [] } : grp(k);
/** 该启动的都启动了：按钮换成「停止全部」 */
const allUp = () => { const on = k => stepGrp(k).running; return farOn() ? on('launcher') || on('game') : srvOnly() ? on('server') && (!headlessOn() || on('headless')) : on('server') && (on('launcher') || on('game')); };

function renderProcs(p) {
  const was = anyRunning(), served = grp('server').running, live = fkLive(), busy = svBusy();
  PS.p = p;
  // 服务端关掉时才把进度写完：重新看一遍两端谁更新
  if (served && !grp('server').running && SV.st) setTimeout(() => loadSaves(true, U.page !== 'save'), 800);
  if (was !== anyRunning()) rerender('mods', 'updates', 'spt', 'sptdlg');
  if (was !== anyRunning() || live !== fkLive() || busy !== svBusy()) rerender('savedlg', 'save'); // 开着的窗口里「先停止服务端」跟着变
  for (const e of p.events || []) if (!PS.seen.has(e.id)) { PS.seen.add(e.id); log(e.message, e.type); syNews(e); }
  watchRecords(p.recordsRev); watchSaves(p.savesRev);
  watchFar(); watchPages();
  rerender('launch', 'shell');
}
async function pollProcs() {
  if (PS.polling) return;
  PS.polling = true;
  try {
    renderProcs(await api('/api/procs'));
    if (PS.failed) { PS.failed = false; log('进程检测已恢复', 'ok'); }
  } catch (e) {
    if (!PS.failed) { PS.failed = true; log('进程检测失败：' + e.message, 'err'); }
    PS.err = e.message; rerender('launch', 'shell');
  } finally { PS.polling = false; }
}
setInterval(pollProcs, 3000);

/** 停止、暂停或恢复程序。返回空字符串表示成功，否则是原因 */
async function control(target, action) {
  if (PS.busy) return '正在处理另一个启停操作，等它完成再试';
  if (action !== 'resume') { LN.seq++; if (LN.running) LN.step = ''; }
  PS.busy = true; LN.stopping = action === 'stop' && (target === 'all' || target === 'session'); rerender('launch', 'shell');
  const what = { all: '全部程序', session: '游戏和服务组件', server: serverLabel(), inactiveServer: '旧服务端', headless: 'Headless', launcher: '启动器', game: '游戏' }[target] || target;
  try {
    const r = await post('/api/procs/control', { target, action });
    if (r.state) renderProcs(r.state);
    log(`已${{ pause: '暂停', resume: '恢复', stop: '停止' }[action]}${what}`, 'ok');
    if (target === 'inactiveServer' && action === 'stop') toast('旧服务端已停止，可以启动了');
    return '';
  } catch (e) { log(`${{ pause: '暂停', resume: '恢复', stop: '停止' }[action]}${what}失败：${e.message}`, 'err'); return e.message; }
  finally { PS.busy = false; LN.stopping = false; await pollProcs(); }
}
async function launchOne(target, label) {
  try {
    const r = await post('/api/launch', { target });
    log((r.alreadyRunning ? '已在运行 ' : '已启动 ') + label, 'ok');
    if (r.prefsRestored) log(hasFika() ? '已恢复画面设置快照（撤销 Headless 端对全屏 / 分辨率的修改）' : '已按设置应用主端显示模式', 'ok');
    await pollProcs();
    return true;
  } catch (e) { LN.why = e.message; log(`启动${label}失败：${e.message}`, 'err'); return false; }
}
/** 有别的电脑正连着这台电脑上的服务端 */
const guests = () => !!PS.p?.guests && !farOn();
/** 自己玩又开服：有 Fika 服务端，朋友就能连进来 */
const hosting = () => !srvOnly() && !farOn() && !!(PS.p?.serverTarget || D.state?.serverTarget)?.isFika;
/** 停止以后会不会影响别人。只当服务器时总是先问；自己也在玩时，有朋友连着才问 */
const stopHurts = k => grp(k === 'all' ? 'server' : k).running && (srvOnly() || (guests() && ['all', 'server', 'headless'].includes(k)));
async function stopAll() {
  if (stopHurts('all') && !await askStop('all')) return '已取消';
  FAR.conn = '';
  return control('all', 'stop');
}
const askStop = k => ask(!srvOnly() ? (n => ({ title: `停止${n}？`, text: '有朋友连着。' + (k === 'headless' ? '由它主持的对局会中断，没打完的那一局可能不会保存。服务端继续运行。' : '停止以后他们会断开，没打完的那一局可能不会保存。'), ok: `停止${n}`, danger: true }))({ headless: ' Headless', server: '服务端' }[k] || '全部') : k === 'headless' ? { title: '停止 Headless？', text: '由它主持的对局会中断，没打完的那一局可能不会保存。服务端继续运行。', ok: '停止 Headless', danger: true } : { title: '停止服务器？', text: '正在玩的人会断开连接，没打完的那一局可能不会保存。', ok: '停止服务器', danger: true });
/** 正在更新模组时不启动程序，免得加载到只换了一半的文件 */
function updatingNow() {
  if (verBusy()) { toast('正在更新 SPT 或模组，做完再启动', { k: 'warn', act: '查看', run: () => verOpen(VP.see ? VP.on : '') }); return true; }
  if (!UP.run) return false;
  toast('正在更新模组，更新完再启动', { k: 'warn', act: '查看', run: () => openUpdates('new') });
  return true;
}
/**
 * 一键启动：服务端 → 等待就绪 → Headless（勾选时）→ 启动器。任何一步失败或被中断都会停下；全部完成时返回 true。
 * 只当服务器时没有启动器这一步；服务端在别的电脑上时，第一步换成连接它
 */
async function launchAll() {
  if (!hasMain() || LN.running || PS.busy || updatingNow()) return;
  const far = farOn();
  if (far && !farAddr()) { toast('先填服务器的地址', { k: 'warn', act: '去填写', run: () => go('fika') }); return; }
  const seq = ++LN.seq, cancelled = () => seq !== LN.seq;
  LN.own = seq; LN.running = true; LN.fail = ''; LN.farBad = false; LN.step = 'check'; rerender('launch', 'shell');
  try {
    if (!await syGate(cancelled) || cancelled()) return;
    const procs = await api('/api/procs');
    renderProcs(procs);
    if (cancelled()) return;
    if (procs.groups.session.pausedCount) { log('有组件处于暂停状态（可能被外部工具挂起），先恢复或停止后再启动。', 'warn'); toast('有程序被暂停了，先恢复或停止它', { k: 'warn' }); return; }
    if (procs.serverTarget?.error) throw new Error(procs.serverTarget.error);
    LN.step = 'server'; rerender('launch', 'shell');
    if (far) {
      const why = await farConnect();
      if (cancelled()) return;
      if (why) { LN.fail = why; LN.farBad = true; return; }
    } else {
      if (!grp('server').running) { if (!await launchOne('server', procs.serverTarget.label)) { LN.fail = '服务端没有启动'; return; } }
      if (cancelled()) return;
      log('等待服务器加载完成…');
      let ready = false;
      for (let i = 0; i < 60; i++) {
        if (cancelled()) return;
        const r = await api('/api/server-ready');
        if (cancelled()) return;
        if (r.ready) { ready = true; LN.addr = r.address || ''; log('服务器加载完成（' + r.address + '）', 'ok'); break; }
        if (r.failed) throw new Error(r.error);
        if (i % 5 === 4) log('仍在等待服务器加载…');
        await sleep(3000);
      }
      if (!ready) throw new Error('等待服务器超时（3 分钟），请检查服务端日志');
    }
    if (cancelled()) return;
    if (headlessOn() && !grp('headless').running) {
      LN.step = 'headless'; rerender('launch', 'shell');
      if (!await launchOne('headless', 'Headless')) { LN.fail = 'Headless 没有启动'; return; }
    }
    if (cancelled()) return;
    if (srvOnly()) { const a = ADR.list?.[0]; log('服务器已经开好' + (a ? `，朋友可以连 ${a.url}` : ''), 'ok'); toast('服务器已经开好'); return true; }
    LN.step = 'launcher'; rerender('launch', 'shell');
    if (!grp('launcher').running && !await launchOne('launcher', '主端启动器')) { LN.fail = '启动器没有打开'; return; }
    if (!cancelled()) { log('启动完成，请在启动器中进入游戏。', 'ok'); toast('启动完成，在启动器里点「开始」进入游戏'); return true; }
  } catch (e) {
    if (!cancelled()) { LN.fail = e.message; log('一键启动失败：' + e.message, 'err'); }
  } finally {
    if (LN.own === seq) { LN.running = false; LN.step = ''; } // 中断以后又点了启动的，状态归后来那一次
    await pollProcs();
    rerender('launch', 'shell');
  }
}
async function startOne(k) {
  if (PS.busy || LN.running || updatingNow()) return;
  PS.busy = true; LN.single = k; rerender('launch', 'shell');
  try { if (k !== 'server' || await syGate()) await launchOne(k, stepName(k)); } finally { PS.busy = false; LN.single = ''; await pollProcs(); }
}
on('launch-all', () => launchAll());
on('launch-cancel', () => { LN.seq++; LN.running = false; LN.step = ''; log('已中断一键启动，已经启动的程序保持运行', 'warn'); rerender('launch', 'shell'); });
on('stop-all', stopAll);
on('proc', async el => { const { t, a } = el.dataset; if (a === 'stop' && stopHurts(t) && !await askStop(t)) return; control(t, a); });
on('start-one', el => startOne(el.dataset.t));
on('hl-toggle', async el => {
  const next = el.getAttribute('aria-checked') !== 'true';
  el.setAttribute('aria-checked', String(next)); // 先滑过去，保存失败时 loadState 会改回来
  await saveConfig({ headlessEnabled: next }, next ? '已勾选同时启动 Headless：服务端就绪后自动启动 Headless' : '已取消同时启动 Headless：只启动服务端和启动器，Fika 服务端的选择不受影响');
});
on('launch-help', () => openDlg({
  render: () => `${dlgHead('启动与停止说明')}<div class="db"><ul class="tips">
    <li>${farOn() ? `服务端在 <span class="mono">${esc(farAddr() || '别的电脑')}</span>，这台电脑只打开启动器和游戏。启动器里的服务器地址要和它一样。要改回来，到「联机」页选「这台电脑」。` : srvOnly() ? `这台电脑只当服务器，不启动游戏。服务器目录：<span class="mono">${esc(D.state.mainPath)}</span>` : esc(PS.p?.serverTarget?.which === 'headless' ? '检测到 Fika：服务端从 Fika 端启动，主端只运行启动器和游戏。' : PS.p?.serverTarget?.isFika ? '主端装有 Fika，且没有单独的 Fika 端：使用主端的服务端。' : '没有检测到 Fika：使用主端自带的服务端。')}${!farOn() && !srvOnly() && PS.p?.serverTarget?.path ? `服务端目录：<span class="mono">${esc(PS.p.serverTarget.path)}</span>` : ''}</li>
    <li>${farOn() ? '先连服务器，连上以后才打开启动器。连不上时会停下，并说明原因。' : `一键启动按 服务端 → Headless${srvOnly() ? '' : ' → 启动器'} 的顺序进行，服务端就绪后才继续，最长等待 3 分钟。已经在运行的部分会跳过。`}</li>
    ${farOn() ? '' : `<li>打开「同时启动 Headless」时才会启动 Headless；关闭后只启动服务端${srvOnly() ? '' : '和启动器'}。这个选项会保存。</li>`}
    <li>停止时先请求程序正常退出，没有响应的会被结束；对局中停止可能丢失没有结算的进度。</li>
    ${farOn() ? '<li>停止时只关闭这台电脑上的启动器和游戏，那台电脑上的服务端不受影响。</li>' : srvOnly() ? '' : `<li>游戏退出后是否自动停止 Headless，在「联机」页设置；有朋友连着时，会等他们离开再停止。当前服务端始终保持运行。</li>
    <li>两个目录的服务端用的是同一个端口：换了服务端来源后，要先停止旧的才能启动新的。</li>`}<li>有些模组带自己的设置网页。服务端就绪后，在启动页的「模组网页」里打开；停止服务端以后就打不开了。</li></ul></div>
    <footer class="df"><span class="end"><button type="button" class="btn pri" data-act="dlg-x" data-af>知道了</button></span></footer>`,
}));

// ---------------- 建议处理：跨系列还在启用的模组、SPT 新版本 ----------------
let relTip = false;
async function loadReleasesForTip() {
  if (relTip || D.releases?.length || !hasMain()) return;
  relTip = true;
  try { const r = await api('/api/spt/releases'); D.releases = r.releases || []; resumeWait(); rerender('launch', 'set', 'setup', 'spt', 'shell'); } catch { /* 下次打开页面再读 */ }
  finally { relTip = false; }
}
function todoItems() {
  const list = [], ups = UP.run ? [] : upView().news;
  if (ups.length) list.push({ w: false, key: 'upd', n: `${ups.length} 个模组可以更新`, d: ups.slice(0, 3).map(r => `${r.name} ${r.to}`).join('、') + (ups.length > 3 ? ' 等' : ''), a: '查看', act: 'data-act="up-open" data-tab="new"' });
  for (const it of D.unified) {
    if (!it.anyInstalled || it.protected) continue;
    const c = modCompatOf(it);
    if (!c) continue;
    for (const end of ['main', 'headless']) {
      if (end === 'headless' && !hasFika()) continue;
      const st = endState(it, end);
      if (st !== 'true' && st !== 'mixed') continue;
      if (compatLevel(c, targetFamily(end)) !== 'other') continue;
      const busy = MODQ.ops.some(o => o.item === it.id && o.end === end);
      list.push({ w: true, key: 'x:' + it.id + end, n: `${it.name} 只适配 SPT ${compatShort(c).t}`, d: `${hasFika() ? sideLabel(end) + '，' : ''}和当前的 ${targetVer(end)} 不是同一系列，进游戏后可能报错。`, a: '关闭它', act: `data-act="todo-off" data-id="${esc(it.id)}" data-end="${end}"`, busy });
    }
  }
  const ver = verTodo();
  list.push(...ver.filter(x => !x.top));
  const old = saveTodo();
  if (old) list.unshift(old);
  const lag = syncTodo();
  if (lag) list.unshift(lag);
  list.unshift(...ver.filter(x => x.top));
  if (!farOn() && !srvOnly() && RC.remote && store.get('spt-mm.farNo', '') !== RC.remote) list.unshift({ w: false, icon: 'users', key: 'far-tip', n: `上次连的是 ${RC.remote} 的服务端`, d: '服务端在别的电脑上时，这里不用再启动本机的服务端。', a: '以后直接连它', act: 'data-act="far-use"' });
  return list;
}
on('todo-off', el => { const it = D.unified.find(x => x.id === el.dataset.id); if (it) flipEnd(it, el.dataset.end, false); });
on('todo-x', el => muteSpt(el.dataset.v));

// ---------------- 启动页 ----------------
R.launch = function renderLaunch() {
  const el = $('#scr-launch');
  if (!D.state) { morph(el, `<header class="head"><h1>启动</h1></header><div class="view"><div class="empty" style="padding-top:120px"><span class="spin"></span>正在读取…</div></div>`); return; }
  if (!hasMain()) {
    morph(el, `<header class="head"><h1>启动</h1></header><div class="view"><div class="empty" style="padding-top:110px"><b style="font-size:22px">还没有 SPT</b><p>设置好装有 SPT 的游戏目录，就能在这里启动游戏、管理模组。</p><div class="row" style="justify-content:center"><button type="button" class="btn pri" data-act="go" data-go="setup">安装 SPT</button><button type="button" class="btn" data-act="setup-have">我已经装好了</button></div><p style="margin-top:26px">这台电脑只用来给大家开服务器，不在上面玩？ <button type="button" class="lnk" data-act="srv-pick">设为服务器…</button></p></div></div>`);
    return;
  }
  const F = hasFika(), S = srvOnly(), far = farOn(), fa = farAddr(), hl = S ? hasHl() : F && !far, st = PS.p?.serverTarget || D.state.serverTarget || {};
  // 服务端在别的电脑上时，本机的服务端用不到，也不占用它的端口
  const g = stepGrp, run = far ? g('launcher').running || g('game').running : anyRunning(), inact = far ? { count: 0, processes: [] } : grp('inactiveServer');
  const stray = far && (grp('server').count || grp('inactiveServer').count), adr = ADR.list?.[0]?.url || '';
  const paused = ['server', 'headless', 'launcher', 'game'].some(k => g(k).pausedCount);
  const busyK = LN.running ? LN.step : LN.single || '';
  const cur = STEPS.indexOf(busyK);
  const ver = detected('main')?.sptVersion || '';
  const from = st.which === 'headless' ? ' Fika 端' : '主端';
  const hlStops = D.state.headlessOnGameExit !== 'none';
  let title, text;
  if (LN.farBad && !LN.running) [title, text] = ['连不上服务器', LN.fail];
  else if (LN.fail && !LN.running) [title, text] = [/超时/.test(LN.fail) ? '服务端没有启动成功' : '没有启动成功', LN.fail + (/超时/.test(LN.fail) ? '' : '。') + '日志里通常能看到原因。'];
  else if (inact.count) [title, text] = ['先停止旧的服务端', '另一个目录的服务端还在运行，两边用同一个端口。停止以后就可以正常启动。'];
  else if (st.error) [title, text] = ['服务端设置有问题', st.error];
  else if (LN.stopping) [title, text] = ['正在停止', '先请求程序正常退出，没有响应的会被结束。'];
  else if (paused) [title, text] = ['有程序被暂停了', '可能是被外部工具挂起的。恢复或停止后再启动。'];
  else if (busyK === 'check') [title, text] = ['正在检查运行状态', '马上开始。'];
  else if (busyK === 'server' && far) [title, text] = ['正在连接服务器', `连上 ${fa} 以后会打开启动器。`];
  else if (busyK === 'server') [title, text] = ['正在启动服务端', S ? (headlessOn() && LN.running ? '就绪以后会接着启动 Headless，最长等待 3 分钟。' : '就绪以后朋友就能连进来，最长等待 3 分钟。') : '就绪以后会自动继续，最长等待 3 分钟。'];
  else if (busyK === 'headless') [title, text] = ['正在启动 Headless', S ? '服务端已就绪。Headless 启动以后，对局由这台电脑主持。' : '服务端已就绪。Headless 启动后会打开启动器。'];
  else if (busyK === 'launcher') [title, text] = ['正在打开启动器', '打开后在启动器里点「开始」进入游戏。'];
  else if (g('game').running && guests()) [title, text] = ['游戏运行中', g('headless').running ? (hlStops ? '有朋友连着。你退出游戏后 Headless 会继续运行，等他们离开再停止。' : '有朋友连着。你退出游戏后，服务端和 Headless 继续运行。') : '有朋友连着。这一局由你主持的话，等他们先离开再退出。'];
  else if (g('game').running) [title, text] = ['游戏运行中', '退出游戏后会自动保存画面设置' + (headlessOn() && D.state.headlessOnGameExit !== 'none' ? '，并停止 Headless。' : '。')];
  else if (g('launcher').running) [title, text] = ['启动器已打开', '在启动器里点「开始」进入游戏。' + (far ? `启动器里的服务器地址要和 ${fa} 一样。` : '')];
  else if (!S && guests()) [title, text] = ['朋友还连着', !g('headless').running ? '服务端继续运行，停止前会先问你。' : hlStops ? '服务端和 Headless 继续运行。朋友都离开以后，Headless 会自动停止。' : '服务端和 Headless 继续运行，停止前会先问你。'];
  else if (far) [title, text] = ['可以启动', fa ? `服务端在 ${fa}，这台电脑只打开启动器和游戏。` : '先到「联机」页填好服务器的地址。'];
  else if (S && allUp()) [title, text] = ['服务器正在运行', adr ? `朋友在启动器里填 ${adr} 就能连进来。` : '朋友可以连进来了，地址在「联机」页。'];
  else if (S && !g('server').running) [title, text] = ['可以启动', `${ver ? 'SPT ' + ver + '，' : ''}${hl ? '服务端和 Headless 都' : '只有服务端'}在这台电脑上运行。`];
  else if (g('server').running) [title, text] = ['服务端正在运行', '继续启动会跳过已经在运行的部分。'];
  else [title, text] = ['可以启动', `${ver ? 'SPT ' + ver + '，' : ''}服务端从${from}运行，就绪后自动继续。`];
  if (PS.err && PS.failed) text += `（进程检测失败：${PS.err}）`;
  const showStop = !LN.running && run && !LN.fail && allUp();
  const goT = LN.farBad ? '重新连接' : LN.fail ? '重新启动' : run ? '继续启动' : S ? '启动服务器' : '启动游戏';
  const goOff = PS.busy || LN.running || !!inact.count || !!st.error || paused || (far && !fa);
  const pids = k => g(k).processes.map(x => x.pid).join('、');
  const sub = {
    server: far ? fa || '还没有填地址' : g('server').running ? [(S && adr.replace(/^https?:\/\//, '')) || LN.addr, pids('server') && 'PID ' + pids('server')].filter(Boolean).join(' · ') : S ? D.state.mainPath : (st.which === 'headless' ? 'Fika 端目录' : '主端目录'),
    headless: g('headless').running ? 'PID ' + pids('headless') : S ? '对局由它主持' : 'Fika 端目录',
    launcher: g('launcher').running ? 'PID ' + pids('launcher') : '主端目录',
    game: g('game').running ? 'PID ' + pids('game') : '在启动器里点「开始」进入',
  };
  const steps = stepKeys().map((k, i, ks) => {
    const gk = g(k), on = gk.running && !gk.pausedCount, pz = gk.pausedCount > 0, bz = busyK === k;
    const skip = k === 'headless' && !headlessOn() && !gk.running;
    const waits = cur >= 0 && STEPS.indexOf(k) > cur && !gk.running && !skip;
    const failed = LN.fail && !LN.running && k === 'server' && !gk.running;
    const c = failed ? 'fail' : skip ? 'skip' : pz ? 'busy' : on ? 'on' : bz ? 'busy' : '';
    const stT = far && k === 'server' ? (failed ? '连不上' : bz ? '连接中' : FARST[FAR.conn] || '还没有连接') : failed ? '没有启动成功' : skip ? '已跳过' : pz ? PSTAT[gk.status] : bz ? '正在启动' : waits ? '等待' + stepName(ks[i - 1] || 'server') : PSTAT[gk.status] || '未运行';
    const canStart = !(far && k === 'server') && !gk.running && k !== 'game' && !skip && !waits && !LN.running && !PS.busy && !inact.count && !(k === 'server' && st.error);
    const btns = (canStart ? `<button type="button" class="icb" data-act="start-one" data-t="${k}" aria-label="只启动${esc(stepName(k))}" title="只启动${esc(stepName(k))}">${ic('play')}</button>` : '')
      + (pz ? `<button type="button" class="icb" data-act="proc" data-t="${k}" data-a="resume" aria-label="恢复${esc(stepName(k))}" title="恢复${esc(stepName(k))}"${attr('disabled', PS.busy)}>${ic('play')}</button>` : '')
      + (gk.count ? `<button type="button" class="icb" data-act="proc" data-t="${k}" data-a="stop" aria-label="停止${esc(stepName(k))}" title="停止${esc(stepName(k))}"${attr('disabled', PS.busy)}>${ic('stop')}</button>` : '');
    return `<li class="${c}" data-key="${k}"><span class="n" aria-hidden="true">${i + 1}</span><b>${stepHtml(k)}</b><span class="bt">${btns}</span><small>${esc(sub[k])}</small><span class="sta">${bz || (k === 'server' && LN.stopping) ? '<span class="spin"></span>' : ''}<span class="fxs">${esc(stTForA11y(stT))}</span></span></li>`;
  }).join('');
  const hlInstalled = hasHl();
  const hlDis = !hl || (!hlInstalled && !D.state.headlessEnabled);
  const hlTip = !hl ? '' : !hlInstalled ? 'Fika 端没有检测到 Headless，先在「联机」页安装' : D.state.headlessEnabled ? '服务端就绪后自动启动 Headless 客户端' : S ? '只启动服务端' : '只启动服务端和启动器';
  const td = todoItems();
  const recents = recentInstalls(3);
  const cnt = (w, side) => { const mc = modsAt(w); const l = mc ? mc[side] || [] : []; return `<button type="button" class="lnk" data-act="go-mods-end" data-end="${w}"><span class="num">${l.filter(m => m.enabled).length} / ${l.length}</span> 启用</button>`; };
  const d = { m: detected('main'), f: detected('headless') };
  const fikaCell = x => !x ? '<span class="dim">目录无效</span>' : x.isFika ? `已安装${x.isHeadless ? '，含 Headless' : ''}` : '<span class="dim">未安装</span>';
  morph(el, `<header class="head"><h1>启动</h1><div class="end"><button type="button" class="btn gho" data-act="launch-help">启动与停止说明</button></div></header>
  <div class="view">
  ${inact.count ? `<section class="note" role="alert" style="margin-bottom:22px">${ic('warn')}<div><b>另一个目录的旧服务端还在运行</b><p>${esc(inact.processes.map(x => `${x.side === 'main' ? '主端' : 'Fika 端'} · PID ${x.pid}`).join('、'))}。两边用同一个端口，要先停止旧的才能启动当前的服务端。</p></div><button type="button" class="btn" data-act="proc" data-t="inactiveServer" data-a="stop"${attr('disabled', PS.busy)}>停止旧服务端</button></section>` : ''}
  ${stray ? `<section class="note" role="alert" style="margin-bottom:22px">${ic('warn')}<div><b>这台电脑上还开着一个服务端</b><p>现在连的是${fa ? ' ' + esc(fa) : '别的电脑'}，用不到它。</p></div><button type="button" class="btn" data-act="proc" data-t="${grp('server').count ? 'server' : 'inactiveServer'}" data-a="stop"${attr('disabled', PS.busy)}>停止它</button></section>` : ''}
  ${st.error && !inact.count ? `<section class="note bad" role="alert" style="margin-bottom:22px">${ic('warn')}<div><b>服务端从哪里启动还没确定</b><p>${esc(st.error)}</p></div><button type="button" class="btn" data-act="go" data-go="set">检查目录</button></section>` : ''}
  ${PS.p?.monitorError ? `<section class="note" style="margin-bottom:22px">${ic('warn')}<div><b>自动处理出了问题</b><p>${esc(PS.p.monitorError)}</p></div><button type="button" class="btn" data-act="log-open">查看日志</button></section>` : ''}
  <section class="go"><div role="status"><h2>${esc(title)}</h2><p>${esc(text)}</p></div>
  <div class="acts">${LN.fail && !LN.running ? '<span class="row" style="gap:8px"><button type="button" class="btn" data-act="log-open">查看日志</button>' + (LN.farBad ? '<button type="button" class="btn" data-act="go" data-go="fika">更改地址…</button>' : '<button type="button" class="btn" data-act="report" data-cat="startup">上报问题</button>') + '</span>' : ''}
  ${hl ? `<label class="lbl" title="${esc(hlTip)}">${sw(String(!!D.state.headlessEnabled), 'hl-toggle', '同时启动 Headless', '', { dis: hlDis || LN.running })}同时启动 Headless</label>` : ''}
  ${LN.running ? `<button type="button" class="btn gho" data-act="launch-cancel">中断</button>` : ''}
  ${showStop ? `<button type="button" class="btn xl fxb" data-act="stop-all"${attr('disabled', PS.busy)}><span class="fxl">${ic('stop')}停止全部</span></button>` : `<button type="button" class="btn pri xl fxb" data-act="launch-all"${attr('disabled', goOff)}><span class="fxl">${LN.running ? '<span class="spin on"></span>' : ic('play')}${S ? hold(LN.running ? '正在启动' : goT, ['启动服务器']) : LN.running ? (far && busyK !== 'launcher' ? '正在连接' : '正在启动') : goT}</span></button>`}</div></section>
  <ol class="seq pan" aria-label="启动顺序">${steps}</ol>
  <div class="two">
  ${recPanel()}
  <div class="stk3">${pagesPanel()}<section aria-labelledby="h-ends"><div class="sec"><h2 id="h-ends">${S ? '服务器目录' : '游戏目录'}</h2><button type="button" class="lnk end" data-act="go" data-go="set">更改</button></div>
  <div class="pan tw"><table class="t kv"><thead><tr><th scope="col" style="width:26%"><br></th><th scope="col" style="width:37%">${sideLabel('main')}</th>${F ? '<th scope="col" style="width:37%">Fika 端</th>' : ''}</tr></thead><tbody>
  <tr><th scope="row">位置</th><td><span class="mono wrap">${esc(D.state.mainPath)}</span></td>${F ? `<td><span class="mono wrap">${esc(D.state.headlessPath)}</span></td>` : ''}</tr>
  <tr><th scope="row">SPT 版本</th><td>${d.m ? `<span class="num">${esc(d.m.sptVersion || '未识别')}</span> ${buildTag(d.m)}` : '<span class="bad">目录无效</span>'}</td>${F ? `<td>${d.f ? `<span class="num">${esc(d.f.sptVersion || '未识别')}</span> ${buildTag(d.f)}` : '<span class="bad">目录无效</span>'}</td>` : ''}</tr>
  <tr><th scope="row">Fika</th><td>${fikaCell(d.m)}</td>${F ? `<td>${fikaCell(d.f)}</td>` : ''}</tr>
  <tr><th scope="row">服务端模组</th><td>${cnt('main', 'server')}</td>${F ? `<td>${cnt('headless', 'server')}</td>` : ''}</tr>
  ${S && !hl ? '' : `<tr><th scope="row">客户端模组</th><td>${cnt('main', 'client')}</td>${F ? `<td>${cnt('headless', 'client')}</td>` : ''}</tr>`}
  </tbody></table></div></section>
  <section aria-labelledby="h-todo"><div class="sec"><h2 id="h-todo">建议处理</h2><span class="dim">不影响启动</span></div>
  <ul class="pan todo">${td.length ? td.map(x => `<li data-key="${esc(x.key)}"><span class="${x.w ? 'warn' : 'dim'}" style="display:grid">${ic(x.w ? 'warn' : x.icon || 'download')}</span><div><b>${esc(x.n)}</b><small>${esc(x.d)}</small></div><span class="row" style="gap:4px;flex-wrap:nowrap"><button type="button" class="btn sm" ${x.act}${attr('disabled', x.busy)}>${x.busy ? '<span class="spin"></span>' : ''}${esc(x.a)}</button>${x.x ? `<button type="button" class="icb bare" ${x.x} aria-label="${x.xt || '不再提示'}" title="${x.xt || '不再提示'}">${ic('x')}</button>` : ''}</span></li>`).join('') : `<li><span class="ok" style="display:grid">${ic('chk')}</span><span class="dim">没有需要处理的事项</span></li>`}</ul></section>
  <section aria-labelledby="h-rec"><div class="sec"><h2 id="h-rec">最近安装</h2><button type="button" class="lnk end" data-act="go-his">全部记录</button></div>
  ${recents.length ? `<div class="pan tw"><table class="t rec"><tbody>${recents.map(h => `<tr data-key="${esc(h.key)}"><th scope="row" style="width:46%"><span class="nm"><b>${esc(h.n)}</b><span class="num">${esc(h.v)}</span></span></th><td style="width:32%" class="dim">${esc(h.e)}</td><td class="r num dim" style="width:22%">${esc(h.t)}</td></tr>`).join('')}</tbody></table></div>` : '<div class="pan"><p class="dim" style="padding:14px 16px">还没有通过管理器安装的模组。</p></div>'}</section></div></div></div>`);
};
const stTForA11y = s => s;
on('log-open', () => setLogOpen(true));
on('go-his', () => { MU.sub = 'his'; go('mods'); });
on('go-mods-end', () => { MU.sub = 'inst'; MU.f = 'all'; go('mods'); });
on('setup-have', () => go('setup', { method: 'existing' }));
/** 最近安装：两端安装清单按时间倒序，同一模组同时装到两端时合并成一行 */
function recentInstalls(n) {
  const all = [];
  for (const w of ['main', 'headless']) for (const m of modsAt(w)?.manifests || []) if (m.installedAt) all.push({ ...m, end: w });
  all.sort((a, b) => Date.parse(b.installedAt) - Date.parse(a.installedAt));
  const out = [];
  for (const m of all) {
    const same = out.find(x => x.n === m.name && x.v === (m.version || '') && Math.abs(Date.parse(x.at) - Date.parse(m.installedAt)) < 600000);
    if (same) { same.e = '主端和 Fika 端'; continue; }
    out.push({ key: m.end + m.id, n: m.name, v: m.version || '', e: sideLabel(m.end), t: fmtDay(m.installedAt) + ' ' + fmtDate(m.installedAt).split(' ')[1], at: m.installedAt });
    if (out.length >= n) break;
  }
  if (!hasFika()) for (const x of out) x.e = sideLabel('main');
  return out;
}

// ---------------- 导航栏：运行状态。启动页上不显示，进出启动页时和那里的步骤、按钮互相变过去（app.css 的 fly） ----------------
R.shell = function renderShell() {
  const nm = D.unified.filter(x => x.anyInstalled).length;
  $('#navModsN').textContent = nm || '';
  const nv = hasMain() && tipSpt()?.v || '', vn = $('#navVerN');
  vn.textContent = nv ? '可更新' : ''; vn.title = nv ? `可以更新到 SPT ${nv}` : ''; vn.classList.toggle('upd', !!nv);
  const box = $('#run');
  const hide = U.page === 'launch';
  box.hidden = hide;
  if (hide) return;
  if (!D.state) { morph(box, ''); return; }
  if (!hasMain()) { morph(box, `<ul></ul><button type="button" class="btn" data-act="go" data-go="setup">${ic('play')}先安装 SPT</button>`); return; }
  const S = srvOnly(), far = farOn(), rows = stepKeys().map(k => {
    const gk = stepGrp(k), farS = far && k === 'server', stT = farS ? (LN.running && LN.step === k ? '连接中' : FARST[FAR.conn] || '未连接') : '', busy = (LN.running && LN.step === k) || gk.pausedCount;
    return `<li class="${gk.running && !gk.pausedCount ? 'on' : busy ? 'busy' : ''}" data-key="${k}" title="${esc(stepName(k))}：${stT || PSTAT[gk.status] || '未运行'}"><span class="dot"></span><span class="fxn">${k === 'server' ? '服务端' : esc(stepName(k))}</span><span class="fxs">${stT ? stT : busy && !gk.pausedCount ? '正在启动' : PSTAT[gk.status] || '未运行'}</span></li>`;
  }).join('');
  const stopNow = !LN.running && allUp();
  morph(box, `<ul>${rows}</ul>${stopNow ? `<button type="button" class="btn fxb" data-act="stop-all"${attr('disabled', PS.busy)}><span class="fxl">${ic('stop')}停止全部</span></button>` : `<button type="button" class="btn pri fxb" data-act="launch-all"${attr('disabled', PS.busy || LN.running || (far ? !farAddr() : !!grp('inactiveServer').count))}><span class="fxl">${LN.running ? '<span class="spin on"></span>' + (far && LN.step !== 'launcher' ? '正在连接' : '正在启动') : ic('play') + (S ? '启动服务器' : '启动游戏')}</span></button>`}`);
};
ENTER.launch = () => { MP.stale ||= !MP.ready; watchPages(); loadReleasesForTip(); verWarm(); loadRecords(); if (srvOnly() || hosting()) loadAddresses(); };
