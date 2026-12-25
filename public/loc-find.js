'use strict';
/*
 * 模组汉化（二）：查找现成的中文、给某个模组导入汉化、装好的汉化插件。
 * 状态都在 loc.js 的 LZ 里：look 正在查找，S 查找窗口，M 导入窗口。判断都在后端，这里只负责展示和确认。
 */
const LZ_SRC = { local: '本机文件', forge: 'Forge 页面', github: 'GitHub 仓库', web: '论坛和网页' };
/** 带程序文件的汉化，游戏开着时不能动 */
const lzLocked = () => { if (!anyRunning()) return false; toast('程序正在运行，先停止再改动模组文件', { k: 'warn', act: '停止全部', run: () => control('all', 'stop') }); return true; };
/** 查找用的模型，和翻译用同一个 */
const lzAi = () => aiReady() ? aiFind(AI.cfg.translate) || aiChatModel() : null;
/** 能查到哪一步：web 模型能上网搜索，ai 只看 Forge 和 GitHub，key 没有接入 AI，只按关键词 */
const lzMode = () => { const x = lzAi(); return !x ? 'key' : x.p.format === 'openai' ? 'ai' : 'web'; };
/** 还没有中文，值得去查的 */
const lzWant = x => /cfg|none|part|new/.test(x.st) || (!!x.key && !x.plug && x.st !== 'run');
const lzWhen = v => { const t = fmtDate(v).split(' '); return !t[1] ? '' : new Date(v).toDateString() === new Date().toDateString() ? `今天 ${t[1]}` : `${fmtDay(v)} ${t[1]}`; };

/** 查找的结果，整理成给人看的。没有查过时是 null */
function lzHit(m, x = lzState(m)) {
  const p = lzMain(m), f = LZ.bad[p.guid] || p.find;
  if (!f) return null;
  const linked = !!m.it?.link, left = f.until ? Math.ceil((f.until - Date.now()) / 60000) : 0, fail = f.kind === 'fail';
  return {
    k: f.kind, at: lzWhen(f.at), url: f.url || '', since: f.since || '', proofs: f.proofs || [], lim: !!f.until,
    // 关联好以后，不用再提示去关联
    link: fail && !!f.unlinked && !linked, retry: fail && !(f.unlinked && !linked), web: f.kind === 'pack' && !x.plug,
    t: { own: '自带中文', new: f.since ? `${f.since} 起自带中文` : '新版自带中文', pack: '有社区汉化', none: '没查到', fail: '没查成' }[f.kind] || '',
    d: f.unlinked && linked ? '已经关联了来源，可以再查一次' : f.until ? `${f.text}，${left > 0 ? `约 ${left} 分钟后恢复` : '现在可以再查'}` : f.kind === 'pack' ? [f.title, x.plug ? '已经装上了' : f.text].filter(Boolean).join('，') : f.text,
  };
}
const lzMark = h => h.k === 'own' ? `<b class="good">${ic('chk')}${esc(h.t)}</b>` : /new|pack/.test(h.k) ? `<b class="upd">${esc(h.t)}</b>` : h.k === 'fail' ? `<b class="flag">${ic('warn')}${esc(h.t)}</b>` : `<b>${esc(h.t)}</b>`;
const lzUpText = h => h.since ? `更新到 ${esc(h.since)}…` : '更新…';

