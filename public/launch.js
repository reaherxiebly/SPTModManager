'use strict';
/* 启动页与侧栏运行状态：进程轮询、一键启动（服务端 → Headless → 启动器）、单独启停、暂停恢复、旧服务端占用、建议处理 */
const PS = { p: null, busy: false, polling: false, failed: false, seen: new Set() };
const LN = { seq: 0, running: false, step: '', fail: '', stopping: false, addr: '', relShown: false };
const PSTAT = { stopped: '未运行', running: '运行中', paused: '已暂停', mixed: '部分暂停' };
const STEPS = ['server', 'headless', 'launcher', 'game'];
const grp = k => PS.p?.groups?.[k] || { status: 'stopped', running: false, count: 0, pausedCount: 0, processes: [] };
const serverLabel = () => PS.p?.serverTarget?.label || D.state?.serverTarget?.label || '服务端';
const stepName = k => ({ server: serverLabel(), headless: 'Headless', launcher: '启动器', game: '游戏' })[k];
const anyRunning = () => !!PS.p && ['server', 'headless', 'launcher', 'game'].some(k => grp(k).running);
const headlessOn = () => hasFika() && !!D.state?.headlessEnabled;

function renderProcs(p) {
  const was = anyRunning();
  PS.p = p;
  if (was !== anyRunning()) rerender('mods', 'updates');
  for (const e of p.events || []) if (!PS.seen.has(e.id)) { PS.seen.add(e.id); log(e.message, e.type); }
  watchRecords(p.recordsRev);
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
/** 正在更新模组时不启动程序，免得加载到只换了一半的文件 */
function updatingNow() {
  if (!UP.run) return false;
  toast('正在更新模组，更新完再启动', { k: 'warn', act: '查看', run: () => openUpdates('new') });
  return true;
}
/** 一键启动：服务端 → 等待就绪 → Headless（勾选时）→ 启动器。任何一步失败或被中断都会停下；全部完成时返回 true */
async function launchAll() {
  if (!hasMain() || LN.running || PS.busy || updatingNow()) return;
  const seq = ++LN.seq, cancelled = () => seq !== LN.seq;
  LN.running = true; LN.fail = ''; LN.step = 'check'; rerender('launch', 'shell');
  try {
    const procs = await api('/api/procs');
    renderProcs(procs);
    if (cancelled()) return;
    if (procs.groups.session.pausedCount) { log('有组件处于暂停状态（可能被外部工具挂起），先恢复或停止后再启动。', 'warn'); toast('有程序被暂停了，先恢复或停止它', { k: 'warn' }); return; }
    if (procs.serverTarget?.error) throw new Error(procs.serverTarget.error);
    LN.step = 'server'; rerender('launch', 'shell');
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
    if (cancelled()) return;
    if (headlessOn() && !grp('headless').running) {
      LN.step = 'headless'; rerender('launch', 'shell');
      if (!await launchOne('headless', 'Headless')) { LN.fail = 'Headless 没有启动'; return; }
    }
    if (cancelled()) return;
    LN.step = 'launcher'; rerender('launch', 'shell');
    if (!grp('launcher').running && !await launchOne('launcher', '主端启动器')) { LN.fail = '启动器没有打开'; return; }
    if (!cancelled()) { log('启动完成，请在启动器中进入游戏。', 'ok'); toast('启动完成，在启动器里点「开始」进入游戏'); return true; }
  } catch (e) {
    if (!cancelled()) { LN.fail = e.message; log('一键启动失败：' + e.message, 'err'); }
  } finally {
    if (seq === LN.seq || !LN.running) { LN.running = false; LN.step = ''; }
    else LN.running = false;
    await pollProcs();
    rerender('launch', 'shell');
  }
}
async function startOne(k) {
  if (PS.busy || LN.running || updatingNow()) return;
  PS.busy = true; LN.single = k; rerender('launch', 'shell');
  try { await launchOne(k, stepName(k)); } finally { PS.busy = false; LN.single = ''; await pollProcs(); }
}
on('launch-all', () => launchAll());
on('launch-cancel', () => { LN.seq++; LN.running = false; LN.step = ''; log('已中断一键启动，已经启动的程序保持运行', 'warn'); rerender('launch', 'shell'); });
on('stop-all', () => control('all', 'stop'));
on('proc', el => control(el.dataset.t, el.dataset.a));
on('start-one', el => startOne(el.dataset.t));
on('hl-toggle', async el => {
  const next = el.getAttribute('aria-checked') !== 'true';
  el.setAttribute('aria-checked', String(next)); // 先滑过去，保存失败时 loadState 会改回来
  await saveConfig({ headlessEnabled: next }, next ? '已勾选同时启动 Headless：服务端就绪后自动启动 Headless' : '已取消同时启动 Headless：只启动服务端和启动器，Fika 服务端的选择不受影响');
});
on('launch-help', () => openDlg({
  render: () => `${dlgHead('启动与停止说明')}<div class="db"><ul class="tips">
    <li>${esc(PS.p?.serverTarget?.which === 'headless' ? '检测到 Fika：服务端从 Fika 端启动，主端只运行启动器和游戏。' : PS.p?.serverTarget?.isFika ? '主端装有 Fika，且没有单独的 Fika 端：使用主端的服务端。' : '没有检测到 Fika：使用主端自带的服务端。')}${PS.p?.serverTarget?.path ? `服务端目录：<span class="mono">${esc(PS.p.serverTarget.path)}</span>` : ''}</li>
    <li>一键启动按 服务端 → Headless → 启动器 的顺序进行，服务端就绪后才继续，最长等待 3 分钟。已经在运行的部分会跳过。</li>
    <li>打开「同时启动 Headless」时才会启动 Headless；关闭后只启动服务端和启动器。这个选项会保存。</li>
    <li>停止时先请求程序正常退出，没有响应的会被结束；对局中停止可能丢失没有结算的进度。</li>
    <li>游戏退出后是否自动停止 Headless，在「联机」页设置；当前服务端始终保持运行。</li>
    <li>两个目录的服务端用的是同一个端口：换了服务端来源后，要先停止旧的才能启动新的。</li></ul></div>
    <footer class="df"><span class="end"><button type="button" class="btn pri" data-act="dlg-x" data-af>知道了</button></span></footer>`,
}));

// ---------------- 建议处理：跨系列还在启用的模组、SPT 新版本 ----------------
async function loadReleasesForTip() {
  if (D.releases || !hasMain()) return;
  try { const r = await api('/api/spt/releases'); D.releases = r.releases || []; rerender('launch'); } catch { D.releases = []; }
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
  const cur = detected('main')?.sptVersion;
  const newest = (D.releases || []).find(r => r.channel !== 'test');
  if (cur && newest && cmpVer(newest.version.split('.').map(Number), cur.split('.').map(Number)) > 0 && store.get('spt-mm.relSeen', '') !== newest.version) {
    const same = seriesOf(newest.version) === seriesOf(cur);
    list.push({ w: false, key: 'rel', n: `SPT ${newest.version} 已发布`, d: `当前是 ${cur}。${same ? '同一系列内升级，已装模组一般可以继续使用。' : '跨系列升级需要全新安装，已装模组要换成新版本。'}`, a: '查看说明', act: `data-act="todo-rel" data-v="${esc(newest.version)}"`, x: true });
  }
  return list;
}
on('todo-off', el => { const it = D.unified.find(x => x.id === el.dataset.id); if (it) flipEnd(it, el.dataset.end, false); });
on('todo-x', el => { store.set('spt-mm.relSeen', el.dataset.v); rerender('launch'); });
on('todo-rel', el => {
  const r = (D.releases || []).find(x => x.version === el.dataset.v);
  openDlg({
    render: () => `${dlgHead(`SPT ${el.dataset.v}`, r?.gameVersion ? `需要 EFT ${r.gameVersion}` : '')}<div class="db">${r?.notes ? `<div class="desc" style="white-space:pre-wrap;max-height:360px">${esc(r.notes)}</div>` : '<p class="dim">这个版本没有附带说明。</p>'}<p class="dim" style="font-size:12.5px">升级会全新安装到另一个空文件夹，原来的目录和存档不受影响。</p></div>
      <footer class="df"><button type="button" class="btn gho" data-act="todo-x2" data-v="${esc(el.dataset.v)}">不再提示</button><span class="end"><button type="button" class="btn" data-act="dlg-x">关闭</button><button type="button" class="btn pri" data-act="todo-setup" data-af>去安装 SPT</button></span></footer>`,
  });
});
on('todo-x2', el => { store.set('spt-mm.relSeen', el.dataset.v); closeDlg(); rerender('launch'); });
on('todo-setup', () => { closeDlg(); go('setup', { method: 'manual' }); });

// ---------------- 启动页 ----------------
R.launch = function renderLaunch() {
  const el = $('#scr-launch');
  if (!D.state) { morph(el, `<header class="head"><h1>启动</h1></header><div class="view"><div class="empty" style="padding-top:120px"><span class="spin"></span>正在读取…</div></div>`); return; }
  if (!hasMain()) {
    morph(el, `<header class="head"><h1>启动</h1></header><div class="view"><div class="empty" style="padding-top:110px"><b style="font-size:22px">还没有 SPT</b><p>设置好装有 SPT 的游戏目录，就能在这里启动游戏、管理模组。</p><div class="row" style="justify-content:center"><button type="button" class="btn pri" data-act="go" data-go="setup">安装 SPT</button><button type="button" class="btn" data-act="setup-have">我已经装好了</button></div></div></div>`);
    return;
  }
  const F = hasFika(), st = PS.p?.serverTarget || D.state.serverTarget || {};
  const g = grp, run = anyRunning(), inact = grp('inactiveServer');
  const paused = ['server', 'headless', 'launcher', 'game'].some(k => g(k).pausedCount);
  const busyK = LN.running ? LN.step : LN.single || '';
  const cur = STEPS.indexOf(busyK);
  const ver = detected('main')?.sptVersion || '';
  const from = st.which === 'headless' ? ' Fika 端' : '主端';
  let title, text;
  if (LN.fail && !LN.running) [title, text] = [/超时/.test(LN.fail) ? '服务端没有启动成功' : '没有启动成功', LN.fail + (/超时/.test(LN.fail) ? '' : '。') + '日志里通常能看到原因。'];
  else if (inact.count) [title, text] = ['先停止旧的服务端', '另一个目录的服务端还在运行，两边用同一个端口。停止以后就可以正常启动。'];
  else if (st.error) [title, text] = ['服务端设置有问题', st.error];
  else if (LN.stopping) [title, text] = ['正在停止', '先请求程序正常退出，没有响应的会被结束。'];
  else if (paused) [title, text] = ['有程序被暂停了', '可能是被外部工具挂起的。恢复或停止后再启动。'];
  else if (busyK === 'check') [title, text] = ['正在检查运行状态', '马上开始。'];
  else if (busyK === 'server') [title, text] = ['正在启动服务端', '就绪以后会自动继续，最长等待 3 分钟。'];
  else if (busyK === 'headless') [title, text] = ['正在启动 Headless', '服务端已就绪。Headless 启动后会打开启动器。'];
  else if (busyK === 'launcher') [title, text] = ['正在打开启动器', '打开后在启动器里点「开始」进入游戏。'];
  else if (g('game').running) [title, text] = ['游戏运行中', '退出游戏后会自动保存画面设置' + (headlessOn() && D.state.headlessOnGameExit !== 'none' ? '，并停止 Headless。' : '。')];
  else if (g('launcher').running) [title, text] = ['启动器已打开', '在启动器里点「开始」进入游戏。'];
  else if (g('server').running) [title, text] = ['服务端正在运行', '继续启动会跳过已经在运行的部分。'];
  else [title, text] = ['可以启动', `${ver ? 'SPT ' + ver + '，' : ''}服务端从${from}运行，就绪后自动继续。`];
  if (PS.err && PS.failed) text += `（进程检测失败：${PS.err}）`;
  const showStop = !LN.running && run && !LN.fail && (g('server').running && (g('launcher').running || g('game').running));
  const goT = LN.fail ? '重新启动' : run ? '继续启动' : '启动游戏';
  const goOff = PS.busy || LN.running || !!inact.count || !!st.error || paused;
  const pids = k => g(k).processes.map(x => x.pid).join('、');
  const sub = {
    server: g('server').running ? [LN.addr, pids('server') && 'PID ' + pids('server')].filter(Boolean).join(' · ') : (st.which === 'headless' ? 'Fika 端目录' : '主端目录'),
    headless: g('headless').running ? 'PID ' + pids('headless') : 'Fika 端目录',
    launcher: g('launcher').running ? 'PID ' + pids('launcher') : '主端目录',
    game: g('game').running ? 'PID ' + pids('game') : '在启动器里点「开始」进入',
  };
  const steps = STEPS.filter(k => k !== 'headless' || F).map((k, i, ks) => {
    const gk = g(k), on = gk.running && !gk.pausedCount, pz = gk.pausedCount > 0, bz = busyK === k;
    const skip = k === 'headless' && !headlessOn() && !gk.running;
    const waits = cur >= 0 && STEPS.indexOf(k) > cur && !gk.running && !skip;
    const failed = LN.fail && !LN.running && k === 'server' && !gk.running;
    const c = failed ? 'fail' : skip ? 'skip' : pz ? 'busy' : on ? 'on' : bz ? 'busy' : '';
    const stT = failed ? '没有启动成功' : skip ? '已跳过' : pz ? PSTAT[gk.status] : bz ? '正在启动' : waits ? '等待' + stepName(ks[i - 1] || 'server') : PSTAT[gk.status] || '未运行';
    const canStart = !gk.running && k !== 'game' && !skip && !waits && !LN.running && !PS.busy && !inact.count && !(k === 'server' && st.error) && !(k === 'headless' && !hasFika());
    const btns = (canStart ? `<button type="button" class="icb" data-act="start-one" data-t="${k}" aria-label="只启动${esc(stepName(k))}" title="只启动${esc(stepName(k))}">${ic('play')}</button>` : '')
      + (pz ? `<button type="button" class="icb" data-act="proc" data-t="${k}" data-a="resume" aria-label="恢复${esc(stepName(k))}" title="恢复${esc(stepName(k))}"${attr('disabled', PS.busy)}>${ic('play')}</button>` : '')
      + (gk.count ? `<button type="button" class="icb" data-act="proc" data-t="${k}" data-a="stop" aria-label="停止${esc(stepName(k))}" title="停止${esc(stepName(k))}"${attr('disabled', PS.busy)}>${ic('stop')}</button>` : '');
    return `<li class="${c}" data-key="${k}"><span class="n" aria-hidden="true">${i + 1}</span><b>${esc(stepName(k))}</b><span class="bt">${btns}</span><small>${esc(sub[k])}</small><span class="sta">${bz || (k === 'server' && LN.stopping) ? '<span class="spin"></span>' : ''}${esc(stTForA11y(stT))}</span></li>`;
  }).join('');
  const hlInstalled = !!detected('headless')?.isHeadless;
  const hlDis = !F || (!hlInstalled && !D.state.headlessEnabled);
  const hlTip = !F ? '' : !hlInstalled ? 'Fika 端没有检测到 Headless，先在「联机」页安装' : D.state.headlessEnabled ? '服务端就绪后自动启动 Headless 客户端' : '只启动服务端和启动器';
  const td = todoItems();
  const recents = recentInstalls(3);
  const cnt = (w, side) => { const mc = modsAt(w); const l = mc ? mc[side] || [] : []; return `<button type="button" class="lnk" data-act="go-mods-end" data-end="${w}"><span class="num">${l.filter(m => m.enabled).length} / ${l.length}</span> 启用</button>`; };
  const d = { m: detected('main'), f: detected('headless') };
  const fikaCell = x => !x ? '<span class="dim">目录无效</span>' : x.isFika ? `已安装${x.isHeadless ? '，含 Headless' : ''}` : '<span class="dim">未安装</span>';
  morph(el, `<header class="head"><h1>启动</h1><div class="end"><button type="button" class="btn gho" data-act="launch-help">启动与停止说明</button></div></header>
  <div class="view">
  ${inact.count ? `<section class="note" role="alert" style="margin-bottom:22px">${ic('warn')}<div><b>另一个目录的旧服务端还在运行</b><p>${esc(inact.processes.map(x => `${x.side === 'main' ? '主端' : 'Fika 端'} · PID ${x.pid}`).join('、'))}。两边用同一个端口，要先停止旧的才能启动当前的服务端。</p></div><button type="button" class="btn" data-act="proc" data-t="inactiveServer" data-a="stop"${attr('disabled', PS.busy)}>停止旧服务端</button></section>` : ''}
  ${st.error && !inact.count ? `<section class="note bad" role="alert" style="margin-bottom:22px">${ic('warn')}<div><b>服务端从哪里启动还没确定</b><p>${esc(st.error)}</p></div><button type="button" class="btn" data-act="go" data-go="set">检查目录</button></section>` : ''}
  ${PS.p?.monitorError ? `<section class="note" style="margin-bottom:22px">${ic('warn')}<div><b>自动处理出了问题</b><p>${esc(PS.p.monitorError)}</p></div><button type="button" class="btn" data-act="log-open">查看日志</button></section>` : ''}
  <section class="go"><div role="status"><h2>${esc(title)}</h2><p>${esc(text)}</p></div>
  <div class="acts">${LN.fail && !LN.running ? '<span class="row" style="gap:8px"><button type="button" class="btn" data-act="log-open">查看日志</button><button type="button" class="btn" data-act="report" data-cat="startup">上报问题</button></span>' : ''}
  ${F ? `<label class="lbl" title="${esc(hlTip)}">${sw(String(!!D.state.headlessEnabled), 'hl-toggle', '同时启动 Headless', '', { dis: hlDis || LN.running })}同时启动 Headless</label>` : ''}
  ${LN.running ? `<button type="button" class="btn gho" data-act="launch-cancel">中断</button>` : ''}
  ${showStop ? `<button type="button" class="btn xl" data-act="stop-all"${attr('disabled', PS.busy)}>${ic('stop')}停止全部</button>` : `<button type="button" class="btn pri xl" data-act="launch-all"${attr('disabled', goOff)}>${LN.running ? '<span class="spin on"></span>' : ic('play')}${LN.running ? '正在启动' : goT}</button>`}</div></section>
  <ol class="seq pan" aria-label="启动顺序">${steps}</ol>
  <div class="two">
  ${recPanel()}
  <div class="stk3"><section aria-labelledby="h-ends"><div class="sec"><h2 id="h-ends">游戏目录</h2><button type="button" class="lnk end" data-act="go" data-go="set">更改</button></div>
  <div class="pan tw"><table class="t kv"><thead><tr><th scope="col" style="width:26%"><br></th><th scope="col" style="width:37%">主端</th>${F ? '<th scope="col" style="width:37%">Fika 端</th>' : ''}</tr></thead><tbody>
  <tr><th scope="row">位置</th><td><span class="mono wrap">${esc(D.state.mainPath)}</span></td>${F ? `<td><span class="mono wrap">${esc(D.state.headlessPath)}</span></td>` : ''}</tr>
  <tr><th scope="row">SPT 版本</th><td>${d.m ? `<span class="num">${esc(d.m.sptVersion || '未识别')}</span> ${buildTag(d.m)}` : '<span class="bad">目录无效</span>'}</td>${F ? `<td>${d.f ? `<span class="num">${esc(d.f.sptVersion || '未识别')}</span> ${buildTag(d.f)}` : '<span class="bad">目录无效</span>'}</td>` : ''}</tr>
  <tr><th scope="row">Fika</th><td>${fikaCell(d.m)}</td>${F ? `<td>${fikaCell(d.f)}</td>` : ''}</tr>
  <tr><th scope="row">服务端模组</th><td>${cnt('main', 'server')}</td>${F ? `<td>${cnt('headless', 'server')}</td>` : ''}</tr>
  <tr><th scope="row">客户端模组</th><td>${cnt('main', 'client')}</td>${F ? `<td>${cnt('headless', 'client')}</td>` : ''}</tr>
  </tbody></table></div></section>
  <section aria-labelledby="h-todo"><div class="sec"><h2 id="h-todo">建议处理</h2><span class="dim">不影响启动</span></div>
  <ul class="pan todo">${td.length ? td.map(x => `<li data-key="${esc(x.key)}"><span class="${x.w ? 'warn' : 'dim'}" style="display:grid">${ic(x.w ? 'warn' : 'download')}</span><div><b>${esc(x.n)}</b><small>${esc(x.d)}</small></div><span class="row" style="gap:4px;flex-wrap:nowrap"><button type="button" class="btn sm" ${x.act}${attr('disabled', x.busy)}>${x.busy ? '<span class="spin"></span>' : ''}${esc(x.a)}</button>${x.x ? `<button type="button" class="icb bare" data-act="todo-x" data-v="${esc(x.key === 'rel' ? (D.releases || []).find(r => r.channel !== 'test')?.version : '')}" aria-label="不再提示" title="不再提示">${ic('x')}</button>` : ''}</span></li>`).join('') : `<li><span class="ok" style="display:grid">${ic('chk')}</span><span class="dim">没有需要处理的事项</span></li>`}</ul></section>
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
  if (!hasFika()) for (const x of out) x.e = '主端';
  return out;
}

// ---------------- 侧栏：运行状态（启动页不重复显示） ----------------
R.shell = function renderShell() {
  const nm = D.unified.filter(x => x.anyInstalled).length;
  $('#navModsN').textContent = nm || '';
  const box = $('#run');
  const hide = U.page === 'launch' && Look.layout !== 'top';
  box.hidden = hide;
  if (hide) return;
  if (!D.state) { morph(box, ''); return; }
  if (!hasMain()) { morph(box, `<ul></ul><button type="button" class="btn" data-act="go" data-go="setup">${ic('play')}先安装 SPT</button>`); return; }
  const rows = STEPS.filter(k => k !== 'headless' || hasFika()).map(k => {
    const gk = grp(k), busy = (LN.running && LN.step === k) || gk.pausedCount;
    return `<li class="${gk.running && !gk.pausedCount ? 'on' : busy ? 'busy' : ''}" data-key="${k}" title="${esc(stepName(k))}：${PSTAT[gk.status] || '未运行'}"><span class="dot"></span><span>${k === 'server' ? '服务端' : esc(stepName(k))}</span><span>${busy && !gk.pausedCount ? '正在启动' : PSTAT[gk.status] || '未运行'}</span></li>`;
  }).join('');
  const stopNow = !LN.running && grp('server').running && (grp('launcher').running || grp('game').running);
  morph(box, `<ul>${rows}</ul>${stopNow ? `<button type="button" class="btn" data-act="stop-all"${attr('disabled', PS.busy)}>${ic('stop')}停止全部</button>` : `<button type="button" class="btn pri" data-act="launch-all"${attr('disabled', PS.busy || LN.running || !!grp('inactiveServer').count)}>${LN.running ? '<span class="spin on"></span>正在启动' : ic('play') + '启动游戏'}</button>`}`);
};
ENTER.launch = () => { loadReleasesForTip(); loadRecords(); };
