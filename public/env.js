'use strict';
/* 环境相关页面：汉化、联机（Fika 端、组件、Headless、健康检查）、安装 SPT、设置，以及上报问题和创建 Fika 端两个弹窗 */

// ---------------- 官方组件清单（安装 SPT 的可选组件、联机页的 Fika 组件共用） ----------------
const PREP = { data: null, err: '', pick: new Set(), busy: '', prog: { core: '', fika: '' }, refreshing: '' };
const PREP_HIDDEN = new Set(['spt-installer']);
const HEADLESS_ONLY = new Set(['fika-headless', 'fika-headless-manager']);
async function loadPrepCatalog(refresh = false, card = '') {
  if (refresh) { PREP.refreshing = card; rerender('fika', 'setup'); }
  const first = !PREP.data;
  try { PREP.data = await api('/api/prep/catalog' + (refresh ? '?refresh=1' : '')); PREP.err = ''; store.set('spt-mm.prepRows', JSON.stringify(PREP.data.items.map(({ id, name, description, category, kind, localStatus }) => ({ id, name, description, category, kind, localStatus })))); if (refresh) toast('已刷新组件的最新版本'); }
  catch (e) { PREP.err = e.message; log('读取官方组件清单失败：' + e.message, 'err', { quiet: true }); }
  if (first) { arrive('fika'); arrive('setup'); }
  PREP.refreshing = ''; rerender('fika', 'setup');
}
/** 上次读到的组件名和说明：这次还没读完时先把行占好 */
const prepSeen = () => { try { return JSON.parse(store.get('spt-mm.prepRows', '[]')); } catch { return []; } };
const prepItems = card => (PREP.data?.items || prepSeen()).filter(x => !PREP_HIDDEN.has(x.id) && (card === 'fika' ? x.category === 'fika' : x.category !== 'fika'));
function prepTargetsFor(item) { return HEADLESS_ONLY.has(item.id) ? (srvOnly() || hasFika() ? [hlEnd()] : []) : selectedTargets(); }
/** 依次处理勾选的组件：install=true 下载并安装（安装器类下载后运行），false 只下载 */
async function runPrep(card, install) {
  if (PREP.busy || !PREP.data) return;
  const picks = prepItems(card).filter(x => PREP.pick.has(x.id));
  if (!picks.length) return;
  PREP.busy = card; PREP.prog[card] = ''; rerender('fika', 'setup');
  watchDownloads();
  const summary = [], done = [];
  try {
    for (const item of picks) {
      const isExe = item.kind === 'exe';
      const targets = !isExe && install ? prepTargetsFor(item) : [];
      if (!isExe && install && !targets.length) { summary.push(`✘ ${item.name}：${HEADLESS_ONLY.has(item.id) ? '要先设置 Fika 端目录' : '先勾选要安装到哪一端'}`); continue; }
      const exeDir = item.id === 'fika-installer' ? (D.state?.headlessPath || D.state?.mainPath || '') : '';
      if (item.id === 'fika-installer' && install && !exeDir) { summary.push(`✘ ${item.name}：要放在 SPT 目录里运行，先设置主端或 Fika 端`); continue; }
      PREP.prog[card] = `正在处理「${item.name}」…（下载进度见底栏）`; rerender('fika', 'setup');
      try {
        const job = await post('/api/prep/install-item', { id: item.id, targets, targetDir: exeDir, launch: isExe && install, install: !isExe && install });
        let r = await watchJob(job.jobId, t => { PREP.prog[card] = t.split('\n').slice(-3).join('\n'); rerender('fika', 'setup'); });
        r = await resumeInstall(r, targets);
        if (r.cancelled) { summary.push(`– ${item.name}：已取消安装，压缩包已下载：${r.file}`); continue; }
        const msg = isExe ? `${install ? '已下载并启动' : '已下载'} ${r.name}（${r.version}）：${r.path}` : install ? `已安装 ${r.name}（${r.version}）→ ${installedText(r.installed)}` : `已下载 ${r.name}（${r.version}）：${r.path}`;
        summary.push('✔ ' + msg); log(msg, 'ok'); done.push(item.id);
      } catch (e) { summary.push(`✘ ${item.name}：${e.message}`); log(`处理 ${item.name} 失败：${e.message}`, 'err'); }
    }
  } finally {
    PREP.prog[card] = summary.join('\n');
    for (const id of done) PREP.pick.delete(id);
    PREP.busy = '';
    if (done.length) toast(`已${install ? '安装' : '下载'} ${done.length} 个组件`);
    if (done.length && install) await loadState().catch(() => {}); // 装了 Fika / Headless 后两端的识别结果都会变
    await loadPrepCatalog(false);
  }
}
on('prep-pick', el => { el.checked ? PREP.pick.add(el.dataset.id) : PREP.pick.delete(el.dataset.id); rerender('fika', 'setup'); });
on('prep-row', (el, e) => { if (e.target.closest('input,button,a') || PREP.busy || !PREP.data) return; const id = el.dataset.id; PREP.pick.has(id) ? PREP.pick.delete(id) : PREP.pick.add(id); rerender('fika', 'setup'); });
on('prep-run', el => runPrep(el.dataset.card, el.dataset.install === '1'));
on('prep-refresh', el => loadPrepCatalog(true, el.dataset.card));
function prepTable(card) {
  const ld = !PREP.data, seen = prepItems(card), items = seen.length || !ld ? seen : Array.from({ length: card === 'fika' ? 5 : 1 }, (_, i) => ({ id: 'ph' + i, name: '' }));
  if (ld && PREP.err) return `<div class="empty" role="alert"><b>读取组件清单失败</b><span>${esc(PREP.err)}</span><button type="button" class="btn sm" data-act="prep-refresh" data-card="${card}">重试</button></div>`;
  const ph = (w = 5) => `<i class="ph" role="img" aria-label="正在读取" style="width:${w}ch"></i>`;
  const n = items.filter(x => PREP.pick.has(x.id)).length, on = PREP.busy === card, busy = on || ld, off = attr('disabled', !n || !!PREP.busy || ld);
  const rows = items.map(x => {
    const local = x.localStatus || '未安装', done = local !== '未下载' && local !== '未安装';
    const where = HEADLESS_ONLY.has(x.id) ? (srvOnly() ? '' : '只装到 Fika 端') : x.id === 'fika-installer' ? (srvOnly() ? '下载到服务器目录后运行' : '下载到 Fika 端（没有时为主端）目录后运行') : x.kind === 'exe' ? '下载后直接运行' : '';
    return `<tr data-key="${esc(x.id)}" data-act="prep-row" data-id="${esc(x.id)}" class="${PREP.pick.has(x.id) ? 'cur' : ''}"><td>${tick(PREP.pick.has(x.id), 'prep-pick', ` data-id="${esc(x.id)}"`, '选择 ' + x.name, { dis: busy })}</td><th scope="row" class="wr">${x.name ? `<b>${esc(x.name)}</b>` : ph(24)} <span class="dim">${esc(x.description || '')}${where ? '。' + esc(where) : ''}</span></th><td class="num">${ld ? ph() : esc(x.remote?.version || '—')}</td><td>${ld ? `<span style="visibility:hidden" aria-hidden="true">${done ? ic('chk') : ''}${esc(x.name ? local : '')}</span>` : done ? `<span class="good">${ic('chk')}${esc(local)}</span>` : `<span class="dim">${esc(local)}</span>`}</td><td class="r num">${x.remote?.size ? fmtSize(x.remote.size) : ''}</td></tr>`;
  }).join('');
  return `<div class="tw"><table class="t pick"><thead><tr><th scope="col" style="width:4%"><br></th><th scope="col" style="width:52%">组件</th><th scope="col" style="width:13%">最新版本</th><th scope="col" style="width:20%">本地</th><th scope="col" class="r" style="width:11%">大小</th></tr></thead><tbody>${rows || '<tr><td colspan="5" class="dim">暂时没有可用的组件</td></tr>'}</tbody></table></div>
  ${card === 'fika' && !hasFika() && !srvOnly() ? '<p class="dim" style="padding:10px 16px 0;font-size:12.5px">还没有 Fika 端：Fika 服务端和客户端插件可以装到主端；Headless 插件和管理器要装在单独的 Fika 端目录里。</p>' : ''}
  <div class="ftr">${n ? `<b>已选 <span class="num">${n}</span> 个</b>` : '<span class="dim">勾选需要的组件，然后一起下载安装</span>'}${targetChecks()}<span class="row push" style="gap:8px"><button type="button" class="btn" data-act="prep-run" data-card="${card}" data-install="0"${off}>仅下载</button><button type="button" class="btn pri" data-act="prep-run" data-card="${card}" data-install="1"${off}>${on ? '<span class="spin"></span>' : ''}下载并安装</button></span></div>
  ${PREP.prog[card] ? `<pre class="prog" style="margin:0 16px 14px">${esc(PREP.prog[card])}</pre>` : ''}`;
}

