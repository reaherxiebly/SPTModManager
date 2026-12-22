'use strict';
/*
 * 模组更新与 Forge 关联：检查更新、更新队列、自动更新，以及「模组更新」「关联 Forge 模组」两个弹窗。
 * 只有确认过来源的模组（it.link）才检查和更新；按名称找到的同名模组只作提示，要用户确认才算关联。
 */
const UP = {
  res: null, at: 0, err: '', busy: false, prep: false, sig: '', req: 0,
  tab: 'new', pick: {}, open: new Set(), more: '', fail: {},
  run: null, pumping: false, again: false, dlg: null,
  guess: new Map(), asking: new Set(), linking: '',
};
const CACHED = 7 * 24 * 60; // 分钟：这么久以内查过的直接用缓存判断，不联网
const upDraw = () => rerender('mods', 'updates', 'launch', 'set');
const verText = v => !v || v === '?' ? '版本不明' : v;
const uniq = list => [...new Set(list.filter(Boolean))];

// ---------------- 哪些模组能更新 ----------------
/** Fika 的组件在「联机」页更新，不列在这里 */
const isFikaPart = it => it.protected || it.isFikaServer || SLOTS.some(s => it.slots[s].installed.some(m => /^fika(core|server|headless|dedicated)?$/.test(normModKey(m.key))));
const linkable = it => it.anyInstalled && !isFikaPart(it) && ENDS().some(e => endParts(it, e).length);
const usesFika = () => !!(detected('main')?.isFika || detected('headless')?.isFika);
const unlinkedItems = () => D.unified.filter(it => linkable(it) && !it.link);
const linkedItems = () => D.unified.filter(it => linkable(it) && it.link);
const whereText = ends => !hasFika() ? '' : ends.length > 1 ? '两端' : sideLabel(ends[0]);
const sptText = constraint => { const c = parseSptRange(constraint); return c ? compatShort(c).t : constraint || '未标注'; };

/**
 * 把检查结果和现在装着的模组对上，每个 Forge 模组一行。
 * 模组编号由后端解释：界面里比较和当键用文字（row.id），传回后端用原值（row.raw），不转换、不拆开。
 */
