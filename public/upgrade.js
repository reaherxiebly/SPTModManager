'use strict';
/*
 * 更新 SPT 时模组怎么办：检查每个模组换到新版以后的情况、记下用户选的做法、找替代，更新后照着做完。
 * 检查只读取发布信息，不改动文件。页面在 version.js，规则见 docs/SPT-UPDATE.md。
 */
/** 每个目标版本各记一份：{ st, res, sig, from, at, err, pick } */
const SG = { by: {}, req: 0 };
const sgOf = v => SG.by[v] ||= { st: '', res: null, sig: '', from: '', at: 0, err: '', pick: {} };
const FATES = ['no', 'ask', 'up', 'ok'];
/** 大版本要重新装一遍，补丁是接着用，说法不一样 */
const FATE_TEXT = { big: { no: '没有新版', ask: '说不准', up: '有新版', ok: '能用' }, fix: { no: '不适配', ask: '说不准', up: '有新版', ok: '照常用' } };
/** 每种情况能选的做法。第一个是默认的，都是最稳妥的那个，不选也能更新 */
const FATE_ACTS = {
  big: { ok: [['go', '装上'], ['drop', '不要了']], up: [['go', '装新版'], ['drop', '不要了']], no: [['wait', '等作者更新'], ['drop', '不要了']], ask: [['wait', '先不装'], ['try', '装上试试'], ['drop', '不要了']] },
  fix: { ok: [['keep', '照常用']], up: [['go', '更新'], ['keep', '先不更新']], no: [['keep', '先留着'], ['off', '关掉']], ask: [['keep', '先留着'], ['off', '关掉']] },
};
const DOES = new Set(['go', 'try', 'swap', 'off']);
const sgDraw = () => rerender('launch', 'set', 'spt', 'sptdlg', 'shell');
const verNums = v => String(v || '').split('.').map(n => parseInt(n, 10) || 0);

// ---------------- 新版本是哪个 ----------------
const releaseList = () => D.releases?.length ? D.releases : SU.rels;
const releaseOf = v => releaseList().find(r => r.version === v) || null;
/** 比主端新的正式版，每个系列只列最新的，旧的在前：先是同系列的补丁，再是大版本 */
function newerSpts() {
  const cur = detected('main')?.sptVersion; if (!cur) return [];
  const best = new Map();
  for (const r of releaseList()) {
    if (r.channel === 'test' || cmpVer(verNums(r.version), verNums(cur)) <= 0) continue;
    const s = seriesOf(r.version), old = best.get(s);
    if (!old || cmpVer(verNums(r.version), verNums(old.version)) > 0) best.set(s, r);
  }
  return [...best.values()].sort((a, b) => cmpVer(verNums(a.version), verNums(b.version))).map(rel => ({ rel, v: rel.version, cur, same: seriesOf(rel.version) === seriesOf(cur), ser: seriesOf(rel.version) }));
}
/** 存档页「对照新版」用的：正在看的那个版本，没有就是最新的 */
function newSpt() { const l = newerSpts(); return l.find(n => n.v === VP.on) || l.at(-1) || null; }
const mutedSpts = () => store.get('spt-mm.relSeen', '').split(',').filter(Boolean);
const sptMuted = v => mutedSpts().includes(v);
/** 要提示的新版本：没有点过「不再提示」的第一个 */
const tipSpt = () => newerSpts().find(n => !sptMuted(n.v)) || null;
function muteSpt(v) {
  store.set('spt-mm.relSeen', uniq([...mutedSpts(), v]).join());
  toast(`不再提示 SPT ${v}，可以在「版本」里查看`);
  sgDraw();
}
/** 发布页：来源记的是下载地址时用这个版本的发布列表 */
const SPT_RELEASES = 'https://github.com/SP-Tushonka/build/releases';
const releaseUrl = rel => /^https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/releases\/tag\//.test(rel?.source || '') ? rel.source : SPT_RELEASES;
const releaseMeta = rel => [rel.checkedAt ? `发布于 <span class="num">${esc(rel.checkedAt.replace(/-/g, '/'))}</span>` : '', rel.gameVersion ? `需要 EFT <span class="num">${esc(rel.gameVersion)}</span>` : '', rel.runtimeMin ? `.NET <span class="num">${esc(rel.runtimeMin)}</span> 或更高` : ''].filter(Boolean);

