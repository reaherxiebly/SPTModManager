'use strict';
/*
 * 模组更新与来源关联：检查更新、更新队列、自动更新，以及「模组更新」「关联更新来源」两个弹窗。
 * 来源可以是 Forge 上的模组，也可以是 GitHub 项目。只有确认过来源的模组（it.link）才检查和更新；
 * 按名称找到的同名模组、写在模组文件里的项目地址都只作提示，要用户确认才算关联。
 */
const UP = {
  res: null, at: 0, err: '', gh: null, busy: false, prep: false, sig: '', req: 0,
  tab: 'new', pick: {}, open: new Set(), more: '', fail: {},
  run: null, pumping: false, again: false, dlg: null,
  guess: new Map(), asking: new Set(), linking: '',
};
const CACHED = 7 * 24 * 60; // 分钟：这么久以内查过的直接用缓存判断，不联网
const upDraw = () => rerender('mods', 'updates', 'launch', 'set');
const verText = v => !v || v === '?' ? '版本不明' : v;
const uniq = list => [...new Set(list.filter(Boolean))];

// ---------------- 哪些模组能更新 ----------------
/** Fika 的组件在「联机」页更新，SPT 核心组件随 SPT 更新，不列在这里 */
const isFikaPart = it => (!it.core && it.protected) || it.isFikaServer || SLOTS.some(s => it.slots[s].installed.some(m => /^fika(core|server|headless|dedicated)?$/.test(normModKey(m.key))));
const linkable = it => it.anyInstalled && !it.core && !isFikaPart(it) && ENDS().some(e => endParts(it, e).length);
const usesFika = () => !!(detected('main')?.isFika || detected('headless')?.isFika);
const unlinkedItems = () => D.unified.filter(it => linkable(it) && !it.link);
const linkedItems = () => D.unified.filter(it => linkable(it) && it.link);
const whereText = ends => !hasFika() ? '' : ends.length > 1 ? '两端' : sideLabel(ends[0]);
const sptText = constraint => { const c = parseSptRange(constraint); return c ? compatShort(c).t : constraint || '未标注'; };

/**
 * 把检查结果和现在装着的模组对上，每个来源一行。
 * kind：new 可以更新 | ask GitHub 上的新版判断不了能不能装，要用户确认 | far 新版只适配别的系列 | ok 其他。
 * 模组编号由后端解释：界面里比较和当键用文字（row.id），传回后端用原值（row.raw），不转换、不拆开。
 */