// ---------------- 右侧详情里的两块 ----------------
/** 装好的汉化插件，或者替换了本体的汉化版 */
function lzPlugCard(m, x) {
  const p = x.plug;
  if (!p) return '';
  const id = ` data-id="${esc(m.id)}"`, wait = LZ.plugTo?.id === m.id, on = wait ? LZ.plugTo.on : p.on, name = [p.name, p.version].filter(Boolean).join(' ');
  const d = p.swap ? `${m.name} 更新后会失效，要换新的汉化版` : on ? `${x.win || '模组里的文字'}已经是中文` : '已停用，显示英文';
  return `<div class="ub"><div><b>${esc(name)}</b><small>${esc(d)}</small></div>${p.swap ? '' : sw(String(on), 'lz-plug-sw', `启用 ${name}`, id, { wait, dis: !!LZ.busy, title: on ? '点一下停用，重启游戏后生效' : '点一下启用，重启游戏后生效' })}<div class="lzx"><span>${p.seen ? '不是用管理器装的' : '来自社区汉化'}</span><button type="button" class="btn sm" data-act="lz-plug-x"${id}${attr('disabled', !!LZ.busy)}>${p.swap ? '换回原版…' : '卸载…'}</button></div></div>`;
}
/** 现成的中文：查过没有、查到什么、下一步做什么 */
function lzFindCard(m, x, e) {
  const L = LZ.look?.end === e ? LZ.look : null, i = L ? L.ids.indexOf(m.id) : -1, run = !!L && L.cur === m.id, wait = !!L && !run && i > L.n, busy = run || wait;
  const h = busy ? null : lzHit(m, x), own = x.st === 'self', id = ` data-id="${esc(m.id)}"`, web = lzMode() === 'web';
  const steps = Object.values(LZ_SRC).map((n, k) => {
    const skip = k === 3 && !web;
    return `<li><i>${run && !skip && L.i === k ? '<span class="spin"></span>' : run && !skip && L.i > k ? ic('chk') : ''}</i><span>${n}</span>${skip ? '<span class="dim">没有联网搜索，跳过</span>' : ''}</li>`;
  }).join('');
  const acts = !h ? '' : [
    h.k === 'new' ? `<button type="button" class="btn sm pri" data-act="lz-up"${id}>${lzUpText(h)}</button>` : '',
    h.web && h.url ? `<button type="button" class="btn sm pri" data-act="ext" data-url="${esc(h.url)}">${ic('ext')}打开网页</button><span class="dim">下载后点「导入汉化…」</span>` : '',
    h.link && m.it ? `<button type="button" class="btn sm" data-act="lz-link"${id}>关联来源…</button>` : '',
    h.retry ? `<button type="button" class="btn sm" data-act="lz-look"${id}${attr('disabled', !!LZ.look)}>重试</button>` : '',
  ].join('');
  return `<section class="lzw" aria-label="现成的中文"><div class="sec"><h2 style="font-size:14px">现成的中文</h2><span class="dim end">${busy ? '' : h ? `${h.at} 查过` : own ? '' : '还没查过'}</span></div>
  ${x.key ? `<p class="lzk">${ic('warn')}<span><b>${esc(x.win)}还是英文</b>文字写在程序里，AI 译不了，要装社区做的汉化。</span></p>` : ''}
  <div class="row" style="gap:6px">${!own || h || busy ? `<button type="button" class="btn" data-act="lz-look"${id}${attr('disabled', !!LZ.look)}>${hold(h ? '重新查找' : '查找', ['重新查找'])}</button>` : ''}<button type="button" class="btn" data-act="lz-imp"${id}>导入汉化…</button>${busy ? `<button type="button" class="btn gho" data-act="lz-halt"${attr('disabled', L.stop)}>${L.stop ? '正在停止' : '停止'}</button>` : ''}</div>
  ${busy ? `<ul class="lzs" role="status">${steps}</ul>` : h ? `<div class="lzb"><div>${lzMark(h)}<p>${esc(h.d)}</p></div>${acts ? `<div class="row" style="gap:6px">${acts}</div>` : ''}${h.proofs.length ? `<button type="button" class="more" data-act="lz-ev" aria-expanded="${LZ.ev}">查了哪些地方${ic('chev')}</button>${fold(LZ.ev, `<ul class="lzs ev">${h.proofs.map(p => `<li><i>${p.mark === 'yes' ? `<span class="good">${ic('chk')}</span>` : p.mark === 'no' ? '<span class="dim">–</span>' : `<span class="flag">${ic('warn')}</span>`}</i><span><b>${LZ_SRC[p.from] || ''}</b>${esc(p.text)}</span></li>`).join('')}</ul>`)}` : ''}</div>`
    : `<p class="dim">${own ? '已经有中文了，不用再找。想换成别的译法，可以自己导入。' : '先查一下模组是不是自带中文、有没有人做过汉化，再决定要不要翻译。'}</p>`}</section>`;
}
on('lz-ev', () => { LZ.ev = !LZ.ev; rerender('lang'); });
on('lz-look', el => lzLook([el.dataset.id], lzEnd(), { one: true }));
on('lz-halt', () => lzHalt());
on('lz-up', el => { const id = lzMod(el.dataset.id, LZ.S?.end)?.it?.link?.id, r = id && rowOf(id); openUpdates(r?.kind === 'ask' ? 'ask' : 'new'); });
on('lz-link', el => { const it = lzMod(el.dataset.id, LZ.S?.end)?.it; if (it) openLink(it); });

