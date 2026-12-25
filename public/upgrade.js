'use strict';
/*
 * 升级 SPT：看新版更新了什么，先检查装着的模组升级后还能不能用，由用户决定每个模组怎么办，再去安装。
 * 检查只读取发布信息，不改动任何文件，也不会自动升级。用户的决定记成清单，换到新版以后照着装回来。
 */
const SG = { sig: '', st: '', v: '', from: '', res: null, at: 0, err: '', pick: {}, tab: 'mods', f: 'all', dlg: null, req: 0, notes: false };
const FATES = ['no', 'ask', 'up', 'ok'];
const FATE_TEXT = { no: '不能用', ask: '说不准', up: '要换新版', ok: '能用' };
const FATE_ACTS = {
  ok: [['go', '照常使用'], ['drop', '不要了']],
  up: [['go', '装新版'], ['drop', '不要了']],
  no: [['', '还没决定'], ['wait', '等作者更新'], ['drop', '不要了']],
  ask: [['', '还没决定'], ['try', '升级后试试'], ['drop', '不要了']],
};
const sgDraw = () => rerender('launch', 'set', 'setup', 'upgrade');
const verNums = v => String(v || '').split('.').map(n => parseInt(n, 10) || 0);

// ---------------- 新版本是哪个 ----------------
const newestRelease = () => (D.releases?.length ? D.releases : SU.rels).find(r => r.channel !== 'test') || null;
/** 比主端新的正式版：{ rel, v, cur, same, ser }，没有就是 null */
function newSpt() {
  const cur = detected('main')?.sptVersion, rel = newestRelease();
  if (!cur || !rel || cmpVer(verNums(rel.version), verNums(cur)) <= 0) return null;
  return { rel, v: rel.version, cur, same: seriesOf(rel.version) === seriesOf(cur), ser: seriesOf(rel.version) };
}
const sptMuted = v => store.get('spt-mm.relSeen', '') === v;
function muteSpt(v) {
  store.set('spt-mm.relSeen', v);
  toast(`不再提示 SPT ${v}，可以在设置里查看`);
  sgDraw();
}
/** 发布页：来源记的是下载地址时用这个版本的发布列表 */
const SPT_RELEASES = 'https://github.com/SP-Tushonka/build/releases';
const releaseUrl = rel => /^https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/releases\/tag\//.test(rel?.source || '') ? rel.source : SPT_RELEASES;
const releaseMeta = rel => [rel.checkedAt ? `发布于 <span class="num">${esc(rel.checkedAt.replace(/-/g, '/'))}</span>` : '', rel.gameVersion ? `需要 EFT <span class="num">${esc(rel.gameVersion)}</span>` : '', rel.runtimeMin ? `.NET <span class="num">${esc(rel.runtimeMin)}</span> 或更高` : ''].filter(Boolean);
const releaseNotes = (rel, cls) => rel.notes ? notesHtml(rel.notes, cls) : `<ul class="tips ${cls || ''}"><li class="lh dim">这里没有读到更新内容，可以到发布页查看</li></ul>`;

