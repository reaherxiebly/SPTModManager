'use strict';
/*
 * 「版本」页：能更新到哪些版本、更新现在这套、另装一套大版本、换成另一套、退回更新前。
 * 更新分 SPT、存档、模组三步，各做各的，做到一半可以先去玩。模组的检查和清单在 upgrade.js，存档的规则在 saves.js。
 */
/** on 正在看哪个版本的更新；job 第 1 步正在做什么；md、sv 每个模组和存档正在做什么 */
const VP = { on: '', see: false, ov: null, chk: {}, job: null, err: null, way: 'inst', src: '', eft: false, dir: {}, f: 'all', md: {}, sv: {}, old: { key: '', st: '', list: [] }, ck: false, busy: '', modRun: false, late: false, rt: {}, note: null, back: null };
bindRoot('VP', VP);
const vDraw = () => rerender('spt', 'sptdlg', 'launch', 'shell');
/** 要另外装一套：系列不同，或者游戏版本对不上 */
const isBig = v => { const r = curRun(); return r?.on === v ? r.big : VP.chk[v]?.r ? VP.chk[v].r.kind === 'big' : seriesOf(v) !== seriesOf(detected('main')?.sptVersion); };
const shortEft = v => String(v || '').split('.').slice(0, 3).join('.');
/** 正在换 SPT 的文件、或者正在装模组：这时候不能启动程序，也不能再开始别的 */
const verBusy = () => !!VP.busy || VP.modRun || (!!VP.job && (!VP.job.big || (VP.job.way === 'inst' && VP.job.i === 2)));

// ---------------- 打开 ----------------
/** 带版本号就直接到更新它的那一页，否则是总览 */
function verOpen(v = '') {
  if (!hasMain()) { go('setup'); return; }
  const deep = v && (curRun()?.on === v || newerSpts().some(n => n.v === v)), was = U.page === 'spt' && VP.see;
  if (deep && VP.on !== v) Object.assign(VP, { on: v, f: 'all', tall: 0, err: VP.err?.v === v ? VP.err : null });
  VP.see = !!deep;
  if (U.page !== 'spt') go('spt');
  else { if (was !== VP.see) soft('page', VP.see ? 1 : -1, 'list'); rerender('spt', 'shell'); ENTER.spt(); }
}
on('ver-open', el => { if (DLG.length) closeDlg(topDlg()); verOpen(el.dataset.v || ''); });
ENTER.spt = () => {
  if (!hasMain()) return;
  if (!newerSpts().some(n => n.v === VP.on) && curRun()?.on !== VP.on) VP.see = false;
  if (!releaseList().length) loadReleases();
  loadOv(); if (!SU.found) findSpt();
  if (SV.st !== 'ok') loadSaves(true).then(vSaves); else vSaves();
  if (VP.see) verNeed();
};
/** 更新页要用到的，缺哪样读哪样 */
function verNeed() {
  const v = VP.on, r = curRun();
  loadRt(releaseOf(v)?.runtimeChannel || runtimeChannelOf(v));
  if (r?.on === v) { lookLate(); return; }
  if (!VP.job && VP.chk[v]?.from !== verSig()) loadChk(v);
  sgNeed(v);
}
const verSig = () => `${detected('main')?.sptVersion}|${detected('headless')?.sptVersion || ''}|${D.state?.mainPath}|${D.state?.headlessPath || ''}`;
async function loadChk(v) {
  const from = verSig(), old = VP.chk[v], me = VP.chk[v] = { from, st: 'load', r: old?.from === from ? old.r : null };
  vDraw();
  try { me.r = await api('/api/spt/update-check?version=' + encodeURIComponent(v)); me.st = 'ok'; }
  catch (e) { me.st = 'err'; me.err = e.message; }
  if (VP.chk[v] === me) { arrive('spt'); vDraw(); }
}
async function loadRt(ch) {
  if (VP.rt[ch]) return;
  VP.rt[ch] = { wait: true };
  try { VP.rt[ch] = await api('/api/prep/runtimes?channel=' + encodeURIComponent(ch)); } catch { delete VP.rt[ch]; }
  rerender('spt');
}
async function loadOv() {
  const first = !VP.ov;
  try { VP.ov = await api('/api/spt/overview'); } catch (e) { VP.ov ||= { sets: [], backups: [] }; log('读取用过的 SPT 失败：' + e.message, 'warn'); }
  if (first) arrive('spt'); rerender('spt');
}
on('ver-check', async () => {
  if (VP.ck) return;
  VP.ck = true; rerender('spt');
  await loadReleases(true); VP.ck = false; VP.chk = {};
  toast(SU.warn && !SU.rels.length ? '没有连上，稍后再试' : newerSpts().length ? '已经是最新的列表' : '没有更新的版本', SU.warn && !SU.rels.length ? { k: 'warn' } : {});
  sgDraw();
});

// ---------------- 第 1 步：更新现在这套 ----------------
const FIX_STEPS = v => [`下载 SPT ${v}`, '核对文件', '备份要替换的文件', `换成 ${v} 的文件`, '检查能不能用'];
const INST_STEPS = () => ['下载官方安装器', '在安装器里装好', '换成新装的 SPT'];
const MAN_STEPS = v => ['检查游戏文件', `下载 SPT ${v}`, '复制到新文件夹', '检查能不能用'];
const stepsOf = j => (!j.big ? FIX_STEPS : j.way === 'inst' ? INST_STEPS : MAN_STEPS)(j.v);
/** 不能开始时说明原因 */
const verWhy = () => anyRunning() ? '先停止正在运行的程序' : UP.run || MODQ.running ? '正在处理模组，等它做完' : verBusy() || VP.job ? '正在更新，等它做完' : '';
function verBlocked() {
  const t = verWhy();
  if (t) toast(t, { k: 'warn', ...(anyRunning() && { act: '停止全部', run: stopAll }) });
  return !!t;
}
/** 更新好了返回 true；没更新成的原因在 VP.err，取消的没有 */
async function fixRun(file = '', v = VP.on) {
  const from = detected('main').sptVersion;
  if (verBlocked()) return false;
  const two = hasFika();
  VP.err = null; const j = VP.job = { v, big: false, i: 0, quit: false };
  log(`开始更新到 SPT ${v}`); vDraw(); watchDownloads();
  try {
    const { jobId } = await post('/api/spt/update-apply', { version: v, file });
    const r = await watchJob(jobId, t => { const n = [...t.matchAll(/^第 (\d) 步/gm)].at(-1); if (n && +n[1] - 1 !== j.i) { j.i = +n[1] - 1; vDraw(); } });
    const items = curRun()?.on === v ? curRun().items : planItems(v);
    RUN.save({ on: v, from, big: false, main: D.state.mainPath, fromPath: D.state.mainPath, fromFika: '', items, backup: r.backup, edited: r.edited || [], at: Date.now(), checkedAt: sgOf(v).at });
    PLAN.save(null);
    log(`${two ? '主端和 Fika 端' : sideLabel('main')}已更新到 SPT ${v}，${r.from} 的文件留了备份${r.edited?.length ? `。${r.edited.join('、')} 换成了新版的，原来的在备份里` : ''}`, 'ok');
    toast(`已更新到 SPT ${v}`);
    await afterSwap();
    return true;
  } catch (e) {
    if (j.quit || /已取消/.test(e.message)) { log('已取消更新，没有改动任何文件', 'warn'); toast('已取消，没有改动任何文件'); }
    else { VP.err = { v, t: j.i === 0 ? '没有下载成功，还没有改动任何文件' : j.i < 3 ? '没有更新，没有改动任何文件' : '没有更新成', d: e.message }; log(`更新到 SPT ${v} 失败：${e.message}`, 'err', { quiet: true }); }
    return false;
  }
  finally { VP.job = null; arrive('spt'); vDraw(); }
}
/** 换了版本或者目录：状态、存档、备份都要重新读 */
async function afterSwap() {
  VP.md = {}; VP.sv = {}; VP.chk = {};
  await loadState();
  await Promise.all([loadOv(), loadSaves(true).then(vSaves), syncUpdates()]);
}
on('ver-stop', async () => {
  const j = VP.job; if (!j) return;
  if (j.big) { VP.job = null; keepWait(); log('已停止等待安装器，安装器不受影响', 'warn'); vDraw(); return; }
  const r = await post('/api/spt/update-cancel', { version: j.v });
  if (r.stopped) j.quit = true; else toast('已经在换文件，停不下来了', { k: 'warn' });
});
on('ver-file', async () => { if (verBlocked()) return; const r = await post('/api/pick-archive', {}); if (r.path) return fixRun(r.path); });

