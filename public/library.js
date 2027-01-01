'use strict';
/* 模组库：Forge 搜索与筛选、版本选择安装 / 仅下载 / 关联本地压缩包、前置依赖、跨系列强制安装 */
const LB = { mode: 'mods', qs: { mods: '', lang: 'Chinese' }, cat: '', spt: null, sort: 'downloads', fika: false, page: 1, last: 1, total: 0, res: null, load: false, err: '', offline: '', cats: [], req: 0, sel: null, dt: null, shown: '', inited: false };
const KW = { mods: ['SAIN', 'Bots', 'Questing', 'UI Fixes', 'Fika'], lang: ['Chinese', 'zh', 'Translator', 'Locale', 'Suntion'] };
/** 简单消毒：去掉脚本、事件和危险标签，保留排版 */
const sanitizeHtml = html => String(html || '')
  .replace(/<(script|style|iframe|object|embed|form|input|link|meta)[\s\S]*?(<\/\1>|$)/gi, '')
  .replace(/\son\w+\s*=\s*("[^"]*"|'[^']*'|[^\s>]+)/gi, '')
  .replace(/(href|src)\s*=\s*(["']?)\s*javascript:[^"'>\s]*\2/gi, '$1="#"')
  .replace(/<img\b([^>]*?)\ssrc=/gi, '<img$1 loading="lazy" data-remote-src=');
/** 缩略图：先显示首字母，远程图片由 api.js 经后端取回后盖上去 */
const thumb = (url, name, size = 40) => `<span class="tile" aria-hidden="true" style="position:relative;overflow:hidden;width:${size}px;height:${size}px;${size > 44 ? 'font-size:22px' : ''}">${esc(Array.from(name || '?')[0] || '?')}${url ? `<img class="thumb" ${/^https?:/i.test(url) ? 'data-remote-src' : 'src'}="${esc(url)}" alt="">` : ''}</span>`;

async function initLib() {
  if (LB.inited) return;
  LB.inited = true;
  const [cats] = await Promise.allSettled([api('/api/forge/categories'), loadSptVersions()]);
  if (cats.status === 'fulfilled') { LB.cats = cats.value.categories || []; if (cats.value.network?.offline) LB.offline = cats.value.network.warning || '离线'; }
  else { LB.inited = false; log('读取 Forge 分类失败：' + cats.reason.message, 'err', { quiet: true }); }
  rerender('lib');
}
function sptOptions() {
  const cur = currentSeries('main'), mainVer = targetVer('main');
  const exact = D.sptVersions.filter(v => /^\d+\.\d+\.\d+$/.test(v));
  return [['', '全部 SPT 版本'],
    `<optgroup label="按系列（同系列的模组通常通用）">${knownSeries().map(s => `<option value="${esc(s)}"${attr('selected', s === LB.spt)}>SPT ${esc(s)}${s === cur && hasMain() ? `（${sideLabel('main')}）` : ''}${isTestSeries(s) ? ' 测试版' : ''}</option>`).join('')}</optgroup>`,
    exact.length ? `<optgroup label="具体补丁版本">${exact.map(v => `<option value="${esc(v)}"${attr('selected', v === LB.spt)}>仅 ${esc(v)}${v === mainVer ? `（${sideLabel('main')}）` : ''}</option>`).join('')}</optgroup>` : ''];
}
async function browse(page = 1) {
  const req = ++LB.req;
  if (LB.spt === null) LB.spt = currentSeries('main');
  const q = LB.qs[LB.mode].trim();
  const params = new URLSearchParams({ page: String(page), sort: LB.sort });
  if (q) params.set('q', q);
  if (LB.cat) params.set('category', LB.cat);
  if (LB.spt) params.set('sptVersion', LB.spt);
  if (LB.fika) params.set('fika', '1');
  const turned = LB.asked !== undefined && LB.asked !== String(params); LB.asked = String(params); // 换了条件或翻了页，列表从头看
  LB.load = true; LB.err = ''; rerender('lib');
  try {
    const r = await api('/api/forge/browse?' + params);
    if (req !== LB.req) return;
    LB.res = r; LB.page = r.page || page; LB.last = r.lastPage || 1; LB.total = r.total || 0;
    LB.offline = r.network?.offline ? (r.network.warning || '离线') : '';
    if (!LB.sel && r.results?.length && !LB.dt) selectMod(r.results[0].id, true);
  } catch (e) {
    if (req !== LB.req) return;
    LB.err = e.message; log('读取 Forge 模组列表失败：' + e.message, 'err', { quiet: true });
  } finally { if (req === LB.req) { LB.load = false; arrive('lib', 'list', turned ? 'list' : ''); rerender('lib'); } }
}
let browseTimer = 0;
const browseSoon = () => { clearTimeout(browseTimer); browseTimer = setTimeout(() => browse(1), 380); };
on('lib-mode', el => { if (LB.mode === el.dataset.v) return; LB.mode = el.dataset.v; LB.page = 1; rerender('lib'); browse(1); });
ACT['LB.q'] = () => { LB.qs[LB.mode] = U.LB?.q ?? ''; browseSoon(); rerender('lib'); };
on('lib-kw', el => { LB.qs[LB.mode] = LB.qs[LB.mode] === el.dataset.v ? '' : el.dataset.v; browse(1); });
ACT['LB.cat'] = () => { LB.cat = U.LB.cat; browse(1); };
ACT['LB.spt'] = () => { LB.spt = U.LB.spt; browse(1); };
ACT['LB.sort'] = () => { LB.sort = U.LB.sort; browse(1); };
on('lib-fika', el => { LB.fika = el.checked; browse(1); });
on('lib-page', el => browse(LB.page + Number(el.dataset.d)));
on('lib-retry', () => { LB.inited = false; initLib(); browse(LB.page); });
on('lib-reset', () => { LB.qs[LB.mode] = LB.mode === 'lang' ? 'Chinese' : ''; LB.cat = ''; LB.spt = currentSeries('main'); LB.fika = false; browse(1); });
on('lib-sel', el => selectMod(el.dataset.id));

// ---------------- 详情与版本 ----------------
async function selectMod(id, quiet) {
  id = String(id);
  if (LB.sel === id && LB.dt) return;
  LB.sel = id;
  const dt = LB.dt = { id, load: true, slow: !LB.shown, err: '', mod: null, vs: [], ver: '', only: true, desc: false, logs: new Set(), link: false, la: '', deps: null, busy: '', note: '', noteK: '' };
  rerender('lib');
  setTimeout(() => { if (LB.dt === dt && dt.load) { dt.slow = true; arrive('lib', 'side', 'side'); rerender('lib'); } }, 180);
  try {
    const r = await api('/api/forge/mod?id=' + encodeURIComponent(id));
    if (LB.dt !== dt) return;
    dt.mod = r.mod; dt.vs = r.versions || [];
    const usable = dt.vs.filter(v => verUsable(v));
    dt.ver = (usable[0] || dt.vs[0])?.version || '';
    dt.only = usable.length > 0;
  } catch (e) { if (LB.dt === dt) { dt.err = e.message; if (!quiet) log('读取模组版本失败：' + e.message, 'err', { quiet: true }); } }
  finally { if (LB.dt === dt) { dt.load = false; arrive('lib', 'side', 'side'); rerender('lib'); loadDeps(dt); } }
}
async function loadDeps(dt) {
  if (!dt.ver) return;
  const ver = dt.ver;
  dt.deps = null;
  try { const r = await api('/api/forge/dependencies?id=' + dt.id + '&version=' + encodeURIComponent(ver)); if (LB.dt === dt && dt.ver === ver) { dt.deps = r.deps || []; arrive('lib', 'side'); rerender('lib'); } }
  catch { if (LB.dt === dt) { dt.deps = []; rerender('lib'); } }
}
const verLevel = (v, t) => v.compat ? compatLevel(v.compat, targetFamily(t)) : null;
function verUsable(v) {
  const T = selectedTargets().length ? selectedTargets() : ['main'];
  return T.every(t => { const lv = verLevel(v, t); return lv === 'exact' || lv === 'series'; }) && (!LB.fika || v.fika === 'compatible');
}
on('ver-pick', el => { const dt = LB.dt; if (!dt) return; dt.ver = el.dataset.v; dt.note = ''; rerender('lib'); loadDeps(dt); });
on('ver-only', el => { LB.dt.only = el.checked; soft('side'); rerender('lib'); });
on('ver-log', el => { const s = LB.dt.logs; s.has(el.dataset.v) ? s.delete(el.dataset.v) : s.add(el.dataset.v); rerender('lib'); });
on('desc-t', () => { LB.dt.desc = !LB.dt.desc; rerender('lib'); });
on('link-t', () => { LB.dt.link = !LB.dt.link; rerender('lib'); });
ACT['LB.la'] = () => { LB.dt.la = U.LB.la; rerender('lib'); };
on('lib-web', async () => { const url = LB.dt?.mod?.detailUrl; if (url) await post('/api/open-external', { url }).catch(e => log('打开浏览器失败：' + e.message, 'err')); });
const localOf = (v, dt = LB.dt) => v?.local || {};
const dlFor = (id, ver) => DL.tasks.find(t => t.key === dlKeyForForge(id, ver));
function libNote(msg, k = '') { if (LB.dt) { LB.dt.note = msg; LB.dt.noteK = k; rerender('lib'); } }
/** 下载并安装：已下载或已安装先确认 → 前置依赖 → 安装 → 跨系列时确认强制安装 */
async function forgeInstall(dt, version, force, depsChoice, targetsOverride) {
  if (dt.busy) return;
  const targets = targetsOverride || selectedTargets();
  if (!targets.length) { libNote('先勾选要安装到哪一端', 'bad'); return; }
  if (!await ensureArchiveDir()) return;
  const id = String(dt.id), name = dt.mod?.name || '#' + id;
  if (!force && !depsChoice) {
    try {
      const r = await api('/api/forge/local'), local = r.mods?.[id];
      const downloaded = local?.downloads?.some(d => d.version === version);
      const inst = local?.installations?.filter(i => targets.includes(i.project) && i.state !== 'absent' && i.state !== 'unknown') || [];
      if ((downloaded || inst.length) && !await ask({ title: `安装 ${name} v${version}？`, text: [downloaded && '这个版本已经下载过，会直接用本地压缩包，不重复下载。', inst.length && '所选的端已经装了这个模组，继续会覆盖安装。'].filter(Boolean).join('\n'), ok: inst.length ? '覆盖安装' : '安装' })) return;
    } catch (e) { log('检查本地状态失败：' + e.message, 'err'); return; }
  }
  if (!depsChoice) {
    try {
      const dr = await api('/api/forge/dependencies?id=' + id + '&version=' + encodeURIComponent(version));
      depsChoice = dr.deps?.length ? await askDeps(`${name} v${version} 需要前置模组`, dr.deps) : 'skip';
      if (depsChoice === 'cancel') { log('已取消安装', 'warn'); return; }
    } catch { depsChoice = 'skip'; } // 查不到前置不阻止安装
  }
  dt.busy = 'install'; libNote(''); rerender('lib');
  log(`正在从 Forge 下载 ${name} v${version} …`);
  DL.retry.set(dlKeyForForge(id, version), () => forgeInstall(dt, version, force, depsChoice || 'skip', targets));
  watchDownloads();
  try {
    const r = await installAsking('/api/forge/install', { id, version, targets, force, confirmExisting: true, withDependencies: depsChoice === 'with' });
    for (const d of r.dependencies || []) d.ok ? log(`前置 ${d.name} v${d.version} 下载并安装完成 → ${installedText(d.installed)}`, 'ok') : log(`前置 ${d.name}${d.version ? ' v' + d.version : ''}：${d.error}`, 'warn');
    const lost = (r.dependencies || []).filter(d => !d.ok).map(d => d.name);
    if (r.dependencies?.length) noteLost({ id, name }, r.dependencies.filter(d => !d.ok), r.dependencies.filter(d => d.ok), targets);
    if (r.cancelled) { log(`已取消安装，没有改动游戏目录，文件保留在压缩包目录：${r.file}`, 'warn'); await loadArchives(); return; }
    if (r.compatMismatch) {
      dt.busy = ''; rerender('lib');
      if (await ask({ title: '版本和目标不是同一系列', text: `这个版本的约束是 ${r.modCompat}，和所选的端不符。文件已经下载到压缩包目录：${r.file}`, ok: '仍要安装' })) return forgeInstall(dt, version, true, depsChoice, targets);
      log(`已取消安装（版本不兼容），文件保留在压缩包目录：${r.file}`, 'warn');
      await loadArchives(); return;
    }
    log(`${r.modName || name} v${r.version} 下载并安装完成${r.compat ? '（约束 ' + r.compat + '）' : ''} → ${installedText(r.installed)}`, 'ok');
    if (r.profileBackup) log(r.profileBackup, 'info');
    if (!wroteAny(r.installed)) toast(`${r.modName || name} 没有安装：文件都被跳过`, { k: 'warn' });
    else toast(`已安装 ${r.modName || name} v${r.version} 到${targets.map(sideLabel).join('和')}${lost.length ? `，但有 ${lost.length} 个前置没有装上：${lost.join('、')}` : ''}`, { k: lost.length ? 'warn' : undefined, act: canRetry(id) ? '重试' : '查看', run: canRetry(id) ? () => retryDeps(id) : () => { MU.sub = 'inst'; MU.q = r.modName || name; go('mods'); } });
    dt.busy = ''; rerender('lib');
    refreshMods().then(() => reloadDetail(dt)).then(() => browse(LB.page));
  } catch (e) {
    libNote('安装失败：' + e.message + (e.topEntries?.length ? '。压缩包里有：' + e.topEntries.join('、') : ''), 'bad');
    log('Forge 安装失败：' + e.message, 'err', { quiet: true });
  } finally { dt.busy = ''; rerender('lib'); }
}
async function forgeDownloadOnly(dt, version) {
  if (dt.busy) return;
  if (!await ensureArchiveDir()) return;
  const id = String(dt.id), name = dt.mod?.name || '#' + id;
  try {
    const local = await api('/api/forge/local');
    if (local.mods?.[id]?.downloads?.some(d => d.version === version)) { libNote('这个版本已经下载好了，可以直接安装。'); return; }
  } catch { /* 查不到就照常下载 */ }
  dt.busy = 'dl'; libNote(''); rerender('lib');
  DL.retry.set(dlKeyForForge(id, version), () => forgeDownloadOnly(dt, version));
  watchDownloads();
  try {
    const r = await post('/api/forge/download', { id, version });
    log((r.reused ? '已复用本地文件：' : '下载完成：') + r.file, 'ok');
    toast(`${name} v${version} 已下载到压缩包目录`);
    dt.busy = ''; rerender('lib');
    loadArchives().then(() => reloadDetail(dt)).then(() => browse(LB.page));
  } catch (e) { libNote('下载失败：' + e.message, 'bad'); log(`下载失败（${name} v${version}）：${e.message}`, 'err', { quiet: true }); }
  finally { dt.busy = ''; rerender('lib'); }
}
async function reloadDetail(dt) {
  try { const r = await api('/api/forge/mod?id=' + encodeURIComponent(dt.id)); if (LB.dt === dt) { dt.mod = r.mod; dt.vs = r.versions || []; rerender('lib'); } } catch { /* 保留旧数据 */ }
}
on('lib-inst', () => { const dt = LB.dt; if (dt?.ver) forgeInstall(dt, dt.ver); });
on('lib-dl', () => { const dt = LB.dt; if (dt?.ver) forgeDownloadOnly(dt, dt.ver); });
on('lib-link', async () => {
  const dt = LB.dt; if (!dt?.la || !dt.ver || dt.busy) return;
  const body = { id: dt.id, modName: dt.mod?.name, version: dt.ver, name: dt.la };
  dt.busy = 'link'; rerender('lib');
  try {
    const r = await post('/api/forge/link-archive', body);
    if (r.consistent) log(`本地包已关联（与 Forge ${dt.mod.name} v${dt.ver} 一致）`, 'ok');
    else if (r.analyzed) {
      dt.busy = ''; rerender('lib');
      if (!await ask({ title: '本地包和这个版本对不上', text: `「${dt.la}」和 ${dt.mod.name} v${dt.ver} 不一致${r.analysis?.name ? `（识别为 ${r.analysis.name}）` : ''}。仍按你的选择关联吗？以后会按 Forge 的信息显示它。`, ok: '仍要关联' })) { log('已取消关联', 'warn'); return; }
      dt.busy = 'link'; rerender('lib');
      await post('/api/forge/link-archive', { ...body, force: true });
      log('已按你的选择关联本地包', 'ok');
    } else log('本地包已关联', 'ok');
    toast('已关联本地压缩包');
    dt.link = false; dt.la = '';
    await loadArchives(); await reloadDetail(dt); browse(LB.page);
  } catch (e) { log('关联失败：' + e.message, 'err'); }
  finally { dt.busy = ''; rerender('lib'); }
});
/** 从模组页「更换版本」打开：直接显示这个模组的版本 */
function openForgeFromMods(forgeId) { go('lib'); LB.sel = null; selectMod(forgeId); }

function libDetail() {
  const dt = LB.dt;
  if (!dt) return '<div class="side-in"><p class="dim">从左侧选一个模组，查看版本和安装选项。</p></div>';
  if (dt.load && !dt.slow) return LB.shown;
  if (dt.load) return `<div class="side-in"><div class="empty"><span class="spin"></span>正在读取版本列表…</div></div>`;
  if (dt.err) return `<div class="side-in"><div class="empty" role="alert"><b>读取失败</b><span>${esc(dt.err)}</span><button type="button" class="btn sm" data-act="lib-sel-again">重试</button></div></div>`;
  const m = dt.mod, T = selectedTargets();
  const list = dt.vs.filter(v => !dt.only || verUsable(v) || v.version === dt.ver);
  const hid = dt.vs.length - dt.vs.filter(verUsable).length;
  const cur = dt.vs.find(v => v.version === dt.ver);
  const lv = cur ? T.reduce((w, t) => { const l = verLevel(cur, t); return l === 'other' || (l === 'series' && w !== 'other') ? l : w || l; }, null) : null;
  const local = localOf(cur);
  const downloaded = local.downloads?.some(d => d.version === dt.ver);
  const instAt = e => { const xs = dt.vs.flatMap(v => (v.local?.installations || []).filter(i => i.project === e && i.state !== 'absent' && i.state !== 'unknown').map(i => ({ ...i, v: v.version }))); const x = xs[0]; return x ? `${{ installed: '已安装', disabled: '已安装，部分关闭', partial: '部分安装' }[x.state] || '已安装'} <span class="num">${esc(x.version || x.v)}</span>` : '<span class="dim">未安装</span>'; };
  const task = cur ? dlFor(dt.id, dt.ver) : null;
  const pct = task?.total ? Math.floor(task.received / task.total * 100) : 0;
  const vRow = v => {
    const l = T.length ? T.reduce((w, t) => { const x = verLevel(v, t); return x === 'other' || (x === 'series' && w !== 'other') ? x : w || x; }, null) : verLevel(v, 'main');
    const s = v.compat ? compatShort(v.compat).t : (v.constraint || '未标注');
    const use = (v.local?.installations || []).some(i => i.state !== 'absent' && i.state !== 'unknown');
    const got = v.local?.downloads?.length;
    const open = dt.logs.has(v.version);
    return `<li data-key="${esc(v.version)}"><label class="vl"><input type="radio" class="ck r" name="ver" aria-label="版本 ${esc(v.version)}"${attr('checked', v.version === dt.ver)} data-change="ver-pick" data-v="${esc(v.version)}"><b class="num">${esc(v.version)}</b>${l === 'other' ? `<span class="warn">仅 SPT <span class="num">${esc(s)}</span></span>` : l === 'series' ? `<span class="dim">SPT <span class="num">${esc(s)}</span>，同系列</span>` : `<span class="dim">SPT <span class="num">${esc(s)}</span></span>`}${use ? '<span class="ok">在用</span>' : got ? '<span class="dim">已下载</span>' : ''}${v.fika === 'incompatible' ? '<span class="bad" title="不兼容 Fika">Fika ✗</span>' : ''}</label>
      <span class="dim vs"><span class="num">${v.published ? esc(fmtDay(v.published)) : ''}</span><span class="num">${v.size ? fmtSize(v.size) : ''}</span></span>
      ${v.description ? `<button type="button" class="icb bare more-i" data-act="ver-log" data-v="${esc(v.version)}" aria-label="${esc(v.version)} 的更新内容" aria-expanded="${open}" title="更新内容">${ic('chev')}</button>` : ''}
      ${v.description ? fold(open, `<div class="desc" style="margin:0 0 10px 26px">${sanitizeHtml(v.description)}</div>`) : ''}</li>`;
  };
  return LB.shown = `<div class="side-in" data-key="${esc(dt.id)}">
  <div style="display:flex;gap:14px;align-items:center">${thumb(m.thumbnail, m.name, 52)}<div style="min-width:0"><h2 style="font-size:16px">${esc(m.name)}</h2><p class="dim">${esc([m.author, m.category].filter(Boolean).join(' · '))}${m.downloads ? ` · <span class="num">${fmtCount(m.downloads)}</span> 次下载` : ''}</p></div></div>
  <div><p>${esc(trView(m).teaser)}</p>${trBar(m)}${m.description ? `<button type="button" class="more" data-act="desc-t" aria-expanded="${dt.desc}">模组介绍${ic('chev')}</button>${fold(dt.desc, `<div class="desc" style="margin-top:6px">${sanitizeHtml(trView(m).html)}</div>`)}` : ''}</div>
  <div><div class="cap" style="margin-bottom:2px"><span class="dim">版本</span>${hid > 0 ? `<label class="lbl end">${tick(dt.only, 'ver-only', '', '只看适配的')}只看适配的</label>` : ''}</div>
  ${list.length ? `<ul class="ver">${list.map(vRow).join('')}</ul>` : `<p class="dim" style="padding:10px 0">${dt.vs.length ? '没有适配所选端的版本。取消「只看适配的」可以看全部历史版本。' : '这个模组没有可下载的版本。'}</p>`}</div>
  <dl class="dl">${dt.deps === null ? '<dt>前置</dt><dd><span class="spin dim"></span></dd>' : `<dt>前置</dt><dd>${dt.deps.map(d => `<span style="display:inline-flex;margin-right:14px">${d.downloadable && !d.conflict ? `<span class="flag" title="安装时可以一起装">${ic('plus')}${esc(d.name)}</span>` : `<span class="bad">${esc(d.name)}（${d.conflict ? '版本冲突' : '没有适配版本'}）</span>`}</span>`).join('') || '<span class="dim">不需要</span>'}</dd>`}
  <dt>Fika</dt><dd>${m.fika ? '兼容' : '<span class="dim">没有标注</span>'}</dd><dt>${sideLabel('main')}</dt><dd>${instAt('main')}</dd>${hasFika() ? `<dt>Fika 端</dt><dd>${instAt('headless')}</dd>` : ''}</dl>
  ${lostBlock(dt.id)}
  ${lv === 'other' ? `<div class="note">${ic('warn')}<div><p>这个版本和所选的端不是同一系列，通常无法使用。</p></div></div>` : ''}
  ${dt.note ? `<div class="note ${dt.noteK === 'bad' ? 'bad' : 'info'}" role="status">${ic(dt.noteK === 'bad' ? 'warn' : 'info')}<div><p>${esc(dt.note)}</p></div></div>` : ''}
  <div style="margin-top:auto;border-top:1px solid var(--line);padding-top:14px">
  <button type="button" class="more" data-act="link-t" aria-expanded="${dt.link}">已经有这个版本的压缩包${ic('chev')}</button>
  ${fold(dt.link, `<div class="row" style="flex-wrap:nowrap;gap:8px;padding:6px 2px 12px">${sel('LB.la', [['', !hasArchiveDir() ? '还没设置压缩包目录' : archiveDirInvalid() ? '压缩包目录不存在' : D.archives.length ? '选择本地压缩包' : '压缩包目录是空的'], ...D.archives.map(f => [f.name, f.name])], dt.la, '选择本地压缩包', ' grow')}<button type="button" class="btn" data-act="lib-link"${attr('disabled', !dt.la || !!dt.busy)}>关联</button></div><p class="dim" style="font-size:12px;padding:0 2px 10px">只记下这个压缩包对应的版本，不下载、不安装。</p>`)}
  <div style="margin:8px 0 12px">${targetChecks()}</div>
  ${dt.busy === 'install' || dt.busy === 'dl' ? `<div role="status" style="display:grid;gap:8px;min-height:38px;align-content:center"><span class="row" style="gap:8px"><span class="spin dim"></span>${dt.busy === 'dl' ? '正在下载' : task && task.status === 'running' ? '正在下载' : '正在安装'} ${esc(dt.ver)}<span class="num dim push">${task?.total ? pct + '%' : ''}</span></span><span class="bar${task?.total ? '' : ' ind'}"><i style="width:${task?.total ? pct : 34}%"></i></span></div>`
    : `<div class="row" style="gap:8px;flex-wrap:nowrap"><button type="button" class="btn pri grow" style="height:38px" data-act="lib-inst"${attr('disabled', !cur || !T.length || !!dt.busy)}>${!T.length ? '先勾选安装到哪一端' : downloaded ? `用本地包安装 ${esc(dt.ver)}` : `下载并安装 ${esc(dt.ver)}`}</button><button type="button" class="btn" style="height:38px" data-act="lib-dl"${attr('disabled', !cur || downloaded || !!dt.busy)}>${downloaded ? '已下载' : '仅下载'}</button>${m.detailUrl ? `<button type="button" class="icb" style="width:38px;height:38px" data-act="lib-web" aria-label="打开 Forge 页面" title="打开 Forge 页面">${ic('ext')}</button>` : ''}</div>`}
  </div></div>`;
}
on('lib-sel-again', () => { const id = LB.sel; LB.sel = null; selectMod(id); });

R.lib = function renderLib() {
  const el = $('#scr-lib');
  const r = LB.res, q = LB.qs[LB.mode];
  U.LB = { q, cat: LB.cat, spt: LB.spt ?? '', sort: LB.sort, la: LB.dt?.la || '' };
  const fmtUp = v => v ? fmtDay(v) : '';
  const rowRight = m => {
    const ins = (m.local?.installations || []).filter(i => i.state !== 'absent' && i.state !== 'unknown');
    const iv = ins.map(i => i.version).filter(Boolean)[0];
    const latest = m.latest?.version;
    // 只有适配那一端 SPT 的新版本才算可以更新
    const fit = [m.matchingVersion, m.latest].find(v => v?.version && ins.some(i => i.version && cmpModVer(v.version, i.version) > 0 && ['exact', 'series'].includes(compatLevel(v.compat, targetFamily(i.project)))));
    if (fit) return `<span class="upd">可更新到 <span class="num">${esc(fit.version)}</span></span>`;
    if (ins.length) return `<span class="good">${ic('chk')}<span>已装${iv ? ` <span class="num">${esc(iv)}</span>` : ''}</span></span>`;
    const got = m.local?.downloads?.map(d => d.version)[0];
    if (got) return `已下载 <span class="num">${esc(got)}</span>`;
    return latest ? `<span class="num dim">${esc(latest)}</span>` : '';
  };
  const libTeaser = m => { const v = trView(m), t = `${m.category || '未分类'} · ${v.teaser}`; return `<small title="${esc(t)}">${v.on ? '<span class="zh" style="margin-right:6px">已翻译</span>' : ''}${esc(t)}</small>`; };
  const canTr = aiReady() && (r?.results || []).some(m => m.teaser && !trView(m).has && !isZh(m.teaser));
  const testEmpty = r && !r.results?.length && isTestSeries(seriesOf(r.sptVersion || ''));
  const rows = r?.results?.map(m => `<li data-key="${m.id}"><button type="button" data-act="lib-sel" data-id="${m.id}" aria-pressed="${String(m.id) === String(LB.sel)}">${thumb(m.thumbnail, m.name)}<span class="tx"><b>${esc(m.name)}</b>${libTeaser(m)}</span><span class="rt" title="${Number(m.downloads || 0).toLocaleString()} 次下载"><span class="num">${fmtCount(m.downloads)}</span></span><span class="rt num dim">${esc(fmtUp(m.updated))}</span><span class="rt">${rowRight(m)}</span></button></li>`).join('') || '';
  const list = LB.load && !r ? `<ul class="pan li" role="status" aria-label="正在加载">${[64, 48, 72, 56, 40].map(w => `<li class="skl"><span class="tile"></span><span><i style="width:${w}%"></i><i style="width:82%;opacity:.6"></i></span></li>`).join('')}</ul>`
    : LB.err && !r ? `<div class="pan empty" role="alert"><b>读取 Forge 失败</b><p>${esc(LB.err)}</p><button type="button" class="btn sm" data-act="lib-retry">重试</button></div>`
    : testEmpty ? `<div class="pan empty"><b>Forge 还没有适配 SPT ${esc(seriesOf(r.sptVersion))} 的模组</b><p style="max-width:460px">这个系列还在测试，适配的模组目前主要在官方测试社区和 <a href="https://sns.oddba.cn/" target="_blank" rel="noopener">oddba 社区</a>发布。下载后把压缩包拖进窗口就能安装。</p><button type="button" class="btn sm" data-act="lib-reset">回到 ${esc(currentSeries('main'))}</button></div>`
    : r && !r.results?.length ? `<div class="pan empty"><b>${q ? `没有找到「${esc(q)}」` : '没有符合条件的模组'}</b><p>换个关键词，或者放宽分类和版本${LB.spt && !/\.x$/i.test(LB.spt) ? `（比如改选整个 ${esc(seriesOf(LB.spt))} 系列）` : ''}。</p><button type="button" class="btn sm" data-act="lib-reset">清除筛选</button></div>`
    : `<ul class="pan li${LB.load ? ' dimmed' : ''}">${rows}</ul>`;
  morph(el, `<header class="head"><h1>模组库</h1>${seg([['mods', '模组'], ['lang', '汉化']], LB.mode, 'lib-mode')}${LB.offline ? `<span class="end warn" role="status">${esc('连不上 Forge，正在显示上次缓存的内容')}<button type="button" class="btn sm" data-act="lib-retry">重试</button></span>` : '<span class="dim end">来自 SPT 官方 Forge</span>'}</header>
  <div class="split lib"><div class="stk"><div class="view">
  <div class="row" style="margin-bottom:10px">${srch('LB.q', LB.mode === 'lang' ? '搜索汉化模组，例如 Chinese' : '搜索模组，例如 SAIN', '搜索模组库', q)}${sel('LB.cat', [['', '全部分类'], ...LB.cats.map(c => [c.id, c.title])], LB.cat, '分类', '', 136)}${sel('LB.spt', sptOptions(), LB.spt ?? '', 'SPT 版本')}${sel('LB.sort', [['downloads', '按下载量'], ['updated', '按更新时间'], ['published', '按发布日期'], ['name', '按名称']], LB.sort, '排序')}<label class="lbl" style="margin-left:4px">${tick(LB.fika, 'lib-fika', '', '仅 Fika 兼容')}仅 Fika 兼容</label></div>
  <div class="row" style="gap:6px;margin-bottom:14px;min-height:28px">${KW[LB.mode].map(k => `<button type="button" class="chip" data-act="lib-kw" data-v="${esc(k)}" aria-pressed="${q === k}">${lb(k === 'zh' ? 'zh / 中文' : k)}</button>`).join('')}${LB.mode === 'lang' ? '<span class="dim push" style="font-size:12.5px">官方中文语言库和汉化文本包在<button type="button" class="lnk" data-act="go" data-go="lang">「汉化」页</button></span>' : TR.page ? '<span class="dim row push" role="status" style="gap:8px"><span class="spin"></span>正在翻译</span>' : canTr ? `<button type="button" class="btn gho sm push" data-act="tr-page">${ic('lang')}翻译本页简介</button>` : ''}</div>
  <div data-blend="list">${list}</div>
  </div><div class="pgr">${r?.results?.length ? `<span class="dim">共 <span class="num">${LB.total}</span> 个${LB.spt ? `适配 SPT ${esc(LB.spt)} 的` : ''}模组</span>` : ''}${LB.load ? '<span class="spin dim"></span>' : ''}<span class="row push" style="gap:6px"><button type="button" class="btn sm" data-act="lib-page" data-d="-1"${attr('disabled', LB.page <= 1 || LB.load)}>上一页</button><span class="num pgn" style="${digits(LB.last)}">${LB.page} / ${LB.last}</span><button type="button" class="btn sm" data-act="lib-page" data-d="1"${attr('disabled', LB.page >= LB.last || LB.load || !r?.results?.length)}>下一页</button></span></div></div>
  <aside class="side" data-blend="side" aria-label="模组详情">${libDetail()}</aside></div>`);
};
ENTER.lib = () => { initLib(); if (!LB.res) browse(1); };
// 下载进度变化时，详情里的进度条跟着走
setInterval(() => { if (U.page === 'lib' && LB.dt?.busy && DL.tasks.length) rerender('lib'); }, 600);