// ---------------- 检查装着的模组 ----------------
const sgMods = () => D.unified.filter(linkable);
/** 用组件的键认模组：列表里的编号会随压缩包分析完而变，不能拿来记结果和决定 */
const partTag = p => `${p.component === 'server' ? 'server' : 'client'}|${normModKey(p.key)}`;
const sgTag = it => linkParts(it).map(partTag).sort()[0];
const sgItem = tag => sgMods().find(it => linkParts(it).some(p => partTag(p) === tag));
const sgDone = () => { const n = newSpt(); return !!n && SG.st === 'ok' && SG.v === n.v && SG.from === n.cur; };
const sgSource = it => it.link || (it.forgeSure ? { id: it.forgeSure, name: it.forgeName } : null);
/** 装着的模组和关联有没有变过 */
const sgSig = () => sgMods().map(it => `${sgTag(it)}|${sgSource(it)?.id ?? ''}|${sgCur(it)}`).join('\n');
/** quiet：保留现在的结果，查完再换上 */
async function sptCheck(quiet = false) {
  const n = newSpt();
  if (!n) return;
  const req = ++SG.req;
  SG.sig = sgSig();
  if (SG.v !== n.v) { SG.pick = {}; SG.res = null; }
  // 上次为同一个版本做过决定的，接着用
  const old = readPlan();
  if (old?.target === n.v && !Object.keys(SG.pick).length) for (const x of old.items) if (x.set) SG.pick[x.id] = { act: x.act, alt: x.alt || null };
  SG.v = n.v; SG.from = n.cur; SG.err = '';
  if (!quiet || !SG.res) SG.st = 'busy';
  sgDraw();
  try {
    const items = sgMods().map(it => ({
      tag: sgTag(it), name: it.rawName, key: linkParts(it)[0]?.key || '', id: sgSource(it)?.id ?? null, compat: modCompatOf(it) || null,
      version: it.link?.version && it.link.version !== '?' ? it.link.version : itemVers(it)[0] || '',
    }));
    const r = await post('/api/spt/upgrade-check', { version: n.v, from: n.cur, fika: usesFika(), items });
    if (req !== SG.req) return;
    // 一个发布都没读到，又不是同一系列：这样的结果没有用，当作没检查成
    if (r.warning && !n.same && items.length && !r.mods.some(m => m.newest)) throw new Error(r.warning);
    SG.res = r; SG.st = 'ok'; SG.at = r.checkedAt || Date.now();
    savePlan();
    const c = sgCount(sgRows());
    log(`检查升级到 SPT ${n.v} 后的模组：${FATES.slice().reverse().map(k => `${FATE_TEXT[k]} ${c[k]} 个`).join('、')}${r.warning ? `（部分来源没有连上：${r.warning}）` : ''}`, r.warning ? 'warn' : 'ok');
  } catch (e) {
    if (req !== SG.req) return;
    SG.st = 'err'; SG.err = e.message;
    log('检查升级后的模组兼容性失败：' + e.message, 'err', { quiet: true });
  }
  sgDraw();
}
/** 每个装着的模组升级后的情况，加上用户的决定 */
function sgRows() {
  if (!SG.res) return [];
  const seen = new Set();
  return [...SG.res.mods].sort((a, b) => FATES.indexOf(a.fate) - FATES.indexOf(b.fate)).map(m => {
    // 检查以后才对上同一个压缩包的两部分合成一项，按差的那个算
    const it = sgItem(m.tag); if (!it || seen.has(it.id)) return null;
    seen.add(it.id);
    const p = SG.pick[m.tag], alt = p?.alt || null, ok = p && (p.act === 'swap' ? alt : FATE_ACTS[m.fate].some(a => a[0] === p.act));
    return { it, m, k: m.fate, act: ok ? p.act : FATE_ACTS[m.fate][0][0], alt, set: !!ok };
  }).filter(Boolean).sort((a, b) => FATES.indexOf(a.k) - FATES.indexOf(b.k) || a.it.name.toLowerCase().localeCompare(b.it.name.toLowerCase()));
}
const sgCount = rows => Object.fromEntries(FATES.map(k => [k, rows.filter(r => r.k === k).length]));
const sgCur = it => it.link?.version && it.link.version !== '?' ? it.link.version : it.version || '';
function sgWhy({ it, m }) {
  const n = newSpt(), to = m.target, cur = sgCur(it), only = c => `只适配 SPT ${sptText(c)}`, base = (n?.v || SG.v).split('.').slice(0, 2).join('.');
  const open = c => { const r = parseConstraintText(c); return r?.min && !r.max ? `${r.min.join('.')} 以上` : c || '任意版本'; };
  const pre = m.guess && m.name ? `按名称找到「${m.name}」，` : '';
  const no = m.target?.fika === 'incompatible' && usesFika() ? '，但和 Fika 不兼容' : '';
  if (m.fate === 'ok') return m.why === 'series' ? '同一系列，装着的版本可以继续用' : `${pre}作者写明适配 SPT ${base}.x`;
  if (m.fate === 'up') return `${pre}${to.version} 适配 SPT ${base}.x${m.constraint && cur ? `，现在的${only(m.constraint)}` : ''}${no}`;
  if (m.fate === 'no') return `${pre}${m.newest ? `最新的 ${m.newest.version} ${only(m.newest.constraint)}` : only(m.constraint)}`;
  if (m.why === 'open') return `${pre}作者写的是 SPT ${open(to?.constraint || m.constraint)}，没有提到 ${base}`;
  if (m.why === 'blank') return to ? `${pre}新版 ${to.version} 没写适配哪个 SPT 版本` : `${pre}作者没写适配哪个 SPT 版本`;
  if (m.why === 'unlinked') return '没有关联来源，不知道有没有新版';
  return `这次没有查到它在 ${srcName(m.id)} 上的发布`;
}