function upView() {
  const run = UP.run, rows = [], seen = new Set();
  const itemsOf = id => D.unified.filter(it => linkable(it) && it.links.some(l => String(l.id) === id));
  const add = (id, m, its) => {
    const ends = (m?.ends || []).filter(e => e.project !== 'headless' || hasFika());
    const news = ends.filter(e => e.status === 'update' && e.target), asks = ends.filter(e => e.status === 'ask' && e.target && e.ask), far = ends.filter(e => e.status === 'far' && e.newest);
    const shown = news.length ? news : asks.length ? asks : ends, linkName = its[0]?.links.find(l => String(l.id) === id)?.name || '';
    rows.push({
      id, raw: m?.id ?? its[0]?.links.find(l => String(l.id) === id)?.id ?? id, its, news, asks, ends, name: (its.length === 1 ? its[0].name : '') || m?.name || linkName || '#' + id,
      src: srcText({ id, name: m?.name || linkName }), file: m?.file || '',
      from: uniq(shown.map(e => verText(e.version))).join(' / ') || verText(its[0]?.link?.version), to: uniq(news.map(e => e.target.version)).join(' / '),
      kind: news.length ? 'new' : asks.length ? 'ask' : far.length ? 'far' : 'ok', far: far[0]?.newest || null, checked: !!m?.checked, missing: !!m?.missing,
      unsure: ends.some(e => e.status === 'unknown') && !m?.missing, auto: its.some(it => it.links.some(l => String(l.id) === id && l.auto)),
      noFika: usesFika() && news.some(e => e.target.fika === 'incompatible'),
    });
    seen.add(id);
  };
  for (const m of UP.res?.mods || []) { const id = String(m.id), its = itemsOf(id); if (its.length) add(id, m, its); }
  for (const it of linkedItems()) for (const l of it.links) { const id = String(l.id); if (!seen.has(id)) add(id, null, itemsOf(id)); }
  rows.sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
  const news = rows.filter(r => r.kind === 'new' && !['wait', 'dep', 'work', 'done'].includes(run?.s[r.id]?.s));
  return { rows, news };
}
/** 要用户确认的新版为什么拿不准 */
const askText = a => a.why === 'file' ? '和现在用的文件名对不上，选一下用哪个文件' : `没写适配哪个 SPT 版本${a.was && a.spt ? `，上一个写明的 ${a.was} 适配 ${sptText(a.spt)}` : ''}`;
const rowOf = id => upView().rows.find(r => r.id === String(id));
const upPicked = r => UP.pick[r.id] ?? !r.noFika;
const upLocked = () => anyRunning();
/** 正在进行的更新：{ s: wait | dep | work | done | err, row, why } */
const runOf = id => UP.run?.s[id] || null;
const runDone = run => run.ids.filter(x => ['done', 'err'].includes(run.s[x].s)).length;
const runText = run => `正在更新 ${Math.min(runDone(run) + 1, run.ids.length)} / ${run.ids.length}`;
/** 这一项现在在做什么：下载进度来自下载任务 */
function workOf(st) {
  if (st.s === 'wait') return { t: '排队中' };
  if (st.s === 'dep') return { t: '正在安装前置', spin: true };
  const task = DL.tasks.find(t => st.keys.includes(t.key));
  if (!task) return { t: '正在准备', spin: true };
  if (task.status === 'running') return { t: '正在下载', bar: true, p: task.total ? Math.min(100, Math.floor(task.received / task.total * 100)) : null };
  return { t: '正在安装', spin: true };
}
/** 版本说明是 Markdown：只留文字和列表 */
function notesHtml(text, cls = '') {
  const plain = String(text || '').replace(/<\s*(br|\/p|\/li|\/h\d|\/div)\s*\/?>/gi, '\n').replace(/<[^>]*>/g, '').replace(/!\[[^\]]*\]\([^)]*\)/g, '')
    .replace(/&nbsp;/g, ' ').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&#39;/g, "'").replace(/&amp;/g, '&');
  const out = [];
  for (let line of plain.split(/\r?\n/)) {
    line = line.trim();
    if (!line || /^([-*_=]\s*){3,}$/.test(line)) continue;
    const head = /^#{1,6}\s+/.test(line);
    const t = esc(line.replace(/^#{1,6}\s+/, '').replace(/^>\s*/, '').replace(/^([-*+•]|\d+[.)])\s+/, ''))
      .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1').replace(/\*\*(.+?)\*\*/g, '<b>$1</b>').replace(/`([^`]+)`/g, '<span class="mono">$1</span>');
    out.push(head ? `<li class="lh"><b>${t}</b></li>` : `<li>${t}</li>`);
    if (out.length >= 60) break;
  }
  return `<ul class="tips ${cls}">${out.join('') || '<li class="lh dim">作者没有写更新内容</li>'}</ul>`;
}
const rowNotes = (r, cls) => { const from = r.news.length ? r.news : r.asks, list = uniq(from.map(e => e.target.version)).map(v => from.find(e => e.target.version === v).target); return list.map(t => (list.length > 1 ? `<p class="num" style="padding:8px 0 0">${esc(t.version)}</p>` : '') + notesHtml(t.notes, cls)).join(''); };

// ---------------- 检查更新 ----------------
/** 模组的关联和版本有没有变过：变了就用缓存重新对一遍 */
const linkSig = () => ['main', 'headless'].flatMap(w => ['server', 'client'].flatMap(s => (D.mods[w]?.[s] || []).filter(m => m.link).map(m => `${w}|${m.component}|${m.key}|${m.link.id}|${m.link.version}`))).join('\n');
function modsChanged() {
  locChanged();
  const sig = linkSig();
  if (sig === UP.sig) return;
  UP.sig = sig;
  if (UP.res && !UP.busy && !UP.run) syncUpdates();
}
function takeUpdates(r) {
  UP.res = r; UP.at = r.checkedAt || 0; UP.err = r.warning || ''; UP.gh = r.github || null; UP.sig = linkSig();
}
/** 用已有的结果重新判断，不打扰界面 */
async function syncUpdates() {
  if (UP.busy) { UP.again = true; return; } // 等正在进行的检查做完再对一遍
  const req = ++UP.req;
  try { const r = await post('/api/updates', { maxAge: CACHED }); if (req === UP.req) takeUpdates(r); }
  catch (e) { log('刷新模组更新状态失败：' + e.message, 'warn'); }
  upDraw();
}
/** maxAge：多少分钟内查过的不再联网。检查完，开了自动更新的直接装好；auto 为 false 时只检查 */
async function checkUpdates(maxAge = 0, auto = true) {
  if (UP.busy || UP.run) return;
  UP.req++; UP.busy = true; upDraw();
  let news = [];
  try {
    const r = await post('/api/updates', { maxAge });
    takeUpdates(r); UP.pick = {}; UP.fail = {};
    if (!maxAge) for (const [k, v] of UP.guess) if (!v) UP.guess.delete(k);
    const view = upView(), asks = view.rows.filter(x => x.kind === 'ask').length;
    news = view.news;
    if (UP.err) log('检查模组更新时连不上 Forge：' + UP.err, 'warn');
    if (UP.gh?.warning) log('检查模组更新时连不上 GitHub：' + UP.gh.warning, 'warn');
    if (ghLimited()) log(`GitHub 暂时不让查了，${clockText(UP.gh.limitedUntil)} 以后再检查 GitHub 来源的模组`, 'warn');
    if (!UP.err && !UP.gh?.warning && r.mods?.length) log(news.length ? `检查模组更新完成，${news.length} 个可以更新：${news.slice(0, 12).map(x => `${x.name} ${x.from} → ${x.to}`).join('、')}${news.length > 12 ? ' 等' : ''}` : asks ? `检查模组更新完成，${asks} 个需要确认` : '检查模组更新完成，已关联的模组都是最新版', 'ok');
  } catch (e) {
    UP.err = e.message; log('检查模组更新失败：' + e.message, 'err', { quiet: true });
  } finally { UP.busy = false; upDraw(); }
  if (UP.again) { UP.again = false; await syncUpdates(); }
  if (auto) await autoUpdate(news);
}
/** GitHub 限制了查询次数，还没到能再查的时候 */
const ghLimited = () => (UP.gh?.limitedUntil || 0) > Date.now();
/** 启动后检查一次：只查已关联的，没有关联就什么都不做 */
async function startupCheck() {
  // 刚打开就切到「模组」页时，列表会重新读一遍，等读完再看有没有关联过的
  for (let i = 0; i < 100 && ENDS().some(e => !D.mods[e]); i++) await sleep(200);
  if (!D.state || D.state.checkModUpdates === false || !linkedItems().length) return;
  await checkUpdates(360);
}
/** 自动更新：没有程序在运行、前置齐全时才装，否则留给用户处理 */
async function autoUpdate(news) {
  let rows = news.filter(r => r.auto && !r.noFika);
  if (!rows.length || UP.run) return;
  const names = l => l.map(r => r.name).join('、');
  try { renderProcs(await api('/api/procs')); } catch { return; }
  if (anyRunning() || LN.running) { log(`${names(rows)} 有新版本。程序正在运行，等下次检查再自动更新`, 'info'); return; }
  if (!hasValidArchiveDir()) { log(`${names(rows)} 有新版本。尚未设置有效的模组压缩包目录，没有自动更新`, 'info'); return; }
  const { needs, unknown } = await missingNeeds(rows), lack = new Set(needs.map(d => String(d.parentId))), blind = new Set(unknown.map(String).filter(id => !lack.has(id)));
  if (lack.size) log(`${names(rows.filter(r => lack.has(r.id)))} 的新版本需要先装前置，没有自动更新，请手动更新`, 'warn');
  if (blind.size) log(`${names(rows.filter(r => blind.has(r.id)))} 的新版本没能查到需要哪些前置，没有自动更新，等下次检查再试`, 'warn');
  rows = rows.filter(r => !lack.has(r.id) && !blind.has(r.id));
  if (!rows.length || UP.run) return;
  log(`开始自动更新：${rows.map(r => `${r.name} ${r.to}`).join('、')}`);
  startRun(rows, [], true);
}
/** needs：缺少的前置；unknown：没能查到前置的模组。手动更新时查不到也继续，自动更新时留给用户 */
async function missingNeeds(rows) {
  try { const r = await post('/api/updates/needs', { items: rows.flatMap(r => r.news.map(e => ({ id: r.raw, version: e.target.version, project: e.project }))) }); return { needs: r.needs || [], unknown: r.unknown || [] }; }
  catch (e) { log('检查前置失败：' + e.message, 'warn'); return { needs: [], unknown: rows.map(r => r.id) }; }
}

// ---------------- 更新队列：一个一个来，出错的跳过，没开始的可以停下 ----------------
/** 拿不准能不能装的新版，用户确认以后当作可以更新 */
const askToNew = r => ({ ...r, news: r.asks, to: uniq(r.asks.map(e => e.target.version)).join(' / ') });
/** 这些更新缺的前置，同一个版本只列一次 */
async function updateDeps(rows) {
  const { needs, unknown } = await missingNeeds(rows), deps = [];
  if (unknown.length) log(`没能查到 ${rows.filter(r => unknown.map(String).includes(r.id)).map(r => r.name).join('、')} 的新版本需要哪些前置，继续更新`, 'warn');
  for (const d of needs) {
    const same = deps.find(x => x.id === d.id && x.version === d.version);
    if (same) { same.projects.push(d.project); continue; }
    deps.push({ ...d, projects: [d.project], parentName: rows.length > 1 ? rows.find(r => r.id === String(d.parentId))?.name || '' : '' });
  }
  return deps;
}
/** 有适合的版本、装得上的前置 */
const depCan = d => d.downloadable && !d.conflict;
/** sure：用户已经确认过，拿不准的新版也装 */
async function runUpdates(ids, sure = false) {
  if (UP.prep) return;
  const want = new Set(ids.map(String)), busy = x => ['wait', 'dep', 'work'].includes(runOf(x)?.s);
  const rows = upView().rows.filter(r => want.has(r.id) && !busy(r.id)).map(r => sure && r.kind === 'ask' ? askToNew(r) : r).filter(r => r.news.length);
  if (!rows.length) return;
  if (upLocked()) { toast('程序正在运行，先停止再更新模组', { k: 'warn', act: '停止全部', run: stopAll }); return; }
  if (!await ensureArchiveDir()) return;
  UP.prep = true; upDraw();
  let deps = [];
  try {
    deps = await updateDeps(rows);
    if (deps.length) {
      const v = await askDeps(rows.length === 1 ? `${rows[0].name} ${rows[0].to} 需要前置模组` : `要更新的模组缺少 ${deps.length} 个前置`, deps, rows.length === 1 ? '只更新模组' : '只更新这些模组');
      if (v === 'cancel') { log('已取消更新', 'warn'); return; }
      // 窗口里已经写明装不了的，不能因为它让整个更新失败
      const bad = deps.filter(d => !depCan(d));
      if (v === 'with' && bad.length) log(`没有适合的版本，要自己装的前置：${bad.map(d => d.name).join('、')}`, 'warn');
      deps = v === 'with' ? deps.filter(depCan) : [];
    }
  } finally { UP.prep = false; upDraw(); }
  startRun(rows, deps, false, sure);
}
function startRun(rows, deps, auto, sure = false) {
  const run = UP.run ||= { ids: [], s: {}, auto };
  if (!auto) run.auto = false;
  for (const r of rows) {
    delete UP.fail[r.id];
    if (!run.ids.includes(r.id)) run.ids.push(r.id);
    const keys = uniq(r.news.map(e => e.target.task || dlKeyForForge(r.id, e.target.version)));
    run.s[r.id] = { s: 'wait', row: r, keys, deps: deps.filter(d => String(d.parentId) === r.id), why: '', told: false, sure, auto };
    for (const k of keys) DL.retry.set(k, () => runUpdates([r.id], sure));
  }
  upDraw();
  pumpUpdates();
}
async function pumpUpdates() {
  if (UP.pumping) return;
  UP.pumping = true;
  const run = UP.run;
  try {
    for (;;) {
      const id = run.ids.find(x => run.s[x].s === 'wait');
      if (!id) break;
      await updateOne(run.s[id], id);
    }
  } finally { UP.pumping = false; }
  await endRun(run);
}
async function updateOne(st, id) {
  const r = st.row;
  try {
    for (const d of st.deps) {
      st.s = 'dep'; upDraw();
      if ((await installDepsSequential([{ dep: d, parent: { id: r.raw, name: r.name } }], d.projects)).length) throw new Error(`前置 ${d.name} 没有装上`);
    }
    st.s = 'work'; upDraw();
    watchDownloads();
    const body = { id: r.raw, ends: r.news.map(e => ({ project: e.project, version: e.target.version })) };
    // 自动更新时没人盯着，会覆盖其他模组的文件就不装，留给用户决定
    const res = await (st.auto ? post : installAsking)('/api/updates/install', body);
    if (res?.cancelled) { st.s = 'err'; st.why = UP.fail[id] = '已取消，没有改动文件'; log(`已取消更新 ${r.name}，没有改动任何文件`, 'warn'); upDraw(); return; }
    if (res?.conflicts?.length) throw new Error(`会改掉「${uniq(res.conflicts.map(g => g.owner)).join('、')}」的文件，没有自动更新，请手动更新`);
    if (res?.ok === false) throw new Error(res.error || '更新没有完成');
    st.s = 'done'; delete UP.fail[id];
    log(`${r.name} 已从 ${r.from === '版本不明' ? '未知版本' : r.from} 更新到 ${r.to} → ${installedText(res?.installed) || r.news.map(e => sideLabel(e.project)).join('、')}`, 'ok');
    if (res?.profileBackup) log(res.profileBackup, 'info');
  } catch (e) {
    st.s = 'err'; st.why = UP.fail[id] = e.message;
    log(`更新 ${r.name} 失败：${e.message}`, 'err', { quiet: !!UP.dlg });
  }
  upDraw();
  await refreshMods();
}
async function endRun(run) {
  const fin = run.ids.filter(x => run.s[x].s === 'done' && !run.s[x].told);
  fin.forEach(x => { run.s[x].told = true; });
  const r = fin.length === 1 ? run.s[fin[0]].row : null;
  if (run.auto && fin.length) toast(r ? `已自动更新 ${r.name} 到 ${r.to}` : `已自动更新 ${fin.length} 个模组`, { act: '查看', run: () => openUpdates('ok') });
  else if (fin.length) toast(r ? `${r.name} 已更新到 ${r.to}` : `已更新 ${fin.length} 个模组`);
  await syncUpdates();
  await sleep(700); // 「已更新」停一下再收走
  if (UP.run === run && !UP.pumping) { UP.run = null; UP.pick = {}; upDraw(); }
}
/** 需要确认的新版：没写适配版本的先问一句；文件名变了的去选文件 */
async function sureUpdate(id) {
  const r = rowOf(id); if (!r?.asks.length) return;
  const e = r.asks[0], v = uniq(r.asks.map(x => x.target.version)).join(' / ');
  if (e.ask.why === 'file') { openLink(r.its[0], r.its[0].links.find(l => String(l.id) === r.id), { newFile: true }); return; }
  if (upLocked()) { toast('程序正在运行，先停止再更新模组', { k: 'warn', act: '停止全部', run: stopAll }); return; }
  const back = r.from === '版本不明' ? '原来的压缩包' : r.from;
  if (!await ask({ title: `更新 ${r.name} 到 ${v}？`, text: `作者没有写 ${v} 适配哪个 SPT 版本。下载后会先看压缩包里写的版本，发现不适配就不安装。装上后有问题，可以在压缩包里换回 ${back}。`, ok: '下载并更新' })) return;
  if (UP.dlg) UP.tab = 'new';
  return runUpdates([r.id], true);
}
function stopUpdates() {
  const run = UP.run; if (!run) return;
  run.ids = run.ids.filter(x => run.s[x].s !== 'wait' || (delete run.s[x], false));
  log('已停止剩余的更新，正在进行的这一个会做完', 'warn');
  upDraw();
}
// 下载进度变化时，进度条和详情里的文字跟着走
setInterval(() => { if (UP.run && DL.tasks.length) rerender('updates', 'mods'); }, 600);

// ---------------- 弹窗：模组更新 ----------------
function openUpdates(tab = 'new') {
  if (UP.dlg) return;
  UP.tab = tab; UP.open.clear();
  if (!UP.run) UP.pick = {};
  UP.dlg = openDlg({ cls: 'w fix', render: updatesHtml, onClose: () => { UP.dlg = null; upDraw(); } });
  if (tab === 'none') loadGuesses(unlinkedItems());
  if (UP.run || UP.busy) return;
  if (tab === 'new' && !upView().rows.some(r => r.kind === 'new' || r.kind === 'ask') && linkedItems().length) checkUpdates();
  else if (!UP.res && linkedItems().length) syncUpdates();
}
R.updates = () => { if (UP.dlg) drawDlg(UP.dlg); };
const checkedText = () => { if (!UP.at) return ''; const t = fmtDate(UP.at).split(' '); return new Date(UP.at).toDateString() === new Date().toDateString() ? t[1] : `${fmtDay(UP.at)} ${t[1]}`; };
function updatesHtml() {
  const { rows, news } = upView(), run = UP.run, lock = upLocked(), none = unlinkedItems();
  // 更新途中已经装好的那几行也留在列表里，做完再一起收走
  const shown = [...news, ...(run ? run.ids.filter(x => !news.some(r => r.id === x)).map(x => run.s[x].row) : [])].sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
  const inRun = r => !!run && run.ids.includes(r.id);
  const asks = rows.filter(r => r.kind === 'ask' && !inRun(r)), cur = UP.tab === 'ask' && !asks.length ? 'new' : UP.tab;
  const far = rows.filter(r => r.kind === 'far' && !inRun(r)), ok = rows.filter(r => r.kind === 'ok' && !inRun(r)), picked = news.filter(upPicked);
  const vers = uniq(ENDS().map(e => detected(e)?.sptVersion)).join(' / ') || '当前版本';
  const row = r => {
    const st = runOf(r.id), w = st && ['wait', 'dep', 'work'].includes(st.s) ? workOf(st) : null, why = st?.s === 'err' ? st.why : !st && UP.fail[r.id] || '', t = r.news[0]?.target;
    const meta = [whereText(r.news.map(e => e.project)), t.constraint || !isGh(r.id) ? `SPT ${sptText(t.constraint)}${t.level === 'series' ? '（同系列）' : ''}` : '没写适配版本', fmtDay(t.published), t.size ? fmtSize(t.size) : '', isGh(r.id) ? 'GitHub' : ''].filter(Boolean).join(' · ');
    const open = UP.open.has(r.id);
    const right = w ? (w.bar ? `<span class="dim">正在下载</span><span class="bar${w.p == null ? ' ind' : ''}" style="width:110px"><i style="width:${w.p ?? 34}%"></i></span>` : `${w.spin ? '<span class="spin dim"></span>' : ''}<span class="dim">${w.t}</span>`)
      : st?.s === 'done' ? `<span class="good">${ic('chk')}已更新</span>`
      : why ? `<span class="bad" title="${esc(why)}">${esc(why)}</span><button type="button" class="btn sm" data-act="up-one" data-id="${esc(r.id)}"${attr('disabled', lock || UP.prep)}>重试</button>`
      : `<button type="button" class="btn sm" data-act="up-one" data-id="${esc(r.id)}"${attr('disabled', lock || UP.prep)}>更新</button>`;
    return `<li data-key="${esc(r.id)}"><div class="ur">${tick(st ? st.s !== 'done' : upPicked(r), 'up-pick', ` data-id="${esc(r.id)}"`, '选择 ' + r.name, { dis: !!run })}<div class="ut"><span class="nm"><b>${esc(r.name)}</b><span class="num dim">${esc(r.from)}</span><span class="dim" aria-label="更新到">→</span><span class="num upd">${esc(r.to)}</span></span><span class="sub">${esc(meta)}${r.noFika ? '<span class="warn"> · 和 Fika 不兼容</span>' : ''} <button type="button" class="lnk" data-act="up-log" data-id="${esc(r.id)}" aria-expanded="${open}">更新内容</button></span></div>
    <div class="us" role="status">${right}</div></div>${fold(open, rowNotes(r, 'ulog'))}</li>`;
  };
  const bodyNew = shown.length ? `<ul class="pan ul" aria-label="可以更新的模组">${shown.map(row).join('')}</ul>`
    : `<div class="pan empty"><b>${asks.length ? '没有可以直接更新的模组' : rows.length ? '已关联的模组都是最新版' : '还没有关联来源的模组'}</b>${none.length ? `<p>${rows.length ? '还' : ''}有 <span class="num">${none.length}</span> 个模组没有关联来源，只能手动更新。</p><button type="button" class="btn sm" data-act="up-tab" data-v="none">去关联</button>` : ''}</div>`;
  const bodyAsk = `<p class="dim">这些新版来自 GitHub，管理器判断不了能不能直接装，所以不会自动更新。看过更新内容再决定。</p><ul class="pan ul" aria-label="需要确认的更新">${asks.map(r => {
    const e = r.asks[0], file = e.ask.why === 'file', open = UP.open.has(r.id), id = esc(r.id), why = UP.fail[r.id];
    return `<li data-key="${id}"><div class="ur two2"><div class="ut"><span class="nm"><b>${esc(r.name)}</b><span class="num dim">${esc(r.from)}</span><span class="dim" aria-label="更新到">→</span><span class="num">${esc(uniq(r.asks.map(x => x.target.version)).join(' / '))}</span></span><span class="sub">${esc(askText(e.ask))}${e.target.published ? ` · <span class="num">${esc(fmtDay(e.target.published))}</span>` : ''} <button type="button" class="lnk" data-act="up-log" data-id="${id}" aria-expanded="${open}">更新内容</button></span></div><div class="us">${why ? `<span class="bad" title="${esc(why)}">${esc(why)}</span>` : ''}<button type="button" class="btn sm" data-act="up-sure" data-id="${id}"${attr('disabled', UP.prep || (lock && !file))}>${file ? '选择文件…' : why ? '重试…' : '更新…'}</button></div></div>${fold(open, rowNotes(r, 'ulog two2'))}</li>`;
  }).join('')}</ul>`;
  const bodyFar = `<p class="dim">这些模组有更新的版本，但只适配别的 SPT 系列。现在装的版本可以继续用。</p><ul class="pan ul">${far.map(r => `<li class="ur two2" data-key="${esc(r.id)}"><div class="ut"><span class="nm"><b>${esc(r.name)}</b><span class="num dim">${esc(r.from)}</span></span></div><div class="us"><span class="num">${esc(r.far.version)}</span><span class="flag">${ic('warn')}<span>仅 <span class="num">${esc(sptText(r.far.constraint))}</span></span></span></div></li>`).join('') || '<li class="empty">没有这样的模组</li>'}</ul>`;
  const bodyNone = `<p class="dim">没有关联的模组只能手动更新。指明它来自 Forge 上的哪个模组，或者哪个 GitHub 项目，就能在这里检查和更新。</p><ul class="pan ul">${none.map(it => {
    const g = UP.guess.get(it.id), id = esc(it.id), wait = UP.asking.has(it.id), lk = UP.linking === it.id;
    return `<li class="ur two2" data-key="${id}"><div class="ut"><span class="nm"><b>${esc(it.name)}</b><span class="num dim">${esc(verText(it.version))}</span><span class="dim">${whereText(ENDS().filter(e => endParts(it, e).length))}</span></span><span class="sub">${wait ? '正在 Forge 上找同名的模组' : g?.gh ? `模组文件里写着 GitHub 项目 <span class="mono">${esc(g.name)}</span>` : g ? `Forge 上有${g.confidence === 'exact' ? '同名' : '名称相近'}的「${esc(g.name)}」${g.author ? `，作者 ${esc(g.author)}` : ''}` : UP.guess.has(it.id) ? 'Forge 上没有找到同名的模组' : '指明它来自哪里'}</span></div>
    <div class="us">${g ? `<button type="button" class="btn sm gho" data-act="up-link" data-id="${id}"${attr('disabled', lk)}>选别的…</button><button type="button" class="btn sm" data-act="up-quick" data-id="${id}"${attr('disabled', !!UP.linking)}>${lk ? '<span class="spin"></span>' : ''}关联</button>` : `<button type="button" class="btn sm" data-act="up-link" data-id="${id}">关联…</button>`}</div></li>`;
  }).join('') || '<li class="empty">所有模组都已经关联</li>'}</ul>`;
  const bodyOk = `<ul class="pan ul">${ok.map(r => `<li class="ur two2" data-key="${esc(r.id)}"><div class="ut"><span class="nm"><b>${esc(r.name)}</b><span class="num dim">${esc(r.from)}</span></span><span class="sub">关联到 ${esc(r.src)}${r.missing ? ` · ${srcName(r.id)} 上已经找不到${isGh(r.id) ? '这个项目' : '这个模组'}` : r.unsure ? ' · 还没有查到它的版本' : !r.checked ? ' · 还没有检查过' : ''}</span></div><div class="us"><span class="dim">自动更新</span>${sw(String(r.auto), 'up-auto', r.name + ' 自动更新', ` data-id="${esc(r.id)}"`, { title: '检查到适配的新版本后自动装好' })}</div></li>`).join('') || '<li class="empty">还没有已是最新版的模组</li>'}</ul>`;
  const tabs = seg([['new', '可更新', shown.length], ...(asks.length ? [['ask', '需要确认', asks.length]] : []), ['far', '新版不适配', far.length], ['none', '没有关联', none.length], ['ok', '已是最新', ok.length]], cur, 'up-tab', '', rows.length + none.length);
  const at = checkedText(), canGo = !!picked.length && !lock && !UP.busy && !UP.prep;
  const foot = run ? `<span class="end"><span class="lk dim" role="status"><span class="spin"></span><span>${runText(run)}</span></span>${run.ids.some(x => run.s[x].s === 'wait') ? '<button type="button" class="btn" data-act="up-stop">停止剩余的</button>' : ''}<button type="button" class="btn" data-act="dlg-x" title="更新会在后台继续" data-af>收起</button></span>`
    : `<button type="button" class="btn gho sm" data-act="up-check"${attr('disabled', UP.busy || UP.prep)}>重新检查</button><span class="end"><button type="button" class="btn" data-act="dlg-x"${canGo ? '' : ' data-af'}>关闭</button><button type="button" class="btn pri" data-act="up-go"${attr('disabled', !canGo)}${canGo ? ' data-af' : ''}>${hold(UP.prep ? '<span class="spin"></span>正在检查前置' : picked.length ? `更新选中的 ${picked.length} 个` : '更新选中的', [`更新选中的 ${Math.max(10, news.length)} 个`, '正在检查前置'], true)}</button></span>`;
  return `${dlgHead('模组更新', `和 Forge、GitHub 上的发布对照，只更新到适配 SPT ${vers} 同系列的版本`)}
  ${UP.busy ? '<div class="recing upb" role="status" style="justify-content:center"><span class="spin"></span><span>正在检查已关联的模组</span></div>' : `<div class="db upb" style="gap:12px">
  ${UP.err ? `<div class="note bad" role="alert">${ic('warn')}<div><b>连不上 Forge</b><p>${at ? `下面是 <span class="num">${at}</span> 检查到的结果。` : ''}检查一下网络，或在设置里填写代理后重试。</p></div></div>` : ''}
  ${ghLimited() ? `<div class="note" role="status">${ic('warn')}<div><b>GitHub 暂时不让查了</b><p>${D.state?.githubToken?.saved && !D.state.githubToken.bad ? '这一小时的查询次数用完了' : '同一个网络每小时只能查 <span class="num">60</span> 次，填一个访问令牌就有 <span class="num">5,000</span> 次'}。<span class="num">${esc(clockText(UP.gh.limitedUntil))}</span> 以后再检查。GitHub 来源的模组显示的是上次的结果，Forge 的不受影响。</p></div>${D.state?.githubToken?.saved && !D.state.githubToken.bad ? '' : '<button type="button" class="btn sm" data-act="tk-open">填写令牌…</button>'}</div>`
    : UP.gh?.warning ? `<div class="note bad" role="alert">${ic('warn')}<div><b>连不上 GitHub</b><p>GitHub 来源的模组显示的是上次的结果。检查一下网络，或在设置里填写代理后重试。</p></div></div>` : ''}
  ${lock ? `<div class="note">${ic('lock')}<div><b>程序正在运行，暂时不能更新模组</b></div><button type="button" class="btn sm" data-act="stop-all"${attr('disabled', PS.busy)}>停止全部</button></div>` : ''}
  <div style="flex:none">${tabs}</div>
  ${{ new: bodyNew, ask: bodyAsk, far: bodyFar, none: bodyNone, ok: bodyOk }[cur]}</div>`}
  <footer class="df"><span class="dim">${at ? `上次检查 <span class="num">${at}</span>` : '还没有检查过'}</span>${foot}</footer>`;
}
on('up-open', el => openUpdates(el.dataset.tab || 'new'));
on('up-tab', el => { UP.tab = el.dataset.v; soft('dlg'); upDraw(); if (UP.tab === 'none') loadGuesses(unlinkedItems()); });
on('up-check', () => checkUpdates());
on('up-pick', el => { UP.pick[el.dataset.id] = el.checked; upDraw(); });
on('up-log', el => { const id = el.dataset.id; UP.open.has(id) ? UP.open.delete(id) : UP.open.add(id); upDraw(); });
on('up-one', el => runUpdates([el.dataset.id], !!UP.run?.s[el.dataset.id]?.sure));
on('up-sure', el => sureUpdate(el.dataset.id));
on('up-go', () => runUpdates(upView().news.filter(upPicked).map(r => r.id)));
on('up-stop', stopUpdates);
on('up-auto', el => setAuto(el.dataset.id, el.getAttribute('aria-checked') !== 'true'));

// ---------------- 关联：同名提示、一步关联、取消与撤销 ----------------
const linkParts = it => ENDS().flatMap(end => endParts(it, end).filter(p => !p.mod.protected).map(p => ({ project: end, component: p.mod.component, key: p.mod.key })));
const itemNames = it => uniq([it.rawName, ...SLOTS.flatMap(s => it.slots[s].installed.flatMap(m => [m.name, m.key]))]);
const itemVers = it => uniq([...SLOTS.flatMap(s => it.slots[s].installed.map(m => m.version)), it.version]);
const nameKey = s => normModKey(String(s || '').replace(/\(.*?\)|\[.*?\]/g, ''));
const alike = (names, other) => { const b = nameKey(other); return names.map(nameKey).some(a => a && b && (a === b || (a.length > 3 && b.includes(a)) || (b.length > 3 && a.includes(b)))); };
const forgeVersions = async id => (await api('/api/forge/mod?id=' + encodeURIComponent(id))).versions || [];
/** 给没有关联的模组找来源：Forge 上同名的，或者写在模组文件里的 GitHub 项目。找过的不再重复找 */
async function loadGuesses(items) {
  const want = items.filter(it => !UP.guess.has(it.id) && !UP.asking.has(it.id));
  for (const it of want) UP.asking.add(it.id);
  if (want.length) upDraw();
  for (let i = 0; i < want.length; i += 12) {
    const part = want.slice(i, i + 12);
    let found = {}, github = {};
    try { ({ found = {}, github = {} } = await post('/api/links/suggest', { items: part.map(it => ({ tag: it.id, name: it.rawName, key: linkParts(it)[0]?.key || '', parts: linkParts(it) })) })); }
    catch (e) { log('查找同名模组失败：' + e.message, 'warn'); }
    for (const it of part) {
      const f = found[it.id], repo = github[it.id];
      UP.asking.delete(it.id); UP.guess.set(it.id, repo && f?.confidence !== 'exact' ? { gh: true, name: repo } : f || null);
    }
    upDraw();
  }
}
let guessTimer = 0;
/** 详情里选中没有关联的模组时，停留一下再去找，避免快速切换时连续查询 */
function guessSoon(it) {
  if (!it || !linkable(it) || it.link || UP.guess.has(it.id) || UP.asking.has(it.id)) return;
  clearTimeout(guessTimer);
  guessTimer = setTimeout(() => { if (U.page === 'mods' && MU.sel === it.id) loadGuesses([it]); }, 300);
}
/** 同名而且版本也对得上时一步关联，否则打开弹窗让用户选。GitHub 项目还要能确定用哪个文件 */
async function quickLink(it) {
  const g = UP.guess.get(it.id);
  if (!g) { openLink(it); return; }
  UP.linking = it.id; upDraw();
  try {
    const vers = itemVers(it);
    if (g.gh) {
      const r = await api('/api/github/project?url=' + encodeURIComponent(g.name)), f = r.status === 'ok' && guessFile(r, itemNames(it));
      const v = f && ghVersions(r, f.id).find(x => vers.some(y => sameModVer(y, x.version)));
      if (v) { await linkItem(it, { id: f.id, name: r.repo, file: f.pattern }, v.version); return; }
    }
    const hit = g.confidence === 'exact' && (await forgeVersions(g.id)).find(v => vers.some(x => sameModVer(x, v.version)));
    if (hit) { await linkItem(it, g, hit.version); return; }
  } catch (e) { log(`关联 ${it.name} 失败：${e.message}`, 'err'); return; }
  finally { UP.linking = ''; upDraw(); }
  openLink(it, g);
}
/** auto 不传时保持原来的自动更新设置 */
async function linkItem(it, src, version, auto) {
  const id = String(src.id), old = it.links.filter(l => String(l.id) !== id);
  await post('/api/links', { items: linkParts(it), id: src.id, name: src.name, file: src.file || '', version, ...(auto === undefined ? {} : { auto }) });
  log(`已把 ${it.name} 关联到 ${srcText(src)}${version === '?' ? '（当前版本不确定）' : ' ' + version}${auto ? '，有新版本时自动更新' : ''}`, 'ok');
  await refreshMods();
  // 换了关联对象，原来那个没有别的模组在用时，它的自动更新也关掉
  for (const l of old) if (l.auto && !D.unified.some(x => x.links.some(y => y.id === l.id))) await post('/api/links/auto', { id: l.id, on: false }).catch(() => {});
  await syncUpdates();
  const r = rowOf(id), nv = r?.news.length ? r.to : '';
  if (nv && auto && !r.noFika && !upLocked()) { toast(`已关联 ${it.name}，正在更新到 ${nv}`); runUpdates([id]); }
  else toast(nv ? `已关联 ${it.name}，可以更新到 ${nv}` : `已关联 ${it.name}`, nv ? { act: '更新', run: () => runUpdates([id]) } : {});
}
async function unlinkItem(it) {
  const was = it.link, items = linkParts(it);
  if (!was) return;
  await post('/api/links/remove', { items });
  log(`已取消 ${it.name} 和 ${srcName(was.id)} 的关联，以后只能手动更新`, 'ok');
  toast(`已取消关联 ${it.name}`, { act: '撤销', run: async () => {
    try { await post('/api/links', { items, id: was.id, name: was.name, file: was.file || '', version: was.version || '?', auto: !!was.auto }); log(`已恢复 ${it.name} 和 ${srcName(was.id)} 的关联`, 'ok'); }
    catch (e) { log('恢复关联失败：' + e.message, 'err'); }
    await refreshMods();
  } });
  await refreshMods();
}
async function setAuto(id, on) {
  const links = D.unified.flatMap(it => SLOTS.flatMap(s => it.slots[s].installed)).map(m => m.link).filter(l => l && String(l.id) === String(id)), name = rowOf(id)?.name || '#' + id;
  const set = v => { for (const l of links) l.auto = v; upDraw(); };
  set(on); // 先滑过去，保存失败再退回
  try { await post('/api/links/auto', { id: links[0]?.id ?? id, on }); log(`${name}：已${on ? '开启' : '关闭'}自动更新`, 'ok'); }
  catch (e) { set(!on); log('保存自动更新设置失败：' + e.message, 'err'); }
}
const itemById = id => D.unified.find(x => x.id === id);
on('up-link', el => { const it = itemById(el.dataset.id); if (it) openLink(it); });
on('up-quick', el => { const it = itemById(el.dataset.id); if (it && !UP.linking) return quickLink(it); });
on('up-unlink', el => { const it = itemById(el.dataset.id); if (it) return unlinkItem(it); });

// ---------------- 弹窗：关联更新来源 ----------------
const LK = {};
bindRoot('LK', LK);
/** 关联已安装的模组。newFile：作者换了文件名，要重新选用哪个文件 */
function openLink(it, pick = it.link || UP.guess.get(it.id), { newFile = false } = {}) {
  const vers = itemVers(it);
  linkDialog({
    title: '关联更新来源', newFile, sub: [[it.name, vers[0]].filter(Boolean).join(' '), uniq(linkParts(it).map(p => p.key)).join('、')].filter(Boolean).join(' · '),
    label: '现在装的是哪个版本', names: itemNames(it), vers, unsure: true, canAuto: true, auto: !!it.link?.auto,
    pick: pick ? { ...pick } : null, sure: it.links.map(l => String(l.id)), ver: it.link && String(pick?.id) === String(it.link.id) ? it.link.version : '',
    save: (f, ver, auto) => linkItem(it, f, ver, auto),
  });
}
/** o：{ title, sub, label, names, vers, unsure, canAuto, auto, pick, sure, ver, newFile, save(来源, 版本, 自动更新) } */
function linkDialog(o) {
  const gh = !!o.pick && (o.pick.gh || isGh(o.pick.id)), pick = gh ? null : o.pick;
  if (LK.g) ghStop(LK.g);
  Object.assign(LK, { o, src: gh ? 'gh' : 'forge', q: pick?.name || o.names[0] || '', rows: null, load: false, err: '', pick, vs: null, vErr: '', ver: '', auto: o.auto, busy: false, fail: '', req: 0, vReq: 0 });
  Object.assign(LK, { g: ghState(gh ? o.pick.name : ''), gf: '', gv: '', hint: !!o.pick?.gh, more: false });
  LK.d = openDlg({ cls: 'fix', busy: () => LK.busy, render: linkHtml, onClose: () => { LK.req++; LK.vReq++; ghStop(LK.g); LK.d = null; clearTimeout(LK.timer); } });
  if (gh) { lookLink(0); return; }
  searchForge();
  if (LK.pick) loadLinkVersions(o.ver);
}
const lookLink = wait => ghLook(LK.g, drawLink, linkReady, wait);
/** 这个项目里能用来更新的文件，每种列一次。最新的发布里没有的放在 old：可能是同一个项目里别的模组，也可能是以前的文件名 */
function ghKinds(res) {
  const top = res.releases.find(r => !r.prerelease && r.files.some(f => !f.no)) || res.releases[0], seen = new Set(top.files.map(f => f.id)), old = [];
  for (const r of res.releases) for (const f of r.files) if (r !== top && !f.no && !seen.has(f.id)) { seen.add(f.id); old.push({ f, r }); }
  // 同一种文件按 SPT 版本分成几个上传时，只列适配当前的那个
  const best = new Map(); for (const f of top.files) if (!f.no) best.set(f.id, ghBest(top, f.id));
  return { top, files: top.files.filter(f => f.no || best.get(f.id) === f), old };
}
/** 猜用哪个文件：名称对得上的优先，只有一个主文件时就是它，都不行就让用户选 */
function guessFile(res, names) {
  const { files, old } = ghKinds(res), can = files.filter(f => !f.no), main = can.filter(f => !f.extra), like = f => alike(names, f.key);
  return main.find(like) || can.find(like) || old.find(x => like(x.f))?.f || (main.length === 1 ? main[0] : null);
}
function linkReady(res) {
  const { o } = LK, cur = o.pick && isGh(o.pick.id) ? String(o.pick.id) : '', all = ghKinds(res), has = id => all.files.find(f => f.id === id && !f.no) || all.old.find(x => x.f.id === id)?.f;
  const f = cur && has(cur) ? (o.newFile ? null : has(cur)) : o.newFile ? null : guessFile(res, o.names);
  LK.gf = ''; LK.gv = ''; LK.more = !!f && !all.files.includes(f);
  pickFile(f, o.ver);
}
/** 换文件后，已经选好的版本还在就留着，否则重新对照 */
function pickFile(f, prefer = LK.gv) {
  LK.gf = f?.id || '';
  const vs = ghVersions(LK.g.res, LK.gf), hit = vs.find(v => prefer && sameModVer(prefer, v.version)) || vs.find(v => LK.o.vers.some(x => sameModVer(x, v.version)));
  LK.gv = hit?.version || (prefer === '?' && LK.o.unsure ? '?' : '');
}
/** 选好的来源和版本；还没选全时是空的 */
function linkChoice() {
  if (LK.src === 'forge') return LK.pick && LK.ver ? { src: LK.pick, ver: LK.ver } : null;
  if (LK.g.st !== 'ok' || !LK.gf || !LK.gv) return null;
  const f = LK.g.res.releases.flatMap(r => r.files).find(x => x.id === LK.gf && !x.no);
  return { src: { id: f.id, name: LK.g.res.repo, file: f.pattern }, ver: LK.gv };
}
const drawLink = () => { if (LK.d) drawDlg(LK.d); };
async function searchForge() {
  const req = ++LK.req, q = String(LK.q || '').trim();
  LK.load = true; LK.err = ''; drawLink();
  try {
    const r = await api('/api/forge/search?q=' + encodeURIComponent(q));
    if (req !== LK.req) return;
    LK.rows = (r.results || []).slice(0, 5);
    // 已经选好的那个不在前几条里时放到最前面，免得看不见自己选了什么
    const on = LK.pick && LK.rows.find(x => String(x.id) === String(LK.pick.id));
    if (on) LK.pick = on;
    else if (LK.pick && q === LK.pick.name) LK.rows = [LK.pick, ...LK.rows].slice(0, 5);
    else if (LK.pick) { LK.pick = null; LK.vs = null; LK.ver = ''; }
  } catch (e) { if (req !== LK.req) return; LK.err = e.message; LK.rows = []; }
  LK.load = false; drawLink();
}
async function loadLinkVersions(prefer = '') {
  const req = ++LK.vReq, id = LK.pick.id;
  LK.vs = null; LK.vErr = ''; LK.ver = ''; drawLink();
  try {
    const vs = await forgeVersions(id);
    if (req !== LK.vReq) return;
    LK.vs = vs;
    const hit = vs.find(v => prefer && sameModVer(prefer, v.version)) || vs.find(v => LK.o.vers.some(x => sameModVer(x, v.version)));
    LK.ver = hit?.version || (prefer === '?' && LK.o.unsure ? '?' : '');
  } catch (e) { if (req !== LK.vReq) return; LK.vErr = e.message; LK.vs = []; }
  drawLink();
}
/** 「现在装的是哪个版本」这一栏，两种来源共用。vs 为 null 时正在读取 */
function linkVerHtml(vs, cur, bind, label = v => ghVer(v)) {
  const { o } = LK, known = vs?.find(v => o.vers.some(x => sameModVer(x, v.version)));
  return `<select class="sel" id="lk-v" data-bind="${bind}" data-change="lk-ver"${attr('disabled', !vs || LK.busy)}><option value="">${vs ? '选择版本' : '正在读取版本…'}</option>${(vs || []).map(v => `<option value="${esc(v.version)}"${attr('selected', v.version === cur)}>${esc(label(v))}</option>`).join('')}${o.unsure && vs ? `<option value="?"${attr('selected', cur === '?')}>不确定，当作旧版本</option>` : ''}</select>
    ${known && cur === known.version ? `<span class="good">${ic('chk')}和识别到的版本 <span class="num">${esc(o.vers.find(x => sameModVer(x, known.version)))}</span> 一致</span>` : vs && !known ? '<span class="dim">没有识别出能对上的版本号，需要你选一下。</span>' : ''}`;
}
const linkDiff = name => `<div class="note">${ic('warn')}<div><b>名称对不上，确认没有选错</b><p>关联后更新时，会用${name}的文件替换现在的文件。</p></div></div>`;
/** GitHub 一侧：项目地址 → 用哪个文件 → 现在是哪个版本 */
function linkGhHtml() {
  const { o, g } = LK, res = g.st === 'ok' ? g.res : null, link = o.pick && !o.pick.gh && isGh(o.pick.id) ? o.pick : null;
  const head = `<label class="fl"><span>项目地址</span><input type="text" class="fld mono" data-bind="LK.g.u" data-input="lk-u" placeholder="github.com/作者/项目" aria-label="GitHub 项目地址" value="${esc(g.u)}" spellcheck="false" data-af${attr('disabled', LK.busy)}>${LK.hint ? '<span class="dim">这个地址写在模组文件里</span>' : ''}</label>${ghStateHtml(g)}`;
  if (!res) return head;
  const { top, files, old } = ghKinds(res), pick = [...files, ...old.map(x => x.f)].find(f => f.id === LK.gf && !f.no), row = (f, more) => ghFileRow(f, 'radio', f === pick, 'lk-f', { tag: f.id, more, dis: LK.busy });
  const known = LK.hint || sameRepo(res.repo, link?.name) || alike(o.names, res.repo.split('/')[1]) || (pick && alike(o.names, pick.key));
  return `${head}<div class="fl"><span>以后用哪个文件更新<span class="end">来自最新的 <span class="num">${esc(top.version)}</span>，<span class="num">${esc(fmtDay(top.published))}</span></span></span><div class="pan ghf" role="radiogroup" aria-label="用哪个文件更新">${files.map(f => row(f)).join('')}${LK.more ? old.map(x => row(x.f, `${x.r.version}，${fmtDay(x.r.published)}`)).join('') : ''}</div>
  ${old.length && !LK.more ? `<button type="button" class="lnk" style="justify-self:start" data-act="lk-more">还有 <span class="num">${old.length}</span> 种文件只在更早的发布里</button>` : ''}${pick ? `<span class="dim">以后的版本会找 <span class="mono">${esc(pick.pattern)}</span> 这样的文件</span>` : ''}</div>
  <div class="fl"><label for="lk-v">${esc(o.label)}</label>${linkVerHtml(ghVersions(res, LK.gf), LK.gv, 'LK.gv')}</div>
  ${known ? '' : linkDiff('这个项目')}`;
}
function linkHtml() {
  const { o, pick, vs } = LK, gh = LK.src === 'gh';
  const list = LK.load && !LK.rows ? '<div class="empty"><span class="spin dim"></span></div>'
    : LK.err ? `<div class="empty" role="alert"><b>连不上 Forge</b><p>${esc(LK.err)}</p></div>`
    : LK.rows?.length ? LK.rows.map(x => `<div class="lkr" data-key="${esc(x.id)}"><label class="pk"><input type="radio" class="ck r" name="lk" data-change="lk-pick" data-id="${esc(x.id)}"${attr('checked', String(x.id) === String(pick?.id))}${attr('disabled', LK.busy)}><span><b>${esc(x.name)}</b><small>${esc(x.author || '')}</small></span><span class="dim">${x.downloads ? `<span class="num">${fmtCount(x.downloads)}</span> 次下载` : ''}</span></label><button type="button" class="icb bare" data-act="forge-web" data-fid="${esc(x.id)}" data-url="${esc(x.detailUrl || '')}" aria-label="在浏览器打开 ${esc(x.name)} 的 Forge 页面" title="在浏览器打开 Forge 页面">${ic('ext')}</button></div>`).join('')
    : `<div class="empty"><b>${String(LK.q || '').trim() ? '没有找到' : '输入名称开始搜索'}</b><p>${String(LK.q || '').trim() ? '换个关键词，或者粘贴' : '也可以粘贴'}它在 Forge 上的页面链接。</p></div>`;
  const forgeVer = v => `${v.version}（${[v.constraint && 'SPT ' + v.constraint, v.published && fmtDate(v.published).split(' ')[0]].filter(Boolean).join('，')}）`;
  const verBox = !pick ? '' : `<div class="fl"><label for="lk-v">${esc(o.label)}</label>${LK.vErr ? `<span class="bad" role="alert">读取版本列表失败：${esc(LK.vErr)} <button type="button" class="lnk" data-act="lk-again">重试</button></span>`
    : linkVerHtml(vs, LK.ver, 'LK.ver', forgeVer)}</div>`;
  const diff = pick && !o.sure?.includes(String(pick.id)) && !alike(o.names, pick.name);
  const forge = `<div class="fl"><span>对应 Forge 上的哪个模组</span><label class="srch full">${ic('search')}<input type="text" class="fld" data-bind="LK.q" data-input="LK.q" placeholder="搜索名称，或粘贴 Forge 页面链接" aria-label="搜索 Forge 模组" value="${esc(LK.q)}" spellcheck="false" data-af${attr('disabled', LK.busy)}></label>
  <div class="pan lkl" role="radiogroup" aria-label="Forge 模组"${LK.load && LK.rows ? ' style="opacity:.6"' : ''}>${list}</div></div>
  ${verBox}
  ${diff ? linkDiff(`「${esc(pick.name)}」`) : ''}`;
  return `${dlgHead(o.title, o.sub)}<div class="db">
  ${seg([['forge', 'Forge 模组库'], ['gh', 'GitHub 项目']], LK.src, 'lk-src', ' wide')}
  ${gh ? linkGhHtml() : forge}
  ${o.canAuto ? `<label class="pan pk">${tick(LK.auto, 'lk-auto', '', '', { dis: LK.busy })}<span><b>有新版本时自动更新</b><small>${gh ? '只装作者写明适配同系列 SPT 的版本，没写明的会先问你。' : '只更新到同系列的版本。'}游戏或服务端正在运行时，等下次检查再更新。</small></span></label>` : ''}
  ${LK.fail ? `<div class="note bad" role="alert">${ic('warn')}<div><b>没有关联成功</b><p>${esc(LK.fail)}</p></div></div>` : ''}
  </div><footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x"${attr('disabled', LK.busy)}>取消</button><button type="button" class="btn pri" data-act="lk-ok"${attr('disabled', !linkChoice() || LK.busy)}>${hold(LK.busy ? '<span class="spin"></span>正在关联' : '关联', ['正在关联'], true)}</button></span></footer>`;
}
on('lk-src', el => {
  if (LK.busy || LK.src === el.dataset.v) return;
  LK.src = el.dataset.v; LK.fail = '';
  if (LK.src === 'forge' && !LK.rows && !LK.load) searchForge(); else drawLink();
});
on('lk-u', () => { LK.hint = false; LK.gf = LK.gv = ''; lookLink(); });
on('lk-f', el => { const f = LK.g.res.releases.flatMap(r => r.files).find(x => x.id === el.dataset.tag && !x.no); if (f) pickFile(f); drawLink(); });
on('lk-more', () => { LK.more = true; drawLink(); });
ACT['LK.q'] = () => {
  // 在 Forge 这一侧粘贴了 GitHub 地址：直接换过去
  if (/github\.com\/[\w.-]+\/[\w.-]+/i.test(LK.q)) {
    const u = LK.q; Object.assign(LK, { src: 'gh', hint: false, gf: '', gv: '', q: LK.pick?.name || LK.o.names[0] || '' }); LK.g.u = u; lookLink();
    const box = LK.d.box.querySelector('[data-bind="LK.g.u"]'); box?.focus(); box?.setSelectionRange(u.length, u.length); return;
  }
  clearTimeout(LK.timer); LK.load = true; drawLink(); LK.timer = setTimeout(searchForge, 380); };
on('lk-pick', el => { const x = LK.rows?.find(r => String(r.id) === el.dataset.id); if (!x) return; LK.pick = x; loadLinkVersions(); });
on('lk-ver', drawLink);
on('lk-auto', el => { LK.auto = el.checked; drawLink(); });
on('lk-again', () => { if (LK.pick) return loadLinkVersions(); });
on('lk-ok', async () => {
  const { o, auto, d } = LK, c = linkChoice();
  if (!c || LK.busy) return;
  LK.busy = true; LK.fail = ''; drawLink();
  try { await o.save(c.src, c.ver, auto); LK.busy = false; closeDlg(d, 'done'); }
  catch (e) { LK.busy = false; LK.fail = e.message; log('关联失败：' + e.message, 'err', { quiet: true }); drawLink(); }
});

// ---------------- 压缩包：先关联好，装完就能检查更新 ----------------
/** 从文件名去掉版本号和扩展名，用来搜索 */
const archiveTitle = name => name.replace(/\.(tar\.gz|zip|7z|rar|tgz|tar|dll)$/i, '').replace(/[-_ ]*v?\d+(\.\d+)+.*$/i, '').replace(/[-_]+/g, ' ').trim() || name;
/** 压缩包可能的版本号：包里写明的，和文件名里的（先去掉「spt4.1」这类适配标记） */
const archiveVers = (name, a) => uniq([a?.version, (/\d+(\.\d+){1,3}[a-z]?/i.exec(name.replace(/spt[-_ ]?v?\d+(\.\d+)*/ig, '')) || [])[0]]);
/** 压缩包已经知道的来源：关联过的 GitHub 项目，或 Forge 上对得上的模组。名称只是相近的不算 */
const archiveSource = rec => !rec || rec === 'error' ? null : rec.github?.id ? { ...rec.github } : rec.forge?.id && rec.forge.confidence !== 'partial' ? { ...rec.forge } : null;
function openArchiveLink(name) {
  const rec = D.analysis[name], a = rec && rec !== 'error' ? rec.analysis : null, fg = archiveSource(rec);
  linkDialog({
    title: '关联这个压缩包', sub: name, label: '这个压缩包是哪个版本', names: uniq([a?.name, archiveTitle(name), ...(a?.serverKeys || []), ...(a?.clientKeys || [])]),
    vers: archiveVers(name, a), canAuto: false, auto: false, pick: fg, sure: [],
    save: async (f, ver) => {
      await post('/api/forge/link-archive', { id: f.id, modName: f.name, file: f.file || '', version: ver, name, force: true });
      log(`已把 ${name} 关联到 ${srcText(f)} ${ver}`, 'ok');
      toast(`已关联 ${name}`);
      delete D.analysis[name];
      await refreshMods();
      if (!D.analysis[name]) { await analyzeOne(name); D.unified = buildUnifiedMods(); rerender('mods'); }
    },
  });
}
on('arc-link', () => { const [name] = MU.asel; if (MU.asel.size === 1) openArchiveLink(name); });
/** 安装确认弹窗里的更新来源一行：I.link = { id, name, file, version, auto } */
const installLinkRow = I => `<dt>更新来源</dt><dd>${I.link ? `<span class="good">${ic('chk')}${esc(srcText(I.link))} <span class="num">${esc(I.link.version)}</span></span>${I.link.auto ? ' <span class="dim">自动更新</span>' : ''} <button type="button" class="lnk" data-act="inst-link"${attr('disabled', I.busy)}>更改</button>` : `<span class="dim">没有关联，装好后只能手动更新</span> <button type="button" class="lnk" data-act="inst-link"${attr('disabled', I.busy)}>关联…</button>`}</dd>`;
on('inst-link', () => {
  const d = topDlg(), I = d?.I; if (!I || I.busy) return;
  const a = I.up.analysis;
  linkDialog({
    title: '关联这个压缩包', sub: I.archive, label: '这个压缩包是哪个版本', names: uniq([I.name, a.name, ...a.serverKeys, ...a.clientKeys]), vers: archiveVers(I.archive, a), canAuto: true, auto: !!(I.link || I.was)?.auto,
    pick: I.link || I.was || archiveSource(I.up), sure: I.was ? [String(I.was.id)] : [], ver: I.link?.version || '',
    save: async (f, version, auto) => { I.link = { id: f.id, name: f.name, file: f.file || '', version, auto }; drawDlg(d); },
  });
});
/** 手动装的是已关联模组的另一个版本：版本对得上就沿用原来的关联 */
async function keepInstallLink(d, I) {
  const a = I.up.analysis, sk = new Set(a.serverKeys.map(normModKey)), ck = new Set([...a.clientKeys, ...a.patcherKeys].map(normModKey));
  const it = D.unified.find(x => x.link && SLOTS.some(s => x.slots[s].installed.some(m => (m.component === 'server' ? sk : ck).has(normModKey(m.key)))));
  if (!it) return;
  I.was = it.link;
  try {
    const vers = archiveVers(I.archive, a), hit = (await sourceVersions(it.link)).find(v => vers.some(x => sameModVer(x, v.version)));
    if (hit && !I.link && !I.busy && d.box.isConnected) { I.link = { id: it.link.id, name: it.link.name, file: it.link.file || '', version: hit.version, auto: it.link.auto }; drawDlg(d); }
  } catch { /* 查不到版本就让用户自己选 */ }
}

// ---------------- 详情面板：更新、关联提示、关联信息 ----------------
/** 按组件开关上面的那一块 */
function updateBlock(it) {
  if (!linkable(it)) return '';
  const id = esc(it.id);
  if (!it.link) {
    const g = UP.guess.get(it.id), lk = UP.linking === it.id;
    return `<div class="ub q"><div><b>没有关联来源，只能手动更新</b><small>${g?.gh ? `模组文件里写着 GitHub 项目 <span class="mono">${esc(g.name)}</span>` : g ? `Forge 上有${g.confidence === 'exact' ? '同名' : '名称相近'}的「${esc(g.name)}」` : '关联到 Forge 或 GitHub 后，就能检查和自动更新'}</small></div><div class="row" style="gap:6px">${g ? `<button type="button" class="btn sm" data-act="up-quick" data-id="${id}"${attr('disabled', !!UP.linking)}>${lk ? '<span class="spin"></span>' : ''}关联</button><button type="button" class="btn sm gho" data-act="up-link" data-id="${id}"${attr('disabled', lk)}>选别的…</button>` : `<button type="button" class="btn sm" data-act="up-link" data-id="${id}">关联来源…</button>`}</div></div>`;
  }
  const r = rowOf(it.link.id), st = r && runOf(r.id);
  if (!r) return '';
  if (st && ['wait', 'dep', 'work'].includes(st.s)) { const w = workOf(st); return `<div class="ub"><div class="row" role="status"><span class="spin"></span><span>${st.s === 'wait' ? '等待更新' : w.t}${w.p != null ? ` <span class="num">${w.p}%</span>` : ''}</span></div></div>`; }
  if (st?.s === 'done') return '';
  const open = UP.more === r.id, why = UP.fail[r.id];
  if (r.kind === 'ask') {
    const e = r.asks[0], file = e.ask.why === 'file';
    return `<div class="ub q"><div><b>GitHub 上有新版 <span class="num">${esc(uniq(r.asks.map(x => x.target.version)).join(' / '))}</span></b><small>${esc(askText(e.ask))} <button type="button" class="lnk" data-act="up-more" data-id="${esc(r.id)}" aria-expanded="${open}">更新内容</button></small></div><button type="button" class="btn sm" data-act="up-sure" data-id="${esc(r.id)}"${attr('disabled', UP.prep || (upLocked() && !file))}${upLocked() && !file ? ' title="程序正在运行，先停止再更新"' : ''}>${file ? '选择文件…' : why ? '重试…' : '更新…'}</button>${why ? `<small class="bad" role="alert" style="grid-column:1/-1;margin-top:6px">上次没有更新成功：${esc(why)}</small>` : ''}${fold(open, rowNotes(r))}</div>`;
  }
  if (!r.news.length) return '';
  const t = r.news[0].target;
  return `<div class="ub"><div><b>可更新到 <span class="num">${esc(r.to)}</span></b><small>${t.published ? `<span class="num">${esc(fmtDay(t.published))}</span> 发布 ` : ''}<button type="button" class="lnk" data-act="up-more" data-id="${esc(r.id)}" aria-expanded="${open}">更新内容</button></small></div><button type="button" class="btn pri" data-act="up-one" data-id="${esc(r.id)}"${attr('disabled', upLocked() || UP.prep)}${upLocked() ? ' title="程序正在运行，先停止再更新"' : ''}>${UP.prep ? '<span class="spin"></span>' : ''}${why ? '重试' : '更新'}</button>${r.noFika ? '<small class="warn" style="grid-column:1/-1;margin-top:6px">作者标注这个版本和 Fika 不兼容</small>' : ''}${why ? `<small class="bad" role="alert" style="grid-column:1/-1;margin-top:6px">上次没有更新成功：${esc(why)}</small>` : ''}${fold(open, rowNotes(r))}</div>`;
}
on('up-more', el => { UP.more = UP.more === el.dataset.id ? '' : el.dataset.id; rerender('mods'); });
/** 信息表里的来源（Forge 或 GitHub）和「自动更新」两行 */
function linkRows(it) {
  if (!linkable(it) || !it.link) return it.forgeName && !linkable(it) ? `<dt>Forge</dt><dd>${esc(it.forgeName)}</dd>` : '';
  const id = esc(it.id), r = rowOf(it.link.id), busy = !!(r && ['wait', 'dep', 'work'].includes(runOf(r.id)?.s));
  const gh = isGh(it.link.id), note = !r || busy || r.kind === 'new' || r.kind === 'ask' ? '' : r.kind === 'far' ? `最新的 <span class="num">${esc(r.far.version)}</span> 只适配 SPT <span class="num">${esc(sptText(r.far.constraint))}</span>` : r.missing ? `${srcName(it.link.id)} 上已经找不到${gh ? '这个项目' : '这个模组'}` : r.checked && !r.unsure ? '已是最新版' : '';
  return `<dt>${srcName(it.link.id)}</dt><dd><span class="wrap">${esc(it.link.name || '#' + it.link.id)}</span>${gh && it.link.file ? `<span class="sub mono">${esc(it.link.file)}</span>` : ''}${note ? ` <span class="dim">${note}</span>` : ''}<span class="row" style="gap:14px;margin-top:4px"><button type="button" class="lnk" data-act="up-link" data-id="${id}"${attr('disabled', busy)}>更改</button><button type="button" class="lnk" data-act="up-unlink" data-id="${id}"${attr('disabled', busy)}>取消关联</button></span></dd><dt>自动更新</dt><dd>${sw(String(!!it.link.auto), 'up-auto', it.name + ' 自动更新', ` data-id="${esc(it.link.id)}"`, { title: '检查到适配的新版本后自动装好' })}</dd>`;
}
/** 模组页右上角的按钮 */
function updateButton() {
  const n = upView().news.length, run = UP.run;
  return `<button type="button" class="btn gho" data-act="up-open" data-tab="new">${run ? `<span class="spin on"></span><span>${runText(run)}</span>` : `${UP.busy ? '<span class="spin"></span>' : ''}${hold(!UP.busy && n ? `<span class="upd">可更新 <span class="num">${n}</span></span>` : '检查更新', ['检查更新', '可更新 88'])}`}</button>`;
}