// ---------------- 记在本机的两份：更新前选好的清单，和更新后还没做完的 ----------------
function kept(key, good) {
  let text = null, data = null;
  return {
    read() { const t = store.get(key, ''); if (t !== text) { text = t; try { data = JSON.parse(t); } catch { data = null; } if (!data || !good(data)) data = null; } return data; },
    save(v) { store.set(key, v ? JSON.stringify(v) : ''); },
  };
}
const PLAN = kept('spt-mm.upPlan', p => p.target && Array.isArray(p.items));
const RUN = kept('spt-mm.sptRun', r => r.on && r.main && Array.isArray(r.items));
const readPlan = () => PLAN.read();
/** 这次更新以后的情况。换到了另一套、或者退回去了就不算 */
function curRun() {
  const r = RUN.read(), cur = detected('main')?.sptVersion;
  return r && cur && pathKey(r.main) === pathKey(D.state.mainPath) && seriesOf(cur) === seriesOf(r.on) && cmpVer(verNums(cur), verNums(r.on)) >= 0 ? r : null;
}
function setRun(patch) { const r = RUN.read(); if (r) RUN.save({ ...r, ...patch }); }
/** 用户自己把主端换到了清单里的版本（比如用官方安装器装的），也接着往下做 */
function adoptPlan() {
  const p = readPlan(), cur = detected('main')?.sptVersion;
  if (!p || !cur || seriesOf(cur) !== seriesOf(p.target) || cmpVer(verNums(cur), verNums(p.target)) < 0 || cmpVer(verNums(p.from), verNums(p.target)) >= 0) return;
  const big = seriesOf(p.from) !== seriesOf(p.target);
  RUN.save({ on: p.target, from: p.from, big, main: D.state.mainPath, fromPath: p.fromPath, fromFika: p.fromFika || '', items: p.items, at: Date.now(), checkedAt: 0 });
  PLAN.save(null);
}

// ---------------- 检查装着的模组 ----------------
const sgMods = () => D.unified.filter(linkable);
/** 用组件的键认模组：列表里的编号会随压缩包分析完而变，不能拿来记结果和决定 */
const partTag = p => `${p.component === 'server' ? 'server' : 'client'}|${normModKey(p.key)}`;
const sgTag = it => linkParts(it).map(partTag).sort()[0];
const sgItem = tag => sgMods().find(it => linkParts(it).some(p => partTag(p) === tag));
const sgSource = it => it.link || (it.forgeSure ? { id: it.forgeSure, name: it.forgeName } : null);
const sgCur = it => it.link?.version && it.link.version !== '?' ? it.link.version : it.version || '';
/** 装着的模组和关联有没有变过 */
const sgSig = () => sgMods().map(it => `${sgTag(it)}|${sgSource(it)?.id ?? ''}|${sgCur(it)}`).join('\n');
const sgDone = v => { const s = sgOf(v); return s.st === 'ok' && s.from === detected('main')?.sptVersion; };
const askCheck = (version, from, items) => post('/api/spt/upgrade-check', { version, from, fika: usesFika(), items });
/** quiet：保留现在的结果，查完再换上 */
async function sptCheck(v, quiet = false) {
  const n = newerSpts().find(x => x.v === v); if (!n) return;
  const s = sgOf(v), req = s.req = ++SG.req;
  s.sig = sgSig();
  // 上次为同一个版本做过决定的，接着用
  const old = readPlan();
  if (old?.target === v && !Object.keys(s.pick).length) for (const x of old.items) if (x.set) s.pick[x.id] = { act: x.act, alt: x.alt || null };
  s.from = n.cur; s.err = '';
  if (!quiet || !s.res) s.st = 'busy';
  sgDraw();
  try {
    const items = sgMods().map(it => ({ tag: sgTag(it), name: it.rawName, key: linkParts(it)[0]?.key || '', id: sgSource(it)?.id ?? null, compat: modCompatOf(it) || null, version: it.link?.version && it.link.version !== '?' ? it.link.version : itemVers(it)[0] || '' }));
    const r = await askCheck(v, n.cur, items);
    if (req !== s.req || !newerSpts().some(x => x.v === v)) return;
    // 一个发布都没读到，又不是同一系列：这样的结果没有用，当作没检查成
    if (r.warning && !n.same && items.length && !r.mods.some(m => m.newest)) throw new Error(r.warning);
    s.res = r; s.st = 'ok'; s.at = r.checkedAt || Date.now();
    savePlan(v);
    const c = sgCount(sgRows(v)), T = FATE_TEXT[n.same ? 'fix' : 'big'];
    log(`检查更新到 SPT ${v} 后的模组：${FATES.slice().reverse().map(k => `${T[k]} ${c[k]} 个`).join('、')}${r.warning ? `（部分来源没有连上：${r.warning}）` : ''}`, r.warning ? 'warn' : 'ok');
  } catch (e) {
    if (req !== s.req) return;
    s.st = 'err'; s.err = e.message;
    log('检查更新后的模组失败：' + e.message, 'err', { quiet: true });
  }
  arrive('spt'); sgDraw();
}
/** 没检查过就检查；检查过但模组变了，先显示原来的结果，查完换上 */
const sgNeed = v => { const s = sgOf(v); if (s.st !== 'busy' && (!sgDone(v) || s.sig !== sgSig())) sptCheck(v, sgDone(v)); };