// ---------------- 弹窗：升级到 SPT X ----------------
function openSpt(tab = 'mods') {
  if (SG.dlg || !newSpt()) return;
  SG.tab = tab; SG.f = 'all';
  SG.dlg = openDlg({ cls: 'w fix', render: sptHtml, onClose: () => { SG.dlg = null; sgDraw(); } });
  if (tab === 'mods') sgNeed();
  if (tab === 'saves') svUpNeed();
}
/** 没检查过就检查；检查过但模组变了，先显示原来的结果，查完换上 */
const sgNeed = () => { if (SG.st !== 'busy' && (!sgDone() || SG.sig !== sgSig())) sptCheck(sgDone()); };
R.upgrade = () => { if (SG.dlg) drawDlg(SG.dlg); if (SA.d) drawDlg(SA.d); };
function sptHtml() {
  const n = newSpt();
  if (!n) return `${dlgHead('升级 SPT')}<div class="db"><div class="pan empty"><b>已经是最新版本</b></div></div><footer class="df"><span class="end"><button type="button" class="btn pri" data-act="dlg-x" data-af>关闭</button></span></footer>`;
  const rows = sgDone() ? sgRows() : [], c = sgCount(rows), un = rows.filter(r => !r.act).length, f = SG.res?.fika, list = rows.filter(r => SG.f === 'all' || r.k === SG.f);
  const kind = { ok: `<span class="good">${ic('chk')}能用</span>`, up: `<span class="good">${ic('download')}要换新版</span>`, no: `<span class="flag bad">${ic('warn')}不能用</span>`, ask: `<span class="flag">${ic('info')}说不准</span>` };
  const row = r => {
    const { it, m } = r, id = esc(m.tag), swap = r.act === 'swap', cur = sgCur(it), opts = [...FATE_ACTS[r.k], ...(r.alt ? [['swap', '换成替代模组']] : [])];
    return `<li class="sgr" data-key="${id}"><div class="ut"><span class="nm"><b>${esc(it.name)}</b><span class="num dim">${esc(verText(cur))}</span>${r.k === 'up' ? `<span class="dim" aria-label="换成">→</span><span class="num upd">${esc(m.target.version)}</span>` : ''}</span>${swap ? `<span class="sub upd">换成 ${esc(r.alt.name)} <span class="num">${esc(r.alt.version)}</span></span>` : `<span class="sub">${esc(sgWhy(r))}${m.why === 'unlinked' ? ` <button type="button" class="lnk" data-act="sg-link" data-id="${id}">关联来源</button>` : ''}</span>`}</div>
    <span class="sgk">${kind[r.k]}</span>
    <div class="us">${r.k === 'no' || r.k === 'ask' ? `<button type="button" class="btn sm gho" data-act="sg-alt" data-id="${id}">${r.alt ? '换一个…' : '找替代…'}</button>` : ''}<span class="selw" style="width:138px"><select class="sel" data-change="sg-pick" data-id="${id}" aria-label="升级后怎么处理 ${esc(it.name)}">${opts.map(([v, t]) => `<option value="${v}"${attr('selected', v === r.act)}>${t}</option>`).join('')}</select></span></div></li>`;
  };
  const fika = f && f.ok !== true ? `<div class="note">${ic('warn')}<div><b>${f.ok === false ? `Fika 还没有适配 SPT <span class="num">${esc(n.ser)}</span> 的版本` : `没能确认 Fika 有没有适配 SPT <span class="num">${esc(n.ser)}</span>`}</b><p>${f.ok === false ? '升级后暂时不能联机。要继续联机，先留在现在的版本。' : '要联机的话，升级前到 Fika 的发布页看一下。'}</p></div></div>` : '';
  const mods = SG.st === 'err' ? `<div class="pan empty sge" role="alert"><b>没有检查成</b><p>${esc(SG.err)}</p><p>检查一下网络，或在设置里填写代理后重试。</p><button type="button" class="btn sm" data-act="sg-again">重试</button></div>`
    : !sgDone() ? '<div class="pan empty sge" role="status"><span class="spin dim"></span><b>正在检查已安装的模组</b><p>对照 Forge 和 GitHub 上的发布，不会改动任何文件。</p></div>'
    : !rows.length ? '<div class="pan empty sge"><b>没有需要检查的模组</b><p>还没有装别的模组，可以直接升级。</p></div>'
    : `${SG.res.warning ? `<div class="note" role="status">${ic('warn')}<div><b>有的来源没有连上</b><p>${esc(SG.res.warning)}。查不到的按上次的结果判断，没有结果的列在「说不准」里。</p></div><button type="button" class="btn sm" data-act="sg-again">重新检查</button></div>` : ''}${fika}
    <div style="align-self:flex-start">${seg([['all', '全部', rows.length], ...FATES.map(k => [k, FATE_TEXT[k], c[k]])], SG.f, 'sg-f')}</div>
    <ul class="pan ul" aria-label="升级后的模组">${list.map(row).join('') || '<li class="empty">没有这样的模组</li>'}</ul>`;
  const notes = `<p class="dim">${releaseMeta(n.rel).join(' · ')}</p>${releaseNotes(n.rel)}<button type="button" class="btn sm" style="align-self:flex-start" data-act="ext" data-url="${esc(releaseUrl(n.rel))}">在浏览器查看完整说明${ic('ext', 'width:13px;height:13px')}</button>`;
  return `${dlgHead(`升级到 SPT ${n.v}`, `现在是 ${n.cur}，${n.same ? '同一系列内升级' : '跨系列升级，需要全新安装'}。管理器不会自动升级，先看清楚再决定。`)}
  <div class="db sgb">${seg([['mods', '模组兼容性'], ['saves', '存档'], ['notes', '更新内容']], SG.tab, 'sg-tab', ' wide')}${SG.tab === 'mods' ? mods : SG.tab === 'saves' ? svUpHtml(n) : notes}</div>
  <footer class="df">${sptMuted(n.v) ? '' : `<button type="button" class="btn gho" data-act="sg-mute" data-v="${esc(n.v)}">不再提示这个版本</button>`}<span class="end sgf"><span class="dim" role="status">${!rows.length ? '' : un ? `还有 <span class="num">${un}</span> 个没决定` : '都决定好了'}</span><button type="button" class="btn" data-act="dlg-x">以后再说</button><button type="button" class="btn pri" data-act="sg-go" data-af>去安装 <span class="num">${esc(n.v)}</span></button></span></footer>`;
}
on('sg-open', el => openSpt(el.dataset.tab || 'mods'));
on('sg-tab', el => { SG.tab = el.dataset.v; soft('dlg'); rerender('upgrade'); if (SG.tab === 'mods') sgNeed(); if (SG.tab === 'saves') svUpNeed(); });
on('sg-f', el => { SG.f = el.dataset.v; rerender('upgrade'); });
on('sg-again', () => sptCheck());
on('sg-mute', el => { closeDlg(SG.dlg); muteSpt(el.dataset.v); });
on('sg-pick', el => { const id = el.dataset.id; SG.pick[id] = { ...SG.pick[id], act: el.value }; savePlan(); sgDraw(); });
/** 关联好来源以后重新判断一遍 */
on('sg-link', el => {
  const it = sgItem(el.dataset.id); if (!it) return;
  openLink(it);
  const d = LK.d, was = d.onClose;
  d.onClose = r => { was(r); if (r === 'done') sptCheck(true); };
});
on('sg-go', () => {
  const n = newSpt(); closeDlg(SG.dlg);
  if (SU.way === 'have') SU.way = 'inst';
  if (n && SU.rels.some(r => r.version === n.v)) { SU.rs = 'all'; SU.rv = n.v; }
  go('setup');
});
/** 装新版之前：没检查过模组就先问一句。返回要不要继续安装 */
async function sptGate(version) {
  const n = newSpt();
  if (!n || version !== n.v || sgDone()) return true;
  const v = await choose({ title: '先看看哪些模组升级后还能用？', text: `还没有检查过装着的模组和 SPT ${n.v} 是否兼容。检查不会改动任何文件，看完再决定要不要升级。`, buttons: [{ v: 'go', t: '直接安装' }, { v: 'check', t: '先检查', pri: true }] });
  if (v === 'check') openSpt();
  return v === 'go';
}