// ---------------- 第 1 步：另外装一套 ----------------
const WAIT_KEY = 'spt-mm.sptWait';
/** 官方安装器要装很久，中途关掉管理器再打开，也接着等 */
const keepWait = () => store.set(WAIT_KEY, VP.job?.way === 'inst' && VP.job.i === 1 ? JSON.stringify({ v: VP.job.v, dir: VP.job.dir, at: VP.job.at }) : '');
function resumeWait() {
  let w; try { w = JSON.parse(store.get(WAIT_KEY, 'null')); } catch { return; }
  if (!w?.v || VP.job || Date.now() - w.at > 864e5 || !newerSpts().some(n => n.v === w.v)) return;
  VP.job = { ...w, big: true, way: 'inst', i: 1 }; vDraw(); vFind();
}
const verDir = v => VP.dir[v] || VP.chk[v]?.r?.dir || '';
/** 官方安装器只会装最新的正式版 */
const canInst = v => newestRelease()?.version === v;
const newestRelease = () => releaseList().find(r => r.channel !== 'test') || null;
async function bigRun() {
  const v = VP.on, dir = verDir(v), way = canInst(v) ? VP.way : 'man';
  if (VP.job || verBusy()) { toast('正在更新，等它做完', { k: 'warn' }); return; }
  if (way === 'man' && anyRunning()) { verBlocked(); return; }
  savePlan(v); VP.err = null;
  const j = VP.job = { v, big: true, way, dir, i: 0, at: Date.now() };
  log(`开始安装 SPT ${v}，装到 ${dir}`); vDraw(); watchDownloads();
  try {
    if (way === 'inst') {
      navigator.clipboard?.writeText(dir).catch(() => {});
      const { jobId } = await post('/api/prep/install-item', { id: 'spt-installer', targetDir: '', launch: true, install: false });
      const r = await watchJob(jobId);
      log('已下载并启动官方 SPT 安装器：' + r.path, 'ok');
      j.i = 1; j.at = Date.now(); keepWait(); vDraw(); return;
    }
    const { jobId } = await post('/api/spt/auto-install', { version: v, sourcePath: VP.src.trim(), targetPath: dir });
    const r = await watchJob(jobId, t => {
      const i = /文件安装完成/.test(t) ? 3 : /检查文件清单|已复制 \d/.test(t) ? 2 : /SPT 发布包|正在下载 SPT|复用校验/.test(t) ? 1 : 0;
      j.line = t.trim().split('\n').at(-1); if (i !== j.i) j.i = i; vDraw();
    });
    if (!r.mainSet) throw new Error(`文件已经装到 ${r.target}，但没有认出 SPT 服务端`);
    await bigDone(r.target, true);
  } catch (e) { bigFail(j, e.message); }
}
function bigFail(j, why) {
  if (VP.job !== j) return;
  VP.job = null; keepWait(); VP.err = { v: j.v, t: j.i === 0 && j.way === 'inst' ? '没有下载成功' : '没有装成', d: `${why}。现在这套没有改动。`.replace('。。', '。') };
  log(`安装 SPT ${j.v} 失败：${why}`, 'err', { quiet: true }); arrive('spt'); vDraw();
}
/** 找新装好的那一套。连着两次都看到才算装完，免得安装器还在往里写 */
async function vFind() {
  const j = VP.job; if (!j || j.way !== 'inst' || j.i !== 1 || j.look) return;
  j.look = true;
  try {
    const { items = [] } = await api('/api/spt/find?dir=' + encodeURIComponent(j.dir)), now = pathKey(D.state.mainPath);
    const hit = items.find(x => !x.legacy && x.sptVersion && pathKey(x.path) === pathKey(j.dir)) || items.find(x => !x.legacy && x.createdMs >= j.at - 120000 && pathKey(x.path) !== now && seriesOf(x.sptVersion) === seriesOf(j.v));
    if (VP.job !== j) return;
    if (!hit) { j.seen = ''; return; }
    if (j.seen !== hit.path) { j.seen = hit.path; return; }
    if (anyRunning()) { if (!j.hold) { j.hold = true; vDraw(); } return; }
    j.i = 2; keepWait(); vDraw();
    await bigDone(hit.path, false);
  } catch (e) { if (j.i === 2) bigFail(j, e.message); }
  finally { j.look = false; }
}
setInterval(() => { if (VP.job && !document.hidden) vFind(); }, 10000);
window.addEventListener('focus', () => vFind());
async function bigDone(path, adopted) {
  const j = VP.job, from = detected('main')?.sptVersion, old = { main: D.state.mainPath, fika: D.state.headlessPath || '' }, plan = readPlan();
  const items = plan?.target === j.v ? plan.items : planItems(j.v);
  if (!adopted) await post('/api/spt/switch', { main: path });
  PLAN.save(null);
  await loadState();
  const on = detected('main')?.sptVersion || j.v;
  RUN.save({ on, from, big: true, main: D.state.mainPath, fromPath: old.main, fromFika: old.fika, items, at: Date.now(), checkedAt: sgOf(j.v).at });
  if (VP.on === j.v) VP.on = on;
  VP.job = null; keepWait();
  log(`SPT ${on} 已装好并设为主端：${D.state.mainPath}。${from} 还在 ${old.main}`, 'ok'); toast(`SPT ${on} 已装好`);
  await afterSwap(); arrive('spt'); vDraw();
}
on('ver-go', () => isBig(VP.on) ? bigRun() : fixRun());
on('ver-way', el => { VP.way = el.dataset.v; rerender('spt'); });
on('ver-eft', el => { VP.eft = el.checked; rerender('spt'); });
ACT['VP.src'] = () => rerender('spt');
on('ver-src', async el => { const p = el.dataset.k === 'zip' ? (await post('/api/pick-archive', {})).path : await pickFolder({ title: '选择游戏文件夹', start: VP.src }); if (p) { VP.src = p; rerender('spt'); } });
on('ver-dir', async () => {
  const v = VP.on, p = await pickGameDir({ title: '选择一个空文件夹安装 SPT', start: verDir(v) }); if (!p) return;
  const has = await api('/api/role/inspect?path=' + encodeURIComponent(p)).catch(() => null);
  if (has?.sptVersion) { toast(`这个文件夹里已经装了 SPT ${has.sptVersion}，换一个空的`, { k: 'warn' }); return; }
  VP.dir[v] = p; rerender('spt');
});