/** 更新前：每个装着的模组换到 v 以后的情况，加上用户的决定 */
function sgRows(v) {
  const s = sgOf(v); if (!s.res) return [];
  const big = isBig(v), seen = new Set(), news = big ? [] : upView().rows.filter(r => r.news.length && !r.noFika);
  return sgSort([...s.res.mods].sort((a, b) => FATES.indexOf(a.fate) - FATES.indexOf(b.fate)).map(m => {
    // 检查以后才对上同一个压缩包的两部分合成一项，按差的那个算
    const it = sgItem(m.tag); if (!it || seen.has(it.id)) return null;
    seen.add(it.id);
    // 补丁更新时照常能用的，平时查到的新版也列在这里，一起更新
    const up = m.fate === 'ok' ? news.find(r => r.its.includes(it)) : null, k = up ? 'up' : m.fate, to = up ? up.news[0].target.version : m.target?.version || '';
    return { tag: m.tag, name: it.name, cur: sgCur(it), k, to, more: !!up, m, it, ...sgAct(big, k, s.pick[m.tag]), st: '' };
  }).filter(Boolean));
}
const sgSort = l => l.sort((a, b) => !!b.nw - !!a.nw || FATES.indexOf(a.k) - FATES.indexOf(b.k) || a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
function sgAct(big, k, p) {
  const list = FATE_ACTS[big ? 'big' : 'fix'][k], ok = p && (p.act === 'swap' ? !!p.alt : list.some(a => a[0] === p.act));
  return { act: ok ? p.act : list[0][0], alt: p?.alt || null, set: !!ok };
}
const sgCount = rows => Object.fromEntries(FATES.map(k => [k, rows.filter(r => r.k === k).length]));
function sgWhy(r, on) {
  const { m, cur, to } = r, base = on.split('.').slice(0, 2).join('.'), only = c => `只适配 SPT ${sptText(c)}`;
  const open = c => { const x = parseConstraintText(c); return x?.min && !x.max ? `${x.min.join('.')} 以上` : c || '任意版本'; };
  if (r.nw) return `刚发布的 ${to || cur} 适配 SPT ${base}.x`;
  if (r.more) return '现在的也能用，可以一起更新到新版';
  const pre = m.guess && m.name ? `按名称找到「${m.name}」，` : '', no = m.target?.fika === 'incompatible' && usesFika() ? '，但和 Fika 不兼容' : '';
  if (r.k === 'ok') return m.why === 'series' ? '同一系列，装着的可以继续用' : `${pre}作者写明适配 SPT ${base}.x`;
  if (r.k === 'up') return `${pre}${to} 适配 SPT ${base}.x${m.constraint && cur ? `，现在的${only(m.constraint)}` : ''}${no}`;
  if (r.k === 'no') return `${pre}${m.newest ? `最新的 ${m.newest.version} ${only(m.newest.constraint)}` : only(m.constraint)}`;
  if (m.why === 'open') return `${pre}作者写的是 SPT ${open(m.target?.constraint || m.constraint)}，没有提到 ${base}`;
  if (m.why === 'blank') return m.target ? `${pre}新版 ${m.target.version} 没写适配哪个 SPT 版本` : `${pre}作者没写适配哪个 SPT 版本`;
  if (m.why === 'unlinked') return '没有关联来源，不知道有没有新版';
  return m.id == null ? '还没有检查过' : `这次没有查到它在 ${srcName(m.id)} 上的发布`;
}

// ---------------- 清单 ----------------
/** 一个模组要记下来的：换到新目录以后，它不在列表里了，也要能认出来、装回来 */
function planItem(r) {
  const it = r.it, parts = SLOTS.flatMap(s => it.slots[s].installed), src = sgSource(it) || (r.m.id != null ? { id: r.m.id, name: r.m.name } : null);
  return {
    id: r.tag, name: it.name, raw: it.rawName, fate: r.k, act: r.act, set: r.set, alt: r.alt, cur: r.cur, to: r.to, more: r.more, m: r.m, src: src && { id: src.id, name: src.name || '' },
    ends: ['main', 'headless'].filter(e => endParts(it, e).length), keys: uniq(parts.map(m => normModKey(m.key))), key: linkParts(it)[0]?.key || '', compat: modCompatOf(it) || null,
    archive: it.archive?.name || parts.map(m => m.archive).find(Boolean) || '',
  };
}
/** 没检查成也能更新：这时候只记下装着哪些 */
const bareRow = big => it => ({ tag: sgTag(it), name: it.name, cur: sgCur(it), k: 'ask', to: '', more: false, it, m: { tag: sgTag(it), id: sgSource(it)?.id ?? null, fate: 'ask', why: 'unread', target: null, newest: null, constraint: '' }, ...sgAct(big, 'ask') });
const planItems = v => (sgDone(v) ? sgRows(v) : sgMods().map(bareRow(isBig(v)))).map(planItem);
/** 检查完、或者改了决定就存一份。没有更新的话它不起作用 */
function savePlan(v) { PLAN.save({ target: v, from: detected('main').sptVersion, fromPath: D.state.mainPath, fromFika: D.state.headlessPath || '', items: planItems(v) }); }

/** 更新后：清单里每个模组做了没有。st：'' 没做 | wait | run | err | done */
const runEnds = x => { const l = (x.ends || [x.end || 'main']).filter(e => e === 'main' || hasFika()); return l.length ? l : ['main']; };
const itId = it => String(it.link?.id ?? it.forgeSure ?? '');
function runItem(x) {
  const ends = runEnds(x), its = D.unified.filter(it => ends.some(e => endParts(it, e).length));
  return its.find(it => ends.some(e => endParts(it, e).some(p => x.keys.includes(normModKey(p.mod.key))))) || (x.src && its.find(it => itId(it) === String(x.src.id))) || null;
}
function runDid(x, r) {
  const it = runItem(x), ends = runEnds(x);
  if (x.act === 'swap') return D.unified.some(i => itId(i) === String(x.alt?.id) && ends.some(e => endParts(i, e).length));
  if (x.act === 'off') return !!it && !ends.some(e => ['true', 'mixed'].includes(endState(it, e)));
  if (r.big) return !!it;
  return x.act === 'go' && !!it && !!x.to && cmpModVer(sgCur(it), x.to) >= 0;
}
const runRows = r => sgSort(r.items.map(x => {
  const live = VP.md[x.id], a = sgAct(r.big, x.fate, { act: x.act, alt: x.alt }), it = runItem(x);
  return { tag: x.id, name: x.name, cur: r.big ? x.cur : it ? sgCur(it) || x.cur : x.cur, k: x.fate, to: x.to, more: x.more, m: x.m || { id: x.src?.id ?? null, why: 'unread' }, nw: x.nw, x, it, ...a, st: live?.s || (runDid({ ...x, act: a.act }, r) ? 'done' : ''), why: live?.why || '' };
}));
/** 还要动手的 */
const runTodo = rows => rows.filter(r => (!r.st || r.st === 'err') && DOES.has(r.act));

/** 等作者更新的，过一阵重新看有没有新版。force：用户点了重新检查 */
const LATE = 6 * 3600e3;
async function lookLate(force) {
  const r = curRun(); if (!r || VP.late || (!force && Date.now() - (VP.lateAt || 0) < 600e3)) return;
  const rows = runRows(r).filter(x => x.st !== 'done' && x.act !== 'drop' && (force || ['no', 'ask'].includes(x.k)));
  if (!rows.length || (!force && (D.state.checkModUpdates === false || Date.now() - (r.checkedAt || 0) < LATE))) return;
  VP.late = true; VP.lateAt = Date.now(); sgDraw();
  try {
    const got = await askCheck(r.on, r.from, rows.map(({ x }) => ({ tag: x.id, name: x.raw || x.name, key: x.key || x.keys[0] || '', id: x.src?.id ?? null, compat: x.compat || null, version: x.cur })));
    if (got.warning && !got.mods.some(m => m.newest)) throw new Error(got.warning);
    const by = new Map(got.mods.map(m => [m.tag, m])), fresh = [];
    const items = curRun()?.items.map(x => {
      const m = by.get(x.id); if (!m || (x.more && m.fate === 'ok')) return x;
      const nw = ['no', 'ask'].includes(x.fate) && m.fate === 'up';
      if (nw) fresh.push(`${x.name} ${m.target.version}`);
      return { ...x, m, fate: m.fate, to: m.target?.version || '', nw: nw || (x.nw && m.fate === 'up'), act: nw && (x.act === 'wait' || x.act === 'keep') ? 'go' : x.act, src: x.src || (m.id != null ? { id: m.id, name: m.name || '' } : null) };
    });
    if (items) setRun({ items, checkedAt: Date.now() });
    if (fresh.length) log(`等着的模组有新版了：${fresh.join('、')}`, 'ok');
    if (force) toast(fresh.length ? `${fresh.length} 个模组有新版了` : '没有新的变化');
  } catch (e) { log('重新检查模组失败：' + e.message, 'err', { quiet: !force }); }
  finally { VP.late = false; if (U.page === 'launch') arrive('launch'); sgDraw(); }
}
/** 改一个模组的做法：更新前记进清单，更新后记进这次更新 */
function sgPick(v, tag, act, alt) {
  const r = curRun();
  if (r?.on === v) setRun({ items: r.items.map(x => x.id === tag ? { ...x, act, alt: alt || x.alt, set: true } : x) });
  else { const s = sgOf(v); s.pick[tag] = { act, alt: alt || s.pick[tag]?.alt || null }; savePlan(v); }
  delete VP.md[tag]; sgDraw();
}
on('sg-pick', el => sgPick(VP.on, el.dataset.id, el.value));
on('sg-again', () => curRun()?.on === VP.on ? lookLate(true) : sptCheck(VP.on));
/** 关联好来源以后重新判断一遍 */
on('sg-link', el => {
  const it = sgItem(el.dataset.id), v = VP.on; if (!it) return;
  openLink(it);
  const d = LK.d, was = d.onClose;
  d.onClose = r => { was(r); if (r === 'done') curRun()?.on === v ? lookLate(true) : sptCheck(v, true); };
});

// ---------------- 弹窗：找替代 ----------------
const SA = { d: null, name: '', on: '', q: '', cat: '', rows: null, load: false, err: '', pick: null, req: 0, timer: 0 };
bindRoot('SA', SA);
on('sg-alt', async el => {
  const r = verRows().find(x => x.tag === el.dataset.id); if (!r) return;
  Object.assign(SA, { name: r.name, on: VP.on, tag: r.tag, own: r.m.id, q: '', cat: '', rows: null, load: true, err: '', pick: r.alt });
  SA.d = openDlg({ cls: 'fix', render: altHtml, onClose: () => { SA.req++; clearTimeout(SA.timer); SA.d = null; } });
  if (!LB.cats.length) try { LB.cats = (await api('/api/forge/categories')).categories || []; } catch { /* 没有分类也能搜索 */ }
  if (SA.tag !== r.tag || !SA.d) return;
  if (LB.cats.some(c => c.id === r.m.category)) SA.cat = String(r.m.category);
  findAlts();
});
async function findAlts() {
  const req = ++SA.req, params = new URLSearchParams({ page: '1', sort: 'downloads', sptVersion: seriesOf(SA.on) }), q = SA.q.trim();
  if (q) params.set('q', q);
  if (SA.cat) params.set('category', SA.cat);
  SA.load = true; SA.err = ''; rerender('sptdlg');
  try {
    const r = await api('/api/forge/browse?' + params);
    if (req !== SA.req) return;
    SA.rows = (r.results || []).filter(x => String(x.id) !== String(SA.own));
  } catch (e) { if (req !== SA.req) return; SA.err = e.message; SA.rows = []; }
  SA.load = false; rerender('sptdlg');
}
const altVer = x => (x.matchingVersion || x.latest)?.version || '';
function altHtml() {
  const ser = seriesOf(SA.on), any = SA.q.trim() || SA.cat;
  const list = SA.load ? '<div class="empty"><span class="spin dim"></span></div>'
    : SA.err ? `<div class="empty" role="alert"><b>连不上 Forge</b><p>${esc(SA.err)}</p><button type="button" class="btn sm" data-act="sa-again">重试</button></div>`
    : !SA.rows?.length ? `<div class="empty"><b>没有找到</b><p>${any ? '换个关键词，或者选「全部分类」。' : `Forge 上还没有适配 SPT ${esc(ser)} 的模组。`}</p></div>`
    : SA.rows.map(x => `<div class="lkr" data-key="${esc(x.id)}"><label class="pk"><input type="radio" class="ck r" name="sa" data-change="sa-pick" data-id="${esc(x.id)}"${attr('checked', String(x.id) === String(SA.pick?.id))}><span><span class="nm"><b>${esc(x.name)}</b><span class="num dim">${esc(altVer(x))}</span></span><small>${esc(x.teaser || '')}</small></span><span class="dim">${x.downloads ? `<span class="num">${fmtCount(x.downloads)}</span> 次下载` : ''}</span></label><button type="button" class="icb bare" data-act="ext" data-url="${esc(x.detailUrl || '')}" aria-label="在浏览器打开 ${esc(x.name)} 的 Forge 页面" title="在浏览器打开 Forge 页面"${attr('disabled', !x.detailUrl)}>${ic('ext')}</button></div>`).join('');
  return `${dlgHead(`给 ${SA.name} 找替代`, `只列出 Forge 上适配 SPT ${ser} 的模组，按下载量排列`)}
  <div class="db"><div class="row sas"><label class="srch">${ic('search')}<input type="text" class="fld" data-bind="SA.q" data-input="SA.q" placeholder="搜索名称或用途" aria-label="搜索替代模组" value="${esc(SA.q)}" spellcheck="false" data-af></label>${sel('SA.cat', [['', '全部分类'], ...LB.cats.map(c => [c.id, c.title])], SA.cat, '分类', '', 170)}</div>
  <div class="pan sal" role="radiogroup" aria-label="替代模组">${list}</div>
  <p class="dim">现在只是记下来，到第 3 步再一起装。</p></div>
  <footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x">取消</button><button type="button" class="btn pri" data-act="sa-ok"${attr('disabled', !SA.pick)}>用它替代</button></span></footer>`;
}
ACT['SA.q'] = () => { clearTimeout(SA.timer); SA.req++; SA.load = true; rerender('sptdlg'); SA.timer = setTimeout(findAlts, 380); };
ACT['SA.cat'] = () => { clearTimeout(SA.timer); findAlts(); };
on('sa-again', findAlts);
on('sa-pick', el => { const x = SA.rows?.find(r => String(r.id) === el.dataset.id); if (x) SA.pick = { id: x.id, name: x.name, version: altVer(x) }; rerender('sptdlg'); });
on('sa-ok', () => { if (!SA.pick) return; closeDlg(SA.d); sgPick(SA.on, SA.tag, 'swap', SA.pick); });