// ---------------- 弹窗：找替代 ----------------
const SA = { d: null, it: null, q: '', cat: '', rows: null, load: false, err: '', pick: null, req: 0, timer: 0 };
bindRoot('SA', SA);
on('sg-alt', async el => {
  const r = sgRows().find(x => x.m.tag === el.dataset.id); if (!r) return;
  Object.assign(SA, { it: r.it, tag: r.m.tag, own: r.m.id, q: '', cat: '', rows: null, load: true, err: '', pick: r.alt });
  SA.d = openDlg({ cls: 'fix', render: altHtml, onClose: () => { SA.req++; clearTimeout(SA.timer); SA.d = null; } });
  if (!LB.cats.length) try { LB.cats = (await api('/api/forge/categories')).categories || []; } catch { /* 没有分类也能搜索 */ }
  if (SA.tag !== r.m.tag || !SA.d) return;
  if (LB.cats.some(c => c.id === r.m.category)) SA.cat = String(r.m.category);
  findAlts();
});
async function findAlts() {
  const req = ++SA.req, params = new URLSearchParams({ page: '1', sort: 'downloads', sptVersion: seriesOf(SG.v) }), q = SA.q.trim();
  if (q) params.set('q', q);
  if (SA.cat) params.set('category', SA.cat);
  SA.load = true; SA.err = ''; rerender('upgrade');
  try {
    const r = await api('/api/forge/browse?' + params);
    if (req !== SA.req) return;
    SA.rows = (r.results || []).filter(x => String(x.id) !== String(SA.own));
  } catch (e) { if (req !== SA.req) return; SA.err = e.message; SA.rows = []; }
  SA.load = false; rerender('upgrade');
}
const altVer = x => (x.matchingVersion || x.latest)?.version || '';
function altHtml() {
  const ser = seriesOf(SG.v), any = SA.q.trim() || SA.cat;
  const list = SA.load ? '<div class="empty"><span class="spin dim"></span></div>'
    : SA.err ? `<div class="empty" role="alert"><b>连不上 Forge</b><p>${esc(SA.err)}</p><button type="button" class="btn sm" data-act="sa-again">重试</button></div>`
    : !SA.rows?.length ? `<div class="empty"><b>没有找到</b><p>${any ? '换个关键词，或者选「全部分类」。' : `Forge 上还没有适配 SPT ${esc(ser)} 的模组。`}</p></div>`
    : SA.rows.map(x => `<div class="lkr" data-key="${esc(x.id)}"><label class="pk"><input type="radio" class="ck r" name="sa" data-change="sa-pick" data-id="${esc(x.id)}"${attr('checked', String(x.id) === String(SA.pick?.id))}><span><span class="nm"><b>${esc(x.name)}</b><span class="num dim">${esc(altVer(x))}</span></span><small>${esc(x.teaser || '')}</small></span><span class="dim">${x.downloads ? `<span class="num">${fmtCount(x.downloads)}</span> 次下载` : ''}</span></label><button type="button" class="icb bare" data-act="ext" data-url="${esc(x.detailUrl || '')}" aria-label="在浏览器打开 ${esc(x.name)} 的 Forge 页面" title="在浏览器打开 Forge 页面"${attr('disabled', !x.detailUrl)}>${ic('ext')}</button></div>`).join('');
  return `${dlgHead(`给 ${SA.it.name} 找替代`, `只列出 Forge 上适配 SPT ${ser} 的模组，按下载量排列`)}
  <div class="db"><div class="row sas"><label class="srch">${ic('search')}<input type="text" class="fld" data-bind="SA.q" data-input="SA.q" placeholder="搜索名称或用途" aria-label="搜索替代模组" value="${esc(SA.q)}" spellcheck="false" data-af></label>${sel('SA.cat', [['', '全部分类'], ...LB.cats.map(c => [c.id, c.title])], SA.cat, '分类', '', 170)}</div>
  <div class="pan sal" role="radiogroup" aria-label="替代模组">${list}</div>
  <p class="dim">现在只是记下来，不会下载。升级后在清单里安装。</p></div>
  <footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x">取消</button><button type="button" class="btn pri" data-act="sa-ok"${attr('disabled', !SA.pick)}>用它替代</button></span></footer>`;
}
ACT['SA.q'] = () => { clearTimeout(SA.timer); SA.req++; SA.load = true; rerender('upgrade'); SA.timer = setTimeout(findAlts, 380); };
ACT['SA.cat'] = () => { clearTimeout(SA.timer); findAlts(); };
on('sa-again', findAlts);
on('sa-pick', el => { const x = SA.rows?.find(r => String(r.id) === el.dataset.id); if (x) SA.pick = { id: x.id, name: x.name, version: altVer(x) }; rerender('upgrade'); });
on('sa-ok', () => { if (!SA.pick) return; SG.pick[SA.tag] = { act: 'swap', alt: SA.pick }; savePlan(); closeDlg(SA.d); sgDraw(); });