// ---------------- 换成另一套、退回更新前 ----------------
/** 主端和它的 Fika 端一起换 */
async function verSwitch(path, v, fika = '') {
  if (verBlocked()) return false;
  const cur = detected('main')?.sptVersion || '现在这套', two = hasFika();
  if (hasMain() && !await ask({ title: `换成 SPT ${v || ''}？`, text: `${fika ? '主端和 Fika 端一起换过去' : `主端会换成 ${path}`}，模组和存档都用它自己的。${two && !fika ? '现在的 Fika 端先不用了，换回来时一起换回。' : ''}\n现在的 ${cur} 不会删除，之后还能换回来。`, ok: '换过去' })) return false;
  if (verBlocked()) return false;
  VP.busy = 'switch'; vDraw();
  try {
    const r = await post('/api/spt/switch', { main: path });
    log(`已换成 SPT ${r.version}：${r.main}${r.fika ? '，Fika 端 ' + r.fika : ''}`, 'ok'); toast(`已换成 SPT ${r.version}`);
    VP.see = false; VP.err = null;
    await afterSwap(); return true;
  } catch (e) { log('换成另一套失败：' + e.message, 'err'); return false; }
  finally { VP.busy = ''; if (U.page === 'spt') soft('page', -1); vDraw(); rerender('setup'); }
}
on('ver-switch', el => verSwitch(el.dataset.p, el.dataset.v, el.dataset.f));
on('ver-add', async () => {
  const p = await pickGameDir({ title: '选择装有 SPT 的目录', start: D.state?.mainPath || '' }); if (!p) return;
  if (pathKey(p) === pathKey(D.state.mainPath)) { toast('这就是现在用的'); return; }
  const r = await api('/api/role/inspect?path=' + encodeURIComponent(p));
  if (r.problem || !r.sptVersion) { toast(r.problem || '这个文件夹里没有找到 SPT', { k: 'err' }); return; }
  return verSwitch(p, r.sptVersion);
});
on('ver-drop', async el => {
  const b = VP.ov.backups.find(x => x.id === el.dataset.id); if (!b) return;
  if (!await ask({ title: '删除这份备份？', text: `删掉以后就不能退回 ${b.from} 了，这份备份也找不回来。`, ok: '删除', danger: true })) return;
  await post('/api/spt/update-drop', { id: b.id }); log(`已删除 SPT ${b.from} 的更新前备份`, 'ok'); toast('备份已删除'); await loadOv();
});
const SK = { d: null, b: null, how: 'keep', run: false };
on('ver-back', el => {
  if (verBlocked()) return;
  const b = VP.ov?.backups.find(x => x.id === el.dataset.id); if (!b) return;
  Object.assign(SK, { b, how: 'keep', run: false });
  SK.d = openDlg({ busy: () => SK.run, render: backHtml, onClose: () => { SK.d = null; } });
});
function backHtml() {
  const b = SK.b, opt = (v, t, d) => `<label class="pk two3"><input type="radio" class="ck r" name="sk"${attr('checked', SK.how === v)}${attr('disabled', SK.run)} data-change="sk-how" data-v="${v}"><span><b>${t}</b><small>${d}</small></span></label>`;
  return `${dlgHead(`退回 SPT ${b.from}`, `用${svWhen(Date.parse(b.at)).replace(/^\d/, ' $&')} 更新前的备份，换掉现在的 ${b.to}`)}
  <div class="db">${b.saves ? `<div class="fl"><span>存档怎么办</span><div class="pan" role="radiogroup" aria-label="存档怎么办">${opt('keep', '用现在的存档', '更新以后玩的进度都在')}${opt('old', '也换回更新前的存档', '更新以后玩的进度会没有。现在的那份先放进档案备份，可以找回')}</div></div>` : ''}<p class="dim">更新过的模组保持现在的版本，不会一起换回去。</p></div>
  <footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x"${attr('disabled', SK.run)}>取消</button><button type="button" class="btn pri" data-act="sk-go" data-af${attr('disabled', SK.run)}>${SK.run ? '<span class="spin"></span>' : ''}退回</button></span></footer>`;
}
on('sk-how', el => { SK.how = el.dataset.v; rerender('sptdlg'); });
/** 用更新前的备份退回。how：keep 存档不动，old 存档也换回；换好就调用 done，再重新读取 */
async function verUndo(b, how, done) {
  VP.busy = 'undo'; vDraw();
  try {
    const r = await post('/api/spt/update-undo', { id: b.id, saves: how });
    log(`已退回 SPT ${b.from}${r.saves ? '，存档也换回了更新前的' : '，存档没有动'}`, 'ok'); if (r.warning) log(r.warning, 'warn');
    if (RUN.read()?.backup === b.id) RUN.save(null);
    VP.see = false; done?.(); toast(r.warning ? 'SPT 已退回，有存档没有换回，看一下日志' : `已退回 SPT ${b.from}`, r.warning ? { k: 'warn' } : {});
    await afterSwap(); return r;
  } finally { VP.busy = ''; vDraw(); }
}
on('sk-go', async () => {
  if (SK.run) return;
  SK.run = true; rerender('sptdlg');
  try { await verUndo(SK.b, SK.how, () => { SK.run = false; closeDlg(SK.d); }); }
  catch (e) { SK.run = false; rerender('sptdlg'); log('退回失败：' + e.message, 'err'); }
});

// ---------------- 第 2 步：存档 ----------------
/** 大版本更新以后，旧目录里的存档：主端和 Fika 端都看，同一个存档取后玩的那份 */
async function readOldSaves(r) {
  const key = `${r.fromPath}|${r.fromFika || ''}|${r.main}`; if (VP.old.key === key && VP.old.st !== 'err') return;
  const me = VP.old = { key, st: 'load', list: [] };
  try {
    const all = (await Promise.all([r.fromPath, r.fromFika].filter(Boolean).map(dir => saves('list', { dir }).then(x => x.saves.map(s => ({ ...s, dir })), e => { if (dir === r.fromPath) throw e; return []; })))).flat();
    const best = new Map(); for (const s of all) if (canMove(s) && !(best.get(s.id)?.mtime >= s.mtime)) best.set(s.id, s);
    me.list = [...best.values()].sort((a, b) => b.mtime - a.mtime); me.st = 'ok';
  } catch (e) { me.st = 'err'; me.err = e.message; }
  arrive('spt'); vDraw();
}
/** 进到这一页、或者换了版本：缺的存档检查补上 */
async function vSaves() {
  const r = curRun(); if (r?.big) await readOldSaves(r);
  if (!VP.see || r?.on === VP.on || !isBig(VP.on)) return;
  const v = VP.on;
  for (const s of svOf('user')) { if (VP.on !== v) return; if (canMove(s) && svChk(s, 'new')?.v !== newSpt()?.v) { await svCheck(s, 'new'); rerender('spt', 'save'); } }
}
const broughtOf = id => SV.list.find(s => s.id === id && s.end !== 'past' && !svBot(s)) || null;
const oldLeft = () => VP.old.st === 'ok' && SV.st === 'ok' ? VP.old.list.filter(s => !broughtOf(s.id) && !VP.sv[s.id]?.stop) : [];
const needConv = () => VP.old.list.some(s => broughtOf(s.id)?.moved?.state === 'wait');
/** 没有要问的直接带过来；要移出模组内容、或者那边有同名的，转到「从旧版带存档过来」里问 */
async function vBring(ids) {
  if (anyRunning()) { verBlocked(); return; }
  let askFor = null;
  for (const id of ids) VP.sv[id] = { s: 'run' };
  vDraw();
  for (const id of ids) {
    const s = VP.old.list.find(x => x.id === id), to = brTarget(), src = { id, dir: s.dir, target: to };
    try {
      const c = await saves('check', src);
      if (c.stop) { VP.sv[id] = { stop: c.stop }; continue; }
      const r = c.mods.some(m => m.stuck) ? { need: true } : await saves('bring', { ...src, out: [], overwrite: false, same: '' });
      delete VP.sv[id];
      if (r.need) { askFor ||= s; continue; }
      log(`已把存档 ${svName(s)} 复制到 SPT ${targetVer(to)}${syAlso(r)}，旧目录里的没有改动`, 'ok'); if (r.warn) log(r.warn, 'warn');
    } catch (e) {
      if (e.status === 409) { delete VP.sv[id]; askFor ||= s; } else { VP.sv[id] = { err: e.message }; log(`带存档 ${svName(s)} 过来失败：${e.message}`, 'err', { quiet: true }); }
    }
  }
  await loadSaves(true); vDraw();
  if (askFor) openBring('dir', { dir: askFor.dir, id: askFor.id });
}
on('ver-bring', el => vBring(el.dataset.id ? [el.dataset.id] : oldLeft().map(s => s.id)));
on('ver-conv', () => startOne('server'));
on('ver-fix', el => { const s = SV.list.find(x => svKey(x) === el.dataset.k); if (s) { svGoto(svKey(s)); SV.to = 'cur'; go('save'); openFix({ s }); } });
on('ver-ai', () => svAsk(`我想把 SPT 更新到 ${VP.on}，看看会不会影响我的存档`));
setInterval(() => { if (U.page === 'spt' && VP.see && SV.st === 'ok' && grp('server').running && needConv()) loadSaves(true); }, 4000);
function saveRows(r, big) {
  const ok = t => `<span class="good">${ic('chk')}${t}</span>`, flag = t => `<span class="flag">${ic('warn')}${t}</span>`, dim = t => `<span class="dim">${t}</span>`, wait = t => `<span class="row dim" style="gap:8px"><span class="spin"></span>${t}</span>`;
  const row = (s, k, sub, right) => `<li class="svf" data-key="${esc(k)}"><div><b>${esc(svName(s))}</b><small>${sub}</small></div><span class="row" style="gap:14px">${right}</span></li>`;
  if (r?.big) {
    if (VP.old.st === 'err') return `<li class="empty" role="alert"><b>没有读到旧目录里的存档</b><p>${esc(VP.old.err)}</p></li>`;
    if (VP.old.st !== 'ok' || SV.st !== 'ok') return '<li class="empty"><span class="spin dim"></span></li>';
    return VP.old.list.map(s => {
      const it = VP.sv[s.id], got = broughtOf(s.id), m = got?.moved, bad = it?.stop ? SVSTOP[it.stop][0] : it?.err ? '没有带过来' : '';
      return row(s, s.id, it?.err ? esc(it.err) : it?.stop ? esc(SVSTOP[it.stop][1]) : `${esc(svSub(s))} · ${svWhen(s.mtime)}`, got ? m?.state === 'done' && !m.fine ? `${flag('换算后有变少的')}<button type="button" class="btn sm" data-act="sv-up" data-k="${esc(svKey(got))}">查看</button>` : ok(m?.state === 'done' ? '已带过来，进度没有变少' : '已带过来') : it?.s ? wait('正在复制') : `${bad ? flag(bad) : ''}${it?.stop ? '' : `<button type="button" class="btn sm" data-act="ver-bring" data-id="${esc(s.id)}"${attr('disabled', anyRunning())}>${bad ? '重试' : '带过来'}</button>`}`);
    }).join('') || '<li class="empty">旧目录里没有存档</li>';
  }
  if (SV.st !== 'ok') return '<li class="empty"><span class="spin dim"></span></li>';
  return svOf('user').map(s => {
    const c = svChk(s, big ? 'new' : 'cur'), x = c && (!big || c.v === newSpt()?.v) ? c.r : null, k = esc(svKey(s)), see = `<button type="button" class="btn sm" data-act="sv-up" data-k="${k}">查看</button>`;
    const sub = s.error ? '文件损坏，先在「存档」页处理' : `${esc(svSub(s))} · ${svWhen(s.mtime)}${big && x?.mods.length ? ` · 有 ${x.mods.length} 个模组的内容${x.mods.some(m => m.state === 'park') ? '，会先收起来' : ''}` : ''}`;
    if (s.error) return row(s, k, sub, flag('读不出来') + see);
    if (!s.ready) return row(s, k, sub, dim('没有角色'));
    if (c?.err) return row(s, k, sub, dim('没有查到') + see);
    if (!x) return row(s, k, sub, dim('正在检查'));
    if (x.stop) return row(s, k, sub, flag(big ? '带不过去' : SVSTOP[x.stop][0]) + see);
    if (x.need) return row(s, k, sub, flag(`<span><span class="num">${x.need}</span> 处要处理</span>`) + (big || !svEdit(s) ? see : `<button type="button" class="btn sm" data-act="ver-fix" data-k="${k}">修复…</button>`));
    return row(s, k, sub, ok(big ? '能带过去' : '能用') + (big ? see : ''));
  }).join('') || '<li class="empty">还没有存档</li>';
}

