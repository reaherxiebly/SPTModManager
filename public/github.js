'use strict';
/*
 * GitHub 来源：读取项目在 Releases 里发布过的版本和文件，以及「从 GitHub 下载」弹窗。
 * 关联到 GitHub 的模组，编号是 github: 开头的文字，由后端生成和解释；界面只看它是哪一种来源，不拆出来做判断。
 */
const isGh = id => String(id ?? '').startsWith('github:');
const srcName = id => isGh(id) ? 'GitHub' : 'Forge';
/** 日志和提示里怎么称呼一个来源：Forge 的 BigBrain、GitHub 的 作者/项目 */
const srcText = l => `${srcName(l.id)} 的 ${l.name || '#' + l.id}`;
const ghUrl = repo => 'https://github.com/' + repo;
const sameRepo = (a, b) => !!a && !!b && String(a).toLowerCase() === String(b).toLowerCase();
/** 项目主页或发布页的链接。直接指向某个文件的下载链接不算，照原来的方式下载 */
function ghPage(text) {
  const m = /^(?:https?:\/\/)?(?:www\.)?github\.com\/([\w.-]+)\/([\w.-]+?)(?:\.git)?\/?(?:\/releases(?:\/(?:latest|tag\/([^?#]+?))?)?\/?)?(?:[?#].*)?$/i.exec(String(text || '').trim());
  if (!m) return null;
  let tag = m[3] || ''; try { tag = decodeURIComponent(tag); } catch { /* 保留原样 */ }
  return { repo: `${m[1]}/${m[2]}`, tag };
}
const clockText = ms => fmtDate(ms).split(' ')[1] || '';
const ghVer = v => `${v.version}（${[v.constraint ? 'SPT ' + sptText(v.constraint) : '没写适配版本', v.prerelease && '预发布', fmtDate(v.published).split(' ')[0]].filter(Boolean).join('，')}）`;

// ---------------- 查询一个项目：两个弹窗共用 ----------------
/** st：'' 没填 | load | ok | bad 不是项目地址 | missing | none 没有可装的文件 | limited | error */
const ghState = (u = '') => ({ u, st: '', res: null, req: 0, timer: 0 });
const ghStop = g => { g.req++; clearTimeout(g.timer); };
/** 停下来再查，免得每个字都去问 GitHub。wait 为 0 时马上查 */
function ghLook(g, draw, ready, wait = 650) {
  ghStop(g);
  const u = g.u.trim(), req = g.req;
  g.res = null; g.st = u ? 'load' : ''; draw();
  if (!u) return;
  const run = async () => {
    let r;
    try { r = await api('/api/github/project?url=' + encodeURIComponent(u)); } catch (e) { r = { status: 'error', error: e.message }; }
    if (req !== g.req) return;
    g.st = r.status; g.res = r;
    if (r.status === 'ok') ready(r);
    draw();
  };
  if (!wait) return run();
  g.timer = setTimeout(run, wait);
}
/** 查到之前和查不到时显示的内容；查到了返回空 */
function ghStateHtml(g) {
  const box = (b, p, more = '') => `<div class="pan empty ghs"><b>${b}</b><p>${p}</p>${more}</div>`;
  if (g.st === 'ok') return '';
  if (!g.st) return box('粘贴模组在 GitHub 上的地址', '作者在 Releases 里上传的 zip、7z、rar 或 dll 都能用来安装和更新。');
  if (g.st === 'load') return '<div class="pan empty ghs" role="status"><span class="spin dim"></span><p>正在查看这个项目发布过的版本</p></div>';
  if (g.st === 'bad') return box('这不是 GitHub 项目的地址', '打开项目主页，复制地址栏里的链接，例如 <span class="mono">github.com/作者/项目</span>。');
  if (g.st === 'missing') return box('没有找到这个项目', '检查地址有没有写错。项目改成私有或被删除后也会找不到。');
  if (g.st === 'none') return box('这个项目没有可以安装的文件', '作者只放了源码，没有在 Releases 里上传打包好的模组。可以看看说明里有没有别的下载地址。', `<button type="button" class="btn sm" data-act="gh-web" data-repo="${esc(g.res.repo)}">打开项目页面${ic('ext', 'width:13px;height:13px')}</button>`);
  if (g.st === 'limited') return box('GitHub 暂时不让查了', `同一个网络每小时只能查 <span class="num">60</span> 次，<span class="num">${esc(clockText(g.res.until))}</span> 以后再试。`);
  return box('连不上 GitHub', `${esc(g.res?.error || '')}`, '<button type="button" class="btn sm" data-act="gh-again">重试</button>');
}
on('gh-web', async el => { try { await post('/api/open-external', { url: ghUrl(el.dataset.repo) }); } catch (e) { log('打开 GitHub 页面失败：' + e.message, 'err'); } });
/** 文件列表里的一行。kind：radio 选一个 | checkbox 选几个 */
const ghFileRow = (f, kind, on, act, o = {}) => `<label class="pk${f.no ? ' off' : ''}" data-key="${esc((o.tag || '') + f.name)}"><input type="${kind}" class="ck${kind === 'radio' ? ' r' : ''}"${kind === 'radio' ? ' name="ghf"' : ''} data-change="${act}" data-n="${esc(f.name)}" data-tag="${esc(o.tag || '')}"${attr('checked', on)}${attr('disabled', !!f.no || o.dis)}><span><b class="mono">${esc(f.name)}</b></span><span class="dim">${[f.no || f.note, o.more].filter(Boolean).map(esc).join(' · ')} <span class="num">${fmtSize(f.size)}</span></span></label>`;
const LEVEL_RANK = { exact: 0, series: 1, other: 3 };
/** 文件和某一端的适配程度；作者没写时是 null */
const ghLevel = (f, end = 'main') => f.constraint ? compatLevel(parseSptRange(f.constraint), targetFamily(end)) : null;
/** 一个发布里最该装的文件：能装的主文件里，适配当前 SPT 的优先。key 是正在用的那种文件 */
function ghBest(rel, key = '') {
  const can = rel.files.filter(f => !f.no), same = key ? can.filter(f => f.id === key) : [], main = can.filter(f => !f.extra);
  const pool = same.length ? same : key ? [] : main.length ? main : can;
  return pool.map((f, i) => [f, LEVEL_RANK[ghLevel(f)] ?? 2, i]).sort((a, b) => a[1] - b[1] || a[2] - b[2])[0]?.[0] || null;
}
/** 打开时默认选哪个发布：最新的正式版；只适配别的系列就往前找一个能用的 */
function ghDefault(rels, key = '') {
  const good = rels.filter(r => ghBest(r, key)), fits = r => ghLevel(ghBest(r, key)) !== 'other';
  return good.find(r => !r.prerelease && fits(r)) || good.find(r => !r.prerelease) || good[0] || rels[0];
}

// ---------------- 弹窗：从 GitHub 下载 ----------------
const GT = { g: ghState() };
bindRoot('GT', GT);
const drawGet = () => { if (GT.d) drawDlg(GT.d); };
/** o：{ tag 指定的发布, key 正在用的那种文件 } */
function openGet(url, o = {}) {
  ghStop(GT.g);
  Object.assign(GT, { g: ghState(url), want: o, tag: '', on: new Set(), tg: { ...targetPrefs() } });
  GT.d = openDlg({ render: getHtml, onClose: () => { ghStop(GT.g); GT.d = null; } });
  return ghLook(GT.g, drawGet, getReady, 0);
}
function getReady(r) {
  const { tag, key } = GT.want;
  const rel = tag && r.releases.find(x => x.tag === tag) || ghDefault(r.releases, key && r.releases.some(x => ghBest(x, key)) ? key : '');
  GT.want = {}; pickRelease(rel, key);
}
function pickRelease(rel, key) { const f = ghBest(rel, key) || ghBest(rel); GT.tag = rel.tag; GT.on = new Set(f ? [f.name] : []); }
const getRel = () => GT.g.st === 'ok' && GT.g.res.releases.find(r => r.tag === GT.tag) || null;
const getEnds = () => ENDS().filter(e => !hasFika() ? e === 'main' : GT.tg[e]);
function getHtml() {
  const g = GT.g, rel = getRel(), files = rel ? rel.files.filter(f => GT.on.has(f.name)) : [], ends = getEnds();
  const far = files.find(f => ends.some(e => ghLevel(f, e) === 'other')), blank = !far && files.some(f => !f.constraint);
  const farEnd = far && ends.find(e => ghLevel(far, e) === 'other');
  return `${dlgHead('从 GitHub 下载', '选好版本和文件，装好后会自动关联到这个项目')}<div class="db">
  <label class="fl"><span>项目地址</span><input type="text" class="fld mono" data-bind="GT.g.u" data-input="gt-u" placeholder="github.com/作者/项目" aria-label="GitHub 项目地址" value="${esc(g.u)}" spellcheck="false" data-af>${g.st === 'ok' && g.res.description ? `<span class="dim">${esc(g.res.description)}</span>` : ''}</label>
  ${ghStateHtml(g)}${rel ? `<div class="fl"><label for="gt-v">版本</label><select class="sel" id="gt-v" data-change="gt-v">${g.res.releases.map(r => `<option value="${esc(r.tag)}"${attr('selected', r === rel)}>${esc(ghVer(r))}</option>`).join('')}</select>${far ? `<span class="warn">只适配 SPT <span class="num">${esc(sptText(far.constraint))}</span>，和${hasFika() ? sideLabel(farEnd) : '当前'}的 <span class="num">${esc(targetVer(farEnd))}</span> 不是同一系列，通常无法使用。</span>` : blank ? '<span class="warn">作者没有写这个版本适配哪个 SPT。下载后会看压缩包里写的版本，发现不适配会先问你。</span>' : ''}</div>
  <div class="fl"><span>下载哪些文件</span><div class="pan ghf">${rel.files.map(f => ghFileRow(f, 'checkbox', GT.on.has(f.name), 'gt-f')).join('')}</div></div>
  ${hasFika() ? `<div class="fl"><span>安装到</span><div class="pan">${ENDS().map(e => `<label class="pk">${tick(!!GT.tg[e], 'gt-tg', ` data-e="${e}"`)}<span><b>${sideLabel(e)}</b></span><span class="mono dim">${esc(e === 'main' ? D.state?.mainPath : D.state?.headlessPath)}</span></label>`).join('')}</div></div>` : ''}` : ''}
  </div><footer class="df"><button type="button" class="btn gho" data-act="gt-save"${attr('disabled', !files.length)}>仅下载</button><span class="end"><button type="button" class="btn" data-act="dlg-x">取消</button><button type="button" class="btn pri" data-act="gt-go"${attr('disabled', !files.length || !ends.length)}>${far ? '仍要下载并安装' : '下载并安装'}</button></span></footer>`;
}
on('gt-u', () => ghLook(GT.g, drawGet, getReady));
on('gh-again', () => { const link = topDlg() === LK.d; return link ? lookLink(0) : ghLook(GT.g, drawGet, getReady, 0); });
on('gt-v', el => { const r = GT.g.res.releases.find(x => x.tag === el.value); if (r) pickRelease(r); drawGet(); });
on('gt-f', el => { el.checked ? GT.on.add(el.dataset.n) : GT.on.delete(el.dataset.n); drawGet(); });
on('gt-tg', el => { GT.tg[el.dataset.e] = el.checked; drawGet(); });
async function getGo(install) {
  const rel = getRel(), files = rel?.files.filter(f => GT.on.has(f.name)) || [], ends = getEnds();
  if (!files.length || (install && !ends.length)) return;
  if (!await ensureArchiveDir()) return;
  const force = install && files.some(f => ends.some(e => ghLevel(f, e) === 'other')); // 弹窗里已经提醒过，按钮写着「仍要」
  const job = { repo: GT.g.res.repo, tag: rel.tag, version: rel.version, files, targets: install ? ends : [], force };
  closeDlg(GT.d, 'done');
  if (ghPage(MU.url)) { MU.url = ''; MU.urlErr = ''; rerender('mods'); }
  return ghDownload(job);
}
on('gt-go', () => getGo(true));
on('gt-save', () => getGo(false));

/** 下载选好的文件；targets 不为空时接着安装并关联到这个项目 */
async function ghDownload(o) {
  if (!await ensureArchiveDir()) return;
  const name = `${o.repo} ${o.version}`, inst = o.targets.length > 0;
  for (const f of o.files) DL.retry.set(f.task, () => ghDownload({ ...o, files: [f] }));
  log(`正在从 GitHub 下载 ${name}：${o.files.map(f => f.name).join('、')}`);
  watchDownloads();
  let list;
  try {
    const r = await installAsking('/api/github/download', { repo: o.repo, tag: o.tag, files: o.files.map(f => f.name), targets: o.targets, install: inst, force: !!o.force, onConflict: o.onConflict });
    if (r.cancelled) { log(`已取消安装 ${name}，没有改动任何文件，下载的文件保留在压缩包目录`, 'warn'); await loadArchives(); rerender('mods'); return; }
    list = r.results || [];
  }
  catch (e) { log(`从 GitHub 下载 ${name} 失败：${e.message}`, 'err'); return; }
  const good = list.filter(r => r.ok), odd = list.filter(r => r.compatMismatch);
  for (const r of good) log(inst ? `${r.modName || r.file} ${o.version} 下载并安装完成 → ${installedText(r.installed)}` : `${r.reused ? '已复用本地文件' : '下载完成'}：${r.file}`, 'ok');
  for (const r of list) if (r.profileBackup) log(r.profileBackup, 'info');
  for (const r of list) if (!r.ok && !r.compatMismatch) log(`${r.file} ${inst ? '没有装上' : '下载失败'}：${r.error}`, 'err');
  if (inst && good.length && !good.some(r => wroteAny(r.installed))) toast(`${good[0].modName || good[0].file} 没有安装：文件都被跳过`, { k: 'warn' });
  else if (good.length) {
    const t = good[0].modName || good[0].file;
    toast(inst ? `已安装 ${t} ${o.version} 到${o.targets.map(sideLabel).join('和')}` : `已下载 ${good.length > 1 ? good.length + ' 个文件' : good[0].file}`, { act: '查看', run: () => { MU.sub = inst ? 'inst' : 'arc'; MU.q = inst ? t : ''; go('mods'); rerender('mods'); } });
  }
  if (inst) await refreshMods(); else await loadArchives();
  rerender('mods');
  if (!odd.length) return;
  if (await ask({ title: '版本和目标不是同一系列', text: '文件已经下载到压缩包目录，还没有安装。跨系列的模组通常无法使用。', list: odd.map(r => `${r.file}：适配 SPT ${r.modCompat}`), ok: '仍要安装' })) return ghDownload({ ...o, files: o.files.filter(f => odd.some(r => r.name === f.name)), force: true });
  log(`已取消安装（版本不兼容），文件保留在压缩包目录：${odd.map(r => r.file).join('、')}`, 'warn');
}
/** 某个来源发布过的版本，用来对照现在装的是哪一个：[{ version, constraint, published }] */
async function sourceVersions(link) {
  if (!isGh(link.id)) return forgeVersions(link.id);
  const r = await api('/api/github/project?url=' + encodeURIComponent(link.name));
  if (r.status !== 'ok') throw new Error({ limited: 'GitHub 暂时不让查了', missing: '没有找到这个项目' }[r.status] || r.error || '没有可以安装的文件');
  return ghVersions(r, link.id);
}
/**
 * 选好以后用哪种文件更新后，能选的版本。含有这种文件的发布用文件自己的版本；
 * 夹在它们之间、却没有这种文件的，是同一个项目里别的模组，不列；更早的保留，作者可能中途改过文件名。
 */
function ghVersions(res, id) {
  const rels = res.releases, oldest = id ? rels.findLastIndex(r => r.files.some(f => f.id === id && !f.no)) : -1, seen = new Set();
  return rels.flatMap((r, i) => {
    const f = id && r.files.find(x => x.id === id && !x.no);
    if (!f && i <= oldest) return [];
    const v = { version: f?.version || r.version, constraint: f ? f.constraint : r.constraint, published: r.published, prerelease: r.prerelease };
    return seen.has(v.version) ? [] : (seen.add(v.version), [v]);
  });
}