on('lz-plug-sw', async el => {
  const e = lzEnd(), m = lzMod(el.dataset.id, e), p = m && lzState(m).plug;
  if (!p || LZ.busy || lzLocked()) return;
  LZ.busy = 'patch'; LZ.plugTo = { id: m.id, on: !p.on }; rerender('lang');
  try {
    await post('/api/mod-loc/patch/toggle', { project: e, guid: lzPlugGuid(m), on: !p.on });
    log(`[${sideLabel(e)}] 已${p.on ? '停用' : '启用'} ${p.name}`, 'ok'); toast(`已${p.on ? '停用' : '启用'} ${p.name}，重启游戏后生效`);
  } catch (x) { log(`${p.on ? '停用' : '启用'} ${p.name} 失败：${x.message}`, 'err'); }
  finally { await loadLoc(e); LZ.busy = ''; LZ.plugTo = null; rerender('lang'); refreshMods(); }
});
const lzPlugGuid = m => (m.parts.find(p => p.plug) || lzMain(m)).guid;
on('lz-plug-x', async el => {
  const e = lzEnd(), m = lzMod(el.dataset.id, e), x = m && lzState(m), p = x?.plug;
  if (!p || LZ.busy || lzLocked()) return;
  const what = p.swap ? `换回原版 ${m.name}` : `卸载 ${p.name}`;
  if (!await ask(p.swap ? { title: what, text: '从安装时的备份恢复原来的文件，你的设置不受影响。', ok: '换回原版' } : { title: what, text: `${x.win || '模组里的文字'}会恢复成英文，${m.name} 和 F12 译文不受影响。`, ok: '卸载', danger: true })) return;
  if (LZ.busy) return;
  LZ.busy = 'patch'; rerender('lang');
  try {
    const r = await post('/api/mod-loc/patch/remove', { project: e, guid: lzPlugGuid(m), label: p.name });
    log(`[${sideLabel(e)}] 已${what}`, 'ok');
    toast(`已${what}，重启游戏后生效`, { act: '撤销', run: () => lzUndoFiles(e, r.id, what, r.redo) });
  } catch (y) { log(`${what} 失败：${y.message}`, 'err'); }
  finally { LZ.busy = ''; await lzReread(e); }
});
/** 模组文件变了，汉化情况、安装记录和模组列表都要重读 */
const lzReread = e => Promise.all([loadLoc(e), loadLang(), refreshMods()]);
/** 撤销带程序文件的那几种。redo：撤销「换回原版」就是把汉化版再装回去 */
async function lzUndoFiles(e, id, what, redo) {
  if (lzLocked()) return;
  try { await post(`/api/community-language/${redo ? 'redo' : 'restore'}`, { project: e, id }); log(`[${sideLabel(e)}] 已撤销：${what}`, 'ok'); }
  catch (x) { log('撤销失败：' + x.message, 'err'); }
  await lzReread(e);
}

// ---------------- 查找 ----------------
/** 逐个查：本机文件、Forge、GitHub、网上。关掉窗口也会继续，查到的由后端存下来 */
async function lzLook(ids, e = lzEnd(), o = {}) {
  if (LZ.look) return;
  const list = ids.map(id => lzMod(id, e)).filter(Boolean);
  if (!list.length) return;
  const L = LZ.look = { end: e, ids: list.map(m => m.id), cur: list[0].id, i: 0, n: 0, one: !!o.one, stop: false, run: '' }, x = lzAi(), many = list.length > 1;
  const ease = () => { if (LZ.S) soft('dlg'); else if (U.page === 'lang') soft('side'); };
  if (!o.quiet) LZ.ck.clear();
  ease(); rerender('lang', 'loc');
  log(many ? `正在查找 ${list.length} 个模组有没有现成的中文` : `正在查找 ${list[0].name} 有没有现成的中文`);
  for (const m of list) {
    if (L.stop) break;
    const guid = lzMain(m).guid;
    Object.assign(L, { cur: m.id, i: 0, run: 'lf' + Math.random().toString(36).slice(2) }); rerender('lang', 'loc');
    let r;
    try {
      r = await modLocFind({ project: e, guid, runId: L.run, provider: x?.p.id || '', model: x?.m.id || '' }, ev => { if (LZ.look === L && L.cur === m.id && ev.step > L.i) { L.i = ev.step; rerender('lang', 'loc'); } });
      delete LZ.bad[guid];
      const now = LZ.data[e]?.items.find(p => p.guid === guid); if (now) now.find = r;
    } catch (y) {
      if (L.stop) break;
      LZ.bad[guid] = { kind: 'fail', text: y.message, at: new Date().toISOString(), proofs: [] };
      log(`查找 ${m.name} 的中文失败：${y.message}`, 'warn');
    }
    L.n++; rerender('lang', 'loc');
  }
  const done = L.ids.slice(0, L.n), got = done.map(id => lzMod(id, e)).filter(Boolean).map(m => lzHit(m)).filter(Boolean), hits = got.filter(h => /own|new|pack/.test(h.k)).length;
  if (L.stop) log(`已停止查找${done.length ? `，查到的 ${done.length} 个会保留` : ''}`, 'warn');
  const text = many ? `查完 ${done.length} 个模组，${hits ? `${hits} 个有现成的中文` : '都没有查到现成的中文'}` : `${list[0].name}：${got[0]?.t || '没查成'}`;
  if (!L.stop) log(text, got.some(h => h.k === 'fail') ? 'warn' : 'ok');
  const win = LZ.S, here = L.one && !win && U.page === 'lang' && LZ.tab === 'mods' && LZ.sel === L.ids[0] && lzEnd() === e;
  ease(); LZ.look = null;
  if (win) Object.assign(win, L.stop && !done.length ? { done: null, on: new Set(L.ids) } : { done });
  rerender('lang', 'loc');
  if (!win && !here && !L.stop && !o.quiet) toast(text, { act: '查看', ms: 9000, run: () => L.one ? lzGoto(L.ids[0], e) : lzFind(null, e, done) });
  return { done, stopped: L.stop };
}
function lzHalt() { const L = LZ.look; if (!L || L.stop) return; L.stop = true; post('/api/mod-loc/find/stop', { runId: L.run }).catch(() => {}); rerender('lang', 'loc'); }
/** 打开汉化页，选中这个模组 */
function lzGoto(id, e) { LT.to = e; Object.assign(LZ, { tab: 'mods', sel: id, f: 'all', q: '', tag: '' }); if (U.page === 'lang') { soft('list'); rerender('lang'); } else go('lang'); }