// ---------------- 第 3 步：模组 ----------------
const verRows = () => { const r = curRun(); return r?.on === VP.on ? runRows(r) : sgDone(VP.on) ? sgRows(VP.on) : []; };
/** 从来源装某个版本。GitHub 上的先找到这个版本的文件 */
async function vInstall(src, version, targets, force) {
  if (!await ensureArchiveDir()) throw new Error('已取消：尚未设置模组压缩包目录');
  if (!isGh(src.id)) return installAsking('/api/forge/install', { id: src.id, version, targets, force, confirmExisting: true, withDependencies: true });
  const p = await api('/api/github/project?url=' + encodeURIComponent(src.name));
  if (p.status !== 'ok') throw new Error(p.status === 'limited' ? 'GitHub 暂时不让查了，过一会儿再试' : p.error || '没有读到这个 GitHub 项目');
  const hit = p.releases.map(rel => ({ rel, f: rel.files.find(f => f.id === src.id && !f.no && (f.version || rel.version) === version) })).find(x => x.f);
  if (!hit) throw new Error(`这个项目里没有找到 ${version} 的文件`);
  const r = await installAsking('/api/github/download', { repo: p.repo, tag: hit.rel.tag, files: [hit.f.name], targets, install: true, force });
  return r.cancelled ? r : r.results?.[0] || r;
}
async function doRow(row, r) {
  const { x, it } = row, ends = runEnds(x);
  if (row.act === 'off') {
    for (const e of ends) for (const p of endParts(it, e)) if (!p.mod.protected && p.mod.enabled) await post('/api/mods/toggle', { project: e, component: p.mod.component, key: p.mod.key, enable: false });
    log(`已关闭 ${row.name}`, 'ok'); return;
  }
  const swap = row.act === 'swap', force = row.act === 'try', arc = !swap && !row.to && D.archives.some(a => a.name === x.archive) ? x.archive : '';
  const src = swap ? row.alt : x.src, ver = swap ? row.alt.version : row.to || x.cur;
  let res;
  if (!swap && !r.big && it?.link && row.to) {
    const at = ends.filter(e => endParts(it, e).length);
    if (!await ensureArchiveDir()) throw new Error('已取消：尚未设置模组压缩包目录');
    res = await installAsking('/api/updates/install', { id: it.link.id, ends: at.map(project => ({ project, version: row.to })) });
  } else if (arc) res = await installAsking('/api/archives/install', { names: [arc], targets: ends, force, forge: forgeHints([arc]) }).then(y => y.cancelled ? y : y.results?.[0]);
  else if (src && ver) res = await vInstall(src, ver, ends, force);
  else throw new Error('没有来源，也没有留着压缩包，要自己下载');
  if (res?.cancelled) throw new Error('已取消，没有改动文件');
  if (res?.compatMismatch) throw new Error(`包里写的是适配 SPT ${res.modCompat || '别的版本'}，没有装`);
  if (!res || res.ok === false) throw new Error(res?.error || '没有装上');
  if (res.profileBackup) log(res.profileBackup, 'info');
  // 补丁更新时原来的还装着，换成替代以后关掉它
  if (swap && !r.big && it) for (const e of ends) for (const p of endParts(it, e)) if (!p.mod.protected && p.mod.enabled) await post('/api/mods/toggle', { project: e, component: p.mod.component, key: p.mod.key, enable: false });
  log(`${swap ? row.alt.name : row.name} ${ver} ${r.big || swap ? '安装' : '更新'}完成`, 'ok');
}
async function vMods(tags) {
  const r = curRun(); if (!r || verBlocked()) return;
  const want = new Set(tags), rows = runTodo(runRows(r)).filter(x => want.has(x.tag)); if (!rows.length) return;
  VP.modRun = true; for (const x of rows) VP.md[x.tag] = { s: 'wait' }; vDraw(); watchDownloads();
  let good = 0;
  try {
    // 更新现在装着的：新版要的前置先问一次
    const ups = r.big ? [] : rows.filter(x => x.act === 'go' && x.it?.link && x.to).map(x => ({ id: x.tag, raw: x.it.link.id, news: runEnds(x.x).filter(e => endParts(x.it, e).length).map(project => ({ project, target: { version: x.to } })) }));
    if (ups.length) {
      const { needs } = await missingNeeds(ups), deps = needs.filter((d, i) => needs.findIndex(y => y.id === d.id && y.project === d.project) === i);
      if (deps.length) {
        const a = await askDeps(`要更新的模组缺少 ${uniq(deps.map(d => String(d.id))).length} 个前置`, deps, '只更新这些模组');
        if (a === 'cancel') { for (const x of rows) delete VP.md[x.tag]; return; }
        if (a === 'with') {
          const lost = [];
          for (const d of deps) lost.push(...await installDepsSequential([{ dep: d, parent: { id: d.parentId, name: d.parentName || '' } }], [d.project]));
          if (lost.length) toast(`有 ${uniq(lost.map(d => d.name)).length} 个前置没有装上：${uniq(lost.map(d => d.name)).join('、')}`, { k: 'warn' });
        }
      }
    }
    for (const x of rows) {
      VP.md[x.tag] = { s: 'run' }; vDraw();
      try { await doRow(x, r); delete VP.md[x.tag]; good++; }
      catch (e) { VP.md[x.tag] = { s: 'err', why: e.message }; log(`${x.name} 没有处理成：${e.message}`, 'err', { quiet: true }); }
      await refreshMods(); vDraw();
    }
    const bad = rows.length - good;
    toast(bad ? `处理好 ${good} 个，${bad} 个没有成功` : r.big ? `已装好 ${good} 个模组` : `已处理 ${good} 个模组`, bad ? { k: 'warn' } : {});
  } finally { VP.modRun = false; vDraw(); }
  syncUpdates();
}
on('ver-mods', el => vMods(el.dataset.id ? [el.dataset.id] : runTodo(verRows()).map(x => x.tag)));
/** 页面滚到下面时筛选，列表变短会让整页往上跳：留着够滚到现在这个位置的高度 */
on('ver-f', el => {
  const box = $('#scr-spt .vlist'), view = $('#scr-spt .view');
  VP.f = el.dataset.v; VP.tall = VP.f === 'all' ? 0 : Math.max(0, Math.ceil(view.scrollTop + view.clientHeight - view.scrollHeight + box.offsetHeight) + 2);
  soft('list'); rerender('spt');
});
/** 装不上的，去看看别的版本或者压缩包 */
on('ver-look', el => {
  const x = verRows().find(y => y.tag === el.dataset.id)?.x; if (!x) return;
  if (x.src) { if (isGh(x.src.id)) openGet(x.src.name, { key: x.src.id }); else openForgeFromMods(x.src.id); }
  else { MU.sub = 'arc'; MU.aq = x.archive; go('mods', { force: true }); }
});