// ---------------- 汉化 ----------------
const LT = { to: 'main', tw: false, off: false, offProg: '', url: '', busy: false, prog: '', kind: '', plan: null, mode: 'structured', folders: [], folder: '', files: [], file: '', json: null, jsonName: '', his: [], chis: [], refs: false, err: '' };
bindRoot('LT', LT);
async function loadLang() {
  const p = LT.to;
  try {
    const [h, ch, fo, lf] = await Promise.all([api('/api/localization/history?project=' + p), api('/api/community-language/history?project=' + p), api('/api/community-language/folders?project=' + p), api('/api/localization/files?project=' + p)]);
    if (p !== LT.to) return;
    LT.his = h.records || []; LT.chis = ch.records || []; LT.folders = fo.targets || []; LT.files = lf.files || [];
  } catch (e) { log('读取汉化记录失败：' + e.message, 'err', { quiet: true }); LT.err = e.message; }
  rerender('lang');
}
const ltReset = () => { LT.kind = ''; LT.plan = null; LT.json = null; LT.jsonName = ''; LT.prog = ''; LT.err = ''; };
on('lt-to', el => { if (LT.to === el.dataset.v) return; LT.to = el.dataset.v; ltReset(); soft('list'); rerender('lang'); loadLang(); });
on('lt-tw', el => { LT.tw = el.checked; });
on('lt-official', async () => {
  if (LT.off) return;
  if (!(LT.to === 'main' ? hasMain() : hasFika())) { toast(`先设置${sideLabel(LT.to)}目录`, { k: 'warn' }); return; }
  LT.off = true; LT.offProg = `正在为${sideLabel(LT.to)}更新 SPT 官方中文语言库…`; rerender('lang');
  try {
    const job = await post('/api/prep/official-zh', { project: LT.to, includeTw: LT.tw });
    const r = await watchJob(job.jobId, t => { LT.offProg = t.split('\n').slice(-2).join('\n'); rerender('lang'); });
    const msg = `[${sideLabel(LT.to)}] ${r.upToDate ? 'SPT 官方中文语言库已经是最新的' : `已更新 ${r.files} 个官方中文语言文件，原文件已备份`}`;
    log(msg, 'ok'); toast(msg); LT.offProg = '';
    loadLang();
  } catch (e) { LT.offProg = e.message; log('更新官方中文语言库失败：' + e.message, 'err'); }
  finally { LT.off = false; rerender('lang'); }
});
const isUrl = s => /^https?:\/\//i.test(s.trim());
on('lt-pick', async () => {
  try { const r = await post('/api/pick-archive', { kind: 'language' }); if (r.path) { LT.url = r.path; ltReset(); rerender('lang'); ACT['lt-go'](); } }
  catch (e) { log('选择汉化包失败：' + e.message, 'err'); }
});
on('lt-pick-dir', async () => { const p = await pickFolder({ title: '选择解压后的汉化文件夹' }); if (p) { LT.url = p; ltReset(); rerender('lang'); ACT['lt-go'](); } });
on('lt-json', () => $('#ltJsonFile')?.click());
on('lt-json-file', async el => {
  const f = el.files[0]; el.value = '';
  if (!f) return;
  ltReset();
  try {
    if (f.size > 1024 * 1024) throw new Error('单个语言包暂时限 1 MB，请拆分大的语言包');
    LT.json = JSON.parse((await f.text()).replace(/^\uFEFF/, '')); LT.jsonName = f.name; LT.kind = 'json';
    LT.file = LT.file || LT.files[0] || '';
    rerender('lang');
    if (LT.file) await previewJson();
  } catch (e) { LT.err = '读取语言包失败：' + e.message; log(LT.err, 'err', { quiet: true }); rerender('lang'); }
});
async function previewJson() {
  if (!LT.json || !LT.file) return;
  LT.busy = true; LT.plan = null; rerender('lang');
  try { const r = await post('/api/localization/preview', { project: LT.to, relativePath: LT.file, translations: LT.json, source: LT.jsonName }); LT.plan = { ...r, project: LT.to }; }
  catch (e) { LT.err = e.message; log('预览汉化失败：' + e.message, 'err', { quiet: true }); }
  finally { LT.busy = false; rerender('lang'); }
}
ACT['LTF.file'] = () => { LT.file = U.LTF.file; previewJson(); };
/** 读取：链接先下载（文本包再预览），本地文件或文件夹直接预览安装位置 */
on('lt-go', async () => {
  const src = LT.url.trim();
  if (!src || LT.busy) { if (!src) { LT.err = '先粘贴链接，或选择下载好的文件'; rerender('lang'); } return; }
  LT.err = ''; LT.busy = true; LT.prog = ''; rerender('lang');
  try {
    let path = src;
    if (isUrl(src)) {
      const r = await downloadByUrl({ url: src, mode: 'language', targets: [LT.to], autoInstall: true, onProg: t => { LT.prog = t.split('\n').slice(-3).join('\n'); rerender('lang'); } });
      if (r.kind !== 'text') {
        const msg = r.installed?.length ? `已安装汉化前置 → ${installedText(r.installed)}` : `已保存到压缩包目录：${r.file}`;
        log(msg, 'ok'); toast(msg); LT.url = ''; LT.prog = '';
        await loadState(); loadLang(); return;
      }
      log(`已下载汉化文本包：${r.file}`, 'ok');
      path = r.path;
    }
    LT.url = path; LT.kind = 'pack';
    await previewPack();
  } catch (e) { LT.err = e.message; log('读取汉化失败：' + e.message, 'err', { quiet: true }); }
  finally { LT.busy = false; rerender('lang'); }
});
async function previewPack() {
  LT.plan = null; LT.busy = true; rerender('lang');
  try {
    const job = await post('/api/community-language/preview', { project: LT.to, sourcePath: LT.url.trim(), mode: LT.mode, targetFolder: LT.mode === 'folder' ? LT.folder : '' });
    const r = await watchJob(job.jobId, t => { LT.prog = t.split('\n').slice(-2).join('\n'); rerender('lang'); });
    LT.plan = { ...r, project: LT.to }; LT.prog = '';
  } catch (e) { LT.err = e.message; log('预览汉化文本包失败：' + e.message, 'err', { quiet: true }); }
  finally { LT.busy = false; rerender('lang'); }
}
on('lt-mode', el => { LT.mode = el.dataset.v; if (LT.mode === 'folder' && !LT.folder) LT.folder = LT.folders[0]?.path || ''; rerender('lang'); if (LT.mode === 'structured' || LT.folder) previewPack(); });
ACT['LTF.folder'] = () => { LT.folder = U.LTF.folder; previewPack(); };
on('lt-path', el => { const v = el.value.trim(); if (!v) return; LT.file = v; el.value = ''; previewJson(); });
on('lt-cancel', () => { ltReset(); LT.url = ''; rerender('lang'); });
on('lt-apply', async () => {
  const plan = LT.plan; if (!plan || LT.busy) return;
  LT.busy = true; rerender('lang');
  try {
    if (LT.kind === 'json') { await post('/api/localization/apply', { project: plan.project, token: plan.token }); log('汉化已合并，原文已备份', 'ok'); toast(`已合并 ${plan.changed} 项文字，原文已备份`); }
    else { await post('/api/community-language/apply', { project: plan.project, token: plan.token }); log('社区汉化已安装（原文件已备份）', 'ok'); toast(`已安装 ${plan.files.length} 个汉化文件，可以随时撤销`); }
    ltReset(); LT.url = '';
    loadLang();
  } catch (e) { LT.err = e.message; log('安装汉化失败：' + e.message, 'err'); }
  finally { LT.busy = false; rerender('lang'); }
});
on('lt-undo', async el => {
  const json = el.dataset.k === 'json';
  if (!await ask({ title: '撤销这次汉化？', text: json ? '恢复这个文件的原文。' : '恢复被覆盖的原文件，并删除这个包新增的汉化文件。', ok: '撤销' })) return;
  el.disabled = true;
  try {
    await post(json ? '/api/localization/restore' : '/api/community-language/restore', { project: LT.to, id: el.dataset.id });
    log(json ? '原文已恢复' : '已撤销社区汉化包', 'ok'); toast('已撤销，原文已恢复');
    loadLang();
  } catch (e) { log('撤销失败：' + e.message, 'err'); el.disabled = false; }
});
on('lt-refs', () => { LT.refs = !LT.refs; rerender('lang'); });
on('ext', el => post('/api/open-external', { url: el.dataset.url }).catch(e => log('打开浏览器失败：' + e.message, 'err')));
R.lang = function renderLang() {
  const el = $('#scr-lang');
  U.LTF = { file: LT.file, folder: LT.folder };
  const F = hasFika(), p = LT.plan;
  const goT = LT.busy ? '正在读取' : isUrl(LT.url) ? '下载并安装' : '预览';
  let res = '';
  if (LT.kind === 'pack' && p) res = `<div class="res" style="border-bottom:1px solid var(--line)"><div class="grow"><b>识别为汉化文本包</b><p class="dim">${esc(p.source || '')} · 共 <span class="num">${p.files.length}</span> 个文件，会覆盖 <span class="num">${p.files.filter(f => /覆盖|替换/.test(f.action)).length}</span> 个。下面是每个文件的去向。</p></div>${seg([['structured', '按压缩包目录'], ['folder', '放进指定文件夹']], LT.mode, 'lt-mode')}</div>
    ${fold(LT.mode === 'folder', `<div style="padding:14px 16px">${sel('LTF.folder', LT.folders.length ? LT.folders.map(t => [t.path, `${t.path}（${t.label}）`]) : [['', '还没有发现汉化前置的目录，先安装前置']], LT.folder, '汉化文件夹', ' full')}</div>`)}
    <div class="tw"><table class="t"><thead><tr><th scope="col" style="width:70%">安装位置（相对游戏目录）</th><th scope="col" style="width:30%">操作</th></tr></thead><tbody>${p.files.map(f => `<tr><td class="mono">${esc(f.relativePath)}</td><td>${/覆盖|替换/.test(f.action) ? `<span class="warn">${esc(f.action)}，先备份</span>` : esc(f.action)}</td></tr>`).join('')}</tbody></table></div>
    ${p.ignored?.length ? `<p class="dim" style="padding:10px 16px 0;font-size:12.5px">跳过说明和图片：${esc(p.ignored.join('、'))}</p>` : ''}
    <div class="ftr"><button type="button" class="btn pri" data-act="lt-apply"${attr('disabled', LT.busy)}>${LT.busy ? '<span class="spin"></span>' : ''}备份并安装</button><button type="button" class="btn gho" data-act="lt-cancel">取消</button><span class="dim push">安装前请先退出游戏、服务端和启动器</span></div>`;
  else if (LT.kind === 'json') res = `<div class="res" style="border-bottom:1px solid var(--line)"><div class="grow"><b>JSON 语言包 ${esc(LT.jsonName)}</b><p class="dim">只替换目标文件里已有的文字，其它内容不动。${p ? `将更新 <span class="num">${p.changed}</span> 项，跳过 <span class="num">${p.skipped}</span> 项对不上的${p.changes?.length < p.changed ? `，下面只列出前 ${p.changes.length} 项` : ''}。` : ''}</p></div><div class="fl" style="flex:1 1 320px;max-width:520px"><span>合并到</span>${LT.files.length ? sel('LTF.file', [...(LT.files.includes(LT.file) || !LT.file ? [] : [[LT.file, LT.file]]), ...LT.files.map(f => [f, f])], LT.file, '合并到哪个文件', ' full') : ''}<input type="text" class="fld mono" placeholder="${LT.files.length ? '或输入' : '没有扫描到语言文件，输入'}相对游戏目录的路径，回车预览" aria-label="目标语言文件路径" data-bind="LTF.path" data-enter="lt-path" value=""></div></div>
    ${p ? `<div class="tw"><table class="t"><thead><tr><th scope="col" style="width:26%">条目</th><th scope="col" style="width:37%">原文</th><th scope="col" style="width:37%">译文</th></tr></thead><tbody>${p.changes.map(c => `<tr><th scope="row" class="mono dim">${esc(c.key)}</th><td class="wr dim">${esc(c.before)}</td><td class="wr">${esc(c.after)}</td></tr>`).join('')}</tbody></table></div>` : LT.busy ? '<div class="recing" style="padding:14px 16px"><span class="spin"></span>正在比对…</div>' : ''}
    <div class="ftr"><button type="button" class="btn pri" data-act="lt-apply"${attr('disabled', !p || LT.busy || !p.changed)}>${LT.busy ? '<span class="spin"></span>' : ''}备份并合并</button><button type="button" class="btn gho" data-act="lt-cancel">取消</button></div>`;
  const his = [...LT.his.map(h => ({ k: 'json', id: h.id, n: h.relativePath, s: h.source, c: 1, t: h.appliedAt, gone: !!h.restoredAt })), ...LT.chis.map(h => ({ k: 'pack', id: h.id, n: h.source, s: '', c: h.files, t: h.appliedAt, gone: !!h.restoredAt }))].sort((a, b) => String(b.t).localeCompare(String(a.t)));
  morph(el, `<header class="head"><h1>汉化</h1>${F ? `<div class="end"><span class="dim">安装到</span>${seg([['main', '主端'], ['headless', 'Fika 端']], LT.to, 'lt-to')}</div>` : ''}</header>
  <div class="view"><div data-blend="list" style="max-width:1080px">
  <section class="pan ln" style="margin-bottom:28px"><div style="flex:1 1 340px"><h2>SPT 官方中文语言库</h2><p class="dim">服务端和界面文字，来自官方仓库 SP-Tushonka/server-csharp。替换前自动备份。</p></div><label class="lbl">${tick(LT.tw, 'lt-tw', '', '同时安装繁体')}同时安装繁体</label><button type="button" class="btn" data-act="lt-official"${attr('disabled', LT.off)}>${LT.off ? '<span class="spin"></span>' : ''}安装或更新</button>${LT.offProg ? `<pre class="prog" style="flex-basis:100%">${esc(LT.offProg)}</pre>` : ''}</section>
  <section aria-labelledby="h-add" style="margin-bottom:28px"><div class="sec"><h2 id="h-add">添加社区汉化</h2><span class="dim">链接、压缩包、文件夹或 JSON 都可以</span><button type="button" class="lnk end" data-act="lib-lang">在模组库里找汉化</button></div>
  <div class="pan"><div class="intake"><input type="text" class="fld big" placeholder="粘贴链接，或选择下载好的文件" aria-label="汉化链接或文件" data-bind="LT.url" data-input="lt-url" value="${esc(LT.url)}" data-enter="lt-go"${attr('disabled', LT.busy)}><button type="button" class="btn" data-act="lt-pick"${attr('disabled', LT.busy)}>选择压缩包…</button><button type="button" class="btn" data-act="lt-json"${attr('disabled', LT.busy)}>选择 JSON…</button><button type="button" class="btn${LT.url ? ' pri' : ''}" data-act="lt-go"${attr('disabled', LT.busy || !LT.url.trim())}>${LT.busy && !LT.plan ? '<span class="spin"></span>' : ''}${goT}</button></div>
  <input type="file" id="ltJsonFile" accept=".json,.jsonc,application/json" hidden data-change="lt-json-file">
  ${LT.busy && !LT.plan && LT.kind !== 'json' ? `<div class="recing" role="status" style="padding:4px 16px 18px"><span class="spin"></span><span>${esc(LT.prog || '正在读取汉化文件…')}</span></div>` : ''}
  ${LT.err ? `<div class="note bad" role="alert" style="margin:0 16px 14px">${ic('warn')}<div><p>${esc(LT.err)}</p></div><button type="button" class="btn sm" data-act="lt-cancel">知道了</button></div>` : ''}
  ${res}</div>
  <button type="button" class="more" data-act="lt-refs" aria-expanded="${LT.refs}" style="margin-top:10px">去哪里找汉化${ic('chev')}</button>${fold(LT.refs, `<div class="row" style="gap:8px 18px;padding:6px 0"><button type="button" class="lnk" data-act="ext" data-url="https://sns.oddba.cn/139847.html">Volcano 汉化总览</button><button type="button" class="lnk" data-act="ext" data-url="https://sns.oddba.cn/153095.html">F12 配置管理器中文</button><button type="button" class="lnk" data-act="ext" data-url="https://sns.oddba.cn/152151.html">Simple Translator</button><button type="button" class="lnk" data-act="ext" data-url="https://sns.oddba.cn/153258.html">JSONC 汉化教程</button><span class="dim">需要登录论坛下载的，下载后在上面选择文件。</span></div>`)}</section>
  <section aria-labelledby="h-lhis"><div class="sec"><h2 id="h-lhis">已安装的汉化</h2>${F ? `<span class="dim">${sideLabel(LT.to)}</span>` : ''}<button type="button" class="icb bare end" data-act="lt-reload" aria-label="重新扫描" title="重新扫描">${ic('refresh')}</button></div>
  ${his.length ? `<div class="pan tw"><table class="t"><thead><tr><th scope="col" style="width:48%">内容</th><th scope="col" style="width:12%">文件</th><th scope="col" style="width:24%">时间</th><th scope="col" style="width:16%"><br></th></tr></thead><tbody>${his.map(h => `<tr data-key="${h.k + h.id}"><th scope="row" class="wr"><b>${esc(h.n)}</b> <span class="dim">${esc(h.s)}</span></th><td class="num">${h.c}</td><td class="num dim">${esc(fmtDate(h.t) || h.t)}</td><td class="r">${h.gone ? '<span class="dim">已撤销</span>' : `<button type="button" class="btn sm gho" data-act="lt-undo" data-k="${h.k}" data-id="${esc(h.id)}">${ic('undo')}撤销</button>`}</td></tr>`).join('')}</tbody></table></div>` : '<div class="pan empty">还没有安装过汉化</div>'}</section>
  </div></div>`);
};
on('lt-url', () => { if (LT.kind) { ltReset(); rerender('lang'); } else rerender('lang'); });
on('lt-reload', () => loadLang());
on('lib-lang', () => { LB.mode = 'lang'; LB.res = null; go('lib'); });
ENTER.lang = () => { if (LT.to === 'headless' && !hasFika()) LT.to = 'main'; loadLang(); };