/** 查找窗口：选择 → 进行中 → 结果。ids 有内容时只勾这几个，没有就勾上还没有中文、也没查过的 */
function lzFind(ids, e = lzEnd(), done = null) {
  if (LZ.S) return;
  const need = lzMods(e).filter(m => lzWant(lzState(m)));
  const S = LZ.S = { end: LZ.look && !LZ.look.one ? LZ.look.end : e, only: ids?.some(id => !need.some(m => m.id === id)) ? 'all' : 'need', on: new Set(ids || need.filter(m => !lzHit(m)).map(m => m.id)), done };
  S.d = openDlg({ cls: 'w fix lzd', render: lzFindHtml, onClose: () => { LZ.S = null; } });
}
function lzSView() {
  const S = LZ.S, L = LZ.look, ph = L && !L.one ? 'run' : S.done ? 'done' : 'pick', e = ph === 'run' ? L.end : S.end, all = lzMods(e).map(m => ({ m, x: lzState(m) }));
  const pool = ph === 'pick' ? all : (ph === 'run' ? L.ids : S.done).map(id => all.find(r => r.m.id === id)).filter(Boolean), need = pool.filter(r => lzWant(r.x)), rows = ph === 'pick' && S.only === 'need' ? need : pool;
  return { ph, e, pool, need, rows, on: ph === 'pick' ? rows.filter(r => S.on.has(r.m.id)) : [] };
}
/** 查完以后：没查成、可以重试的；没查到、还能翻译的 */
const lzAgain = rows => rows.filter(r => lzHit(r.m, r.x)?.retry), lzNone = rows => rows.filter(r => lzHit(r.m, r.x)?.k === 'none' && /none|part/.test(r.x.st));
function lzFindHtml() {
  const S = LZ.S, L = LZ.look, { ph, pool, need, rows, on } = lzSView(), mode = lzMode();
  const [t, sub] = ph === 'run' ? ['正在查找', '可以关掉这个窗口，查找会继续。'] : ph === 'done' ? ['查完了', '没查到不等于没有，过一阵可以再查。'] : ['查找现成的中文', '看模组是不是自带中文、新版有没有加入中文，或者有没有人做过汉化。'];
  const all = on.length > 0 && on.length === rows.length, again = ph === 'done' ? lzAgain(rows) : [], left = ph === 'done' && aiReady() && !LZ.run ? lzNone(rows) : [], why = again.length ? lzHit(again[0].m, again[0].x) : null;
  const line = ({ m, x }) => {
    const h = lzHit(m, x), id = ` data-id="${esc(m.id)}"`, i = ph === 'run' ? L.ids.indexOf(m.id) : -1, cur = ph === 'run' && i === L.n, got = ph === 'done' || (ph === 'run' && i < L.n);
    const mid = ph === 'pick' ? `<span class="dim">${h ? `${h.at} 查过，${esc(h.t)}` : '还没查过'}</span>` : cur ? `<span class="lk"><span class="spin"></span>正在看 ${Object.values(LZ_SRC)[L.i]}</span>` : got && h ? `${lzMark(h)}<small>${esc(h.d)}</small>` : '<span class="dim">排队中</span>';
    const act = ph !== 'done' || !h ? '' : h.k === 'new' ? `<button type="button" class="btn sm" data-act="lz-up"${id}>${lzUpText(h)}</button>`
      : h.web ? `${h.url ? `<button type="button" class="btn sm" data-act="ext" data-url="${esc(h.url)}" aria-label="在浏览器打开 ${esc(m.name)} 的汉化网页">${ic('ext')}打开网页</button>` : ''}<button type="button" class="btn sm" data-act="lz-imp"${id} aria-label="给 ${esc(m.name)} 导入汉化">导入…</button>`
      : h.link && m.it ? `<button type="button" class="btn sm" data-act="lz-link"${id}>关联来源…</button>` : '';
    return `<div class="lzr f" data-key="${esc(m.id)}"><label>${ph === 'pick' ? tick(S.on.has(m.id), 'lz-stk', id, '选择 ' + m.name) : ''}<b title="${esc(m.name)}">${esc(m.name)}</b><span class="num dim">${esc(m.version)}</span></label><div class="lzt2">${mid}</div><span class="us">${act}</span></div>`;
  };
  const N = k => rows.filter(r => lzHit(r.m, r.x)?.k === k).length;
  const foot = ph === 'run' ? (L.stop ? '正在停止' : `${L.n} / ${L.ids.length} 个模组`) : ph === 'done' ? [['own', '个自带中文'], ['new', '个新版才有'], ['pack', '个有社区汉化'], ['none', '个没查到'], ['fail', '个没查成']].map(([k, w]) => [N(k), w]).filter(([n]) => n).map(([n, w]) => `${n} ${w}`).join('，') : on.length ? `已选 ${on.length} 个，只发送模组名、作者和公开资料` : '没有选择';
  const btns = ph === 'pick' ? `<button type="button" class="btn" data-act="dlg-x">取消</button><button type="button" class="btn pri" data-act="lz-sgo" data-af${attr('disabled', !on.length || !!L)}>${ic('search')}开始查找</button>`
    : ph === 'run' ? `<button type="button" class="btn" data-act="lz-halt"${attr('disabled', L.stop)}>${ic('stop')}停止</button><button type="button" class="btn" data-act="dlg-x" data-af>在后台继续</button>`
    : `<button type="button" class="btn" data-act="dlg-x" data-af>关闭</button>${again.length ? `<button type="button" class="btn" data-act="lz-sagain"${attr('disabled', !!L)}>重试 ${again.length} 个</button>` : ''}${left.length ? `<button type="button" class="btn pri" data-act="lz-str">${ic('spark')}翻译没查到的 ${left.length} 个…</button>` : ''}`;
  return `${dlgHead(t, sub)}<div class="db" style="gap:12px">
  ${ph === 'pick' ? `<div class="row">${seg([['need', '还缺中文的', need.length], ['all', '全部', pool.length]], S.only, 'lz-sonly')}${mode === 'key' ? '' : `<span class="dim push" title="${mode === 'web' ? '由你接入的模型去搜索，可能会多用一些额度' : '这个接口格式没有自带的联网搜索，查不到论坛里的汉化'}">使用 ${esc(lzAi().m.name)}，${mode === 'web' ? '会上网搜索' : '只查 Forge 和 GitHub'} <button type="button" class="lnk" data-act="lz-ai">更改</button></span>`}</div>` : ''}
  ${ph === 'pick' && mode === 'key' ? `<div class="note info">${ic('info')}<div><b>没有接入 AI，只按关键词查 Forge 和 GitHub</b><p>接入能上网搜索的模型后，还能查到论坛里的社区汉化。</p></div><button type="button" class="btn sm" data-act="lz-ai">去设置</button></div>` : ''}
  ${why ? `<div class="note bad" role="alert">${ic('warn')}<div><b>有几个没查成</b><p>${esc(why.d)}。已经查到的会保留。</p></div></div>` : ''}
  <div class="pan lzl">${rows.length ? `<div class="lzh">${ph === 'pick' ? `<label class="lbl">${tick(all, 'lz-stka', '', '全选', { mixed: !all && on.length > 0 })}模组</label>` : '<span>模组</span>'}</div>${rows.map(line).join('')}` : `<div class="empty"><b>${pool.length ? '都已经有中文了' : '没有可以查找的模组'}</b>${pool.length ? '<p>想再查一遍，可以切换到「全部」。</p>' : ''}</div>`}</div></div>
  <footer class="df"><span class="row dim" role="status" style="gap:8px">${ph === 'run' ? '<span class="spin"></span>' : ''}${foot}</span><span class="end">${btns}</span></footer>`;
}
on('lz-find', () => lzFind());
on('lz-sonly', el => { LZ.S.only = el.dataset.v; soft('dlg'); rerender('loc'); });
on('lz-stk', el => { el.checked ? LZ.S.on.add(el.dataset.id) : LZ.S.on.delete(el.dataset.id); rerender('loc'); });
on('lz-stka', el => { for (const { m } of lzSView().rows) el.checked ? LZ.S.on.add(m.id) : LZ.S.on.delete(m.id); rerender('loc'); });
on('lz-sgo', () => { const { on: list, e } = lzSView(); return lzLook(list.map(r => r.m.id), e); });
on('lz-sagain', () => { const { rows, e } = lzSView(); return lzLook(lzAgain(rows).map(r => r.m.id), e); });
on('lz-str', () => { const { rows, e } = lzSView(), ids = lzNone(rows).map(r => r.m.id), T = LZ.T; closeDlg(LZ.S.d); if (T) { T.on = new Set(ids); T.only = 'need'; soft('dlg'); rerender('loc'); } else lzPick(ids, { end: e }); });