// ---------------- 还剩什么、启动页的建议 ----------------
/** 大版本更新以后还没做的。补丁更新完就能玩，不算没做完 */
function verLeft(r) {
  const n = oldLeft().length, conv = needConv(), mods = runTodo(runRows(r)).length;
  return { n, conv, mods, any: !!(n || conv || mods), t: [n ? `${n} 个存档还没带过来` : conv ? '存档还要换算一次' : '', mods ? `${mods} 个模组还没装` : ''].filter(Boolean).join('，') };
}
function verTodo() {
  const r = curRun(), out = [];
  if (r) {
    const late = runRows(r).filter(x => x.nw && x.st !== 'done' && x.act !== 'drop' && x.act !== 'keep');
    const left = r.big && !r.hush ? verLeft(r) : null;
    if (late.length) out.push({ top: true, w: false, key: 'late', n: `${late.length} 个等着的模组有新版了`, d: `${late.slice(0, 3).map(x => `${x.name} ${x.to}`).join('、')}${late.length > 3 ? ' 等' : ''}，适配 SPT ${seriesOf(r.on)}`, a: '去安装', act: `data-act="ver-open" data-v="${esc(r.on)}"` });
    else if (left?.any) out.push({ top: true, w: false, key: 'plan', n: `更新到 SPT ${r.on} 还没做完`, d: left.t + '。', a: '接着做', act: `data-act="ver-open" data-v="${esc(r.on)}"`, x: 'data-act="ver-hush"', xt: '不再提示' });
  }
  if (VP.job) return out;
  const n = tipSpt(), more = n && newerSpts().filter(x => x.v !== n.v && !sptMuted(x.v)).at(-1);
  if (n) out.push({ w: false, key: 'rel', n: n.same ? `SPT 可以更新到 ${n.v}` : `SPT ${n.v} 发布了`, d: n.same ? `直接更新，存档和模组都留着。${more ? `另外还有大版本 ${more.v}。` : ''}` : `大版本，要另外装一套。现在的 ${n.cur} 不动，先看看模组能不能用。`, a: n.same ? '更新…' : '查看…', act: `data-act="ver-open" data-v="${esc(n.v)}"`, x: `data-act="todo-x" data-v="${esc(n.v)}"` });
  return out;
}
/** 进启动页时把建议要用到的读好 */
function verWarm() { const r = curRun(); if (!r) return; if (r.big && !r.hush) readOldSaves(r); lookLate(); }
on('ver-hush', () => { setRun({ hush: true }); rerender('launch'); toast('不再提示，可以在「版本」里接着做'); });

// ---------------- 总览 ----------------
const verPage = () => VP.see && VP.on && hasMain();
R.spt = () => { if (D.state) morph($('#scr-spt'), verPage() ? upHtml() : ovHtml()); };
R.sptdlg = () => { for (const x of [SA, SK]) if (x.d) drawDlg(x.d); if (VP.note) drawDlg(VP.note); };
function ovHtml() {
  if (!hasMain()) return `<header class="head"><h1>SPT 版本</h1></header><div class="view"><div class="empty" style="padding-top:110px"><b>还没有 SPT</b><button type="button" class="btn pri" data-act="go" data-go="setup">安装 SPT</button></div></div>`;
  const cur = detected('main')?.sptVersion || '?', news = newerSpts(), r = curRun(), left = r?.big ? verLeft(r) : null, run = anyRunning(), S = srvOnly(), j = VP.job, off = attr('disabled', run || !!VP.busy || !!j), rels = releaseList().length;
  const item = (n, i) => `<li class="opt vnr" data-key="${esc(n.v)}"><div><b>SPT <span class="num">${esc(n.v)}</span> <span class="vk${isBig(n.v) ? ' big' : ''}">${isBig(n.v) ? '大版本' : '补丁'}</span></b><small>${isBig(n.v) ? `游戏也要换${n.rel.gameVersion ? `成 EFT <span class="num">${esc(shortEft(n.rel.gameVersion))}</span>` : '版本'}，所以另外装一套，现在的 <span class="num">${esc(cur)}</span> 不动。模组要等作者适配。` : '直接更新现在的目录，存档、模组和设置都留着。'}</small></div><span class="dim num vsz">${isBig(n.v) ? '约 70 GB' : n.rel.bytes ? '下载 ' + fmtSize(n.rel.bytes) : ''}</span><button type="button" class="btn gho" data-act="ver-note" data-v="${esc(n.v)}">更新内容</button><button type="button" class="btn${i || left?.any ? '' : ' pri'}" data-act="ver-open" data-v="${esc(n.v)}">${j?.v === n.v ? '看进度' : '更新…'}</button></li>`;
  const sets = [{ main: D.state.mainPath, version: cur, fika: D.state.headlessPath || '', fikaVersion: detected('headless')?.sptVersion || '', cur: true }, ...(VP.ov?.sets || []).filter(x => pathKey(x.main) !== pathKey(D.state.mainPath))], seen = new Set(sets.flatMap(x => [x.main, x.fika]).filter(Boolean).map(pathKey));
  if (!S) for (const x of SU.found || []) if (!x.legacy && x.sptVersion && !seen.has(pathKey(x.path))) sets.push({ main: x.path, version: x.sptVersion, fika: '' });
  const set = x => `<li class="opt vst" data-key="${esc(x.main)}"><b class="num">${esc(x.version || '?')}</b><div>${x.fika ? `<div class="ep"><span>主端</span><span class="mono wrap">${esc(x.main)}</span><span>Fika 端</span><span><span class="mono wrap">${esc(x.fika)}</span>${x.fikaVersion && x.version && x.fikaVersion !== x.version ? ` <span class="flag">${ic('warn')}<span>SPT <span class="num">${esc(x.fikaVersion)}</span>，和主端不一样</span></span>` : ''}</span></div>` : `<span class="mono wrap">${esc(x.main)}</span>`}</div>${x.cur ? `<span class="good">${ic('chk')}现在用的</span>` : S ? '' : `<button type="button" class="btn sm" data-act="ver-switch" data-p="${esc(x.main)}" data-v="${esc(x.version)}" data-f="${esc(x.fika)}"${off}>换成这个…</button>`}</li>`;
  const backs = VP.ov?.backups || [];
  return `<header class="head"><h1>SPT 版本</h1><span class="dim">更新、换版本，或者退回去</span><div class="end"><button type="button" class="btn gho" data-act="ver-check"${attr('disabled', VP.ck)}>${VP.ck ? '<span class="spin"></span>' : ic('refresh')}检查更新</button></div></header>
  <div class="view vv" data-key="ov">
  ${left?.any ? `<section class="ub" role="status" data-key="part"><div><b>更新到 <span class="num">${esc(r.on)}</span> 还没做完</b><small>${left.t}</small></div><button type="button" class="btn pri" data-act="ver-open" data-v="${esc(r.on)}">接着做</button></section>` : ''}
  <section aria-labelledby="h-vn" data-key="news"><div class="sec"><h2 id="h-vn">${news.length ? '可以更新到' : '更新'}</h2><span class="dim">现在是 <span class="num">${esc(cur)}</span></span></div>
  <ul class="pan">${news.map(item).join('') || `<li class="opt">${rels ? `<span class="good">${ic('chk')}已经是最新版本</span>` : SU.relLoad ? '<span class="row dim" style="gap:8px"><span class="spin"></span>正在读取官方版本</span>' : `<span class="dim">没有读到官方版本${SU.warn ? '：' + esc(SU.warn) : ''}</span>`}</li>`}</ul></section>
  <section aria-labelledby="h-vs" data-key="sets"><div class="sec"><h2 id="h-vs">这台电脑上的 SPT</h2><span class="dim">${S ? '' : '换版本时整套一起换，模组和存档各用各的'}</span></div>
  <ul class="pan">${sets.map(set).join('')}</ul>
  <div class="row" style="gap:8px;margin-top:10px">${S ? '<button type="button" class="btn gho" data-act="srv-pick">更改目录…</button>' : `<button type="button" class="btn gho" data-act="ver-add"${off}>添加已经装好的…</button>`}<button type="button" class="btn gho" data-act="go" data-go="setup">另外装一套…</button>${run ? '<span class="dim">先停止正在运行的程序，才能更新或换版本</span>' : SU.finding ? '<span class="row dim" style="gap:8px"><span class="spin"></span>正在本机查找</span>' : ''}</div></section>
  ${backs.length ? `<section aria-labelledby="h-vb" data-key="backs"><div class="sec"><h2 id="h-vb">更新前的备份</h2></div><ul class="pan">${backs.map(b => `<li class="opt" data-key="${esc(b.id)}"><div><b>SPT <span class="num">${esc(b.from)}</span></b><small>${svWhen(Date.parse(b.at))} 更新到 <span class="num">${esc(b.to)}</span> 前自动留的，<span class="num">${fmtSize(b.bytes)}</span>${!b.here ? ` · <span class="mono wrap">${esc(b.path || '')}</span>` : ''}</small></div>${b.can && b.here ? '' : `<span class="dim">${b.here ? '那之后又换过版本，退不回去了' : '换回那一套才能退回'}</span>`}<button type="button" class="btn sm gho" data-act="ver-drop" data-id="${esc(b.id)}"${attr('disabled', !!VP.busy || !!j)}>删除</button>${b.can && b.here ? `<button type="button" class="btn sm" data-act="ver-back" data-id="${esc(b.id)}"${off}>退回…</button>` : ''}</li>`).join('')}</ul></section>` : ''}
  </div>`;
}
/** 更新内容 */
on('ver-note', el => {
  const v = el.dataset.v, rel = releaseOf(v); if (!rel || VP.note) return;
  VP.note = openDlg({
    onClose: () => { VP.note = null; },
    render: () => `<header class="dh"><div><h2>SPT <span class="num">${esc(v)}</span> 更新了什么</h2><p>${releaseMeta(rel).join(' · ')}</p></div><button type="button" class="icb bare" data-act="dlg-x" aria-label="关闭" title="关闭（Esc）">${ic('x')}</button></header>
    <div class="db">${rel.notes ? notesHtml(rel.notes) : '<p class="dim">这里没有读到更新内容，可以到发布页查看。</p>'}</div>
    <footer class="df">${newerSpts().some(n => n.v === v) && !sptMuted(v) ? `<button type="button" class="btn gho" data-act="ver-mute" data-v="${esc(v)}">不再提示这个版本</button>` : ''}<span class="end"><button type="button" class="btn" data-act="ext" data-url="${esc(releaseUrl(rel))}">在浏览器查看完整说明${ic('ext', 'width:13px;height:13px')}</button><button type="button" class="btn pri" data-act="dlg-x" data-af>关闭</button></span></footer>`,
  });
});
on('ver-mute', el => { closeDlg(VP.note); muteSpt(el.dataset.v); });