// ---------------- 清单：换到新版以后照着把模组装回来 ----------------
const PLAN_KEY = 'spt-mm.upPlan';
let planText = null, planData = null;
function readPlan() {
  const text = store.get(PLAN_KEY, '');
  if (text !== planText) { planText = text; try { planData = JSON.parse(text); } catch { planData = null; } if (!planData?.target || !Array.isArray(planData.items)) planData = null; }
  return planData;
}
/** 检查完、或者改了决定就存一份。没有升级的话它不起作用 */
function savePlan() {
  const items = sgRows().map(r => {
    const parts = SLOTS.flatMap(s => r.it.slots[s].installed), src = sgSource(r.it) || (r.m.id != null ? { id: r.m.id, name: r.m.name } : null);
    return {
      id: r.m.tag, name: r.it.name, fate: r.k, act: r.act, set: r.set, alt: r.alt, cur: sgCur(r.it), to: r.m.target?.version || '',
      src: src && { id: src.id, name: src.name || '' }, end: endParts(r.it, 'main').length ? 'main' : 'headless',
      keys: uniq(parts.map(m => normModKey(m.key))), archive: r.it.archive?.name || parts.map(m => m.archive).find(Boolean) || '',
    };
  });
  store.set(PLAN_KEY, JSON.stringify({ target: SG.v, from: SG.from, fromPath: D.state.mainPath, items }));
}
/** 主端已经换到清单里的版本时，每个模组装回来没有；还没升级、或没有清单时是 null */
function planRows() {
  const p = readPlan(), cur = detected('main')?.sptVersion;
  if (!p || !cur || cmpVer(verNums(cur), verNums(p.target)) < 0) return null;
  const ok = end => cmpVer(verNums(detected(end)?.sptVersion), verNums(p.target)) >= 0;
  return p.items.filter(x => x.act !== 'drop').map(x => {
    const swap = x.act === 'swap' && x.alt, src = swap ? { id: x.alt.id, name: x.alt.name } : x.src, end = x.end === 'headless' && hasFika() ? 'headless' : 'main';
    const done = ok(end) && D.unified.some(it => endParts(it, end).length && (src && String(it.link?.id ?? it.forgeSure ?? '') === String(src.id) || !swap && endParts(it, end).some(q => x.keys.includes(normModKey(q.mod.key)))));
    const arc = !swap && x.act !== 'wait' && x.act && !x.to && D.archives.some(a => a.name === x.archive) ? x.archive : '';
    const need = x.act === 'go' || x.act === 'try' || swap;
    return { x, done, need, swap, src, arc, t: swap ? `换成 ${x.alt.name} ${x.alt.version}` : x.act === 'wait' ? '升级前还没有适配的版本，等作者更新' : !x.act ? '升级前没有决定怎么处理' : x.to ? `${x.act === 'try' ? '试试' : '装'} ${x.to}` : `${x.act === 'try' ? '试试原来的' : '继续用'} ${x.cur || '原来的版本'}` };
  });
}
/** 启动页「建议处理」里的一条 */
function planTodo() {
  const rows = planRows(); if (!rows) return null;
  const left = rows.filter(r => !r.done), need = left.filter(r => r.need), l = need.length ? need : left;
  if (!l.length) return null;
  return { w: false, key: 'plan', n: need.length ? `还有 ${l.length} 个模组没装回来` : `有 ${l.length} 个模组升级前没法用`, d: `升级前选好的清单：${l.slice(0, 3).map(r => r.x.name).join('、')}${l.length > 3 ? ' 等' : ''}`, a: '打开清单', act: 'data-act="sg-plan"', x: 'data-act="sg-plan-x"', xt: '不用清单了' };
}
R.sptplan = () => { if (SG.pd) drawDlg(SG.pd); };
on('sg-plan', () => { if (!SG.pd) SG.pd = openDlg({ cls: 'w', render: planHtml, onClose: () => { SG.pd = null; } }); });
function planHtml() {
  const p = readPlan(), rows = planRows() || [], moved = p && pathKey(p.fromPath) !== pathKey(D.state?.mainPath);
  const right = r => r.done ? `<span class="good">${ic('chk')}已装好</span>` : r.arc ? `<button type="button" class="btn sm" data-act="sg-plan-arc" data-n="${esc(r.arc)}">去压缩包</button>`
    : r.src ? `<button type="button" class="btn sm${r.need ? '' : ' gho'}" data-act="sg-plan-go" data-id="${esc(r.x.id)}">${r.need ? '去安装' : '看看新版'}</button>` : '<span class="dim">没有来源，要自己下载</span>';
  return `${dlgHead('把模组装回来', `升级到 SPT ${p?.target || ''} 前选好的清单，装好的会自动打勾`)}
  <div class="db"><ul class="pan ul" aria-label="升级清单">${rows.map(r => `<li class="ur two2" data-key="${esc(r.x.id)}"><div class="ut"><span class="nm"><b>${esc(r.x.name)}</b></span><span class="sub">${esc(r.t)}</span></div><div class="us">${right(r)}</div></li>`).join('') || '<li class="empty">清单里没有要装的模组</li>'}</ul>${moved ? `<p class="dim">旧目录是 <span class="mono">${esc(p.fromPath)}</span>，管理器没有改动它。</p>` : ''}</div>
  <footer class="df"><button type="button" class="btn gho" data-act="sg-plan-x">不用清单了</button><span class="end"><button type="button" class="btn pri" data-act="dlg-x" data-af>关闭</button></span></footer>`;
}
on('sg-plan-x', () => {
  const was = store.get(PLAN_KEY, '');
  if (SG.pd) closeDlg(SG.pd);
  store.set(PLAN_KEY, ''); sgDraw();
  toast('已收起升级清单', { act: '撤销', run: () => { store.set(PLAN_KEY, was); sgDraw(); } });
});
on('sg-plan-arc', el => { closeDlg(SG.pd); MU.sub = 'arc'; MU.aq = el.dataset.n; go('mods', { force: true }); });
on('sg-plan-go', el => {
  const r = planRows()?.find(x => x.x.id === el.dataset.id); if (!r?.src) return;
  closeDlg(SG.pd);
  if (isGh(r.src.id)) openGet(r.src.name, { key: r.src.id }); else openForgeFromMods(r.src.id);
});