// ---------------- 联机 ----------------
const FK = { health: null, hb: false, hsel: new Set(), why: false };
HEALTH.reset = () => { FK.health = null; FK.hsel.clear(); };
async function checkHeadless() {
  if (FK.hb) return;
  FK.hb = true; rerender('fika');
  try {
    const r = await api('/api/headless/issues');
    const same = (a, b) => String(a || '').replace(/[\\/]+$/, '').toLowerCase() === String(b || '').replace(/[\\/]+$/, '').toLowerCase();
    if (!same(r.projectPath, D.state.headlessPath)) throw new Error('Fika 端目录变了，请重新检查');
    FK.health = r; FK.hsel = new Set();
  } catch (e) { FK.health = { error: e.message }; log('Headless 健康检查失败：' + e.message, 'err', { quiet: true }); }
  finally { FK.hb = false; rerender('fika'); }
}
on('hc-run', checkHeadless);
on('hc-pick', el => { el.checked ? FK.hsel.add(el.dataset.k) : FK.hsel.delete(el.dataset.k); rerender('fika'); });
on('hc-why', () => { FK.why = !FK.why; rerender('fika'); });
on('hc-disable', async el => {
  const keys = el.dataset.all ? FK.health.issues.map(i => i.key) : [...FK.hsel];
  if (!keys.length || !await ask({ title: '只禁用 Headless 客户端的这些插件？', text: '请先关闭 Headless。主端和服务端不受影响，文件会保留。', list: keys, ok: '禁用' })) return;
  try {
    const r = await post('/api/headless/disable-issues', { keys, projectPath: FK.health.projectPath });
    for (const x of r.results || []) x.ok ? log(`已禁用 Headless 客户端插件 ${x.key}，重启后生效`, 'ok') : log(`${x.key} 禁用失败：${x.error}`, 'err');
    toast('已禁用，重启 Headless 后生效');
    await refreshMods();
  } catch (e) { log('禁用失败：' + e.message, 'err'); }
  checkHeadless();
});
on('fk-browse', async () => { const p = await pickGameDir({ title: '选择 Fika 端目录', start: D.state?.headlessPath || '', hint: '运行 Fika 服务端和 Headless 的第二个游戏目录' }); if (p) await saveConfig({ headlessPath: p }, '已设置 Fika 端：' + p); });
ACT['FKX.exit'] = () => saveConfig({ headlessOnGameExit: U.FKX.exit }, '已更新游戏退出后的 Headless 处理方式');
R.fika = function renderFika() {
  const el = $('#scr-fika');
  if (!D.state) return;
  const S = srvOnly(), far = farOn(), F = hasFika(), d = detected(hlEnd()), h = FK.health, hl = S ? hasHl() : F && !far;
  U.FKX = { exit: D.state.headlessOnGameExit || 'stop' };
  let hc;
  if (FK.hb) hc = '<div class="opt"><span class="spin dim"></span><div class="dim">正在检查启动文件、配置和日志</div></div>';
  else if (!h) hc = '<div class="opt"><span class="dim" style="display:grid">' + ic('info') + '</span><div><b>还没有检查</b><small>检查 Fika 启动文件、配置和最近一次连接记录，只显示影响启动或托管的问题。</small></div></div>';
  else if (h.error) hc = `<div class="opt"><span class="bad" style="display:grid">${ic('warn')}</span><div><b>检查失败</b><small>${esc(h.error)}</small></div></div>`;
  else {
    const total = h.issues.length + h.checks.length, src = h.logFiles?.length ? `读取了 ${h.logFiles.join('、')}。` : '';
    if (!total) hc = `<div class="opt"><span class="${h.status === 'connected' ? 'ok' : 'dim'}" style="display:grid">${ic(h.status === 'connected' ? 'chk' : 'info')}</span><div><b>${h.status === 'connected' ? '最近一次启动已经连接' : h.stale ? '被拒绝的插件已经关闭' : '没有发现会阻止启动的问题'}</b><small>${esc(h.status === 'connected' ? '没有发现会阻止启动的问题。' + src : h.stale ? '重启 Headless，再重新检查一次。' : h.logFiles?.length ? '日志里还没有连接成功的记录，启动完成后再检查一次。' + src : '没有找到可读的启动日志。先运行 Headless，再检查启动结果。')}</small></div></div>`;
    else hc = h.checks.map(c => `<div style="padding:13px 16px;border-bottom:1px solid var(--line)" class="health"><b>${esc(c.title)}</b><p>${esc(c.advice)}</p>${c.detail ? `<pre class="prog" style="margin-top:6px">${esc(c.detail)}</pre>` : ''}<span class="src">${esc(c.source || '')}</span></div>`).join('')
      + (h.issues.length ? `<div style="padding:13px 16px" class="health"><b>${h.issues.length > 1 ? `${h.issues.length} 个插件` : '这个插件'}没有通过 Fika 校验</b><p>它会阻止 Headless 托管战局。禁用后文件会保留，重启 Headless 生效。</p>${h.issues.map(it => `<label class="plug">${tick(FK.hsel.has(it.key), 'hc-pick', ` data-k="${esc(it.key)}"`)}<span><b>${esc(it.name)}</b><small class="mono dim">${esc(it.key)} · ${esc(it.guid)}</small></span><span class="warn">阻止托管</span></label>`).join('')}<button type="button" class="more" data-act="hc-why" aria-expanded="${FK.why}">查看依据${ic('chev')}</button>${fold(FK.why, `<p class="src" style="padding-bottom:8px">${esc([...new Set(h.issues.flatMap(i => i.sources || []))].join('、'))}</p>`)}</div><div class="ftr"><button type="button" class="btn" data-act="hc-disable"${attr('disabled', !FK.hsel.size)}>禁用选中的插件${FK.hsel.size ? `（${FK.hsel.size}）` : ''}</button>${h.issues.length > 1 ? '<button type="button" class="btn gho" data-act="hc-disable" data-all="1">全部禁用</button>' : ''}</div>` : '');
  }
  const hn = !h || h.error ? '' : (h.issues.length + h.checks.length) ? `<span class="warn">${h.issues.length + h.checks.length} 项需要处理</span>` : h.status === 'connected' ? '<span class="ok">正常</span>' : '';
  const hlInst = !!d?.isHeadless;
  morph(el, `<header class="head"><h1>联机</h1>${S ? '' : '<span class="dim">用 Fika 和朋友一起玩。只玩单机可以跳过这一页。</span>'}<div class="end"><button type="button" class="btn gho" data-act="ext" data-url="https://wiki.project-fika.com/">Fika 文档${ic('ext', 'width:13px;height:13px')}</button></div></header>
  <div class="view"><div style="max-width:1080px">
  ${S ? `<section class="pan ln" aria-label="服务器目录" style="margin-bottom:26px"><div style="flex:1 1 300px"><h2>这台电脑只当服务器</h2><span class="mono wrap">${esc(D.state.mainPath)}</span> <span class="dim">${d ? `· SPT <span class="num">${esc(d.sptVersion || '?')}</span>${d.isFika ? ' · Fika' : ''}${d.isHeadless ? ' · Headless' : ''}` : '· <span class="bad">目录无效</span>'}</span> ${buildTag(d)}</div><button type="button" class="btn" data-act="srv-pick">更改目录…</button><button type="button" class="btn gho" data-act="srv-off">也在这台电脑上玩…</button></section>${addressPanel()}` : farPanel() + (hosting() ? addressPanel() : '')}
  ${S || far ? '' : F ? `<section class="pan ln" aria-label="Fika 端目录" style="margin-bottom:26px"><div style="flex:1 1 300px"><h2>Fika 端</h2><span class="mono wrap">${esc(D.state.headlessPath)}</span> <span class="dim">${d ? `· SPT <span class="num">${esc(d.sptVersion || '?')}</span>${d.isFika ? ' · Fika' : ''}${d.isHeadless ? ' · Headless' : ''}` : '· <span class="bad">目录无效</span>'}</span> ${buildTag(d)}</div><button type="button" class="btn" data-act="fk-browse">更改目录…</button><button type="button" class="btn" data-act="fk-create">从主端创建…</button><button type="button" class="btn gho" data-act="fk-off"${attr('disabled', FO.wait)}>${hold((FO.wait ? '<span class="spin on"></span>' : '') + '不再使用', ['不再使用'], true)}</button></section>`
    : `<section class="pan ln" aria-label="设置 Fika 端" style="margin-bottom:26px"><div style="flex:1 1 360px"><h2>还没有 Fika 端</h2><p class="dim">自己开服务器，或者用 Headless 分担运算时，才需要第二个游戏目录。只是加入朋友的服务器，装好下面的客户端插件就行。</p></div><button type="button" class="btn" data-act="fk-browse">选择现有目录…</button><button type="button" class="btn" data-act="fk-create"${attr('disabled', !hasMain())}>从主端创建…</button></section>`}
  <section aria-labelledby="h-comp"><div class="sec"><h2 id="h-comp">组件</h2><span class="dim">Project Fika 联机与 Headless 套件</span><button type="button" class="btn sm gho end" data-act="prep-refresh" data-card="fika"${attr('disabled', !!PREP.refreshing)}>${PREP.refreshing === 'fika' ? '<span class="spin"></span>' : ''}检查最新版本</button></div><div class="pan">${prepTable('fika')}</div></section>
  ${hl ? `<div class="two" style="margin-top:26px">
  <section aria-labelledby="h-run"><div class="sec"><h2 id="h-run">Headless 运行</h2></div><div class="pan">
  <div class="opt"><div><b>${S ? '随服务端一起启动' : '随游戏一起启动'}</b><small>${hlInst || D.state.headlessEnabled ? '服务端就绪后自动启动，和「启动」页的开关是同一个' : 'Fika 端没有检测到 Headless，先在上面安装'}</small></div>${sw(String(!!D.state.headlessEnabled), 'hl-toggle', S ? '随服务端一起启动 Headless' : '随游戏一起启动 Headless', '', { dis: !hlInst && !D.state.headlessEnabled })}</div>
  ${S ? '' : `<div class="opt"><div><b>退出游戏后</b><small>约 5 秒后处理，当前服务端保持运行。有朋友连着时，等他们离开再停止</small></div>${sel('FKX.exit', [['stop', '停止 Headless'], ['none', '保持 Headless 运行']], U.FKX.exit, '退出游戏后', '')}</div>`}</div></section>
  <section aria-labelledby="h-chk"><div class="sec"><h2 id="h-chk">健康检查</h2>${hn}<button type="button" class="btn sm gho end" data-act="hc-run"${attr('disabled', FK.hb)}>${FK.hb ? '<span class="spin"></span>' : ''}${h ? '重新检查' : '检查'}</button></div><div class="pan">${hc}</div></section></div>` : ''}
  </div></div>`);
};
ENTER.fika = () => { if (!PREP.data) loadPrepCatalog(); if (!farOn()) loadAddresses(); };