// ---------------- 更新某一个版本 ----------------
const needRow = (key, k, body, right = '<span></span>') => `<li data-key="${key}"><span class="${k === 'wait' ? 'spin dim' : k === 'info' ? 'dim' : k}"${k === 'wait' ? '' : ' style="display:grid"'}>${k === 'wait' ? '' : ic({ ok: 'chk', warn: 'warn', info: 'info' }[k])}</span><div>${body}</div>${right}</li>`;
function stepOne(v, big, r) {
  const j = VP.job?.v === v ? VP.job : null, c = VP.chk[v], x = c?.r, cur = detected('main')?.sptVersion || '?', live = anyRunning(), rel = releaseOf(v), num = t => `<span class="num">${esc(t)}</span>`;
  if (r) {
    const b = !r.big && VP.ov?.backups.find(y => y.id === r.backup && y.can && y.here), back = r.big && r.fromPath, two = !r.big && hasFika();
    return `<div class="pan"><div class="opt"><span class="ok" style="display:grid">${ic('chk')}</span><div style="flex:1;min-width:0"><b>已经是 SPT ${num(targetVer('main'))}</b><small>${r.big ? `主端换成了 <span class="mono wrap">${esc(r.main)}</span>。${esc(r.from)} 还在 <span class="mono wrap">${esc(r.fromPath)}</span>` : `${two ? '主端和 Fika 端都' : ''}更新好了${b ? '，换下来的文件留了备份' : ''}${r.edited?.length ? `。${esc(r.edited.join('、'))} 换成了新版的${b ? '，原来的在备份里' : ''}` : ''}`}</small></div>${back ? `<button type="button" class="btn sm" data-act="ver-switch" data-p="${esc(r.fromPath)}" data-v="${esc(r.from)}" data-f="${esc(r.fromFika || '')}"${attr('disabled', live || !!VP.busy)}><span>换回 ${num(r.from)}…</span></button>` : b ? `<button type="button" class="btn sm" data-act="ver-back" data-id="${esc(b.id)}"${attr('disabled', live || !!VP.busy)}><span>退回 ${num(r.from)}…</span></button>` : ''}</div></div>`;
  }
  if (j) {
    const L = stepsOf(j), task = DL.tasks.find(t => t.key === `spt-${v}` && t.status === 'running'), dl = !j.big ? 0 : j.way === 'man' ? 1 : -1, pct = i => i === j.i && i === dl && task?.total ? `<span class="num dim">${Math.floor(task.received / task.total * 100)}%</span>` : '<span></span>';
    return `<ul class="pan need vrun" role="status">${L.map((t, i) => `<li data-key="${i}">${i < j.i ? `<span class="ok" style="display:grid">${ic('chk')}</span>` : i === j.i ? '<span class="spin"></span>' : '<span class="vdot" aria-hidden="true"></span>'}<div${i > j.i ? ' class="dim"' : ''}>${esc(t)}${i === 2 && j.i === 2 && j.line && j.way === 'man' ? ` <span class="dim">${esc(j.line)}</span>` : ''}</div>${pct(i)}</li>`).join('')}</ul>
    ${j.way === 'inst' && j.i === 1 ? j.hold ? `<div class="note" style="margin-top:12px">${ic('warn')}<div><b>装好了，先停止正在运行的程序</b><p>服务端、启动器和游戏都停下以后，这里会自动换成新装的 SPT。</p></div><button type="button" class="btn sm" data-act="stop-all"${attr('disabled', PS.busy)}>停止全部</button></div>`
      : `<div class="note info" style="margin-top:12px">${ic('info')}<div><b>在安装器里选这个文件夹：<span class="mono wrap">${esc(j.dir)}</span></b><p>路径已经复制，直接粘贴就行。装好以后这里会自动接着做，关掉管理器再打开也可以。</p></div><button type="button" class="btn sm" data-act="copy" data-t="${esc(j.dir)}">再复制一次</button></div>` : ''}
    <div class="row vgo">${j.big ? j.way === 'inst' && j.i === 1 ? '<button type="button" class="btn" data-act="ver-stop">不等了</button>' : '' : j.i < 3 ? `<button type="button" class="btn" data-act="ver-stop"${attr('disabled', j.quit)}>取消</button>` : ''}<span class="dim">可以去别的页面，不影响更新</span></div>`;
  }
  const err = VP.err?.v === v ? `<div class="note bad" role="alert" style="margin-bottom:12px">${ic('warn')}<div><b>${esc(VP.err.t)}</b><p>${esc(VP.err.d)}</p></div><button type="button" class="btn sm" data-act="log-open">查看日志</button></div>` : '';
  const bad = c?.st === 'err' ? `<div class="note bad" role="alert" style="margin-bottom:12px">${ic('warn')}<div><b>没有检查成</b><p>${esc(c.err)}</p></div><button type="button" class="btn sm" data-act="ver-chk">重试</button></div>` : '';
  const stop = live ? needRow('live', 'warn', '<b>SPT 还在运行</b><small>服务端、启动器和游戏都要先关掉</small>', `<button type="button" class="btn sm" data-act="stop-all"${attr('disabled', PS.busy)}>停止全部</button>`) : '';
  const far = farOn() ? needRow('far', 'warn', '<b>服务端在别的电脑上</b><small>两边的 SPT 版本要一样才能连，那台电脑也要一起更新</small>') : '';
  const ch = rel?.runtimeChannel || runtimeChannelOf(v), rt = SU.rt?.channel === ch ? SU.rt : VP.rt[ch], min = rel?.runtimeMin || RUNTIME_MIN[ch] || '';
  const lack = !rt || rt.wait ? null : ['desktop', 'aspnetcore'].filter(k => rt[k] && !(rt[k].installed && !(min && versionLess(rt[k].version, min))));
  const net = lack === null ? needRow('rt', 'wait', '<b>.NET 运行库</b><small>正在检查</small>') : lack.length ? lack.map(k => needRow('rt-' + k, 'warn', `<b>缺少${k === 'desktop' ? ' .NET Desktop' : ' ASP.NET Core'} ${esc(ch.split('.')[0])}</b><small>要 <span class="num">${esc(min)}</span> 或更高。从 Microsoft 官方下载，安装时会请求管理员权限</small>`, `<button type="button" class="btn sm" data-act="su-runtime" data-kind="${k}" data-ch="${esc(ch)}"${attr('disabled', !!SU.busy)}>${SU.busy === 'rt' ? '<span class="spin"></span>' : ''}下载并安装</button>`)).join('') : needRow('rt', 'ok', `<b>.NET 运行库都有了</b><small>Desktop 和 ASP.NET Core ${esc(ch.split('.')[0])}</small>`);
  if (!big) {
    const ends = x?.ends || [{ id: 'main', path: D.state.mainPath, version: cur }, ...(hasFika() ? [{ id: 'headless', path: D.state.headlessPath, version: detected('headless')?.sptVersion || '?' }] : [])], n = x?.edited?.length || 0;
    const low = x?.freeBytes != null && x.freeBytes < 3e9;
    return `${err}${bad}<ul class="pan need">${ends.map(e => needRow(e.id, 'ok', `<b>${sideLabel(e.id === 'main' ? 'main' : 'headless')}</b><small class="mono wrap">${esc(e.path)}</small>`, `<span class="num dim">${esc(e.version)} → ${esc(v)}</span>`)).join('')}
    ${!x ? c?.st === 'err' ? '' : needRow('game', 'wait', '<b>游戏版本和设置</b><small>正在检查</small>') : x.fits === true ? needRow('game', 'ok', `<b>游戏不用换</b><small>两个版本都用 EFT ${num(x.need)}</small>`) : needRow('game', 'info', `<b>没能核对游戏版本</b><small>SPT ${num(v)} 需要 EFT ${num(x.need || '?')}${x.have ? `，现在是 ${num(x.have)}` : ''}</small>`)}
    ${lack?.length ? net : ''}${n ? needRow('edit', 'info', `<b>你改过 ${num(n)} 个 SPT 设置文件</b><small>${esc(x.edited.slice(0, 4).join('、'))}${n > 4 ? ' 等' : ''}。联机地址照旧；新版也改过的会换成新的，原来的留在备份里</small>`) : ''}${low ? needRow('low', 'warn', `<b>磁盘空间可能不够</b><small>备份和下载约要 3 GB，管理器所在的盘还有 ${num((x.freeBytes / 1073741824).toFixed(1))} GB</small>`) : ''}${far}${stop}</ul>
    <div class="row vgo"><button type="button" class="btn pri" data-act="ver-go"${attr('disabled', live || !x || c.st !== 'ok' || !!lack?.length || verBusy() || !!VP.job)}><span>更新到 ${num(v)}</span></button><span class="dim">${live ? '先停止正在运行的程序' : `更新前自动备份，出错会自动换回 ${num(cur)}`}</span><button type="button" class="lnk end dim" data-act="ver-file">用下载好的包…</button></div>`;
  }
  if (srvOnly()) return `<p class="vlead">SPT ${num(v)} 用的游戏版本不一样，不能盖在 ${num(cur)} 上，要另外装一套。装好以后到「联机」页把服务器目录换过去。</p><div class="row"><button type="button" class="btn pri" data-act="go" data-go="setup">去安装…</button></div>`;
  const inst = canInst(v), way = inst ? VP.way : 'man', dir = verDir(v), free = !VP.dir[v] || VP.dir[v].slice(0, 2).toLowerCase() === String(x?.dir || '').slice(0, 2).toLowerCase() ? x?.freeBytes : null, tight = free != null && free < 75e9, f = sgOf(v).res?.fika;
  const wayRow = (k, t, sub, extra, body, dis) => `<div class="way${way === k ? ' open' : ''}"><label><input type="radio" class="ck r" name="vway"${attr('checked', way === k)}${attr('disabled', dis)} data-change="ver-way" data-v="${k}"><span><b>${t}</b><small>${sub}</small></span><span class="dim">${extra}</span></label>${body ? fold(way === k, `<div class="wb">${body}</div>`) : ''}</div>`;
  const wait = way === 'man' && !VP.src.trim() ? '先选好游戏来源' : way === 'inst' && !VP.eft ? '先确认正版游戏已经更新' : '';
  return `${err}${bad}<p class="vlead">SPT ${num(v)} 用的游戏版本不一样，不能盖在 ${num(cur)} 上。现在这套不会动，随时能换回来。</p><ul class="pan need">
  ${x ? needRow('dir', tight ? 'warn' : 'ok', `<b>装到 <span class="mono wrap">${esc(dir)}</span></b><small>${way === 'man' ? '文件夹会自动建好。' : ''}要 ${num('70')} GB${free != null ? `，这个盘还有 ${num(Math.floor(free / 1073741824))} GB${tight ? '，不够用' : ''}` : ''}</small>`, '<button type="button" class="btn sm" data-act="ver-dir">更改…</button>') : c?.st === 'err' ? '' : needRow('dir', 'wait', '<b>装到哪里</b><small>正在找合适的位置</small>')}
  ${net}${usesFika() && f && f.ok !== true ? needRow('fika', 'warn', f.ok === false ? `<b>Fika 还不支持 ${num(seriesOf(v))}</b><small>换过去以后先不能联机。想联机就换回 ${num(cur)}，两端一起换</small>` : `<b>没能确认 Fika 支不支持 ${num(seriesOf(v))}</b><small>要联机的话，先到 Fika 的发布页看一下</small>`) : ''}${far}${stop}</ul>
  <div class="pan" role="radiogroup" aria-label="游戏文件从哪里来" style="margin-top:12px">${wayRow('inst', '从正版游戏复制', inst ? '用官方安装器，电脑上要装有正版《逃离塔科夫》' : `官方安装器只装最新的 ${num(newestRelease()?.version || '')}，装不了这个版本`, inst ? '推荐' : '', '', !inst)}
  ${wayRow('man', '我有现成的游戏文件', `EFT ${num(rel?.gameVersion || x?.need || '?')}，文件夹或压缩包都行`, '', `<div class="row" style="flex-wrap:nowrap;gap:8px"><input type="text" class="fld mono" aria-label="游戏来源" placeholder="E:\\Downloads\\EFT.7z" data-bind="VP.src" data-input="VP.src" value="${esc(VP.src)}" spellcheck="false"><button type="button" class="btn" data-act="ver-src" data-k="dir">选择目录…</button><button type="button" class="btn" data-act="ver-src" data-k="zip">选择压缩包…</button></div>`)}</div>
  ${way === 'inst' ? `<label class="lbl" style="margin-top:12px"><input type="checkbox" class="ck"${attr('checked', VP.eft)} data-change="ver-eft"><span>正版游戏已经更新到最新版，游戏和 BSG 启动器都关了</span></label>` : ''}
  <div class="row vgo"><button type="button" class="btn pri" data-act="ver-go"${attr('disabled', live || !x || !dir || !!wait || verBusy() || !!VP.job)}>${way === 'inst' ? '下载并运行安装器' : `<span>安装 ${num(v)}</span>`}</button><span class="dim">${live ? '先停止正在运行的程序' : wait || '装的时候可以接着做别的'}</span></div>`;
}
on('ver-chk', () => loadChk(VP.on));
function stepThree(v, big, r) {
  const s = sgOf(v), T = FATE_TEXT[big ? 'big' : 'fix'], box = (b, p, more = '', role = 'status') => `<div class="pan empty sge" role="${role}">${b}<p>${p}</p>${more}</div>`;
  if (!r && s.st === 'err') return box('<b>连不上，没有查到</b>', `${esc(s.err)}。不影响前两步，检查一下网络，或在设置里填写代理后重试。`, '<button type="button" class="btn sm" data-act="sg-again">重试</button>', 'alert');
  if (!r && !sgDone(v)) return box('<span class="spin dim"></span><b>正在看哪些模组有适配的版本</b>', '对照 Forge 和 GitHub 上的发布，不会改动任何文件。');
  const rows = verRows(), c = sgCount(rows), f = FATES.includes(VP.f) ? VP.f : 'all', list = rows.filter(x => f === 'all' || x.k === f), todo = runTodo(rows), offs = todo.filter(x => x.act === 'off').length, puts = todo.length - offs, live = anyRunning();
  if (!rows.length) return box('<b>没有别的模组</b>', '更新以后不用再处理模组。');
  const kind = x => ({ ok: `<span class="good">${ic('chk')}${T.ok}</span>`, up: `<span class="good">${ic('download')}${x.nw ? '刚有新版' : T.up}</span>`, no: `<span class="flag bad">${ic('warn')}${T.no}</span>`, ask: `<span class="flag">${ic('info')}${T.ask}</span>` })[x.k];
  const row = x => {
    const id = esc(x.tag), swap = x.act === 'swap', idle = !x.st || x.st === 'err', opts = [...FATE_ACTS[big ? 'big' : 'fix'][x.k], ...(x.alt ? [['swap', '换成替代']] : [])], er = x.st === 'err';
    const right = x.st === 'run' ? '<span class="row dim" style="gap:8px"><span class="spin"></span>正在处理</span>' : x.st === 'wait' ? '<span class="dim">排队中</span>' : x.st === 'done' ? `<span class="good">${ic('chk')}${x.act === 'off' ? '已关掉' : !big && x.act === 'go' ? '已更新' : '已装好'}</span>`
      : `${er && r && (x.x?.src || x.x?.archive) ? `<button type="button" class="btn sm gho" data-act="ver-look" data-id="${id}">自己选…</button>` : !er && (x.k === 'no' || x.k === 'ask') ? `<button type="button" class="btn sm gho" data-act="sg-alt" data-id="${id}">${x.alt ? '换一个…' : '找替代…'}</button>` : ''}${opts.length > 1 ? `<span class="selw" style="width:122px"><select class="sel" data-change="sg-pick" data-id="${id}" aria-label="怎么处理 ${esc(x.name)}">${opts.map(([a, t]) => `<option value="${a}"${attr('selected', a === x.act)}>${t}</option>`).join('')}</select></span>` : ''}${er && r && DOES.has(x.act) ? `<button type="button" class="btn sm" data-act="ver-mods" data-id="${id}"${attr('disabled', live || VP.modRun)}>重试</button>` : ''}`;
    return `<li class="sgr" data-key="${id}"><div class="ut"><span class="nm"><b>${esc(x.name)}</b><span class="num dim">${esc(verText(x.cur))}</span>${x.k === 'up' && x.st !== 'done' ? `<span class="dim" aria-label="换成">→</span><span class="num upd">${esc(x.to)}</span>` : ''}</span>${er ? `<span class="sub bad">${esc(x.why)}</span>` : swap && idle ? `<span class="sub upd">换成 ${esc(x.alt.name)} <span class="num">${esc(x.alt.version)}</span></span>` : `<span class="sub">${esc(sgWhy(x, v))}${x.m.why === 'unlinked' && x.it && idle && !r ? ` <button type="button" class="lnk" data-act="sg-link" data-id="${id}">关联来源</button>` : ''}</span>`}</div><span class="sgk">${kind(x)}</span><div class="us">${right}</div></li>`;
  };
  const wait = big ? rows.filter(x => x.k === 'no' && x.act === 'wait' && x.st !== 'done').length : 0;
  const actT = [puts ? `${big ? '装上' : '更新'} ${puts} 个` : '', offs ? `关掉 ${offs} 个` : ''].filter(Boolean).join('，');
  return `${!r && s.res?.warning ? `<div class="note" role="status" style="margin-bottom:12px">${ic('warn')}<div><b>有的来源没有连上</b><p>${esc(s.res.warning)}。查不到的按上次的结果判断，没有结果的列在「说不准」里。</p></div><button type="button" class="btn sm" data-act="sg-again">重新检查</button></div>` : ''}
  <div class="row vact">${seg([['all', '全部', rows.length], ...FATES.map(k => [k, T[k], c[k]])], f, 'ver-f')}<span class="row end">${r ? `<button type="button" class="btn gho" data-act="sg-again"${attr('disabled', VP.late || VP.modRun)}>${VP.late ? '<span class="spin"></span>' : ic('refresh')}重新检查</button>` : ''}${todo.length ? `${r ? '' : '<span class="dim">先做完第 1 步</span>'}<button type="button" class="btn pri" data-act="ver-mods"${attr('disabled', !r || live || VP.modRun || !!VP.job)}>${VP.modRun ? '<span class="spin"></span>' : ''}${actT}</button>` : ''}</span></div>
  <div class="vlist"${f !== 'all' && VP.tall ? ` style="min-height:${VP.tall}px"` : ''}><ul class="pan ul" data-blend="list" aria-label="更新后的模组">${list.map(row).join('') || '<li class="empty">没有这样的模组</li>'}</ul></div>
  ${wait ? `<p class="dim vft">没有新版的 <span class="num">${wait}</span> 个不会装进 ${esc(v)}，留在旧目录里。作者发布以后，启动页会提醒你。</p>` : ''}`;
}
function upHtml() {
  const v = VP.on, r0 = curRun(), r = r0?.on === v ? r0 : null, big = isBig(v), from = r ? r.from : detected('main')?.sptVersion || '?', left = r?.big ? verLeft(r) : null, live = anyRunning(), n = r?.big ? oldLeft().length : 0, conv = r?.big && needConv();
  const cur = !r ? 1 : n || conv ? 2 : 3, cls = i => cur === i ? ' now' : r && i < cur ? ' fin' : '', busy = grp('server').running || LN.single === 'server';
  const first = big && !r && svOf('user').map(s => svChk(s, 'new')).find(c => c?.v === v && c.r?.auto.length)?.r;
  const todo = r ? runTodo(runRows(r)).length : 0, waits = r?.big && runRows(r).some(x => x.k === 'no' && x.act === 'wait' && x.st !== 'done');
  const st = (i, title, head, body) => `<section class="st${cls(i)}" data-key="st${i}"><span class="n" aria-hidden="true">${i}</span><div><div class="sec"><h2>${title}</h2>${head}</div>${body}</div></section>`;
  return `<header class="head"><h1>更新到 SPT <span class="num">${esc(v)}</span></h1><span class="dim">从 <span class="num">${esc(from)}</span>，${big ? '大版本，另外装一套' : '直接更新现在的目录'}</span><div class="end">${releaseOf(v) ? `<button type="button" class="btn gho" data-act="ver-note" data-v="${esc(v)}">更新内容</button>` : ''}<button type="button" class="btn gho" data-act="ver-open">返回「版本」</button></div></header>
  <div class="view" data-key="up">
  ${st(1, 'SPT', '', stepOne(v, big, r))}
  ${st(2, '存档', `<button type="button" class="btn sm gho end" data-act="ver-ai">${ic('spark')}问问 AI</button>`, `<p class="vlead">${big ? r ? '从旧目录复制过来，旧的那份不会动。' : '装好以后复制过去，旧目录里的那份不会动。' : r ? '还在原来的位置，可以接着玩。' : '同一系列的存档可以直接用，留在原来的位置。更新前会自动备份。'}</p>
  ${conv ? `<div class="note info" style="margin-bottom:12px">${ic('info')}<div><b>还差一步：启动一次服务端</b><p>它会把存档换成新格式，换完管理器再核对进度有没有变少。</p></div><button type="button" class="btn sm" data-act="ver-conv"${attr('disabled', busy || PS.busy)}>${busy ? '<span class="spin"></span>' : ''}启动服务端</button></div>` : ''}
  <ul class="pan ul" aria-label="更新后的存档">${saveRows(r, big)}</ul>
  ${first ? `<div class="fl" style="margin-top:12px"><span>新版服务端第一次启动时会自动换算</span><ul class="tips">${first.auto.map(a => `<li>${esc(a.name)}：${esc(a.detail)}</li>`).join('')}</ul></div>` : ''}
  ${big && seriesOf(v) === '5.0.x' ? '<p class="dim vft">带过去的存档可以正常玩，但 5.0 的剧情先锁着，重置角色或升威望以后才开放。</p>' : ''}
  ${n > 1 ? `<div class="row vgo"><button type="button" class="btn pri" data-act="ver-bring"${attr('disabled', live || Object.values(VP.sv).some(x => x.s))}>全部带过来</button></div>` : ''}`)}
  ${st(3, '模组', r ? '' : '<span class="dim">先选好怎么处理，做完第 1 步再动手</span>', stepThree(v, big, r))}
  ${r && !live && !VP.modRun ? `<section class="ub vend" role="status" data-key="end"><div><b>${left?.any || todo ? '剩下的可以以后再做' : '都做完了'}</b><small>${left?.any ? `${left.t}。启动页会提醒你接着做。` : todo ? 'SPT 已经更新好，现在就能进游戏。模组随时可以回来更新。' : waits ? '没有新版的模组还在等作者，有消息会提醒你。' : '可以进游戏了。'}</small></div><button type="button" class="btn" data-act="go" data-go="launch">去启动</button></section>` : ''}
  </div>`;
}
/** 设置里的一行 */
function sptEnvText() {
  const l = newerSpts();
  return l.length ? `可以更新到 <span class="num">${l.map(n => esc(n.v)).join('</span> 或 <span class="num">')}</span>` : detected('main')?.sptVersion && newestRelease() ? '已经是最新版本' : '更新、换一套，或者另外装一套';
}