// ---------------- 设置里的一行、「安装 SPT」页顶部的一栏 ----------------
function sptEnvText() {
  const n = newSpt();
  if (n) return `有新版本 <span class="num">${esc(n.v)}</span>，${n.same ? '同系列内升级' : '跨系列需要全新安装'}。管理器不会自动更新`;
  return detected('main')?.sptVersion && newestRelease() ? '已经是最新版本' : '安装新版本、换一个目录，或检查运行库';
}
const sgBtn = () => { const t = SG.st === 'busy' ? '检查中…' : sgDone() ? '查看结果…' : '检查…'; return `<button type="button" class="btn sm" data-act="sg-open">${hold(t, ['检查…', '检查中…', '查看结果…'])}</button>`; };
function setupTop() {
  const n = newSpt(), rel = newestRelease(), cur = detected('main')?.sptVersion, main = hasMain();
  if (!main && !rel) return '';
  let sum = '检查哪些装着的模组升级后还能用，不会改动任何文件';
  if (n && sgDone()) { const rows = sgRows(), c = sgCount(rows), un = rows.filter(r => !r.act).length; sum = `<span class="num">${c.ok}</span> 个能用，<span class="num">${c.up}</span> 个要换新版，<span class="num">${c.no}</span> 个不能用，<span class="num">${c.ask}</span> 个说不准${un ? `；还有 <span class="num">${un}</span> 个没决定` : ''}`; }
  return `<section class="pan sgc" aria-label="版本">
  ${main ? `<div class="opt"><div><b>${cur ? `现在用的是 SPT <span class="num">${esc(cur)}</span>` : '已经设置了' + sideLabel('main')}</b><small class="mono">${esc(D.state.mainPath)}</small></div><button type="button" class="btn sm gho" data-act="go" data-go="launch">回到启动</button></div>` : ''}
  ${rel ? `<div class="opt"><div><b>SPT <span class="num">${esc(rel.version)}</span> 更新了什么</b><small>${releaseMeta(rel).slice(0, 2).join(' · ')}</small></div><button type="button" class="btn sm" data-act="sg-notes" aria-expanded="${SG.notes}">更新内容</button><button type="button" class="btn sm" data-act="ext" data-url="${esc(releaseUrl(rel))}">打开发布页${ic('ext', 'width:13px;height:13px')}</button></div>${fold(SG.notes, releaseNotes(rel, 'sgn'))}`
    : `<div class="opt"><div><b>新版更新了什么</b><small>${SU.relLoad ? '正在读取官方版本…' : '没有读到官方版本'}</small></div>${SU.relLoad ? '' : '<button type="button" class="btn sm" data-act="su-refresh">重试</button>'}<button type="button" class="btn sm" data-act="ext" data-url="${SPT_RELEASES}">打开发布页${ic('ext', 'width:13px;height:13px')}</button></div>`}
  ${n ? `<div class="opt"><div><b>模组兼容性</b><small>${sum}</small></div>${sgBtn()}</div>` : ''}</section>`;
}
on('sg-notes', () => { SG.notes = !SG.notes; rerender('setup'); });