// ---------------- 从主端创建 Fika 端 ----------------
on('fk-create', () => {
  if (!hasMain()) { toast('先设置主端目录', { k: 'warn' }); return; }
  const C = { path: '', mode: 'symlink', st: 'form', lines: [], err: '', notes: [] };
  const d = openDlg({
    busy: () => C.st === 'run',
    render: () => {
      const head = `<header class="dh"><div><h2>从主端创建 Fika 端</h2><p>复制出第二个游戏目录，用来运行 Fika 服务端和 Headless</p></div><button type="button" class="icb bare" data-act="dlg-x" aria-label="关闭" title="关闭（Esc）"${attr('disabled', C.st === 'run')}>${ic('x')}</button></header>`;
      if (C.st === 'run') return `${head}<div class="db"><span class="bar ind"><i></i></span><pre class="prog" role="status" style="height:150px">${esc(C.lines.join('\n'))}</pre><p class="dim">通常需要几分钟，期间不要关闭管理器。</p></div>`;
      if (C.st === 'done') return `${head}<div class="db"><div class="note info"><span class="ok" style="display:grid">${ic('chk')}</span><div><b>已经创建好</b><p class="mono">${esc(C.path)}</p></div></div>${C.notes.map(n => `<p class="warn">${esc(n)}</p>`).join('')}<p>设为 Fika 端以后，可以在「组件」里安装 Headless。</p></div><footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x">以后再说</button><button type="button" class="btn pri" data-act="cr-use" data-af>设为 Fika 端</button></span></footer>`;
      return `${head}<div class="db">${C.err ? `<div class="note bad" role="alert">${ic('warn')}<div><b>没有创建成功</b><p>${esc(C.err)}</p></div></div>` : ''}<label class="fl"><span>放在哪个空文件夹</span><span class="row" style="flex-wrap:nowrap;gap:8px"><input type="text" class="fld mono" data-af aria-label="目标文件夹" data-bind="CRX.path" data-input="cr-path" value="${esc(C.path)}" placeholder="例如 E:\\Games\\SPT-Fika"><button type="button" class="btn" data-act="cr-browse">选择目录…</button></span></label>
        <div class="pan" role="radiogroup" aria-label="复制方式"><label class="pk top"><input type="radio" class="ck r" name="crmode"${attr('checked', C.mode === 'symlink')} data-change="cr-mode" data-v="symlink"><span><b>共享游戏文件</b><small>约 50 GB 的游戏数据和主端共用，不多占空间。BepInEx 和 SPT_Runtime 单独复制，两端的模组和配置互不影响。</small></span><span class="dim">推荐</span></label><label class="pk top"><input type="radio" class="ck r" name="crmode"${attr('checked', C.mode === 'copy')} data-change="cr-mode" data-v="copy"><span><b>完整复制一份</b><small>最稳妥，但要占用同样大的磁盘空间。</small></span></label></div>
        <p class="dim" style="font-size:12.5px">从 <span class="mono">${esc(D.state.mainPath)}</span> 复制。目标文件夹必须是空的。</p></div>
        <footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x">取消</button><button type="button" class="btn pri" data-act="cr-go"${attr('disabled', !C.path.trim())}>开始创建</button></span></footer>`;
    },
  });
  d.C = C;
});
on('cr-path', el => { const d = topDlg(); d.C.path = el.value; const b = d.box.querySelector('[data-act="cr-go"]'); if (b) b.disabled = !el.value.trim(); });
on('cr-mode', el => { topDlg().C.mode = el.dataset.v; });
on('cr-browse', async () => { const d = topDlg(); const p = await pickGameDir({ title: '选择一个空文件夹放 Fika 端' }); if (p) { d.C.path = p; drawDlg(d); } });
on('cr-go', async () => {
  const d = topDlg(), C = d.C, target = C.path.trim();
  if (!target) return;
  C.st = 'run'; C.err = ''; C.lines = ['正在准备…']; drawDlg(d);
  try {
    const r = await post('/api/instances/create', { targetPath: target, mode: C.mode });
    log(`正在从主端创建 Fika 端（${C.mode === 'symlink' ? '共享游戏文件' : '完整复制'}）…`, 'ok');
    for (;;) {
      await sleep(1000);
      const j = await api('/api/jobs?id=' + r.jobId);
      C.lines = (j.logs || []).slice(-12); drawDlg(d);
      if (j.status === 'error') throw new Error(j.error || '未知错误');
      if (j.status === 'done') { C.notes = j.result?.notes || []; for (const n of C.notes) log('提示：' + n, 'warn'); break; }
    }
    C.st = 'done'; C.path = target; log('Fika 端创建完成：' + target, 'ok');
  } catch (e) { C.st = 'form'; C.err = e.message; log('创建 Fika 端失败：' + e.message, 'err', { quiet: true }); }
  drawDlg(d);
});
on('cr-use', async () => { const d = topDlg(), p = d.C.path; closeDlg(d); await saveConfig({ headlessPath: p }, '已设为 Fika 端：' + p); });