function upView() {
  const run = UP.run, rows = [], seen = new Set();
  const itemsOf = id => D.unified.filter(it => linkable(it) && it.links.some(l => String(l.id) === id));
  const add = (id, m, its) => {
    const ends = (m?.ends || []).filter(e => e.project !== 'headless' || hasFika());
    const news = ends.filter(e => e.status === 'update' && e.target), far = ends.filter(e => e.status === 'far' && e.newest);
    const shown = news.length ? news : ends;
    rows.push({
      id, raw: m?.id ?? its[0]?.links.find(l => String(l.id) === id)?.id ?? id, its, news, ends, name: (its.length === 1 ? its[0].name : '') || m?.name || its[0]?.links.find(l => String(l.id) === id)?.name || '#' + id,
      forge: m?.name || its[0]?.links.find(l => String(l.id) === id)?.name || '',
      from: uniq(shown.map(e => verText(e.version))).join(' / ') || verText(its[0]?.link?.version), to: uniq(news.map(e => e.target.version)).join(' / '),
      kind: news.length ? 'new' : far.length ? 'far' : 'ok', far: far[0]?.newest || null, checked: !!m?.checked, missing: !!m?.missing,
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
const rowNotes = (r, cls) => { const list = uniq(r.news.map(e => e.target.version)).map(v => r.news.find(e => e.target.version === v).target); return list.map(t => (list.length > 1 ? `<p class="num" style="padding:8px 0 0">${esc(t.version)}</p>` : '') + notesHtml(t.notes, cls)).join(''); };

// ---------------- 检查更新 ----------------
/** 模组的关联和版本有没有变过：变了就用缓存重新对一遍 */
const linkSig = () => ['main', 'headless'].flatMap(w => ['server', 'client'].flatMap(s => (D.mods[w]?.[s] || []).filter(m => m.link).map(m => `${w}|${m.component}|${m.key}|${m.link.id}|${m.link.version}`))).join('\n');
function modsChanged() {
  const sig = linkSig();
  if (sig === UP.sig) return;
  UP.sig = sig;
  if (UP.res && !UP.busy && !UP.run) syncUpdates();
}
function takeUpdates(r) {
  UP.res = r; UP.at = r.checkedAt || 0; UP.err = r.warning || ''; UP.sig = linkSig();
}
/** 用已有的结果重新判断，不打扰界面 */
async function syncUpdates() {
  if (UP.busy) { UP.again = true; return; } // 等正在进行的检查做完再对一遍
  const req = ++UP.req;
  try { const r = await post('/api/updates', { maxAge: CACHED }); if (req === UP.req) takeUpdates(r); }
  catch (e) { log('刷新模组更新状态失败：' + e.message, 'warn'); }
  upDraw();
}
/** maxAge：多少分钟内查过的不再联网。检查完，开了自动更新的直接装好 */
async function checkUpdates(maxAge = 0) {
  if (UP.busy || UP.run) return;
  UP.req++; UP.busy = true; upDraw();
  let news = [];
  try {
    const r = await post('/api/updates', { maxAge });
    takeUpdates(r); UP.pick = {}; UP.fail = {};
    if (!maxAge) for (const [k, v] of UP.guess) if (!v) UP.guess.delete(k);
    news = upView().news;
    if (UP.err) log('检查模组更新时连不上 Forge：' + UP.err, 'warn');
    else if (r.mods?.length) log(news.length ? `检查模组更新完成，${news.length} 个可以更新：${news.slice(0, 12).map(x => `${x.name} ${x.from} → ${x.to}`).join('、')}${news.length > 12 ? ' 等' : ''}` : '检查模组更新完成，已关联的模组都是最新版', 'ok');
  } catch (e) {
    UP.err = e.message; log('检查模组更新失败：' + e.message, 'err', { quiet: true });
  } finally { UP.busy = false; upDraw(); }
  if (UP.again) { UP.again = false; await syncUpdates(); }
  await autoUpdate(news);
}
/** 启动后检查一次：只查已关联的，没有关联就什么都不做 */
async function startupCheck() {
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
async function runUpdates(ids) {
  if (UP.prep) return;
  const want = new Set(ids.map(String)), busy = x => ['wait', 'dep', 'work'].includes(runOf(x)?.s);
  const rows = upView().rows.filter(r => want.has(r.id) && r.news.length && !busy(r.id));
  if (!rows.length) return;
  if (upLocked()) { toast('程序正在运行，先停止再更新模组', { k: 'warn', act: '停止全部', run: () => control('all', 'stop') }); return; }
  UP.prep = true; upDraw();
  let deps = [];
  try {
    const { needs, unknown } = await missingNeeds(rows);
    if (unknown.length) log(`没能查到 ${rows.filter(r => unknown.map(String).includes(r.id)).map(r => r.name).join('、')} 的新版本需要哪些前置，继续更新`, 'warn');
    for (const d of needs) {
      const same = deps.find(x => x.id === d.id && x.version === d.version);
      if (same) { same.projects.push(d.project); continue; }
      deps.push({ ...d, projects: [d.project], parentName: rows.length > 1 ? rows.find(r => r.id === String(d.parentId))?.name || '' : '' });
    }
    if (deps.length) {
      const v = await askDeps(rows.length === 1 ? `${rows[0].name} ${rows[0].to} 需要前置模组` : `要更新的模组缺少 ${deps.length} 个前置`, deps, rows.length === 1 ? '只更新模组' : '只更新这些模组');
      if (v === 'cancel') { log('已取消更新', 'warn'); return; }
      if (v !== 'with') deps = [];
    }
  } finally { UP.prep = false; upDraw(); }
  startRun(rows, deps, false);
}
function startRun(rows, deps, auto) {
  const run = UP.run ||= { ids: [], s: {}, auto };
  if (!auto) run.auto = false;
  for (const r of rows) {
    delete UP.fail[r.id];
    if (!run.ids.includes(r.id)) run.ids.push(r.id);
    const keys = uniq(r.news.map(e => dlKeyForForge(r.id, e.target.version)));
    run.s[r.id] = { s: 'wait', row: r, keys, deps: deps.filter(d => String(d.parentId) === r.id), why: '', told: false };
    for (const k of keys) DL.retry.set(k, () => runUpdates([r.id]));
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
    const res = await post('/api/updates/install', { id: r.raw, ends: r.news.map(e => ({ project: e.project, version: e.target.version })) });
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
  UP.dlg = openDlg({ cls: 'w', render: updatesHtml, onClose: () => { UP.dlg = null; upDraw(); } });
  if (tab === 'none') loadGuesses(unlinkedItems());
  if (UP.run || UP.busy) return;
  if (tab === 'new' && !upView().news.length && linkedItems().length) checkUpdates();
  else if (!UP.res && linkedItems().length) syncUpdates();
}
R.updates = () => { if (UP.dlg) drawDlg(UP.dlg); };
const checkedText = () => { if (!UP.at) return ''; const t = fmtDate(UP.at).split(' '); return new Date(UP.at).toDateString() === new Date().toDateString() ? t[1] : `${fmtDay(UP.at)} ${t[1]}`; };
function updatesHtml() {
  const { rows, news } = upView(), run = UP.run, lock = upLocked(), none = unlinkedItems();
  // 更新途中已经装好的那几行也留在列表里，做完再一起收走
  const shown = [...news, ...(run ? run.ids.filter(x => !news.some(r => r.id === x)).map(x => run.s[x].row) : [])].sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
  const inRun = r => !!run && run.ids.includes(r.id);
  const far = rows.filter(r => r.kind === 'far' && !inRun(r)), ok = rows.filter(r => r.kind === 'ok' && !inRun(r)), picked = news.filter(upPicked);
  const vers = uniq(ENDS().map(e => detected(e)?.sptVersion)).join(' / ') || '当前版本';
  const row = r => {
    const st = runOf(r.id), w = st && ['wait', 'dep', 'work'].includes(st.s) ? workOf(st) : null, why = st?.s === 'err' ? st.why : !st && UP.fail[r.id] || '', t = r.news[0]?.target;
    const meta = [whereText(r.news.map(e => e.project)), `SPT ${sptText(t.constraint)}${t.level === 'series' ? '（同系列）' : ''}`, fmtDay(t.published), t.size ? fmtSize(t.size) : ''].filter(Boolean).join(' · ');
    const open = UP.open.has(r.id);
    const right = w ? (w.bar ? `<span class="dim">正在下载</span><span class="bar${w.p == null ? ' ind' : ''}" style="width:110px"><i style="width:${w.p ?? 34}%"></i></span>` : `${w.spin ? '<span class="spin dim"></span>' : ''}<span class="dim">${w.t}</span>`)
      : st?.s === 'done' ? `<span class="good">${ic('chk')}已更新</span>`
      : why ? `<span class="bad" title="${esc(why)}">${esc(why)}</span><button type="button" class="btn sm" data-act="up-one" data-id="${esc(r.id)}"${attr('disabled', lock || UP.prep)}>重试</button>`
      : `<button type="button" class="btn sm" data-act="up-one" data-id="${esc(r.id)}"${attr('disabled', lock || UP.prep)}>更新</button>`;
    return `<li data-key="${esc(r.id)}"><div class="ur">${tick(st ? st.s !== 'done' : upPicked(r), 'up-pick', ` data-id="${esc(r.id)}"`, '选择 ' + r.name, { dis: !!run })}<div class="ut"><span class="nm"><b>${esc(r.name)}</b><span class="num dim">${esc(r.from)}</span><span class="dim" aria-label="更新到">→</span><span class="num upd">${esc(r.to)}</span></span><span class="sub">${esc(meta)}${r.noFika ? '<span class="warn"> · 和 Fika 不兼容</span>' : ''} <button type="button" class="lnk" data-act="up-log" data-id="${esc(r.id)}" aria-expanded="${open}">更新内容</button></span></div>
    <div class="us" role="status">${right}</div></div>${fold(open, rowNotes(r, 'ulog'))}</li>`;
  };
  const bodyNew = shown.length ? `<ul class="pan ul" aria-label="可以更新的模组">${shown.map(row).join('')}</ul>`
    : `<div class="pan empty"><b>${rows.length ? '已关联的模组都是最新版' : '还没有关联 Forge 的模组'}</b>${none.length ? `<p>${rows.length ? '还' : ''}有 <span class="num">${none.length}</span> 个模组没有关联 Forge，只能手动更新。</p><button type="button" class="btn sm" data-act="up-tab" data-v="none">去关联</button>` : ''}</div>`;
  const bodyFar = `<p class="dim">这些模组有更新的版本，但只适配别的 SPT 系列。现在装的版本可以继续用。</p><ul class="pan ul">${far.map(r => `<li class="ur two2" data-key="${esc(r.id)}"><div class="ut"><span class="nm"><b>${esc(r.name)}</b><span class="num dim">${esc(r.from)}</span></span></div><div class="us"><span class="num">${esc(r.far.version)}</span><span class="flag">${ic('warn')}<span>仅 <span class="num">${esc(sptText(r.far.constraint))}</span></span></span></div></li>`).join('') || '<li class="empty">没有这样的模组</li>'}</ul>`;
  const bodyNone = `<p class="dim">没有关联的模组只能手动更新。指明它对应 Forge 上的哪个模组后，就能在这里检查和更新。</p><ul class="pan ul">${none.map(it => {
    const g = UP.guess.get(it.id), id = esc(it.id), wait = UP.asking.has(it.id), lk = UP.linking === it.id;
    return `<li class="ur two2" data-key="${id}"><div class="ut"><span class="nm"><b>${esc(it.name)}</b><span class="num dim">${esc(verText(it.version))}</span><span class="dim">${whereText(ENDS().filter(e => endParts(it, e).length))}</span></span><span class="sub">${wait ? '正在 Forge 上找同名的模组' : g ? `Forge 上有${g.confidence === 'exact' ? '同名' : '名称相近'}的「${esc(g.name)}」${g.author ? `，作者 ${esc(g.author)}` : ''}` : UP.guess.has(it.id) ? 'Forge 上没有找到同名的模组' : '指明它对应的 Forge 模组'}</span></div>
    <div class="us">${g ? `<button type="button" class="btn sm gho" data-act="up-link" data-id="${id}"${attr('disabled', lk)}>选别的…</button><button type="button" class="btn sm" data-act="up-quick" data-id="${id}"${attr('disabled', !!UP.linking)}>${lk ? '<span class="spin"></span>' : ''}关联</button>` : `<button type="button" class="btn sm" data-act="up-link" data-id="${id}">关联…</button>`}</div></li>`;
  }).join('') || '<li class="empty">所有模组都已经关联</li>'}</ul>`;
  const bodyOk = `<ul class="pan ul">${ok.map(r => `<li class="ur two2" data-key="${esc(r.id)}"><div class="ut"><span class="nm"><b>${esc(r.name)}</b><span class="num dim">${esc(r.from)}</span></span><span class="sub">关联到 ${esc(r.forge)}${r.missing ? ' · Forge 上已经找不到这个模组' : r.unsure ? ' · 还没有查到它的版本' : !r.checked ? ' · 还没有检查过' : ''}</span></div><div class="us"><span class="dim">自动更新</span>${sw(String(r.auto), 'up-auto', r.name + ' 自动更新', ` data-id="${esc(r.id)}"`, { title: '检查到适配的新版本后自动装好' })}</div></li>`).join('') || '<li class="empty">还没有已是最新版的模组</li>'}</ul>`;
  const tabs = seg([['new', '可更新', shown.length], ['far', '新版不适配', far.length], ['none', '没有关联', none.length], ['ok', '已是最新', ok.length]].map(([v, t, n]) => [v, `${t} <span class="num">${n}</span>`]), UP.tab, 'up-tab');
  const at = checkedText(), canGo = !!picked.length && !lock && !UP.busy && !UP.prep;
  const foot = run ? `<span class="end"><span class="lk dim" role="status"><span class="spin"></span><span>${runText(run)}</span></span>${run.ids.some(x => run.s[x].s === 'wait') ? '<button type="button" class="btn" data-act="up-stop">停止剩余的</button>' : ''}<button type="button" class="btn" data-act="dlg-x" title="更新会在后台继续" data-af>收起</button></span>`
    : `<button type="button" class="btn gho sm" data-act="up-check"${attr('disabled', UP.busy || UP.prep)}>重新检查</button><span class="end"><button type="button" class="btn" data-act="dlg-x"${UP.tab === 'new' && canGo ? '' : ' data-af'}>关闭</button>${UP.tab === 'new' ? `<button type="button" class="btn pri" data-act="up-go"${attr('disabled', !canGo)}${canGo ? ' data-af' : ''}>${UP.prep ? '<span class="spin"></span>正在检查前置' : picked.length ? `更新选中的 ${picked.length} 个` : '更新选中的'}</button>` : ''}</span>`;
  return `${dlgHead('模组更新', `和 Forge 对照，只更新到适配 SPT ${vers} 同系列的版本`)}
  ${UP.busy ? '<div class="recing upb" role="status" style="justify-content:center"><span class="spin"></span><span>正在和 Forge 对照已关联的模组</span></div>' : `<div class="db upb" style="gap:12px">
  ${UP.err ? `<div class="note bad" role="alert">${ic('warn')}<div><b>连不上 Forge</b><p>${at ? `下面是 <span class="num">${at}</span> 检查到的结果。` : ''}检查一下网络，或在设置里填写代理后重试。</p></div></div>` : ''}
  ${lock ? `<div class="note">${ic('lock')}<div><b>程序正在运行，暂时不能更新模组</b></div><button type="button" class="btn sm" data-act="stop-all"${attr('disabled', PS.busy)}>停止全部</button></div>` : ''}
  <div style="flex:none">${tabs}</div>
  ${{ new: bodyNew, far: bodyFar, none: bodyNone, ok: bodyOk }[UP.tab]}</div>`}
  <footer class="df"><span class="dim">${at ? `上次检查 <span class="num">${at}</span>` : '还没有检查过'}</span>${foot}</footer>`;
}
on('up-open', el => openUpdates(el.dataset.tab || 'new'));
on('up-tab', el => { UP.tab = el.dataset.v; upDraw(); if (UP.tab === 'none') loadGuesses(unlinkedItems()); });
on('up-check', () => checkUpdates());
on('up-pick', el => { UP.pick[el.dataset.id] = el.checked; upDraw(); });
on('up-log', el => { const id = el.dataset.id; UP.open.has(id) ? UP.open.delete(id) : UP.open.add(id); upDraw(); });
on('up-one', el => runUpdates([el.dataset.id]));
on('up-go', () => runUpdates(upView().news.filter(upPicked).map(r => r.id)));
on('up-stop', stopUpdates);
on('up-auto', el => setAuto(el.dataset.id, el.getAttribute('aria-checked') !== 'true'));

// ---------------- 关联：同名提示、一步关联、取消与撤销 ----------------
const linkParts = it => ENDS().flatMap(end => endParts(it, end).filter(p => !p.mod.protected).map(p => ({ project: end, component: p.mod.component, key: p.mod.key })));
const itemNames = it => uniq([it.name, ...SLOTS.flatMap(s => it.slots[s].installed.flatMap(m => [m.name, m.key]))]);
const itemVers = it => uniq([...SLOTS.flatMap(s => it.slots[s].installed.map(m => m.version)), it.version]);
const nameKey = s => normModKey(String(s || '').replace(/\(.*?\)|\[.*?\]/g, ''));
const alike = (names, other) => { const b = nameKey(other); return names.map(nameKey).some(a => a && b && (a === b || (a.length > 3 && b.includes(a)) || (b.length > 3 && a.includes(b)))); };
const forgeVersions = async id => (await api('/api/forge/mod?id=' + encodeURIComponent(id))).versions || [];
/** 给没有关联的模组找 Forge 上同名的，找过的不再重复找 */
async function loadGuesses(items) {
  const want = items.filter(it => !UP.guess.has(it.id) && !UP.asking.has(it.id));
  for (const it of want) UP.asking.add(it.id);
  if (want.length) upDraw();
  for (let i = 0; i < want.length; i += 12) {
    const part = want.slice(i, i + 12);
    let found = {};
    try { found = (await post('/api/links/suggest', { items: part.map(it => ({ tag: it.id, name: it.name, key: linkParts(it)[0]?.key || '' })) })).found || {}; }
    catch (e) { log('在 Forge 上查找同名模组失败：' + e.message, 'warn'); }
    for (const it of part) { UP.asking.delete(it.id); UP.guess.set(it.id, found[it.id] || null); }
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
/** 同名而且版本也对得上时一步关联，否则打开弹窗让用户选 */
async function quickLink(it) {
  const g = UP.guess.get(it.id);
  if (!g) { openLink(it); return; }
  UP.linking = it.id; upDraw();
  try {
    const vers = itemVers(it), hit = g.confidence === 'exact' && (await forgeVersions(g.id)).find(v => vers.some(x => sameModVer(x, v.version)));
    if (hit) { await linkItem(it, g, hit.version); return; }
  } catch (e) { log(`关联 ${it.name} 失败：${e.message}`, 'err'); return; }
  finally { UP.linking = ''; upDraw(); }
  openLink(it, g);
}
/** auto 不传时保持原来的自动更新设置 */
async function linkItem(it, forge, version, auto) {
  const id = String(forge.id), old = it.links.filter(l => String(l.id) !== id);
  await post('/api/links', { items: linkParts(it), id: forge.id, name: forge.name, version, ...(auto === undefined ? {} : { auto }) });
  log(`已把 ${it.name} 关联到 Forge 的 ${forge.name}${version === '?' ? '（当前版本不确定）' : ' ' + version}${auto ? '，有新版本时自动更新' : ''}`, 'ok');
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
  log(`已取消 ${it.name} 和 Forge 的关联，以后只能手动更新`, 'ok');
  toast(`已取消关联 ${it.name}`, { act: '撤销', run: async () => {
    try { await post('/api/links', { items, id: was.id, name: was.name, version: was.version || '?', auto: !!was.auto }); log(`已恢复 ${it.name} 和 Forge 的关联`, 'ok'); }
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

// ---------------- 弹窗：关联 Forge 模组 ----------------
const LK = {};
bindRoot('LK', LK);
/** 关联已安装的模组 */
function openLink(it, pick = it.link || UP.guess.get(it.id)) {
  const vers = itemVers(it);
  linkDialog({
    title: '关联 Forge 模组', sub: [[it.name, vers[0]].filter(Boolean).join(' '), uniq(linkParts(it).map(p => p.key)).join('、')].filter(Boolean).join(' · '),
    label: '现在装的是哪个版本', names: itemNames(it), vers, unsure: true, canAuto: true, auto: !!it.link?.auto,
    pick: pick ? { ...pick } : null, sure: it.link ? [String(it.link.id)] : [], ver: it.link && pick === it.link ? it.link.version : '',
    save: (f, ver, auto) => linkItem(it, f, ver, auto),
  });
}
/** o：{ title, sub, label, names, vers, unsure, canAuto, auto, pick, sure, ver, save(模组, 版本, 自动更新) } */
function linkDialog(o) {
  const q = o.pick?.name || o.names[0] || '';
  Object.assign(LK, { o, q, rows: null, load: false, err: '', pick: o.pick, vs: null, vErr: '', ver: '', auto: o.auto, busy: false, fail: '', req: 0, vReq: 0 });
  LK.d = openDlg({ busy: () => LK.busy, render: linkHtml, onClose: () => { LK.req++; LK.vReq++; LK.d = null; clearTimeout(LK.timer); } });
  searchForge();
  if (LK.pick) loadLinkVersions(o.ver);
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
function linkHtml() {
  const { o, pick, vs } = LK;
  const list = LK.load && !LK.rows ? '<div class="empty"><span class="spin dim"></span></div>'
    : LK.err ? `<div class="empty" role="alert"><b>连不上 Forge</b><p>${esc(LK.err)}</p></div>`
    : LK.rows?.length ? LK.rows.map(x => `<label class="pk" data-key="${esc(x.id)}"><input type="radio" class="ck r" name="lk" data-change="lk-pick" data-id="${esc(x.id)}"${attr('checked', String(x.id) === String(pick?.id))}${attr('disabled', LK.busy)}><span><b>${esc(x.name)}</b><small>${esc(x.author || '')}</small></span><span class="dim">${x.downloads ? `<span class="num">${fmtCount(x.downloads)}</span> 次下载` : ''}</span></label>`).join('')
    : `<div class="empty"><b>${String(LK.q || '').trim() ? '没有找到' : '输入名称开始搜索'}</b><p>${String(LK.q || '').trim() ? '换个关键词，或者粘贴' : '也可以粘贴'}它在 Forge 上的页面链接。</p></div>`;
  const known = vs?.find(v => o.vers.some(x => sameModVer(x, v.version)));
  const verOpt = v => `<option value="${esc(v.version)}"${attr('selected', v.version === LK.ver)}>${esc(v.version)}（${[v.constraint && 'SPT ' + esc(v.constraint), v.published && fmtDate(v.published).split(' ')[0]].filter(Boolean).join('，')}）</option>`;
  const verBox = !pick ? '' : `<div class="fl"><label for="lk-v">${esc(o.label)}</label>${LK.vErr ? `<span class="bad" role="alert">读取版本列表失败：${esc(LK.vErr)} <button type="button" class="lnk" data-act="lk-again">重试</button></span>`
    : `<select class="sel" id="lk-v" data-bind="LK.ver" data-change="lk-ver"${attr('disabled', !vs || LK.busy)}><option value="">${vs ? '选择版本' : '正在读取版本…'}</option>${(vs || []).map(verOpt).join('')}${o.unsure && vs ? `<option value="?"${attr('selected', LK.ver === '?')}>不确定，当作旧版本</option>` : ''}</select>`}
    ${known && LK.ver === known.version ? `<span class="good">${ic('chk')}和识别到的版本 <span class="num">${esc(o.vers.find(x => sameModVer(x, known.version)))}</span> 一致</span>` : vs && !known && !LK.vErr ? '<span class="dim">没有识别出能对上的版本号，需要你选一下。</span>' : ''}</div>`;
  const diff = pick && !o.sure?.includes(String(pick.id)) && !alike(o.names, pick.name);
  return `${dlgHead(o.title, o.sub)}<div class="db">
  <div class="fl"><span>对应 Forge 上的哪个模组</span><label class="srch full">${ic('search')}<input type="text" class="fld" data-bind="LK.q" data-input="LK.q" placeholder="搜索名称，或粘贴 Forge 页面链接" aria-label="搜索 Forge 模组" value="${esc(LK.q)}" spellcheck="false" data-af${attr('disabled', LK.busy)}></label>
  <div class="pan lkl" role="radiogroup" aria-label="Forge 模组"${LK.load && LK.rows ? ' style="opacity:.6"' : ''}>${list}</div></div>
  ${verBox}
  ${diff ? `<div class="note">${ic('warn')}<div><b>名称对不上，确认没有选错</b><p>关联后更新时，会用「${esc(pick.name)}」的文件替换现在的文件。</p></div></div>` : ''}
  ${o.canAuto ? `<label class="pan pk">${tick(LK.auto, 'lk-auto', '', '', { dis: LK.busy })}<span><b>有新版本时自动更新</b><small>只更新到同系列的版本。游戏或服务端正在运行时，等下次检查再更新。</small></span></label>` : ''}
  ${LK.fail ? `<div class="note bad" role="alert">${ic('warn')}<div><b>没有关联成功</b><p>${esc(LK.fail)}</p></div></div>` : ''}
  </div><footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x"${attr('disabled', LK.busy)}>取消</button><button type="button" class="btn pri" data-act="lk-ok"${attr('disabled', !pick || !LK.ver || LK.busy)}>${LK.busy ? '<span class="spin"></span>正在关联' : '关联'}</button></span></footer>`;
}
ACT['LK.q'] = () => { clearTimeout(LK.timer); LK.load = true; drawLink(); LK.timer = setTimeout(searchForge, 380); };
on('lk-pick', el => { const x = LK.rows?.find(r => String(r.id) === el.dataset.id); if (!x) return; LK.pick = x; loadLinkVersions(); });
on('lk-ver', drawLink);
on('lk-auto', el => { LK.auto = el.checked; drawLink(); });
on('lk-again', () => { if (LK.pick) return loadLinkVersions(); });
on('lk-ok', async () => {
  const { o, pick, ver, auto, d } = LK;
  if (!pick || !ver || LK.busy) return;
  LK.busy = true; LK.fail = ''; drawLink();
  try { await o.save(pick, ver, auto); LK.busy = false; closeDlg(d, 'done'); }
  catch (e) { LK.busy = false; LK.fail = e.message; log('关联失败：' + e.message, 'err', { quiet: true }); drawLink(); }
});

// ---------------- 压缩包：先关联好，装完就能检查更新 ----------------
/** 从文件名去掉版本号和扩展名，用来搜索 */
const archiveTitle = name => name.replace(/\.(tar\.gz|zip|7z|rar|tgz|tar|dll)$/i, '').replace(/[-_ ]*v?\d+(\.\d+)+.*$/i, '').replace(/[-_]+/g, ' ').trim() || name;
/** 压缩包可能的版本号：包里写明的，和文件名里的（先去掉「spt4.1」这类适配标记） */
const archiveVers = (name, a) => uniq([a?.version, (/\d+(\.\d+){1,3}[a-z]?/i.exec(name.replace(/spt[-_ ]?v?\d+(\.\d+)*/ig, '')) || [])[0]]);
function openArchiveLink(name) {
  const rec = D.analysis[name], a = rec && rec !== 'error' ? rec.analysis : null, fg = rec && rec !== 'error' ? rec.forge : null;
  linkDialog({
    title: '关联这个压缩包', sub: name, label: '这个压缩包是哪个版本', names: uniq([a?.name, archiveTitle(name), ...(a?.serverKeys || []), ...(a?.clientKeys || [])]),
    vers: archiveVers(name, a), canAuto: false, auto: false, pick: fg?.id && fg.confidence !== 'partial' ? { ...fg } : null, sure: [],
    save: async (f, ver) => {
      await post('/api/forge/link-archive', { id: f.id, modName: f.name, version: ver, name, force: true });
      log(`已把 ${name} 关联到 Forge 的 ${f.name} ${ver}`, 'ok');
      toast(`已关联 ${name}`);
      delete D.analysis[name];
      await refreshMods();
      if (!D.analysis[name]) { await analyzeOne(name); D.unified = buildUnifiedMods(); rerender('mods'); }
    },
  });
}
on('arc-link', () => { const [name] = MU.asel; if (MU.asel.size === 1) openArchiveLink(name); });
/** 安装确认弹窗里的 Forge 一行：I.link = { id, name, version, auto } */
const installLinkRow = I => `<dt>Forge</dt><dd>${I.link ? `<span class="good">${ic('chk')}${esc(I.link.name)} <span class="num">${esc(I.link.version)}</span></span>${I.link.auto ? ' <span class="dim">自动更新</span>' : ''} <button type="button" class="lnk" data-act="inst-link"${attr('disabled', I.busy)}>更改</button>` : `<span class="dim">没有关联，装好后只能手动更新</span> <button type="button" class="lnk" data-act="inst-link"${attr('disabled', I.busy)}>关联…</button>`}</dd>`;
on('inst-link', () => {
  const d = topDlg(), I = d?.I; if (!I || I.busy) return;
  const a = I.up.analysis, fg = I.up.forge;
  linkDialog({
    title: '关联这个压缩包', sub: I.archive, label: '这个压缩包是哪个版本', names: uniq([I.name, a.name, ...a.serverKeys, ...a.clientKeys]), vers: archiveVers(I.archive, a), canAuto: true, auto: !!(I.link || I.was)?.auto,
    pick: I.link || I.was || (fg?.id && fg.confidence !== 'partial' ? { ...fg } : null), sure: I.was ? [String(I.was.id)] : [], ver: I.link?.version || '',
    save: async (f, version, auto) => { I.link = { id: f.id, name: f.name, version, auto }; drawDlg(d); },
  });
});
/** 手动装的是已关联模组的另一个版本：版本对得上就沿用原来的关联 */
async function keepInstallLink(d, I) {
  const a = I.up.analysis, sk = new Set(a.serverKeys.map(normModKey)), ck = new Set([...a.clientKeys, ...a.patcherKeys].map(normModKey));
  const it = D.unified.find(x => x.link && SLOTS.some(s => x.slots[s].installed.some(m => (m.component === 'server' ? sk : ck).has(normModKey(m.key)))));
  if (!it) return;
  I.was = it.link;
  try {
    const vers = archiveVers(I.archive, a), hit = (await forgeVersions(it.link.id)).find(v => vers.some(x => sameModVer(x, v.version)));
    if (hit && !I.link && !I.busy && d.box.isConnected) { I.link = { id: it.link.id, name: it.link.name, version: hit.version, auto: it.link.auto }; drawDlg(d); }
  } catch { /* 查不到版本就让用户自己选 */ }
}

// ---------------- 详情面板：更新、关联提示、关联信息 ----------------
/** 按组件开关上面的那一块 */
function updateBlock(it) {
  if (!linkable(it)) return '';
  const id = esc(it.id);
  if (!it.link) {
    const g = UP.guess.get(it.id), lk = UP.linking === it.id;
    return `<div class="ub q"><div><b>没有关联 Forge，只能手动更新</b><small>${g ? `找到${g.confidence === 'exact' ? '同名' : '名称相近'}的「${esc(g.name)}」` : '关联对应的模组后，就能检查和自动更新'}</small></div><div class="row" style="gap:6px">${g ? `<button type="button" class="btn sm" data-act="up-quick" data-id="${id}"${attr('disabled', !!UP.linking)}>${lk ? '<span class="spin"></span>' : ''}关联</button><button type="button" class="btn sm gho" data-act="up-link" data-id="${id}"${attr('disabled', lk)}>选别的…</button>` : `<button type="button" class="btn sm" data-act="up-link" data-id="${id}">关联 Forge 模组…</button>`}</div></div>`;
  }
  const r = rowOf(it.link.id), st = r && runOf(r.id);
  if (!r) return '';
  if (st && ['wait', 'dep', 'work'].includes(st.s)) { const w = workOf(st); return `<div class="ub"><div class="row" role="status"><span class="spin"></span><span>${st.s === 'wait' ? '等待更新' : w.t}${w.p != null ? ` <span class="num">${w.p}%</span>` : ''}</span></div></div>`; }
  if (!r.news.length || st?.s === 'done') return '';
  const t = r.news[0].target, open = UP.more === r.id, why = UP.fail[r.id];
  return `<div class="ub"><div><b>可更新到 <span class="num">${esc(r.to)}</span></b><small>${t.published ? `<span class="num">${esc(fmtDay(t.published))}</span> 发布 ` : ''}<button type="button" class="lnk" data-act="up-more" data-id="${esc(r.id)}" aria-expanded="${open}">更新内容</button></small></div><button type="button" class="btn pri" data-act="up-one" data-id="${esc(r.id)}"${attr('disabled', upLocked() || UP.prep)}${upLocked() ? ' title="程序正在运行，先停止再更新"' : ''}>${UP.prep ? '<span class="spin"></span>' : ''}${why ? '重试' : '更新'}</button>${r.noFika ? '<small class="warn" style="grid-column:1/-1;margin-top:6px">作者标注这个版本和 Fika 不兼容</small>' : ''}${why ? `<small class="bad" role="alert" style="grid-column:1/-1;margin-top:6px">上次没有更新成功：${esc(why)}</small>` : ''}${fold(open, rowNotes(r))}</div>`;
}
on('up-more', el => { UP.more = UP.more === el.dataset.id ? '' : el.dataset.id; rerender('mods'); });
/** 信息表里的「Forge」和「自动更新」两行 */
function linkRows(it) {
  if (!linkable(it) || !it.link) return it.forgeName && !linkable(it) ? `<dt>Forge</dt><dd>${esc(it.forgeName)}</dd>` : '';
  const id = esc(it.id), r = rowOf(it.link.id), busy = !!(r && ['wait', 'dep', 'work'].includes(runOf(r.id)?.s));
  const note = !r || busy || r.kind === 'new' ? '' : r.kind === 'far' ? `最新的 <span class="num">${esc(r.far.version)}</span> 只适配 SPT <span class="num">${esc(sptText(r.far.constraint))}</span>` : r.missing ? 'Forge 上已经找不到这个模组' : r.checked && !r.unsure ? '已是最新版' : '';
  return `<dt>Forge</dt><dd>${esc(it.link.name || r?.forge || '#' + it.link.id)}${note ? ` <span class="dim">${note}</span>` : ''}<span class="row" style="gap:14px;margin-top:4px"><button type="button" class="lnk" data-act="up-link" data-id="${id}"${attr('disabled', busy)}>更改</button><button type="button" class="lnk" data-act="up-unlink" data-id="${id}"${attr('disabled', busy)}>取消关联</button></span></dd><dt>自动更新</dt><dd>${sw(String(!!it.link.auto), 'up-auto', it.name + ' 自动更新', ` data-id="${esc(it.link.id)}"`, { title: '检查到适配的新版本后自动装好' })}</dd>`;
}
/** 模组页右上角的按钮 */
function updateButton() {
  const n = upView().news.length, run = UP.run;
  return `<button type="button" class="btn gho" data-act="up-open" data-tab="new">${run ? `<span class="spin"></span><span>${runText(run)}</span>` : UP.busy ? '<span class="spin"></span>检查更新' : n ? `<span class="upd">可更新 <span class="num">${n}</span></span>` : '检查更新'}</button>`;
}