// ---------------- 给某个模组导入汉化 ----------------
/** 导入窗口。选好文件先看清楚是什么，点安装才会改动游戏目录。o：{ end, url, r 已经读过的结果, add 从「添加汉化」页来的 } */
function lzImp(id, o = {}) {
  const e = o.end || LZ.S?.end || lzEnd();
  if (LZ.M || !lzMod(id, e)) return;
  const M = LZ.M = { id, end: e, url: o.url || '', r: o.r || null, ld: false, ok: false, busy: false, err: '', add: !!o.add, req: 0 };
  M.d = openDlg({ cls: 'w fix lzd', render: lzImpHtml, busy: () => M.busy, onClose: () => { M.req++; if (LZ.M === M) LZ.M = null; } });
}
/** 读取并判断是哪一种。token 有值时是换个模组再看同一个文件，不用重新下载 */
async function lzImpRead(src, token = '') {
  const M = LZ.M, m = lzMod(M.id, M.end), n = ++M.req;
  if (!m || (!src && !token)) return;
  if (src) M.url = src;
  Object.assign(M, { ld: true, err: '', ok: false }); soft('dlg'); rerender('loc');
  try {
    const read = (guid, more) => post('/api/mod-loc/read', { project: M.end, guid, source: M.url, ...more });
    let r = await read(lzMain(m).guid, token && { token });
    // 一个模组带好几个插件时，译文可能是给另外那个插件的
    if (r.kind === 'other' && m.parts.some(p => p.guid.toLowerCase() === r.guid.toLowerCase())) r = await read(r.guid, { token: r.token });
    if (n !== M.req) return;
    M.r = r;
  } catch (x) { if (n !== M.req) return; M.r = null; M.err = x.message; log('读取汉化文件失败：' + x.message, 'warn'); }
  M.ld = false; soft('dlg'); rerender('loc');
}
const lzFileName = u => String(u || '').split(/[?#]/)[0].split(/[\\/]/).filter(Boolean).pop() || '';
function lzImpHtml() {
  const M = LZ.M, m = lzMod(M.id, M.end), x = m && lzState(m), r = M.r, k = M.ld ? 'busy' : M.err ? 'err' : r?.kind || '', E = sideLabel(M.end), name = esc(m?.name || ''), run = anyRunning();
  const mid = (t, d, more = '') => `<div class="pan lzm mid"><b>${t}</b><p class="dim">${d}</p>${more}</div>`;
  const files = list => list.map(f => `<tr><th scope="row">${f.add ? '新增' : '替换'} ${esc(f.name)}</th><td class="mono dim wr">${esc(f.path)}</td></tr>`).join('');
  let res = '';
  if (k === 'busy') res = `<div class="pan lzm mid" role="status"><span class="spin"></span><span>正在读取 ${esc(lzFileName(M.url))}</span></div>`;
  else if (k === 'err') res = mid('没有读出来', esc(M.err));
  else if (k === 'text') {
    const miss = r.n - r.hit;
    res = `<div class="lzt3"><b>F12 译文，给 ${name} 用</b>${r.cfg ? `<p>对上 <span class="num">${r.hit} / ${r.n}</span> 条${miss ? `，另外 <span class="num">${miss}</span> 条文件里没有` : ''}。</p>` : '<p>这个模组还没有设置文件，进一次游戏后才能核对。现在也能先装上。</p>'}${r.keep ? '<p>已有的 AI 译文会保留。两边都有的用这一份，这里没有的继续用 AI 译文。</p>' : ''}${r.others ? `<p>文件里还有给其他模组的译文，这次只装 ${name} 的。想一起装，到「添加汉化」里装整包。</p>` : ''}<p class="mono dim">${esc(r.file.replace(/\//g, '\\'))}</p></div>
    ${r.cfg && !r.hit ? `<div class="note">${ic('warn')}<div><b>一条都没有对上</b><p>可能是给旧版本做的，装上以后看不到效果。</p></div></div>` : ''}
    ${r.rows.length ? `<div class="pan lzl"><div class="lzh two"><span>原文</span><span>中文</span></div>${r.rows.map((i, n) => `<div class="lzi" data-key="${n}"><div><span>${esc(i.a)}</span>${i.da ? `<small>${esc(i.da)}</small>` : ''}</div><div class="lzz">${i.ok ? `<div>${esc(i.z || i.a)}${i.dz ? `<small>${esc(i.dz)}</small>` : ''}</div>` : '<div class="dim">文件里没有</div>'}</div></div>`).join('')}</div>` : ''}`;
  } else if (k === 'plug') {
    const fit = !r.stated ? '<span class="dim">没有写明，是按名字认出来的</span>' : !r.needs ? `<span class="good">${ic('chk')}${name}，没有限定版本</span>` : r.enough ? `<span class="good">${ic('chk')}${name} <span class="num">${esc(r.needs)}</span> 起，已安装的是 <span class="num">${esc(r.version)}</span></span>` : `<span class="flag">${ic('warn')}要 ${name} <span class="num">${esc(r.needs)}</span> 起，已安装的是 <span class="num">${esc(r.version)}</span></span>`;
    res = `<div class="lzt3"><b>独立的汉化插件，给 ${name} 用</b><p>不改 ${name} 本体，更新 ${name} 后还能用。装上后，${esc(x?.win || '模组里的文字')}会变成中文。</p></div>
    <div class="pan"><table class="t kv"><tbody><tr><th scope="row">名称</th><td>${esc(r.title)} <span class="num">${esc(r.patch)}</span></td></tr><tr><th scope="row">写明适配</th><td>${fit}</td></tr>${r.old ? `<tr><th scope="row">换掉现在的</th><td>${esc(r.old)}</td></tr>` : ''}${files(r.files)}</tbody></table></div>
    <div class="note">${ic('warn')}<div><b>里面有程序文件，会在游戏里运行</b><p>管理器认得出它是什么，但查不出有没有问题。只装信得过的来源。</p></div></div>
    ${usesFika() ? '<p class="dim">和别人联机时，房主如果限定了模组名单，多装的插件会让你连不上，要请房主把它加进名单。</p>' : ''}`;
  } else if (k === 'swap') res = `<div class="lzt3"><b>汉化版 ${name}，会替换模组本体</b><p>这不是单独的译文，而是改过的 ${name}。${name} 更新后它会失效，要等作者出新的汉化版。</p></div>
    ${r.same ? '' : `<div class="note bad" role="alert">${ic('warn')}<div><b>版本对不上</b><p>${r.theirs ? `汉化版是 <span class="num">${esc(r.theirs)}</span>` : '汉化版没有写版本'}，已安装的是 <span class="num">${esc(r.version)}</span>。装上可能进不去游戏，或者设置丢失。</p></div></div>`}
    <div class="pan"><table class="t kv"><tbody>${files(r.files)}<tr><th scope="row">原来的文件</th><td>先备份，可以在详情里换回原版</td></tr></tbody></table></div>
    ${usesFika() ? '<p class="dim">和别人联机时，房主如果限定了模组名单，改过的模组会让你连不上，要请房主更新名单。</p>' : ''}
    <label class="lbl lzc2">${tick(M.ok, 'lz-mok', '', '', { dis: M.busy })}我知道它会替换模组本体${r.same ? '' : '，而且版本不一致'}</label>`;
  else if (k === 'other') { const to = lzByGuid(r.guid, M.end); res = mid(`这是给 ${esc(to?.name || r.name)} 的汉化，不是 ${name} 的`, `文件里的模组标识是 ${esc(r.guid)}，和 ${name} 对不上。`, to ? `<button type="button" class="btn" data-act="lz-mto" data-id="${esc(to.id)}">改为给 ${esc(to.name)} 导入</button>` : ''); }
  else if (k === 'web') res = mid('这是网页，不是能直接下载的文件', `${esc(r.host)} 可能要登录后才能下载。先在浏览器里下好，再回来选择文件。`, `<button type="button" class="btn" data-act="ext" data-url="${esc(r.url)}">${ic('ext')}打开网页</button>`);
  else if (k === 'bad') res = mid('没有认出汉化内容', esc(r.why || '里面没有译文，也没有汉化插件。可能选错了文件，或者压缩包里还套着一层压缩包。'), r.files?.length ? `<ul class="row mono dim" aria-label="文件里的内容">${r.files.map(f => `<li>${esc(f)}</li>`).join('')}${r.more ? `<li>等 ${r.files.length + r.more} 个</li>` : ''}</ul>` : '');
  else res = `<div class="pan lzm"><h3>可以导入这几种，自动判断</h3><ul class="lzo2"><li><b>F12 译文</b><span>JSON 或 JSONC。先看每一条对不对得上，再装。</span></li><li><b>独立的汉化插件</b><span>带 DLL 的压缩包。不改模组本体，能翻译写在程序里的文字。</span></li><li><b>汉化版模组</b><span>用改过的 DLL 替换原来的文件。先备份，随时能换回来。</span></li></ul>${LZ.look || LZ.S ? '' : '<p class="dim">手里没有文件？<button type="button" class="lnk" data-act="lz-mfind">查找现成的中文</button></p>'}</div>`;
  const fin = /text|plug|swap/.test(k), prog = /plug|swap/.test(k), spin = M.busy ? '<span class="spin on"></span>' : '';
  const foot = k === 'text' ? '游戏开着也能装' : prog ? (run ? `<span class="warn">程序正在运行，先停止再装</span>` : '安装前要先退出游戏') : '';
  return `${dlgHead(`给 ${m?.name || ''} 导入汉化`, '先看清楚里面是什么，再决定装不装。选好文件不会马上改动游戏目录。')}<div class="db" style="gap:12px"><div class="intake lzy"><input type="text" class="fld big" data-af data-bind="LZ.M.url" data-input="lz-murl" data-enter="lz-mgo" placeholder="粘贴下载链接，或选择文件" aria-label="汉化链接或文件" value="${esc(M.url)}" spellcheck="false"${attr('disabled', M.busy)}><button type="button" class="btn" data-act="lz-mpick"${attr('disabled', M.busy)}>选择压缩包…</button><button type="button" class="btn" data-act="lz-mpick" data-v="language"${attr('disabled', M.busy)}>选择 JSON…</button><button type="button" class="btn" data-act="lz-mgo"${attr('disabled', !M.url.trim() || M.ld || M.busy)}>${hold(k && k !== 'busy' ? '重新识别' : '识别', ['重新识别'])}</button></div>
  ${res}</div>
  <footer class="df"><span class="dim">${foot}</span><span class="end"><button type="button" class="btn" data-act="dlg-x"${attr('disabled', M.busy)}>${LZ.S ? '返回' : '取消'}</button>${fin ? `<button type="button" class="btn ${k === 'swap' ? 'dan' : 'pri'}" data-act="lz-mput"${attr('disabled', M.busy || (k === 'swap' && !M.ok) || (prog && run))}>${spin}${k === 'swap' ? '备份并替换' : `安装到${E}`}</button>` : ''}</span></footer>`;
}
on('lz-imp', el => lzImp(el.dataset.id));
on('lz-murl', () => { const M = LZ.M; if (M.r || M.err || M.ld) { M.req++; Object.assign(M, { r: null, err: '', ld: false }); } rerender('loc'); });
on('lz-mgo', () => lzImpRead(LZ.M.url.trim()));
on('lz-mok', el => { LZ.M.ok = el.checked; rerender('loc'); });
on('lz-mpick', async el => {
  try { const r = await post('/api/pick-archive', { kind: el.dataset.v || 'mod' }); if (r.path && LZ.M) return lzImpRead(r.path); }
  catch (e) { log('选择文件失败：' + e.message, 'err'); }
});
on('lz-mto', el => { LZ.M.id = el.dataset.id; return lzImpRead('', LZ.M.r.token); });
on('lz-mfind', () => { const { id, end, d } = LZ.M; closeDlg(d); lzGoto(id, end); lzLook([id], end, { one: true }); });
on('lz-mput', async () => {
  const M = LZ.M, r = M?.r, m = r && lzMod(M.id, M.end), e = M?.end, E = sideLabel(e);
  if (!m || M.busy || LZ.busy) return;
  if (r.kind !== 'text' && lzLocked()) return;
  const f = lzFront(e), ver = v => v ? ' ' + v : '';
  if (r.kind === 'text' && !f.ok) {
    if (!await ask({ title: `先${f.b} F12 中文插件`, text: '游戏里按 F12 打开的设置界面，要靠这个插件显示中文。只装译文看不到效果。', list: ['插件：ConfigurationManager.zh-cn', ...(f.state === 'off' ? [] : ['来源：github.com，MIT 许可']), `译文：${m.name}`, `装到：${E}`], ok: `${f.b}插件和译文` })) return;
    M.busy = true; rerender('loc');
    const ok = await lzPlug(e);
    M.busy = false; rerender('loc');
    if (!ok) return;
  }
  const what = r.kind === 'text' ? `${m.name} 的 F12 译文` : r.kind === 'plug' ? r.title + ver(r.patch) : `${m.name} 汉化版${ver(r.theirs)}`;
  M.busy = true; M.err = ''; LZ.busy = 'ins'; rerender('loc', 'lang');
  try {
    const got = await post('/api/mod-loc/import', { project: e, token: r.token, label: what });
    log(`[${E}] 已安装 ${what}（原文件已备份）`, 'ok');
    M.busy = false; LZ.busy = ''; closeDlg(M.d); if (LZ.S) closeDlg(LZ.S.d);
    if (M.add) { ltReset(); LT.url = ''; }
    LZ.sel = m.id;
    toast(`已安装 ${what}，${r.kind === 'text' ? '游戏里按 F12 查看' : '重启游戏后生效'}`, { act: '撤销', ms: 8000, run: () => r.kind === 'text' ? lzUndo(e, got.id, what) : lzUndoFiles(e, got.id, what) });
    await (r.kind === 'text' ? Promise.all([loadLoc(e), loadLang()]) : lzReread(e));
  } catch (x) { M.busy = false; LZ.busy = ''; log(`安装 ${what} 失败：${x.message}`, 'err'); rerender('loc', 'lang'); }
});