// ---------------- 安装 SPT ----------------
const SU = { way: 'inst', eft: false, ssd: false, src: '', dst: '', pk: 'online', lp: '', rs: 'all', rv: '', rels: [], sources: {}, warn: '', relLoad: false, notes: false, rt: null, rtLoad: '', busy: '', prog: '', preview: '', plan: null, found: null, finding: false, launchedAt: 0, tips: false, rtProg: '' };
const RUNTIME_MIN = { '10.0': '10.0.9', '9.0': '9.0.10' };
const runtimeChannelOf = v => /^4\.0\./.test(v || '') ? '9.0' : '10.0';
const versionLess = (a, b) => { const x = String(a || '').split('.').map(n => parseInt(n, 10) || 0), y = String(b || '').split('.').map(n => parseInt(n, 10) || 0); for (let i = 0; i < 3; i++) if ((x[i] || 0) !== (y[i] || 0)) return (x[i] || 0) < (y[i] || 0); return false; };
const SPT_REQUIREMENTS = [
  ['5.0.x', '当前正式服客户端（不降级；每个测试包对应一个正式服构建号）', '.NET 10（以发布说明为准）', '暂无官方版本', '只在官方 Discord 的 #be-testing 频道分发，没有安装器；客户端改用 BepInEx 6'],
  ['4.1.x', '0.16.9.5.40743（4.1.6）', '.NET 10 Desktop 与 ASP.NET Core，10.0.9 或更高', 'Fika 2.4.x，Headless 1.5.x', '当前正式版，服务端在 SPT_Runtime'],
  ['4.0.x', '0.16.9.0.40087（4.0.14）', '.NET 9 Desktop 与 ASP.NET Core，9.0.10 或更高', 'Fika 2.0 – 2.3.x', '服务端在 SPT 文件夹'],
  ['3.11.x', '0.16.1.3.35392（3.11.5）', '.NET 8 Runtime', 'Fika 插件 1.2.x', '旧版，本管理器面向 SPT 4.x'],
];
const relList = () => SU.rels.filter(r => SU.rs === 'all' || (SU.rs === 'test' ? r.channel === 'test' : (r.origins || []).includes(SU.rs) || (r.origins || []).includes('builtin')));
const newestStable = () => SU.rels.find(r => r.channel !== 'test') || SU.rels[0];
function setupTarget() {
  if (SU.way === 'have') { const v = detected('main')?.sptVersion; if (!v) return null; const rel = SU.rels.find(x => x.version === v) || SU.rels.find(x => seriesOf(x.version) === seriesOf(v) && x.runtimeMin); return { version: v, channel: rel?.runtimeChannel || runtimeChannelOf(v), min: rel?.runtimeMin || '' }; }
  const rel = SU.way === 'man' ? (SU.rels.find(x => x.version === SU.rv) || newestStable()) : newestStable();
  return rel ? { version: rel.version, gameVersion: rel.gameVersion, channel: rel.runtimeChannel || runtimeChannelOf(rel.version), min: rel.runtimeMin || '' } : null;
}
async function loadRuntimes() {
  const t = setupTarget(), ch = t?.channel || '10.0';
  if (SU.rtLoad === ch || (SU.rt && SU.rt.channel === ch)) return;
  SU.rtLoad = ch;
  try { const rt = await api('/api/prep/runtimes?channel=' + encodeURIComponent(ch)); if (SU.rtLoad === ch) SU.rt = rt; } catch { /* 读不到就不显示 */ }
  finally { if (SU.rtLoad === ch) SU.rtLoad = ''; rerender('setup', 'set'); }
}
async function loadReleases(force) {
  if (SU.relLoad) return;
  SU.relLoad = true; rerender('setup');
  try {
    const r = await api('/api/spt/releases' + (force ? '?refresh=1' : ''));
    SU.rels = D.releases = r.releases || []; SU.sources = r.sources || {}; SU.warn = r.warning || '';
    if (r.runtimes) SU.rt = r.runtimes;
    if (!SU.rels.some(x => x.version === SU.rv)) SU.rv = relList()[0]?.version || '';
    if (force) log(`已加载 ${SU.rels.length} 个官方 SPT 版本（官方安装器清单 ${SU.sources.official?.count ?? 0} 个、GitHub 发布页 ${SU.sources.github?.count ?? 0} 个）`, r.offline || SU.warn ? 'warn' : 'ok');
  } catch (e) { SU.warn = e.message; log('读取官方 SPT 版本列表失败：' + e.message, 'err', { quiet: true }); }
  finally { SU.relLoad = false; rerender('setup'); loadRuntimes(); }
}
async function discardSetup() { if (SU.plan) { await post('/api/spt/discard', { token: SU.plan.token }).catch(() => {}); SU.plan = null; } }
on('su-way', el => { SU.way = el.dataset.v; discardSetup(); rerender('setup'); loadRuntimes(); if (SU.way === 'have' && !SU.found) findSpt(); });
on('su-eft', el => { SU.eft = el.checked; });
on('su-ssd', el => { SU.ssd = el.checked; });
on('su-pk', el => { SU.pk = el.dataset.v; discardSetup(); rerender('setup'); });
ACT['SUX.rs'] = () => { SU.rs = U.SUX.rs; if (!relList().some(x => x.version === SU.rv)) SU.rv = relList()[0]?.version || ''; rerender('setup'); loadRuntimes(); };
ACT['SUX.rv'] = () => { SU.rv = U.SUX.rv; SU.notes = false; rerender('setup'); loadRuntimes(); };
on('su-txt', el => { SU[el.dataset.k] = el.value; if (SU.plan) { discardSetup(); rerender('setup'); } });
on('su-browse', async el => { const p = await (el.dataset.k === 'dst' ? pickGameDir : pickFolder)({ title: el.dataset.k === 'dst' ? '选择一个空文件夹安装 SPT' : '选择游戏文件夹' }); if (p) { SU[el.dataset.k] = p; await discardSetup(); rerender('setup'); } });
on('su-file', async el => { try { const r = await post('/api/pick-archive', {}); if (r.path) { SU[el.dataset.k] = r.path; await discardSetup(); rerender('setup'); } } catch (e) { log(e.message, 'err'); } });
on('su-refresh', () => loadReleases(true));
on('su-notes', () => { SU.notes = !SU.notes; rerender('setup'); });
on('su-tips', () => { SU.tips = !SU.tips; rerender('setup'); });
on('su-reqs', () => openDlg({ cls: 'w', render: () => `${dlgHead('各版本需要什么', 'EFT 客户端版本必须和 SPT 完全一致；运行库要同一大版本、不低于表中版本')}<div class="db"><div class="pan tw"><table class="t"><thead><tr><th scope="col">SPT</th><th scope="col">EFT 客户端（该系列最新补丁）</th><th scope="col">运行库（x64）</th><th scope="col">Fika</th><th scope="col">说明</th></tr></thead><tbody>${SPT_REQUIREMENTS.map(r => `<tr${seriesOf(detected('main')?.sptVersion) === r[0] ? ' class="cur"' : ''}><th scope="row"><b>SPT ${r[0]}</b>${r[0] === '5.0.x' ? ' <span class="tag warn">测试版</span>' : ''}</th>${r.slice(1).map(x => `<td class="wr">${esc(x)}</td>`).join('')}</tr>`).join('')}</tbody></table></div><p class="dim" style="font-size:12.5px">资料来自官方安装器的版本清单和官方 wiki。跨大版本升级（如 4.0 → 4.1）需要全新安装。</p></div><footer class="df"><span class="end"><button type="button" class="btn pri" data-act="dlg-x" data-af>知道了</button></span></footer>` }));
on('su-runtime', async el => {
  if (SU.busy) return;
  SU.busy = 'rt'; SU.rtProg = '正在获取 Microsoft 官方运行库直链…'; rerender('setup');
  watchDownloads();
  try {
    const job = await post('/api/prep/install-runtime', { channel: el.dataset.ch, kind: el.dataset.kind });
    const r = await watchJob(job.jobId, t => { SU.rtProg = t.split('\n').slice(-3).join('\n'); rerender('setup'); });
    if (r.runtimes) SU.rt = r.runtimes;
    const msg = `运行库 ${el.dataset.kind === 'desktop' ? '.NET Desktop' : 'ASP.NET Core'} ${r.version} 安装完成${r.rebootRequired ? '（建议重启电脑）' : ''}`;
    log(msg, 'ok'); toast(msg); SU.rtProg = '';
  } catch (e) { SU.rtProg = e.message; log('运行库安装失败：' + e.message, 'err'); }
  finally { SU.busy = ''; rerender('setup'); }
});
async function afterSptInstalled(r) {
  SU.preview = r.mainSet ? `SPT 已安装到 ${r.target}，并已设为${SIDE.main}${r.previousMain ? `（原来的 ${r.previousMain} 里的文件保持不变）` : ''}。` : `文件已安装到 ${r.target}，但没有识别到 SPT 服务端，没有设为主端。请在「设置 → 目录」里检查。`;
  await loadState();
  log(r.mainSet ? `SPT 安装完成，已设为${SIDE.main}：${r.target}` : `SPT 文件已安装到 ${r.target}，没有设为主端`, r.mainSet ? 'ok' : 'warn');
  if (r.mainSet) toast(`SPT 已装好并设为${SIDE.main}`, { act: '去启动', run: () => go('launch') });
}
on('su-installer', async el => {
  if (SU.busy) return;
  const launch = el.dataset.launch === '1';
  if (launch && !await sptGate(newestRelease()?.version)) return;
  SU.busy = 'inst'; SU.prog = '正在下载官方 SPTInstaller.exe…（进度见底栏）'; rerender('setup');
  watchDownloads();
  try {
    const job = await post('/api/prep/install-item', { id: 'spt-installer', targetDir: '', launch, install: false });
    const r = await watchJob(job.jobId, t => { SU.prog = t; rerender('setup'); });
    if (launch) SU.launchedAt = Date.now();
    SU.prog = (launch ? '已下载并启动官方安装器：' : '已下载到：') + r.path + (launch ? '\n在安装器里选新的空文件夹（推荐 C:\\Games\\SPT）完成安装。装好后回到这个窗口，管理器会自动找到它并设为主端。' : '');
    log((launch ? '已下载并启动官方 SPT 安装器：' : '已下载官方 SPT 安装器：') + r.path, 'ok');
  } catch (e) { SU.prog = '下载官方安装器失败：' + e.message; log('下载官方 SPT 安装器失败：' + e.message, 'err'); }
  finally { SU.busy = ''; rerender('setup'); }
});
on('su-auto', async el => { const install = el.dataset.install === '1'; if (!install || await sptGate(SU.rv)) return downloadSpt(install); });
async function downloadSpt(install) {
  if (SU.busy) return;
  if (install && (!SU.src.trim() || !SU.dst.trim())) { SU.prog = '先选好游戏来源和安装位置。'; rerender('setup'); return; }
  SU.busy = install ? 'auto' : 'dl'; SU.prog = '正在准备 SPT 下载…（进度也显示在底栏）'; await discardSetup(); rerender('setup');
  watchDownloads();
  try {
    const job = await post(install ? '/api/spt/auto-install' : '/api/spt/download', { version: SU.rv, sourcePath: SU.src.trim(), targetPath: SU.dst.trim() });
    const r = await watchJob(job.jobId, t => { SU.prog = t; rerender('setup'); });
    if (install) await afterSptInstalled(r);
    else { SU.lp = r.path; SU.pk = 'local'; SU.preview = '已下载并校验：' + r.path + '。下面可以直接检查并安装。'; log('SPT 发布包已下载：' + r.path, 'ok'); }
  } catch (e) { SU.prog += '\n' + e.message; log(e.message, 'err'); }
  finally { SU.busy = ''; rerender('setup'); }
}
on('su-check', async () => {
  if (SU.busy) return;
  SU.busy = 'chk'; SU.prog = ''; rerender('setup');
  try {
    await discardSetup();
    const j = await post('/api/spt/prepare', { sourcePath: SU.src.trim(), sptPath: SU.lp.trim(), targetPath: SU.dst.trim() });
    SU.plan = await watchJob(j.jobId, t => { SU.prog = t; rerender('setup'); });
  } catch (e) { SU.prog += '\n' + e.message; log('安装检查失败：' + e.message, 'err'); }
  finally { SU.busy = ''; rerender('setup'); }
});
on('su-install', async () => {
  if (!SU.plan || SU.busy) return;
  SU.busy = 'install'; rerender('setup');
  try { const j = await post('/api/spt/install', { token: SU.plan.token }); const r = await watchJob(j.jobId, t => { SU.prog = t; rerender('setup'); }); SU.plan = null; await afterSptInstalled(r); }
  catch (e) { SU.prog += '\n' + e.message; log('SPT 安装失败：' + e.message, 'err'); SU.plan = null; }
  finally { SU.busy = ''; rerender('setup'); }
});
on('su-discard', async () => { await discardSetup(); rerender('setup'); });
const pathKey = p => String(p || '').replace(/[\\/]+$/, '').toLowerCase();
const isFresh = x => SU.launchedAt && x.createdMs >= SU.launchedAt - 120000;
async function findSpt({ auto = false } = {}) {
  if (SU.finding) return;
  SU.finding = true; rerender('setup');
  try {
    const r = await api('/api/spt/find');
    SU.found = r.items || [];
    const fresh = SU.found.filter(x => !x.legacy && pathKey(x.path) !== pathKey(D.state?.mainPath) && isFresh(x));
    if (auto && fresh.length === 1 && !hasMain()) await adoptMain(fresh[0].path, true);
    else if (auto && fresh.length) log(`找到刚安装的 SPT：${fresh.map(x => x.path).join('、')}。在「安装 SPT」里点「设为主端」就能切换。`, 'ok');
  } catch (e) { SU.findErr = e.message; log('查找本机 SPT 失败：' + e.message, 'err', { quiet: true }); }
  finally { SU.finding = false; rerender('setup'); }
}
async function adoptMain(path, auto) { await saveConfig({ mainPath: path }, auto ? `已自动把刚安装的 SPT 设为${SIDE.main}：${path}` : `已设为${SIDE.main}：${path}`); rerender('setup'); }
on('su-find', () => findSpt());
on('su-adopt', el => adoptMain(el.dataset.p, false));
on('su-pick-main', async () => { const p = await pickGameDir({ title: '选择装有 SPT 的游戏目录', start: D.state?.mainPath || '' }); if (p) await adoptMain(p, false); });
// 官方安装器运行期间：回到窗口时、以及每 30 秒找一次刚装好的 SPT（最长 1 小时）
const installerWatch = () => SU.launchedAt && Date.now() - SU.launchedAt < 3600000 && !(SU.found || []).some(x => !x.legacy && isFresh(x) && pathKey(x.path) === pathKey(D.state?.mainPath));
window.addEventListener('focus', () => { if (installerWatch()) findSpt({ auto: true }); });
setInterval(() => { if (installerWatch() && !document.hidden) findSpt({ auto: true }); }, 30000);
R.setup = function renderSetup() {
  const el = $('#scr-setup');
  U.SUX = { rs: SU.rs, rv: SU.rv };
  const t = setupTarget(), rt = SU.rt, min = (t?.min && t.min.startsWith((rt?.channel || '') + '.') ? t.min : '') || RUNTIME_MIN[rt?.channel] || '';
  const rtRow = (kind, info) => {
    if (!info) return '';
    const ok = info.installed && !(min && versionLess(info.version, min)), old = info.installed && !ok;
    const name = info.name || (kind === 'desktop' ? `.NET ${rt.channel} Desktop Runtime` : `ASP.NET Core ${rt.channel} Runtime`);
    return ok ? `<li data-key="${kind}"><span class="ok" style="display:grid">${ic('chk')}</span><div><b>${esc(name)}</b></div><span class="num dim">${esc(info.version)}</span></li>`
      : `<li data-key="${kind}"><span class="warn" style="display:grid">${ic('warn')}</span><div><b>${old ? '版本过低：' : '缺少 '}${esc(name)}</b><small>SPT 服务端和启动器需要${min ? ` ${esc(min)} 或更高` : ''}。从 Microsoft 官方下载并校验，安装时会请求管理员权限。</small></div><button type="button" class="btn sm" data-act="su-runtime" data-kind="${kind}" data-ch="${esc(rt.channel)}"${attr('disabled', !!SU.busy)}>${SU.busy === 'rt' ? '<span class="spin"></span>' : ''}${old ? '升级' : '下载并安装'}</button></li>`;
  };
  const rel = SU.rels.find(x => x.version === SU.rv);
  const relInfo = rel ? ['SPT ' + rel.version, rel.gameVersion ? (/\./.test(rel.gameVersion) ? 'EFT ' : 'EFT 构建 ') + rel.gameVersion : '', rel.bytes ? fmtSize(rel.bytes) : '', rel.checkedAt ? '发布于 ' + rel.checkedAt : '', rel.runtimeMin ? '.NET ' + rel.runtimeMin + ' 或更高' : ''].filter(Boolean).join(' · ')
    : SU.relLoad ? '正在读取官方版本…' : SU.rels.length ? '这个来源没有可下载的版本，换个来源试试' : '没有读到官方版本，点刷新重试，或改用本地的包';
  const need = !SU.src.trim() || !SU.dst.trim();
  const way = (v, title, sub, extra, body) => `<div class="way${SU.way === v ? ' open' : ''}"><label><input type="radio" class="ck r" name="way"${attr('checked', SU.way === v)} data-change="su-way" data-v="${v}"><span><b>${title}</b><small>${sub}</small></span><span class="dim">${extra}</span></label>${fold(SU.way === v, `<div class="wb">${body}</div>`)}</div>`;
  const found = (SU.found || []).filter(x => !x.legacy), legacy = (SU.found || []).filter(x => x.legacy);
  const newest = newestStable();
  morph(el, `<header class="head"><h1>安装 SPT</h1><span class="dim">装好后会自动设为${SIDE.main}，就可以启动${srvOnly() ? '服务端' : '游戏'}和管理模组</span><div class="end"><button type="button" class="btn gho" data-act="ext" data-url="https://wiki.sp-tushonka.com/en/SPT_4x/Installation_Guide">官方安装指南${ic('ext', 'width:13px;height:13px')}</button></div></header>
  <div class="view">
  ${setupTop()}
  <section class="st now"><span class="n" aria-hidden="true">1</span><div><div class="sec"><h2>准备</h2>${t ? `<span class="dim">按 SPT ${esc(t.version)} 检查</span>` : ''}<button type="button" class="lnk end dim" data-act="su-reqs">各版本需要什么</button></div><ul class="pan need">
  ${rt ? rtRow('desktop', rt.desktop) + rtRow('aspnetcore', rt.aspnetcore) : [['desktop', `.NET ${t?.channel || '10.0'} Desktop Runtime`], ['aspnetcore', `ASP.NET Core ${t?.channel || '10.0'} Runtime`]].map(([k, name]) => `<li data-key="${k}"><span class="spin dim"></span><div class="dim">${name}</div><span class="dim">检查中</span></li>`).join('')}
  <li><input type="checkbox" class="ck" aria-label="正版游戏已更新"${attr('checked', SU.eft)} data-change="su-eft"><div><b>正版《逃离塔科夫》已更新到最新版</b><small>能正常进入游戏；安装期间关闭游戏和 BSG 启动器</small></div><span></span></li>
  <li><input type="checkbox" class="ck" aria-label="磁盘空间足够"${attr('checked', SU.ssd)} data-change="su-ssd"><div><b>SSD 有 70 GB 以上可用空间</b><small>并准备一个新的空文件夹，例如 C:\\Games\\SPT，不要放在桌面、下载、Program Files 或同步盘里</small></div><span></span></li></ul>
  ${SU.rtProg ? `<pre class="prog" style="margin-top:10px">${esc(SU.rtProg)}</pre>` : ''}</div></section>
  <section class="st"><span class="n" aria-hidden="true">2</span><div><h2 style="margin-bottom:10px">选择安装方式</h2><div class="pan" role="radiogroup" aria-label="安装方式">
  ${way('inst', '用官方安装器', '电脑上装有正版 EFT 时选这个', '推荐', `<p style="max-width:620px">安装器会复制游戏、降级到对应版本并装好 SPT${newest ? ' <span class="num">' + esc(newest.version) + '</span>' : ''}。在安装器里选刚才准备的空文件夹，完成后回到这里，会自动找到它。</p><div class="row" style="gap:8px"><button type="button" class="btn pri" data-act="su-installer" data-launch="1"${attr('disabled', !!SU.busy)}>${SU.busy === 'inst' ? '<span class="spin"></span>' : ''}下载并运行安装器</button><button type="button" class="btn gho" data-act="su-installer" data-launch="0"${attr('disabled', !!SU.busy)}>只下载</button></div>`)}
  ${way('man', '手动安装', '已经有 EFT 游戏文件或完整包，支持文件夹、ZIP、7Z、RAR', '', `<p class="dim">管理器只从本地复制文件，不会运行压缩包里的程序。</p>
    <div class="fl"><span>游戏来源</span><div class="row" style="flex-wrap:nowrap;gap:8px"><input type="text" class="fld mono" aria-label="游戏来源" placeholder="E:\\Downloads\\EFT.7z" data-bind="SUX.src" data-input="su-txt" data-k="src" value="${esc(SU.src)}"><button type="button" class="btn" data-act="su-browse" data-k="src">选择目录…</button><button type="button" class="btn" data-act="su-file" data-k="src">选择压缩包…</button></div></div>
    <div class="fl"><span>安装到一个空文件夹</span><div class="row" style="flex-wrap:nowrap;gap:8px"><input type="text" class="fld mono" aria-label="安装位置" placeholder="E:\\Games\\SPT" data-bind="SUX.dst" data-input="su-txt" data-k="dst" value="${esc(SU.dst)}"><button type="button" class="btn" data-act="su-browse" data-k="dst">选择目录…</button></div></div>
    <div class="fl"><span>SPT 发布包</span><div class="row" style="gap:8px">${seg([['online', '在线下载'], ['local', '用本地的包']], SU.pk, 'su-pk')}
    ${SU.pk === 'online' ? `${sel('SUX.rs', [['all', `全部来源（${SU.rels.length}）`], ['official', '官方安装器清单'], ['github', 'GitHub 发布页'], ['test', '测试版']], SU.rs, '版本来源')}${sel('SUX.rv', relList().length ? relList().map(r => [r.version, `SPT ${r.version}${r.gameVersion ? '（EFT ' + r.gameVersion + '）' : ''}${r.channel === 'test' ? ' 测试版' : ''}`]) : [['', SU.relLoad ? '正在读取…' : '没有可下载的版本']], SU.rv, 'SPT 版本')}<button type="button" class="icb bare" data-act="su-refresh" aria-label="刷新版本列表" title="刷新版本列表">${SU.relLoad ? '<span class="spin"></span>' : ic('refresh')}</button>`
      : `<input type="text" class="fld mono" style="flex:1 1 260px;width:auto" aria-label="本地 SPT 发布包" placeholder="和游戏版本匹配的发布包；游戏来源里已有 SPT 时留空" data-bind="SUX.lp" data-input="su-txt" data-k="lp" value="${esc(SU.lp)}"><button type="button" class="btn" data-act="su-file" data-k="lp">选择压缩包…</button>`}</div>
    ${SU.pk === 'online' ? `<div class="row" style="gap:4px 12px"><span class="dim num">${esc(relInfo)}</span>${rel?.notes ? `<button type="button" class="more" data-act="su-notes" aria-expanded="${SU.notes}">版本说明${ic('chev')}</button>` : ''}</div>${rel?.notes ? fold(SU.notes, `<div class="desc" style="white-space:pre-wrap">${esc(rel.notes)}</div>`) : ''}${SU.rs === 'test' && !relList().length ? '<p class="dim">SPT 5.0 目前只有 Bleeding Edge 测试构建，只在官方 Discord 的 #be-testing 频道分发；按测试版说明装好后，在「已经装好了」里指定目录。</p>' : ''}${SU.warn ? `<p class="warn">${esc(SU.warn)}</p>` : ''}` : ''}</div>
    ${SU.plan ? `<div class="note info">${ic('info')}<div><b>检查通过，可以安装</b><p>装到 ${esc(SU.plan.target)}，${SU.plan.files} 个文件、${fmtSize(SU.plan.bytes)}，SPT ${esc(SU.plan.sptVersion)}${SU.plan.freeBytes == null ? '，没能读取剩余空间，请自己确认' : '，目标磁盘可用 ' + fmtSize(SU.plan.freeBytes)}。</p>${(SU.plan.notes || []).map(n => `<p>${esc(n)}</p>`).join('')}</div></div>` : ''}
    ${SU.pk === 'online' ? `<div class="row" style="gap:8px"><button type="button" class="btn pri" data-act="su-auto" data-install="1"${attr('disabled', need || !SU.rv || !!SU.busy)}>${SU.busy === 'auto' ? '<span class="spin"></span>' : ''}下载 SPT 并安装</button><button type="button" class="btn gho" data-act="su-auto" data-install="0"${attr('disabled', !SU.rv || !!SU.busy)}>${SU.busy === 'dl' ? '<span class="spin"></span>' : ''}仅下载发布包</button>${need ? '<span class="dim">先选好游戏来源和安装位置</span>' : ''}</div>`
      : `<div class="row" style="gap:8px"><button type="button" class="btn${SU.plan ? '' : ' pri'}" data-act="su-check"${attr('disabled', need || !!SU.busy)}>${SU.busy === 'chk' ? '<span class="spin"></span>' : ''}检查并预览</button>${SU.plan ? `<button type="button" class="btn pri" data-act="su-install"${attr('disabled', !!SU.busy)}>${SU.busy === 'install' ? '<span class="spin"></span>' : ''}确认安装</button><button type="button" class="btn gho" data-act="su-discard"${attr('disabled', !!SU.busy)}>取消</button>` : ''}</div>`}`)}
  ${way('have', '已经装好了', '在本机查找 SPT，或手动选择目录', '', `<div class="row" style="gap:8px"><button type="button" class="btn" data-act="su-find"${attr('disabled', SU.finding)}>${SU.finding ? '<span class="spin"></span>' : ''}在本机查找</button><button type="button" class="btn gho" data-act="su-pick-main">手动选择目录…</button><span class="dim">${SU.found ? (found.length ? `找到 ${found.length} 个` : '没有找到') : ''}</span></div>
    ${found.length ? `<ul class="pan">${found.map(x => { const cur = pathKey(x.path) === pathKey(D.state?.mainPath), fk = pathKey(x.path) === pathKey(D.state?.headlessPath); return `<li class="opt" style="padding:9px 14px" data-key="${esc(x.path)}"><div><span class="mono">${esc(x.path)}</span> <span class="dim">${x.sptVersion ? '· SPT <span class="num">' + esc(x.sptVersion) + '</span>' : ''}${x.isFika ? ' · Fika' : ''}${x.isHeadless ? ' · Headless' : ''}</span> ${buildTag(x)}${isFresh(x) ? ' <span class="tag ok">刚安装</span>' : ''}</div>${cur ? `<span class="dim">当前${SIDE.main}</span>` : fk ? '<span class="dim">已是 Fika 端</span>' : `<button type="button" class="btn sm" data-act="su-adopt" data-p="${esc(x.path)}">设为${SIDE.main}</button>`}</li>`; }).join('')}</ul>` : SU.found && !SU.finding ? '<p class="dim">在各磁盘根目录、Games / SPT 等文件夹和桌面、下载、文档里都没有找到装有 SPT 4.x 或 5.0 的游戏目录。装在别处时点「手动选择目录」。</p>' : ''}
    ${legacy.length ? `<p class="dim" style="font-size:12.5px">另有 ${legacy.length} 个 SPT 3.x 旧版目录（${esc(legacy.map(x => x.path).join('、'))}）：本管理器只支持 SPT 4.0 及以上。</p>` : ''}`)}
  </div>
  ${SU.preview ? `<div class="note info" style="margin-top:10px">${ic('info')}<div><p>${esc(SU.preview)}</p></div>${hasMain() ? '<button type="button" class="btn sm" data-act="go" data-go="launch">去启动</button>' : ''}</div>` : ''}
  ${SU.prog ? `<pre class="prog" style="margin-top:10px" role="status">${esc(SU.prog)}</pre>` : ''}
  <button type="button" class="more" data-act="su-tips" aria-expanded="${SU.tips}" style="margin-top:8px">安装失败怎么办${ic('chev')}</button>${fold(SU.tips, '<ul class="tips"><li>官服刚更新、降级补丁还没跟上时，官方安装器会暂时装不了，等补丁更新后再试。</li><li>部分杀毒软件会误拦截 SPT，把整个 SPT 文件夹加入排除项。提示「应用控制策略已阻止此文件」时，在 Windows 安全中心关闭「智能应用控制」。</li><li>SPT_Runtime（4.0 为 SPT）文件夹里的服务端和启动器不要移到别处，需要时在桌面建快捷方式。</li></ul>')}</div></section>
  <section class="st" style="padding-bottom:0"><span class="n" aria-hidden="true">3</span><div><div class="sec"><h2>可选组件</h2><span class="dim">以后也可以回来添加</span><button type="button" class="btn sm gho end" data-act="prep-refresh" data-card="core"${attr('disabled', !!PREP.refreshing)}>${PREP.refreshing === 'core' ? '<span class="spin"></span>' : ''}检查最新版本</button></div><div class="pan">${prepTable('core')}</div><p class="dim" style="margin-top:10px">Fika 联机组件在<button type="button" class="lnk" data-act="go" data-go="fika">「联机」页</button>设置。</p></div></section>
  </div>`);
};
ENTER.setup = opts => { if (opts?.method) SU.way = { existing: 'have', manual: 'man', installer: 'inst' }[opts.method] || SU.way; if (!SU.rels.length) loadReleases(); loadRuntimes(); if (!PREP.data) loadPrepCatalog(); if (SU.way === 'have' && !SU.found) findSpt(); };

// ---------------- 设置 ----------------
const SE = { px: null, mi: null, net: null, nb: false, nerr: '', sb: false, toc: 'dir' };
/** 只当服务器的电脑上不玩游戏，没有「画面」 */
const tocNow = () => TOC.filter(([k]) => k !== 'gfx' || !srvOnly());
const TOC = [['dir', '目录'], ['env', 'SPT 环境'], ['upd', '模组更新'], ['bak', '档案备份'], ['gfx', '画面'], ['net', '网络与下载'], ['ai', 'AI'], ['log', '日志与上报'], ['look', '外观']];
on('set-toc', el => { const s = $('#set-' + el.dataset.v); if (s) { SE.toc = el.dataset.v; SE.lock = Date.now(); s.scrollIntoView({ block: 'start', behavior: reduceMotion() ? 'auto' : 'smooth' }); rerender('set'); } });
on('set-dir', async el => {
  const k = el.dataset.k, title = { mainPath: '选择主端（装有 SPT 的游戏目录）', headlessPath: '选择 Fika 端目录' }[k];
  const p = await pickGameDir({ title, start: D.state?.[k] || '' });
  if (p) await saveConfig({ [k]: p }, '路径已保存：' + p);
});
ACT['SEX.disp'] = () => { const v = U.SEX.disp, label = { '': '跟随游戏内设置', fullscreen: '独占全屏', borderless: '无边框窗口化', windowed: '窗口化' }[v]; saveConfig({ displayMode: v }, v ? `显示模式已设为「${label}」，下次启动主端生效` : '显示模式已改为跟随游戏内设置'); };
on('set-snap', async () => {
  SE.sb = true; rerender('set');
  try { const r = await post('/api/prefs/snapshot', {}); log(`画面设置快照已保存（${r.keys} 项）`, 'ok'); toast(`画面设置快照已保存（${r.keys} 项）`); await loadState(); }
  catch (e) { log('保存画面设置失败：' + e.message, 'err'); }
  finally { SE.sb = false; rerender('set'); }
});
const netValues = () => ({ downloadProxy: (SE.px ?? D.state?.downloadProxy ?? '').trim(), githubMirror: (SE.mi ?? D.state?.githubMirror ?? '').trim() });
on('net-in', el => { SE[el.dataset.k] = el.value; });
on('net-test', async () => {
  SE.nb = true; SE.nerr = ''; rerender('set');
  try {
    SE.net = await post('/api/network/test', netValues());
    const bad = (SE.net.results || []).filter(x => !x.ok).map(x => x.name);
    bad.length ? log(`网络测试完成，${bad.length} 项没有连通：${bad.join('、')}`, 'warn') : log(`网络测试完成，${(SE.net.results || []).length} 项全部连通`, 'ok');
  } catch (e) { SE.nerr = e.message; log('网络测试失败：' + e.message, 'err', { quiet: true }); }
  finally { SE.nb = false; rerender('set'); }
});
on('net-save', async () => {
  try { await post('/api/config', netValues()); log('网络设置已保存，新的下载会马上使用', 'ok'); toast('网络设置已保存'); SE.px = SE.mi = null; await loadState(); }
  catch (e) { SE.nerr = e.message; log('保存网络设置失败：' + e.message, 'err'); rerender('set'); }
});
on('log-dir', async () => { try { const r = await post('/api/logs/open-dir', {}); log('已打开日志目录：' + (r.path || ''), 'info'); } catch (e) { log('打开日志目录失败：' + e.message, 'err'); } });
on('look', el => setLook(el.dataset.k, el.dataset.v));
// 档案备份：装、卸服务端模组前自动备份，这里列出并恢复
const BAK = { main: null, headless: null, err: {}, busy: false };
const bakLabel = sideLabel;
async function loadBackups() {
  for (const p of ['main', ...(hasFika() ? ['headless'] : [])]) {
    try { BAK[p] = await api('/api/profile-backups?project=' + p); BAK.err[p] = ''; }
    catch (e) { BAK[p] = null; BAK.err[p] = e.message; }
  }
  rerender('set'); redrawDlgs();
}
const bakRow = p => {
  const b = BAK[p], list = b?.backups || [], last = list[0];
  const info = BAK.err[p] ? `<span class="bad">${esc(BAK.err[p])}</span>`
    : !b ? '读取中…'
    : !b.hasServer ? '这个端没有服务端，没有档案需要备份'
    : !last ? '还没有备份。装、卸服务端模组前会自动备份'
    : `最近一次 ${esc(fmtDate(last.createdAt))}（${esc(last.reason)}），共 <span class="num">${list.length}</span> 份`;
  return `<div class="opt"><div><b>${bakLabel(p)}</b><small>${info}</small></div><button type="button" class="btn sm" data-act="bak-list" data-p="${p}"${attr('disabled', !last)}>恢复…</button><button type="button" class="btn sm gho" data-act="bak-dir" data-p="${p}">打开目录</button></div>`;
};
on('bak-dir', async el => { try { const r = await post('/api/profile-backups/open-dir', { project: el.dataset.p }); log('已打开档案备份目录：' + (r.path || ''), 'info'); } catch (e) { log('打开档案备份目录失败：' + e.message, 'err'); } });
on('bak-list', el => {
  const p = el.dataset.p;
  openDlg({
    cls: 'w', busy: () => BAK.busy,
    render: () => `${dlgHead(`恢复${bakLabel(p)}档案`, '恢复前请先关闭服务端。当前档案会先自动备份一份，恢复错了还能换回来')}<div class="db"><ul class="pan mini">${(BAK[p]?.backups || []).map(b => `<li data-key="${esc(b.id)}"><span class="wrap">${esc(fmtDate(b.createdAt))} · ${esc(b.reason)} · <span class="num">${b.files}</span> 个档案</span><button type="button" class="btn sm" data-act="bak-restore" data-p="${p}" data-id="${esc(b.id)}"${attr('disabled', BAK.busy)}>恢复</button></li>`).join('') || '<li class="dim">没有备份</li>'}</ul></div><footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x" data-af>关闭</button></span></footer>`,
  });
});
on('bak-restore', async el => {
  const p = el.dataset.p, b = (BAK[p]?.backups || []).find(x => x.id === el.dataset.id);
  if (!b || BAK.busy) return;
  if (svBusy()) { toast('先停止服务端，再恢复档案', { k: 'warn' }); return; } // 另一端的在运行也不行：恢复以后两端要一起换
  const ok = await ask({ title: '用这份备份覆盖当前档案？', text: `${fmtDate(b.createdAt)}（${b.reason}）的 ${b.files} 个档案会覆盖${bakLabel(p)}现在的同名档案。`, note: `覆盖前会先把当前档案备份一份。备份里没有的档案文件不会被删除。${hasFika() ? '两端一样的存档，另一端的也会跟着换，换下来的放进「存档」页的回收站。' : ''}`, ok: '恢复', danger: true });
  if (!ok) return;
  BAK.busy = true; redrawDlgs();
  try {
    const r = await post('/api/profile-backups/restore', { project: p, id: b.id });
    log(`已恢复${bakLabel(p)}的 ${r.restored} 个档案${syAlso(r)}${r.safety ? '；恢复前的档案备份在 ' + r.safety : ''}${r.kept?.length ? `；备份里没有的 ${r.kept.length} 个档案保持不变` : ''}${r.bots ? '；Headless 的存档没有改动' : ''}`, 'ok');
    syToast(`已恢复${bakLabel(p)}档案`, r);
    BAK.busy = false; closeDlg(topDlg());
  } catch (e) { log('恢复档案失败：' + e.message, 'err'); }
  finally { BAK.busy = false; await loadBackups(); }
});
on('upd-start', async el => {
  const on = el.getAttribute('aria-checked') !== 'true';
  el.setAttribute('aria-checked', String(on)); // 先滑过去，保存失败时 loadState 会改回来
  await saveConfig({ checkModUpdates: on }, on ? '启动时会检查模组更新' : '启动时不再检查模组更新');
});
R.set = function renderSet() {
  const el = $('#scr-set');
  if (!D.state) return;
  const s = D.state, F = hasFika(), d = { m: detected('main'), f: detected('headless') }, lkd = linkedItems();
  U.SEX = { disp: s.displayMode || '' };
  const net = SE.net, gh = net?.results?.find(x => /github\.com$/.test(x.host || ''));
  const netT = SE.nb ? '<small>正在测试，最长约 15 秒</small>' : SE.nerr ? `<small class="bad">${esc(SE.nerr)}</small>` : net ? `<small>${net.results.map(x => `${esc(x.name)} ${x.ok ? `<span class="ok"><span class="num">${x.ms}</span> ms</span>` : `<span class="bad">${esc(x.error || '连接失败')}</span>`}`).join('，')}${gh && !gh.ok ? '。连不上 GitHub 时大部分 Forge 模组会下载失败，建议填写代理或镜像' : net.results.every(x => x.ok) ? '，可以正常下载' : ''}${net.mode ? `（测试方式：${esc(net.mode)}）` : ''}</small>` : `<small>当前：${!s.downloadProxy ? '跟随系统代理' : /^direct$/i.test(s.downloadProxy) ? '直连' : '代理 ' + esc(s.downloadProxy)}${s.githubMirror ? '，已设置镜像' : ''}</small>`;
  const rt = SU.rt;
  const lookSeg = (k, items) => `<div class="seg" data-ind role="group">${items.map(([v, t]) => `<button type="button" data-act="look" data-k="${k}" data-v="${v}" aria-pressed="${Look[k] === v}">${t}</button>`).join('')}</div>`;
  const cur = d.m?.sptVersion;
  morph(el, `<header class="head"><h1>设置</h1></header>
  <div class="view" id="setView"><div class="set"><nav class="toc" aria-label="设置分区">${tocNow().map(([v, t]) => `<button type="button" data-act="set-toc" data-v="${v}"${SE.toc === v ? ' aria-current="true"' : ''}>${t}</button>`).join('')}</nav><div>
  <section id="set-dir" aria-labelledby="h-dir"><h2 id="h-dir">目录</h2><div class="pan">
  <div class="opt"><div><b>这台电脑用来</b><small>${srvOnly() ? '只管理服务端和 Headless，不出现启动器和游戏' : '不在这台电脑上玩、只给大家开服务器时，选「只当服务器」'}</small></div>${seg([['play', '玩游戏'], ['srv', '只当服务器']], srvOnly() ? 'srv' : 'play', 'role')}</div>
  <div class="opt"><div><b>${sideLabel('main')}</b><small>${!srvOnly() ? '游戏和启动器从这里运行' : hasHl() ? '服务端和 Headless 从这里运行' : '服务端从这里运行'}。${d.m?.sptVersion ? 'SPT <span class="num">' + esc(d.m.sptVersion) + '</span>' : s.mainPath ? '<span class="bad">目录无效</span>' : ''} ${buildTag(d.m)}</small></div><span class="mono wrap">${esc(s.mainPath || '未设置')}</span><button type="button" class="btn sm" ${srvOnly() ? 'data-act="srv-pick"' : 'data-act="set-dir" data-k="mainPath"'}>更改…</button></div>
  ${srvOnly() ? '' : F ? `<div class="opt"><div><b>Fika 端</b><small>运行 Fika 服务端和 Headless。${d.f?.sptVersion ? 'SPT <span class="num">' + esc(d.f.sptVersion) + '</span>' : '<span class="bad">目录无效</span>'} ${buildTag(d.f)}</small></div><span class="mono wrap">${esc(s.headlessPath)}</span><button type="button" class="btn sm" data-act="set-dir" data-k="headlessPath">更改…</button><button type="button" class="btn sm gho" data-act="fk-off"${attr('disabled', FO.wait)}>${hold((FO.wait ? '<span class="spin on"></span>' : '') + '清除', ['清除'], true)}</button></div>`
    : `<div class="opt"><div><b>Fika 端</b><small>可选。不联机，或者 Fika 服务端直接装在主端时，不用设置</small></div><span class="dim">未设置</span><button type="button" class="btn sm" data-act="set-dir" data-k="headlessPath">选择…</button></div>`}</div></section>
  <section id="set-env" aria-labelledby="h-env"><h2 id="h-env">SPT 环境</h2><div class="pan">
  <div class="opt"><div><b>SPT ${cur ? `<span class="num">${esc(cur)}</span>` : '还没有设置'}</b><small>${sptEnvText()}</small></div>${newSpt() ? '<button type="button" class="btn sm" data-act="sg-open">查看新版…</button>' : ''}<button type="button" class="btn sm" data-act="go" data-go="setup">安装或更新…</button></div>
  <div class="opt"><div><b>.NET 运行库</b><small>${srvOnly() ? '服务端需要' : '服务端和启动器需要'}</small></div>${rt ? ['desktop', 'aspnetcore'].map(k => rt[k]?.installed ? `<span class="good" data-key="${k}">${ic('chk')}${k === 'desktop' ? 'Desktop' : 'ASP.NET Core'} <span class="num">${esc(rt[k].version)}</span></span>` : `<span class="warn" data-key="${k}">缺少 ${k === 'desktop' ? 'Desktop' : 'ASP.NET Core'}</span>`).join('') : '<span class="dim" data-key="wait">检查中…</span>'}${rt && !(rt.desktop?.installed && rt.aspnetcore?.installed) ? '<button type="button" class="btn sm" data-act="go" data-go="setup">去安装</button>' : ''}</div></div></section>
  <section id="set-upd" aria-labelledby="h-upd"><h2 id="h-upd">模组更新</h2><div class="pan">
  <div class="opt"><div><b>启动时检查模组更新</b><small>只检查已经关联 Forge 或 GitHub 的模组，<span class="num">6</span> 小时内检查过就不再联网</small></div>${sw(String(s.checkModUpdates !== false), 'upd-start', '启动时检查模组更新')}</div>
  <div class="opt"><div><b>自动更新</b><small>已关联 <span class="num">${lkd.length}</span> 个模组，其中 <span class="num">${lkd.filter(it => it.links.some(l => l.auto)).length}</span> 个检查到新版本后会自动装好</small></div><button type="button" class="btn sm" data-act="up-open" data-tab="ok">管理…</button></div></div></section>
  <section id="set-bak" aria-labelledby="h-bak"><h2 id="h-bak">档案备份</h2><div class="pan">${bakRow('main')}${F ? bakRow('headless') : ''}</div></section>
  ${srvOnly() ? '' : `<section id="set-gfx" aria-labelledby="h-gfx"><h2 id="h-gfx">画面</h2><div class="pan">
  <div class="opt"><div><b>显示模式</b><small>选择后立即写入，下次启动主端生效，优先于快照</small></div>${sel('SEX.disp', [['', '跟随游戏内设置'], ['fullscreen', '独占全屏'], ['borderless', '无边框窗口化'], ['windowed', '窗口化']], s.displayMode || '', '显示模式')}</div>
  <div class="opt"><div><b>画面设置快照</b><small>退出游戏时自动保存画质、音量、语言等设置；${F ? '启动主端前自动恢复，撤销 Headless 端对全屏和分辨率的改动' : '设置了 Fika 端时，启动主端前会自动恢复'}</small></div><span class="dim">${s.prefsSnapshot ? `已保存 <span class="num">${s.prefsSnapshot.keys}</span> 项` : '还没有快照'}</span><button type="button" class="btn sm" data-act="set-snap"${attr('disabled', SE.sb)}>${SE.sb ? '<span class="spin"></span>' : ''}立即保存</button></div></div></section>`}
  <section id="set-net" aria-labelledby="h-net"><h2 id="h-net">网络与下载</h2><div class="pan">
  <div class="opt"><div><b>下载代理</b><small>留空跟随系统；direct 为直连。填加速器的 HTTP 端口，例如 127.0.0.1:7890，不支持 SOCKS</small></div><input type="text" class="fld mono" style="width:320px" placeholder="127.0.0.1:7890" aria-label="下载代理" spellcheck="false" data-bind="SEX.px" data-input="net-in" data-k="px" value="${esc(SE.px ?? s.downloadProxy ?? '')}"></div>
  <div class="opt"><div><b>GitHub 镜像</b><small>第三方提供，只在直连 GitHub 失败后使用。不确定时留空</small></div><input type="text" class="fld mono" style="width:320px" placeholder="https://镜像域名/" aria-label="GitHub 镜像" spellcheck="false" data-bind="SEX.mi" data-input="net-in" data-k="mi" value="${esc(SE.mi ?? s.githubMirror ?? '')}"></div>
  <div class="opt"><div><b>连接测试</b>${netT}</div><button type="button" class="btn sm" data-act="net-test"${attr('disabled', SE.nb)}>${SE.nb ? '<span class="spin"></span>' : ''}${net ? '重新测试' : '测试连接'}</button><button type="button" class="btn sm pri" data-act="net-save">保存</button></div></div></section>
  ${aiSettings()}
  <section id="set-log" aria-labelledby="h-log"><h2 id="h-log">日志与上报</h2><div class="pan"><div class="opt"><div><b>日志文件</b><small>按天保存在本机，平时不会上传</small></div><button type="button" class="btn sm" data-act="log-dir">打开目录</button></div><div class="opt"><div><b>上报问题</b><small>只有点提交时才会发送，会自动去掉用户名、密码和令牌</small></div><button type="button" class="btn sm" data-act="report">填写…</button></div></div></section>
  <section id="set-look" aria-labelledby="h-look"><h2 id="h-look">外观</h2><div class="pan">
  <div class="opt"><div><b>主题</b><small>跟随系统时随 Windows 的深色 / 浅色设置切换</small></div>${lookSeg('theme', [['system', '跟随系统'], ['light', '浅色'], ['dark', '深色']])}</div>
  <div class="opt"><div><b>主题色</b></div><div class="sd" role="group" aria-label="主题色">${[['pine', '松绿', '#2b5c49'], ['cobalt', '钴蓝', '#2f559c'], ['amber', '琥珀', '#7a4d1c'], ['violet', '紫', '#5b4596'], ['graphite', '石墨', '#3f4549']].map(([v, n, h]) => `<button type="button" data-act="look" data-k="accent" data-v="${v}" aria-pressed="${Look.accent === v}" aria-label="${n}" title="${n}"><i style="background:${h}"></i></button>`).join('')}</div></div>
  <div class="opt"><div><b>对比度</b><small>文字或边框看不清时调高</small></div>${lookSeg('contrast', [['standard', '标准'], ['medium', '中等'], ['high', '高']])}</div>
  <div class="opt"><div><b>动画</b><small>弹性动画在停下时有一点回弹；系统开了「减少动画」时都会关闭</small></div>${lookSeg('motion', [['standard', '标准'], ['expressive', '弹性']])}</div>
  <div class="opt"><div><b>导航位置</b><small>Ctrl + B 切换</small></div>${lookSeg('layout', [['side', '侧边'], ['top', '顶部']])}</div></div></section>
  </div></div></div>`);
  const v = $('#setView');
  if (v && !v.dataset.spy) {
    v.dataset.spy = '1';
    v.addEventListener('scroll', () => {
      if (Date.now() - (SE.lock || 0) < 700) return;
      let curS = TOC[0][0];
      for (const [k] of tocNow()) { const s = $('#set-' + k); if (s && s.offsetTop - v.offsetTop - 40 <= v.scrollTop) curS = k; }
      if (v.scrollTop + v.clientHeight >= v.scrollHeight - 4) curS = TOC.at(-1)[0];
      if (curS !== SE.toc) { SE.toc = curS; rerender('set'); }
    });
  }
};
ENTER.set = () => { loadReleasesForTip(); if (!SU.rt) loadRuntimes(); loadBackups(); };

// ---------------- 上报问题 ----------------
const RP_CATS = [['startup', '启动或闪退'], ['mods', '模组'], ['install', '安装 SPT'], ['fika', '联机'], ['download', '下载或网络'], ['localization', '汉化'], ['ui', '其他']];
const RP_GROUPS = { manager: '管理器', main: '主端', headless: 'Fika 端', unity: 'Unity 引擎（较大，一般不需要）' };
const RP = { cat: 'startup', title: '', desc: '', contact: '', items: null, scanErr: '', sel: new Set(), extra: [], unity: false, view: 'form', busy: false, err: '', note: '', code: '', meta: '', tryTitle: false, tryFiles: false, copied: false };
on('report', async el => {
  if (el?.dataset?.cat) RP.cat = el.dataset.cat;
  RP.view = 'form'; RP.err = ''; RP.note = ''; RP.tryTitle = RP.tryFiles = false;
  flushClientLogs();
  const d = openDlg({ cls: 'w', busy: () => RP.busy, render: reportHtml });
  if (RP.items === null || !RP.items.length) {
    try {
      const r = await post('/api/diagnostics/scan', { uiLogLen: uiLogText().length });
      RP.items = r.items || []; RP.sel = new Set(RP.items.filter(x => x.defaultChecked).map(x => x.id)); RP.scanErr = '';
    } catch (e) { RP.items = []; RP.scanErr = e.message; log('扫描诊断文件失败：' + e.message, 'err', { quiet: true }); }
    drawDlg(d);
  }
});
const rpIds = () => [...[...RP.sel].filter(id => RP.items?.some(x => x.id === id)), ...RP.extra.map(x => x.id)];
const rpSize = () => { const ids = new Set(rpIds()); return [...(RP.items || []), ...RP.extra].filter(x => ids.has(x.id)).reduce((s, x) => s + Number(x.cappedSize || x.size || 0), 0); };
function reportHtml() {
  if (RP.view === 'done') return `<div class="done"><span class="big">${ic('chk')}</span><h2>已经收到</h2><p>${esc(RP.meta)}<br>之后要追问或补充，提供下面的编号就行。</p><div class="code"><code>${esc(RP.code)}</code><button type="button" class="btn sm" data-act="rp-copy">${RP.copied ? ic('chk') + '已复制' : '复制'}</button></div><div class="row" style="gap:8px"><button type="button" class="btn gho" data-act="rp-again">再报一个</button><button type="button" class="btn pri" data-act="dlg-x" data-af>完成</button></div></div>`;
  const groups = {};
  for (const x of RP.items || []) (groups[x.group] ||= []).push(x);
  const n = rpIds().length, total = (RP.items || []).length + RP.extra.length;
  const files = RP.items === null ? '<div class="empty"><span class="spin"></span>正在扫描管理器和 SPT 的日志文件…</div>'
    : RP.scanErr ? `<div class="empty" role="alert"><b>扫描失败</b><span>${esc(RP.scanErr)}</span></div>`
    : ['manager', 'main', 'headless', 'unity'].filter(g => groups[g]?.length).map(g => {
      const list = groups[g], on = list.filter(x => RP.sel.has(x.id)).length;
      const rows = list.map(x => `<label class="fi">${tick(RP.sel.has(x.id), 'rp-file', ` data-id="${esc(x.id)}"`, '', { dis: RP.busy })}<span><b>${esc(x.label)}</b><small>${esc([x.mtime, x.note].filter(Boolean).join(' · '))}</small></span><span class="num dim">${x.size ? fmtSize(x.size) : ''}</span></label>`).join('');
      return g === 'unity' ? `<div class="fg"><button type="button" class="more gh" data-act="rp-unity" aria-expanded="${RP.unity}"><span>${RP_GROUPS[g]}</span><span class="num">${on} / ${list.length}</span>${ic('chev')}</button>${fold(RP.unity, rows)}</div>` : `<div class="fg"><div class="gh"><span>${RP_GROUPS[g] || g}</span><span class="num">${on} / ${list.length}</span></div>${rows}</div>`;
    }).join('') + (RP.extra.length ? `<div class="fg"><div class="gh"><span>手动添加</span></div>${RP.extra.map(x => `<div class="fi"><span style="display:grid" class="dim">${ic('file')}</span><span><b>${esc(x.label)}</b>${x.note ? `<small>${esc(x.note)}</small>` : ''}</span><span class="num dim">${fmtSize(x.size)}</span><button type="button" class="icb bare" data-act="rp-x" data-id="${esc(x.id)}" aria-label="移除 ${esc(x.label)}">${ic('x')}</button></div>`).join('')}</div>` : '') || '<div class="empty">没有发现日志文件，可以手动添加</div>';
  const noTitle = RP.tryTitle && !RP.title.trim(), noFiles = RP.tryFiles && !n;
  return `<header class="dh"><div><h2>上报问题</h2><p>只有点「提交」才会发送。平时不收集、不上传任何数据。</p></div><button type="button" class="icb bare" data-act="dlg-x" aria-label="关闭" title="关闭（Esc）"${attr('disabled', RP.busy)}>${ic('x')}</button></header>
  <div class="rpb"${RP.busy ? ' inert' : ''}><div class="rpl">
  <div class="fl"><span>哪方面的问题</span><div class="row" style="gap:6px">${RP_CATS.map(([v, t]) => `<button type="button" class="chip" data-act="rp-cat" data-v="${v}" aria-pressed="${RP.cat === v}">${lb(t)}</button>`).join('')}</div></div>
  <label class="fl"><span>遇到了什么问题<span class="end num">${RP.title.length} / 120</span></span><input type="text" class="fld${noTitle ? ' no' : ''}" data-af maxlength="120" placeholder="一句话说明，例如：一键启动后服务端闪退" data-bind="RPX.title" data-input="rp-in" data-k="title" value="${esc(RP.title)}">${noTitle ? '<span class="bad" role="alert">先用一句话说明遇到的问题</span>' : ''}</label>
  <label class="fl"><span>怎样会出现<span class="end">选填</span></span><textarea class="fld" rows="5" placeholder="出问题前做了什么？有没有看到错误提示？" data-bind="RPX.desc" data-input="rp-in" data-k="desc">${esc(RP.desc)}</textarea></label>
  <label class="fl"><span>怎么联系你<span class="end">选填</span></span><input type="text" class="fld" maxlength="80" placeholder="QQ、邮箱或 GitHub，不填就是匿名" data-bind="RPX.contact" data-input="rp-in" data-k="contact" value="${esc(RP.contact)}"></label>
  </div><div class="rpr">
  <div class="cap"><span>附带的日志</span><span class="end row" style="gap:2px"><button type="button" class="btn gho xs" data-act="rp-pick" data-v="core">推荐</button><button type="button" class="btn gho xs" data-act="rp-pick" data-v="all">全选</button><button type="button" class="btn gho xs" data-act="rp-pick" data-v="none">全不选</button></span></div>
  <div class="fls">${files}</div>
  <div class="row" style="justify-content:space-between"><span>${noFiles ? '<span class="bad" role="alert">至少选一个日志文件。</span>' : `<span class="dim">${n} / ${total} 个文件，约 ${fmtSize(rpSize())}</span>`}</span><button type="button" class="btn sm" data-act="rp-add">${ic('plus')}添加文件…</button></div>
  <p class="dim" style="font-size:12px">会自动去掉 Windows 用户名、代理密码和令牌。存档、账号凭据和证书不会包含在内。</p>
  </div></div>
  ${RP.err ? `<div class="note bad" role="alert" style="margin:0 24px 14px">${ic('warn')}<div><b>没有传上去</b><p>${esc(RP.err)}。填写的内容都还在，可以稍后再试，或者导出到本地直接发给开发者。</p></div></div>` : ''}
  ${RP.note ? `<div class="note info" role="status" style="margin:0 24px 14px">${ic('info')}<div><p>${esc(RP.note)}</p></div></div>` : ''}
  <footer class="df"><button type="button" class="btn gho" data-act="log-dir"${attr('disabled', RP.busy)}>${ic('folder')}日志目录</button><button type="button" class="btn gho" data-act="rp-export"${attr('disabled', RP.busy)}>导出到本地</button><span class="end">${RP.busy ? `<span class="row dim" style="gap:8px"><span class="spin"></span>${esc(RP.busy)}</span>` : ''}<button type="button" class="btn" data-act="dlg-x"${attr('disabled', !!RP.busy)}>取消</button><button type="button" class="btn pri" data-act="rp-send"${attr('disabled', !!RP.busy)}>${ic('upload')}提交</button></span></footer>`;
}
const rpDraw = () => { const d = DLG.find(x => x.render === reportHtml); if (d) drawDlg(d); };
on('rp-cat', el => { RP.cat = el.dataset.v; rpDraw(); });
on('rp-in', el => { RP[el.dataset.k] = el.value; if (el.dataset.k === 'title') { const c = el.closest('.fl')?.querySelector('.end'); if (c) c.textContent = `${el.value.length} / 120`; if (RP.tryTitle && el.value.trim()) { RP.tryTitle = false; rpDraw(); } } });
on('rp-file', el => { el.checked ? RP.sel.add(el.dataset.id) : RP.sel.delete(el.dataset.id); RP.tryFiles = false; rpDraw(); });
on('rp-unity', () => { RP.unity = !RP.unity; rpDraw(); });
on('rp-pick', el => { const v = el.dataset.v; RP.sel = new Set((RP.items || []).filter(x => v === 'all' || (v === 'core' && x.defaultChecked)).map(x => x.id)); rpDraw(); });
on('rp-x', el => { RP.extra = RP.extra.filter(x => x.id !== el.dataset.id); rpDraw(); });
on('rp-add', async () => {
  try {
    const r = await post('/api/diagnostics/pick-files', {});
    if (r.items?.length) RP.extra.push(...r.items);
    RP.note = r.skipped?.length ? '跳过了这些文件：' + r.skipped.join('、') : '';
    rpDraw();
  } catch (e) { RP.err = '添加文件失败：' + e.message; log('添加日志文件失败：' + e.message, 'err', { quiet: true }); rpDraw(); }
});
const rpPayload = () => ({ category: RP.cat, title: RP.title.trim(), description: RP.desc.trim(), contact: RP.contact.trim(), selectedIds: rpIds(), uiLog: uiLogText() });
on('rp-export', async () => {
  if (RP.busy) return;
  const p = rpPayload();
  if (!p.selectedIds.length) { RP.tryFiles = true; rpDraw(); return; }
  RP.busy = '正在打包'; RP.err = ''; RP.note = ''; rpDraw();
  try { const r = await post('/api/diagnostics/export', p); if (r.path) { RP.note = `已导出本地诊断包（${r.fileCount} 个文件，${fmtSize(r.size)}）：${r.path}`; log('诊断包已导出到本地：' + r.path, 'ok'); } }
  catch (e) { RP.err = '导出失败：' + e.message; log('导出诊断包失败：' + e.message, 'err', { quiet: true }); }
  finally { RP.busy = false; rpDraw(); }
});
on('rp-send', async () => {
  if (RP.busy) return;
  const p = rpPayload();
  RP.tryTitle = !p.title; RP.tryFiles = !p.selectedIds.length;
  if (RP.tryTitle || RP.tryFiles) { rpDraw(); if (RP.tryTitle) topDlg()?.box.querySelector('[data-k="title"]')?.focus(); return; }
  RP.busy = '正在脱敏打包并上传'; RP.err = ''; RP.note = ''; rpDraw();
  try {
    const r = await post('/api/diagnostics/upload', p);
    RP.code = r.reportId || ''; RP.meta = `上传了 ${r.fileCount} 个文件（${fmtSize(r.size)}），已经去掉个人信息。`; RP.view = 'done'; RP.copied = false;
    log('问题日志已上报，回执编号：' + RP.code, 'ok');
  } catch (e) { RP.err = e.message; log('上传问题日志失败：' + e.message, 'err', { quiet: true }); }
  finally { RP.busy = false; rpDraw(); }
});
on('rp-copy', async () => { try { await navigator.clipboard.writeText(RP.code); RP.copied = true; rpDraw(); } catch { /* 剪贴板不可用 */ } });
on('rp-again', () => { RP.title = ''; RP.desc = ''; RP.extra = []; RP.view = 'form'; RP.err = ''; RP.note = ''; rpDraw(); });
