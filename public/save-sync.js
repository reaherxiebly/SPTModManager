'use strict';
/*
 * 一份存档两处用：两端的进度编号、自动同步、冲突时选一份、删除和回收站，以及启动前、不再使用 Fika 端之前的处理。
 * 每次玩完由后台自动同步（save_auto.rs），哪边的进度多、能不能同步都由后端判断，这里只展示和确认。
 */

// ---------------- 两端的关系 ----------------
/** 需要用户选一份的：两边都单独玩过、有一边重新建过角色，或者一边更新、但换掉另一边会丢东西，或者另一边是用户刚恢复的 */
const syPicky = l => !!l && (['fork', 'restart'].includes(l.state) || (l.state === 'ahead' && (l.guess || l.lost || ['less', 'back'].includes(l.why))));
/** 自动同步停下来等用户决定的。版本更新、带不回来的，决定不了什么，只在存档页写明 */
const syAsks = l => l?.auto === 'ask' && !['newer', 'older'].includes(l.why);
/** 另一端的更新，又不会马上自动同步过来 */
const syBehind = x => { const l = svLink(x); return !!l && l.state === 'ahead' && l.lead !== x.end && !['go', 'wait'].includes(l.auto); };
/** 那边没有这个存档，可以带过去。别的目录里还有更新的进度时不推荐这一份 */
const syMissing = s => { const l = svLink(s); return !!l && l.state === 'missing' && l.to === SV.active && !l.block && !l.older; };
/** 一起联机的朋友的存档也在 Fika 端。认得出哪个是自己玩过的，就只提醒自己的 */
const syOwn = l => { const own = l.filter(s => svRows(s.id).some(x => x.last)); return own.length ? own : l; };
const syWhen = s => s.lastRaid ? `最近一局 ${svWhen(s.lastRaid * 1000)}` : '还没有打过对局';
const syMine = s => s.error ? '读不出来' : `${s.summary.level} 级 · ${s.raids} 局 · ${syWhen(s)}`;
const syNo = s => `编号 <span class="num">${s.error ? '—' : s.no}</span>`;
/** 和以前的 Fika 端之间的：选过就完了，以后没有要自动同步的 */
const syPast = l => l.lead === 'past' || l.to === 'past';
/** 为什么停下来，或者为什么要选一份 */
const syWhy = l => l.auto === 'ask' && !['newer', 'older'].includes(l.why) ? l.why : l.mail ? 'mail' : l.guess ? 'guess' : l.lost ? 'lost' : l.why === 'back' ? 'back' : l.state;
function syReason(l) {
  const S = sideLabel(l.lead), T = sideLabel(l.to), d = l.detail || {}, mods = (d.mods || d.less || []).map(svMod).join('、');
  return ({
    fork: l.real ? '两边都单独玩过，进度没法合并。' : '对局进度两边一样，只是物品不完全相同。',
    restart: '有一边重新建过角色，不是同一轮进度。',
    guess: '两端以前没有同步过，看不出哪边是接着哪边玩的。',
    lost: `${S}的${l.real ? '进度更多' : '内容更新'}，但${sp(T)}也有自己的改动。`,
    mail: `${S}的进度更多，但${sp(T)}收到了新的邮件附件，还没有领。`,
    back: '你恢复或修改过一端的存档，两端不一样了。',
    less: `${T}的存档里有 ${mods} 的内容，${S}没有装，同步过去会少掉。`,
    mods: `${T}没有装 ${mods}，存档里有它的内容。`,
    same: `${T}有一个同名存档。`,
    drops: `存档里有服务端收起来的模组内容，${T}的服务端认不出，会丢掉。`,
    cross: `${T}的 SPT 版本更新，同步过去以后会换算成新格式。`,
    broken: `${T}这一份读不出来，可以用${sp(S)}的替换它。`,
    fail: `没能自动同步：${d.error || '原因不明'}。`,
  })[syWhy(l)] || '';
}
/** 处理它的按钮 */
const syDoes = l => syPicky(l) ? '选一份…' : ['mods', 'same', 'drops', 'cross'].includes(syWhy(l)) ? '去处理…' : `同步到${sp(sideLabel(l.to))}…`;
/** 要提醒的存档：自动同步停下来等着决定的，不管在哪一端；正在用的那一端根本没有存档、进度在另一端的 */
function syLag() {
  if (SV.st !== 'ok') return [];
  const users = svOf('user'), idle = svOf('idle'), asks = [...users, ...idle].filter(s => syAsks(svLink(s)));
  const far = users.length ? [] : syOwn(idle.filter(s => s.raids > 0 && syMissing(s))).filter(s => { const l = svLink(s); return !['go', 'wait'].includes(l.auto) && l.why !== 'user'; }); // 选过「以后不同步它」的不再催
  return [...asks, ...far].filter((s, i, l) => l.findIndex(x => x.id === s.id) === i);
}
/** 启动页「建议处理」里的一条 */
function syncTodo() {
  const l = SV.remote || farOn() || srvOnly() ? [] : syLag(), s = l[0]; if (!s) return null; // 连的是别的服务端，本机的先不提；从本机启动服务端之前仍会问
  const k = svLink(s), t = svTwin(s), name = svName(s.error && t ? t : s), none = k.state === 'missing' && k.to === SV.active && !svOf('user').length, fork = k.state === 'fork' && k.real;
  return {
    w: true, key: 'sync', n: fork ? `${name} 在两端都单独玩过` : none ? `${sideLabel(SV.active)}还没有存档` : `${name} 没能自动同步`,
    d: (fork ? `进度没法合并，选一份接着玩${syPast(k) ? '' : '，以后继续自动同步'}。` : none ? `${name} 的进度在${sp(sideLabel(k.lead))}，编号 ${s.no}。${syAsks(k) ? syReason(k) : '同步过来就不用新建角色。'}` : syReason(k)) + (l.length > 1 ? `另外还有 ${l.length - 1} 个存档要处理。` : ''),
    a: none && !syAsks(k) ? '同步…' : syDoes(k).replace(/^同步到.*/, '同步…'), act: `data-act="sy-todo" data-id="${esc(s.id)}"`,
  };
}
/** 打开存档页，指着这个存档，再打开同步窗口 */
function syShow(id) {
  const s = SV.list.find(x => x.id === id && !svBot(x)); if (!s) return;
  const h = svHeadOf(s); SV.cur = svKey(h); SV.alt = false; if (h.role === 'idle') SV.show = { ...SV.show, idle: true };
  go('save'); openSync(id);
}
on('sy-todo', el => syShow(el.dataset.id));

// ---------------- 自动同步 ----------------
/** 现在就把能同步的都同步好，返回做了什么、哪些要用户决定。平时由后台做，启动前、清掉 Fika 端前要先做完 */
async function syAuto() {
  const r = await saves('auto', {});
  for (const x of r.did) { log(`已自动把存档 ${x.nickname} 同步到${sp(sideLabel(x.to))}（进度编号 ${x.no}）${x.warn ? '；' + x.warn : ''}`, x.warn ? 'warn' : 'ok'); toast(sp(`${x.nickname} 已同步到${sideLabel(x.to)}`)); }
  return r;
}
on('sy-auto', async el => {
  const s = svHead(), l = svLink(s), on = el.getAttribute('aria-checked') !== 'true', name = svName(s);
  if (on && l?.why === 'back' && syPicky(l)) { openSync(s.id); return; } // 打开就会用新的盖掉刚恢复的，先选接着哪一份玩
  el.setAttribute('aria-checked', String(on)); // 先滑过去，没存上时重新读取会改回来
  try {
    await saves('follow', { id: s.id, on }); log(`${on ? '已打开' : '已关闭'}存档 ${name} 的自动同步`, 'ok');
    if (on) await syAuto();
  } catch (e) { log(`自动同步没能${on ? '打开' : '关闭'}：${e.message}`, 'err'); toast(e.message, { k: 'err' }); }
  await loadSaves(true, false, 'list');
});
/** 后台发来的提醒：同步好了，或者要用户决定 */
function syNews(e) {
  const m = e.more; if (!m?.toast || Date.now() - parseInt(e.id, 10) > 15000) return; // 重新打开界面时，以前的不再弹
  if (m.save) syTell(m.save, m.why, m.toast); else toast(sp(m.toast));
}
/** 提醒会盖住窗口下面的按钮，打开要处理它的窗口时先收起来 */
const syHush = () => { SY.tip?.(); SY.tip = null; };
const syTell = (id, why, text) => { syHush(); SY.tip = toast(text, { k: 'warn', act: why === 'fork' ? '选一份…' : '查看', ms: 12000, run: async () => { await loadSaves(true, true); syShow(id); } }); };
/** 在一端恢复、修改了存档以后，另一端跟上了没有。接在说明后面 */
const syAlso = r => { const f = r?.followed; return !f ? '' : f.ok ? `，${sideLabel(f.to)}也换成了一样的` : f.same ? `，${sideLabel(f.to)}没有跟着改，两端的进度还是一样的` : `，但${sp(sideLabel(f.to))}没能跟着换，可以在「存档」页处理`; };
/** 恢复、修改以后的提示 */
const syToast = (text, r) => toast(text + syAlso(r), r?.followed?.ok === false && !r.followed.same ? { k: 'warn', ms: 9000 } : {});
/** 后台做过自动同步，或者有新的事要问：重新读取列表 */
function watchSaves(rev) {
  if (rev && SV.rev && rev !== SV.rev && SV.st) loadSaves(true, U.page !== 'save');
  SV.rev = rev || SV.rev;
}

/** 存档页「两端的进度」 */
function syEndsHtml(s, on) {
  const l = svLink(s), t = svTwin(s);
  if (!l || !(s.role === 'user' || t)) return '';
  const other = t ? t.end : l.to, H = sideLabel(s.end), O = sideLabel(other), L = sideLabel(l.lead), T = sideLabel(l.to), pick = syPicky(l), same = l.state === 'same', on1 = l.auto === 'on', next = other === 'past' ? '' : '，以后继续自动同步';
  const gone = l.lead === 'past' ? hasFika() ? '以前的 Fika 端目录里还有更新的进度。' : 'Fika 端已经不用了，最新的进度在那边。' : '';
  const off = { undo: '你换回过同步前的存档，自动同步先停了。', back: '你恢复或修改过一端的存档，自动同步先停了。', del: `${T}的那一份是你删掉的，不会再自动放回去。`, who: '这个存档没有在这台电脑的游戏里用过，可能是朋友的，不自动同步。',
    user: same ? '两端现在一样，但自动同步关着，玩过以后要自己同步。' : pick ? '自动同步关着，两端各玩各的。' : t ? `自动同步关着，${T}还是旧的进度。` : `自动同步关着，${T}还没有这个存档。` }[l.why];
  const block = l.block ? `${L}的 SPT 版本更新，在那边玩过的存档不能带回${sp(T)}。` : '';
  const [say, btn, hot] = block && !pick ? [block, '', l.lead !== s.end]
    : l.why === 'older' ? l.apart ? ['以前的主端目录里还有它单独玩过的进度。想用那边的，用「从旧版带过来」；想用这一份，直接同步过去。', syDoes(l)] : ['在以前的主端目录里接着玩过，那边的进度更新。可以用「从旧版带过来」把它带进来。', '']
    : l.auto === 'ask' ? [gone + syReason(l) + block + (pick ? `选一份接着玩${next}。` : l.why === 'mods' ? `决定怎么处理${next && '，以后都会照着自动同步'}。` : l.why === 'same' ? '先决定怎么处理。' : ''), syDoes(l), true]
    : l.auto === 'off' ? [off, same ? '' : syDoes(l)]
    : l.auto === 'wait' ? [`正在运行。服务端停下以后，会自动同步到${sp(T)}。`, '']
    : l.auto === 'rest' ? [`${gone}现在连的是别的电脑上的服务端，本机的存档先不自动同步。`, syDoes(l)]
    : l.auto === 'go' ? [`${gone}马上自动同步到${sp(T)}。`, '']
    : same ? ['两端一样，从哪边启动都能接着玩。每次玩完会自动同步。', '']
    : [`还没有打过对局。玩过以后，会自动在${sp(T)}也放一份。`, ''];
  const row = (x, alt) => `<label class="pk syr" data-key="${x.end}"><input type="radio" class="ck r" name="sy-end" data-change="sy-end" data-v="${alt ? 1 : ''}"${attr('checked', on === x)}><span><b>${sideLabel(x.end)}</b>${x.end === SV.active ? '<span class="use">正在用</span>' : ''}<small>${esc(syMine(x))}</small></span><span class="syn">${l.state === 'ahead' && l.real && !l.guess && l.lead === x.end ? '<span class="good">最新</span>' : ''}<span>${syNo(x)}</span></span></label>`;
  const foot = hot ? `<div class="syf wn">${ic('warn')}<p>${esc(say)}</p>${btn ? `<button type="button" class="btn pri" data-act="sy-open">${btn}</button>` : ''}</div>`
    : `<div class="syf">${same && on1 ? `<span class="ok" style="display:grid">${ic('chk')}</span>` : ''}<p>${esc(say)}</p>${same && on1 && l.last ? `<span class="dim num">${svWhen(new Date(l.last.at))} 同步</span>` : ''}${btn ? `<button type="button" class="btn" data-act="sy-open">${btn}</button>` : ''}</div>`;
  return `<section aria-labelledby="h-sy" data-key="ends"><div class="sec"><h2 id="h-sy">${other === 'past' ? H + '和以前的 Fika 端' : '两端的进度'}</h2><span class="dim">编号大的进度更多。${t ? '选哪一端，下面就显示哪一端的' : ''}</span>${other !== 'past' ? `<label class="end syw">自动同步${sw(l.auto !== 'off', 'sy-auto', '玩完自动同步两端的存档', '', { title: '玩完自动同步两端的存档' })}</label>` : ''}</div>
  <div class="pan syp" role="radiogroup" aria-labelledby="h-sy">${row(s)}${t ? row(t, true) : `<div class="pk syr na"><i></i><span><b>${O}</b><small>还没有这个存档</small></span></div>`}${foot}</div></section>`;
}
on('sy-end', el => { SV.alt = !!el.dataset.v; SV.bakAll = false; soft('side'); rerender('save'); svRecheck(true); });
on('sy-open', () => openSync(svHead().id));

// ---------------- 弹窗：同步 ----------------
const SY = { d: null, id: '', st: 'form', pick: false, from: '', to: '', how: {}, same: '', v: null, err: '', res: null, seq: 0, head: '' };
/** 打开存档页时先比较好放着，点开同步窗口马上有结果，内容不会晚一拍再撑开。link.key 变了就作废 */
async function syPrefetch(s) {
  const l = svLink(s); if (!l || l.block || syPicky(l) || ['on', 'go', 'wait'].includes(l.auto) || l.state === 'same' || SV.pre[s.id]?.key === l.key) return;
  try { const v = await saves('compare', { id: s.id, from: l.lead, to: l.to }); SV.pre[s.id] = { key: l.key, v }; } catch { /* 打开窗口时再比较，那时会说明原因 */ }
}
/** next：从启动前的提醒过来的，处理完用「继续启动」接着启动 */
function openSync(id, err = '', next) {
  if (!SV.links[id]) { next?.(); return; }
  syHush(); syReset(id); SY.err = err; SY.next = !!next;
  SY.d = openDlg({ busy: () => SY.st === 'run', render: syncHtml, onClose: v => { SY.seq++; SY.d = null; next?.(v); } });
  syLook(!!SY.v, true); // 提前比较的结果先显示着，再查一遍：可能刚装好模组，或者处理了同名的
}
function syReset(id) {
  const l = SV.links[id], pick = syPicky(l), pre = SV.pre[id];
  Object.assign(SY, { id, st: 'form', pick, from: pick ? '' : l.lead, to: pick ? '' : l.to, how: {}, same: '', v: !pick && pre?.key === l.key ? pre.v : null, err: '', res: null, wait: false });
}
/** 这个存档在两端的样子，正在用的那一端在前 */
const syPair = () => { const s = SV.list.find(x => x.id === SY.id && !svBot(x)); if (!s) return []; const h = svHeadOf(s); return [h, svTwin(h)].filter(Boolean); };
/** 对照要写进去的那一端：缺哪些模组、有没有同名的。quiet：已经有结果，查到不一样的再换。first：刚打开，列表要是旧的就悄悄换成最新的 */
async function syLook(quiet, first, again) {
  const req = ++SY.seq; if (!SY.from || SY.from === 'both') { SY.wait = false; rerender('savedlg'); return; }
  // 以前的 Fika 端只读，选了主端的不用写过去，也就没有要对照的
  const past = SY.to === 'past', ask = past ? { id: SY.id } : { id: SY.id, from: SY.from, to: SY.to };
  const need = () => syLack().map(m => m.key).join() + '|' + (SY.v?.same?.id || ''), was = need();
  SY.wait = !quiet; rerender('savedlg');
  try {
    const v = await saves('compare', ask); if (req !== SY.seq) return;
    if (!again && v.link?.key !== SV.links[SY.id]?.key) { await syStale(SY.id, first ? '' : 'changed'); return; } // 窗口里的数字已经是旧的
    SY.v = { ...(past ? { sides: v.sides } : v), from: SY.from, to: SY.to }; if (!past) for (const k of v.out || []) SY.how[k] ??= 'out'; if (ask.from && SV.links[SY.id]) SV.pre[SY.id] = { key: SV.links[SY.id].key, v };
  } catch (e) { if (req !== SY.seq) return; SY.v = null; SY.err = e.message; }
  SY.wait = false;
  if (SY.d === topDlg() && need() !== was) soft('dlg');
  rerender('savedlg');
}
/** 比较结果是不是对着现在选的方向 */
const syNow = () => SY.v && SY.v.from === SY.from && SY.v.to === SY.to ? SY.v : null;
const syLack = () => syNow()?.check?.mods?.filter(m => m.stuck) || [];
on('sy-pick', el => { const l = syPair(); SY.from = el.dataset.v; SY.to = SY.from === 'both' ? '' : l.find(x => x.end !== SY.from).end; Object.assign(SY, { how: {}, same: '', err: '' }); syLook(); });
on('sy-how', el => { SY.how[el.dataset.k] = el.value; rerender('savedlg'); });
on('sy-same', el => { SY.same = el.value; rerender('savedlg'); });

const SYROWS = [['进度编号', s => s.no], ['等级', s => s.summary.level], ['经验', s => svN(s.summary.experience)], ['打过的对局', s => s.raids], ['完成的任务', s => s.summary.questsDone], ['藏身处', s => s.summary.hideoutLevels ? `${s.summary.hideoutBuilt} 个区域，共 ${s.summary.hideoutLevels} 级` : '还没有建'], ['卢布', s => svN(s.summary.rub)], ['物品', s => `${svN(s.summary.items)} 件`], ['最近一局', s => s.lastRaid ? svWhen(s.lastRaid * 1000) : '还没有']];
const sySelect = (act, v, opts, label, data = '', w = 190) => `<span class="selw" style="width:${w}px"><select class="sel" data-change="${act}"${data} aria-label="${esc(label)}">${opts.map(([k, t]) => `<option value="${k}"${attr('selected', k === v)}>${esc(t)}</option>`).join('')}</select></span>`;
/** 目标那一端有同名、编号不同的存档：启动器只按登录名认人 */
const sySameHtml = (x, v, act) => `<div class="note">${ic('warn')}<div><b>${sideLabel(x.end)}已经有一个同名存档</b><p>编号不同，${x.level} 级 · ${x.raids} 局。两份同名时，启动器分不清是哪一份，登录、删除或清档可能用到另一份。</p><div style="margin-top:8px">${sySelect(act, v, [['', '请选择怎么处理'], ['bin', '把它放进回收站'], ['ren', `两份都留，它的登录名改成 ${x.newName}`]], '怎么处理同名存档', '', 300)}</div></div></div>`;
function syncHtml() {
  const pair = syPair(), [a, b] = pair, l = SV.links[SY.id], src = pair.find(x => x.end === SY.from), dst = pair.find(x => x.end === SY.to), S = sideLabel(SY.from), T = sideLabel(SY.to);
  const name = svName(pair.find(x => !x.error) || a || { summary: null, file: SY.id });
  if (SY.st === 'done') {
    const r = SY.res, extra = [r.itemsOut && `移出了 ${r.itemsOut} 件模组物品${r.list ? `，清单在${r.backup ? '备份旁边' : '管理器数据目录的 save-removed 里'}` : ''}。`, r.mailed && `${r.mailed} 件普通物品用邮件寄回了，进游戏后领取。`, r.replaced && '换下来的那份在「存档」页的回收站里。', r.renamed && `${T}原来同名的那份（${r.renamed.raids} 局）还在，它的登录名改成了 ${r.renamed.login}。`].filter(Boolean).join('');
    SY.head = dlgHead(SY.pick ? '选一份接着玩' : `把存档同步到${sp(T)}`);
    return `${SY.head}<div class="db"><div class="note info"><span class="ok" style="display:grid">${ic('chk')}</span><div><b>${esc(`${r.nickname || name} 已经同步到${sp(T)}`)}</b><p>${r.cross ? `还差一步：启动一次${sp(T)}的服务端，让它把存档换算成新格式。换算完可以在「存档」页看前后对比。` : r.from === 'past' ? `${T}现在是进度编号 ${r.no}，启动游戏就能接着玩。` : `两端都是进度编号 ${r.no}，从哪边启动都能接着玩。`}${r.auto && !r.cross && r.from !== 'past' && !SY.v?.drops ? '以后每次玩完会自动同步。' : ''}${extra}</p></div></div>${r.warn ? `<div class="note">${ic('warn')}<div><p>${esc(r.warn)}</p></div></div>` : ''}</div>
    <footer class="df">${r.same ? '' : `<button type="button" class="btn gho" data-act="sy-undo"${attr('disabled', svBusy())}>${ic('undo')}换回同步前</button>`}<span class="end">${SY.next ? '<button type="button" class="btn pri" data-act="dlg-ok" data-v="next" data-af>继续启动</button>' : '<button type="button" class="btn pri" data-act="dlg-x" data-af>完成</button>'}</span></footer>`;
  }
  // 同步的时候后台可能已经读到新的列表，标题沿用开始前的
  if (SY.st === 'run') return `${SY.head}<div class="db"><div class="svw" role="status"><p>正在备份、同步并核对</p><span class="bar ind"><i></i></span><p class="dim">核对不上就不会写入，两端的存档都不变。</p></div></div>`;
  if (!a || !l || l.state === 'same') return `${dlgHead('同步存档')}<div class="db"><div class="empty"><b>没有要同步的内容</b><p>两端的存档已经一样，或者这个存档不在了。</p></div></div><footer class="df"><span class="end"><button type="button" class="btn pri" data-act="dlg-x" data-af>知道了</button></span></footer>`;
  const past = SY.to === 'past';
  // 以前的 Fika 端只读：选它就用在现在这一端，选现在这一端就什么都不改
  const both = pair.some(x => x.end === 'past') ? `选中的那份用在${sp(sideLabel(a.end))}，以前的 Fika 端不会改动` : `选中的那份会放到两端，另一份放进回收站，${l.auto === 'off' && l.why === 'user' ? '自动同步仍然关着' : '以后继续自动同步'}`, apart = SY.from === 'both';
  const sub = SY.pick ? l.state === 'fork' ? `${name} ${l.real ? '在两端都单独玩过' : '两端的物品不完全相同'}。${both}` : `${name}：${syReason(l)}${both}` : l.state === 'missing' ? `${name} 会在${sp(T)}新建一份，内容和${sp(S)}一样` : l.state === 'broken' ? `${T}的那份读不出来，换成${sp(S)}的` : `${name}：${S}编号 ${src?.no}，比${sp(T)}的编号 ${dst?.no} 新`;
  const head = dlgHead(SY.pick ? '选一份接着玩' : `把存档同步到${sp(T)}`, l.state === 'restart' && SY.pick ? `${name} 有一边重新建过角色。${both}` : sub);
  SY.head = head;
  const v = syNow(), c = v?.check, lack = syLack(), wait = lack.some(m => !SY.how[m.key]), keep = lack.some(m => SY.how[m.key] === 'keep');
  const picks = SY.pick ? `<div class="pan" role="radiogroup" aria-label="保留哪一份">${pair.map(x => `<label class="pk syr" data-key="${x.end}"><input type="radio" class="ck r" name="sy-pick" data-change="sy-pick" data-v="${x.end}"${attr('checked', x.end === SY.from)}><span><b>接着${sp(sideLabel(x.end))}的玩</b><small>${esc(syMine(x))}</small></span>${['fork', 'ahead'].includes(l.state) && l.real && x.end === l.lead ? '<span class="good">进度更多</span>' : ''}</label>`).join('')}${pair.some(x => x.end === 'past') ? '' : `<label class="pk syr" data-key="both"><input type="radio" class="ck r" name="sy-pick" data-change="sy-pick" data-v="both"${attr('checked', apart)}><span><b>两份都留着，各玩各的</b><small>不再自动同步，以后可以重新打开</small></span></label>`}</div>` : '';
  const mods = lack.length ? `<div class="fl"><span>${T}没有安装的模组留下的内容</span><ul class="pan ul">${lack.map(m => `<li class="svf" data-key="${esc(m.key || '-')}"><div><b>${esc(svMod(m.key))}</b><small>${esc(svParts(m))}${m.state === 'off' ? '，模组装着但关了' : ''}</small></div>${sySelect('sy-how', SY.how[m.key] || '', [['', '请选择'], ['out', '移出后再同步'], ['keep', m.state === 'off' ? '我先去打开模组' : '我先去装模组']], `怎么处理 ${svMod(m.key)} 的内容`, ` data-k="${esc(m.key)}"`, 150)}</li>`).join('')}</ul><span class="dim">${T}没有这些模组，带着它们的物品会读不出存档。移出的内容另存一份，${S}的存档不变${SY.from === 'past' ? '' : '；以后自动同步也照这样处理'}。</span></div>` : '';
  const stop = c?.stop ? `<div class="note">${ic('warn')}<div><b>${SVSTOP[c.stop][0]}</b><p>${SVSTOP[c.stop][1]}</p></div></div>` : '';
  const tips = apart ? '两端的存档都不改动，以后不再自动同步。可以在「存档」页重新打开。' : [
    keep && '装好模组以后再来同步，这里会重新检查。',
    past ? `${S}的存档不会改动，以后不再提醒以前的 Fika 端那份${dst?.kept ? '，它会放进回收站' : ''}。` : dst ? `同步前先备份${sp(T)}现在的存档，随时可以换回来。` : SY.from && `${S}的存档不会改动。`,
    l.guess && '两端以前没有同步过，哪边更新是按对局数和经验推断的，先看看上面的数字对不对。',
    v?.less?.length && `${S}没有装 ${v.less.map(svMod).join('、')}，${T}存档里它的内容会少掉${SY.pick ? '' : '，换下来的那份会放进回收站'}。`,
    v?.drops && `存档里有服务端收起来的模组内容，${T}的服务端认不出，会丢掉。`,
    c?.cross && !c.stop && `${T}的 SPT 版本更新，同步后第一次启动服务端时会换算成新格式。`,
    c?.issues?.length && '存档本身有小问题，同步不会改它，之后可以在「存档」页修复。',
  ].filter(Boolean).join('');
  const cell = (s, f) => s.error ? '—' : String(f(s));
  const table = `<div class="pan tw syt"><table class="t kv cmp"><thead><tr><th scope="col" style="width:30%"><br></th>${pair.map(x => `<th scope="col">${sideLabel(x.end)}</th>`).join('')}</tr></thead><tbody>${SYROWS.map(([t, f]) => { const x = cell(a, f), y = b && cell(b, f); return `<tr><th scope="row">${t}</th><td class="num">${esc(x)}</td>${b ? `<td class="num"><span${x === y ? ' class="dim"' : ''}>${esc(y)}</span></td>` : ''}</tr>`; }).join('')}</tbody></table></div>`;
  const off = !apart && ((!past && svBusy()) || !SY.from || !v || SY.wait || !!c?.stop || wait || keep || (!!v?.same && !SY.same));
  return `${head}<div class="db">${past || apart ? '' : svStopNote('运行中的服务端会把旧内容写回来，这时同步会丢进度。')}${SY.err ? `<div class="note bad" role="alert">${ic('warn')}<div><b>没有同步</b><p>${esc(SY.err)}</p></div></div>` : ''}
  ${picks}${stop}${mods}${v?.same ? sySameHtml(v.same, SY.same, 'sy-same') : ''}${table}
  <p class="dim row" role="status" style="gap:8px;min-height:20px">${!apart && (SY.wait || (SY.from && !v && !SY.err)) ? `<span class="spin"></span>正在检查${sp(T)}能不能读这个存档` : esc(tips || '选好以后会检查另一端能不能读它。')}</p></div>
  <footer class="df">${l.auto === 'ask' && !SY.pick && !syPast(l) ? '<button type="button" class="btn gho" data-act="sy-never">以后不同步它</button>' : ''}<span class="end"><button type="button" class="btn" data-act="dlg-x">取消</button><button type="button" class="btn pri" data-act="sy-go" data-af${attr('disabled', off)}>${hold(apart ? '各玩各的' : SY.pick ? '保留这一份' : `同步到${sp(T)}`, SY.pick ? ['保留这一份', '各玩各的'] : [`同步到${sp(T)}`])}</button></span></footer>`;
}
const syPrint = end => syNow()?.sides.find(x => x.end === end)?.print || '';
const syLogged = (r, id) => log(`已把存档 ${r.nickname || id} 从${sp(sideLabel(r.from))}同步到${sp(sideLabel(r.to))}（进度编号 ${r.no}）${r.backup ? '，同步前的存档已备份' : ''}${r.itemsOut ? `；移出 ${r.itemsOut} 件模组物品` : ''}${r.replaced ? '；换下来的那份在回收站里' : ''}${r.warn ? `；${r.warn}` : ''}`, r.warn ? 'warn' : 'ok');
/** 不再自动同步这个存档，两端各玩各的，也不再提醒 */
async function syNever() {
  const { id, d } = SY, name = svName(svRows(id).find(x => !x.error) || {});
  try { await saves('follow', { id, on: false }); closeDlg(d, 'next'); log(`已关闭存档 ${name} 的自动同步`, 'ok'); toast(`${name} 不再自动同步`); }
  catch (e) { SY.err = e.message; rerender('savedlg'); }
  await loadSaves(true, false, 'list');
}
on('sy-never', syNever);
on('sy-go', async () => {
  const { id, from, to, pick, same } = SY, out = syLack().filter(m => SY.how[m.key] === 'out').map(m => m.key), expect = { from: syPrint(from), to: syPrint(to) };
  if (from === 'both') { await syNever(); return; }
  SY.seq++; // 打开窗口时还在后台重查的那次作废，晚回来也不会改正在同步的窗口
  SY.st = 'run'; SY.err = ''; rerender('savedlg');
  try {
    const r = await saves('sync', { id, from, to, out, same, confirm: pick, expect });
    if (r.need) { await syStale(id, r.need); return; }
    if (r.left) {
      const H = sp(sideLabel(r.from)), gate = SY.next; SY.st = 'done'; closeDlg(SY.d, 'next'); log(`存档 ${r.nickname} 接着${H}的玩，以前的 Fika 端那份${r.replaced ? '放进了回收站' : '没有改动'}`, 'ok'); toast(`以后接着${H}的 ${r.nickname} 玩`);
      if (!gate) await syAuto().catch(e => log('没能自动同步存档：' + e.message, 'warn')); // 选定以后，现在的两端可能还要同步。启动前过来的，那边会做
    } else { SY.st = 'done'; SY.res = r; SV.alt = false; if (!r.same) syLogged(r, id); }
  } catch (e) { SY.st = 'form'; SY.err = e.message; log('同步存档失败：' + e.message, 'err', { quiet: true }); }
  rerender('savedlg'); await loadSaves(true, false, 'list');
});
/** 窗口开着的时候存档变了：重新读一遍，让用户看着新的数字再决定。why 为空时不用说明 */
async function syStale(id, why) {
  const { d } = SY;
  // 只读列表，不等全部检查完；读好之前窗口一直显示正在同步，不会先退回旧的数字
  await loadSaves(true, true); loadSaves(true);
  if (!d || SY.d !== d || SY.id !== id) return;
  if (!SV.links[id] || SV.links[id].state === 'same') { SY.st = 'form'; SY.err = ''; rerender('savedlg'); return; }
  const { from, how, same } = SY; // 读的时候用户可能又选了别的
  syReset(id);
  if (SY.pick && from && from !== 'both') { SY.from = from; SY.to = syPair().find(x => x.end !== from)?.end || ''; }
  Object.assign(SY, { how, same, err: !why ? '' : why === 'changed' || why === 'confirm' ? '存档刚刚有变化，已经换成最新的内容，请重新看一遍' : '还有要先决定的事，请看下面' });
  await syLook(false, false, true);
}
on('sy-undo', async () => {
  const { d, id } = SY, { nickname } = SY.res;
  SY.st = 'run'; rerender('savedlg');
  try { await saves('unsync', { id, end: SY.res.to }); SY.st = 'done'; closeDlg(d); log(`已换回同步前的存档 ${nickname}，自动同步先停了`, 'ok'); toast('已换回同步前的存档，自动同步先停了'); }
  catch (e) { SY.st = 'done'; rerender('savedlg'); log('换回同步前的存档失败：' + e.message, 'err'); toast(e.message, { k: 'err' }); }
  await loadSaves(true, false, 'list');
});

// ---------------- 弹窗：删除 ----------------
const SX = { d: null, id: '', on: {}, st: '', err: '', past: false };
const sxEnds = () => { const s = SV.list.find(x => x.id === SX.id && !svBot(x)); if (!s) return []; const h = svHeadOf(s); return [h, ...svRows(s.id).filter(x => x !== h)].filter(x => x.end !== 'past' || (x.kept && SX.past)); };
/** 删掉的是哪里的。两端共用一个存档文件夹时是同一份，删了两端都没有 */
const sxWhere = end => SV.shared ? '主端和 Fika 端共用' : end === 'past' ? '管理器留的副本' : sideLabel(end);
on('sv-del', () => {
  const s = svCur(); Object.assign(SX, { id: s.id, on: { [s.end]: true }, st: '', err: '', past: s.end === 'past' });
  SX.d = openDlg({ cls: 'n', busy: () => !!SX.st, render: delHtml, onClose: () => { SX.d = null; } });
});
on('sx-on', el => { SX.on[el.dataset.v] = el.checked; rerender('savedlg'); });
function delHtml() {
  const l = sxEnds(), many = l.length > 1, name = svName(l.find(x => !x.error) || l[0] || { summary: null, file: SX.id }), pick = l.filter(x => SX.on[x.end]), left = l.filter(x => !SX.on[x.end] && !x.error);
  const k = SV.links[SX.id], worse = left.length && k?.real && ['ahead', 'fork', 'restart'].includes(k.state) && pick.some(x => x.end === k.lead);
  return `${dlgHead(`删除存档 ${name}？`)}<div class="db">${svStopNote('运行中的服务端会把删掉的存档写回来。')}${SX.err ? `<div class="note bad" role="alert">${ic('warn')}<div><b>没有删除</b><p>${esc(SX.err)}</p></div></div>` : ''}
  <div class="pan" role="group" aria-label="删除哪一端的">${l.map(x => `<label class="pk syd" data-key="${x.end}">${many ? tick(!!SX.on[x.end], 'sx-on', ` data-v="${x.end}"`) : ''}<span><b>${hasFika() || x.end === 'past' ? sxWhere(x.end) : esc(svName(x))}</b><small>${esc(syMine(x))}</small></span><span class="dim">${syNo(x)}</span></label>`).join('')}</div>
  ${worse ? `<p class="flag">${esc(`这是进度最新的一份，删掉以后只剩编号 ${Math.max(...left.map(x => x.no))} 的旧进度。`)}</p>` : ''}<p class="dim">删除后放在「存档」页的回收站里，可以恢复。</p></div>
  <footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x" data-af>取消</button><button type="button" class="btn dan" data-act="sx-go"${attr('disabled', svBusy() || !pick.length || !!SX.st)}>${hold(SX.st ? '<span class="spin on"></span>' : '删除', ['删除'], true)}</button></span></footer>`;
}
on('sx-go', async () => {
  const l = sxEnds().filter(x => SX.on[x.end]), name = svName(l.find(x => !x.error) || l[0]), id = SX.id; SX.st = 'run'; SX.err = ''; rerender('savedlg');
  let r;
  try { r = await saves('remove', { id, ends: l.map(x => x.end) }); }
  catch (e) { SX.st = ''; SX.err = e.message; log('删除存档失败：' + e.message, 'err', { quiet: true }); rerender('savedlg'); loadSaves(true); return; }
  SX.st = ''; closeDlg(SX.d);
  const where = hasFika() || r.removed.some(x => x.end === 'past') ? r.removed.map(x => sxWhere(x.end)).join('和') + '的' : '';
  log(`已删除${sp(where)}存档 ${name}，放进了回收站${r.warn ? '；' + r.warn : ''}`, r.warn ? 'warn' : 'ok');
  const keep = SV.list.find(x => x.id === id && !svBot(x) && !r.removed.some(y => y.end === x.end));
  if (keep) svGoto(svKey(keep)); else SV.alt = false;
  if (r.warn) toast(r.warn, { k: 'warn' });
  else toast('已删除 ' + name, { act: '撤销', ms: 8000, run: () => sxUndo(r.removed, id, name) });
  await loadSaves(true, false, 'list');
});
async function sxUndo(removed, id, name) {
  try {
    const r = await saves('restore', { list: removed.map(x => ({ key: x.key, ...(x.end === 'past' ? {} : { end: x.end }) })) }); // 一次放回，中间不会插进自动同步
    svGoto(`${removed[0].end}|${id}`); log(`已撤销删除 ${name}${r.warn ? '；' + r.warn : ''}`, r.warn ? 'warn' : 'ok'); if (r.warn) toast(r.warn, { k: 'warn' });
  } catch (e) { log('撤销删除失败：' + e.message, 'err'); toast(e.message, { k: 'err' }); }
  await loadSaves(true, false, 'list');
}

// ---------------- 回收站 ----------------
const BINWHY = { del: '删除', rep: '被另一份进度替换', same: '给同名存档让位', gone: '从文件夹里消失，这是管理器留的副本' };
/** 恢复到哪一端：原来的那一端没有了（清掉了，或者文件夹已经删了），就放到正在用的 */
const binTo = y => y.end === 'headless' && !(hasFika() && detected('headless')?.sptVersion) ? SV.active || 'main' : y.end;
const binLine = y => `${svWhen(new Date(y.at))} ${BINWHY[y.why] || '删除'}，原来在${sp(sideLabel(y.end))}，进度编号 ${y.no || '—'}`;
on('bin-back', async () => {
  const y = svCur(); if (!y?.bin || SV.act) return;
  if (svBusy()) { toast('先停止服务端，再恢复存档', { k: 'warn' }); return; }
  const body = { key: y.key, end: binTo(y) };
  SV.act = 'bin'; rerender('save');
  try {
    for (;;) {
      const r = await saves('restore', body);
      if (r.need === 'exists') {
        if (!await ask({ title: `用回收站里的这份换掉${sp(sideLabel(r.end))}现在的？`, text: `${sideLabel(r.end)}现在是编号 ${r.no}，${r.level} 级 · ${r.raids} 局。\n要恢复的是编号 ${y.no}，${y.summary ? `${y.summary.level} 级 · ${y.raids} 局` : '读不出来'}。`, note: '现在的那份会放进回收站，之后还能换回来。', ok: '换成这份', danger: true })) break;
        body.overwrite = true;
      } else if (r.need === 'mods') {
        if (!await ask({ title: `${sideLabel(r.end)}没有安装存档里用到的模组`, text: `${r.mods.map(svMod).join('、')} 在存档里留下了内容，${sideLabel(r.end)}没有这些模组，会读不出整个存档。\n可以先装好模组再来恢复，也可以移出这些内容再恢复。`, note: '移出以后，回收站里完整的那份还会留着。', ok: '移出并恢复' })) break;
        body.out = r.out;
      } else if (r.need === 'same') {
        if (!await ask({ title: `${sideLabel(r.end)}已经有一个同名存档`, text: `它是 ${r.same.level} 级 · ${r.same.raids} 局。两份同名时启动器分不清是哪一份，所以要给恢复的这份换个登录名：${r.same.newName}。`, note: '角色名和进度不变，只是在启动器里登录时用新名字。', ok: '改名并恢复' })) break;
        body.same = 'ren';
      } else {
        svGoto(`${r.end}|${r.id}`);
        log(`已把 ${svName(y)} 从回收站恢复到${sp(sideLabel(r.end))}${syAlso(r)}${r.itemsOut ? `；移出 ${r.itemsOut} 件模组物品，完整的那份还在回收站里` : ''}${r.warn ? `；${r.warn}` : ''}`, r.warn ? 'warn' : 'ok'); if (r.warn) toast(r.warn, { k: 'warn' }); else syToast('已恢复 ' + svName(y), r); break;
      }
    }
  } catch (e) { log('恢复存档失败：' + e.message, 'err'); toast(e.message, { k: 'err' }); }
  SV.act = ''; await loadSaves(true, false, 'list');
});
on('bin-drop', async () => {
  const y = svCur(); if (!y?.bin || SV.act) return;
  if (!await ask({ title: `彻底删除 ${svName(y)}？`, text: '回收站里的这一份会从磁盘删除，不能恢复。', ok: '彻底删除', danger: true })) return;
  try { await saves('purge', { key: y.key }); log(`已彻底删除回收站里的 ${svName(y)}`, 'ok'); toast('已彻底删除 ' + svName(y)); }
  catch (e) { log('彻底删除失败：' + e.message, 'err'); toast(e.message, { k: 'err' }); }
  await loadSaves(true, false, 'list');
});

// ---------------- 启动前 ----------------
const PG = { d: null, s: null, text: '', seen: {}, on: null };
/** 服务端从正在用的这一端启动，会不会接着旧的玩，或者有冲突要先选。只是另一端缺、另一端旧的，不拦 */
const syGated = l => ['fork', 'restart'].includes(l.state) || l.lead !== SV.active;
/** 服务端启动前：能自动同步的先同步好，有冲突的先问。返回 false 表示这次先不启动。gone：这次启动是不是已经取消了 */
async function syGate(gone = () => false) {
  if (!hasMain() || srvOnly() || farOn() || grp('server').running) return true; // 只当服务器、连别的电脑时，用不上本机另一端的存档
  while (PG.on) await PG.on; // 上一次刚取消、还没做完的，等它收尾
  if (gone()) return false;
  let end; PG.on = new Promise(res => { end = res; });
  try {
    for (;;) {
      // 没同步成也不拦着启动，下面有要问的才停下。选过一份以后再来一次：选定的那份可能还要放到正在用的这一端
      try { for (const x of (await syAuto()).news || []) if (!syGated(x)) syTell(x.id, x.why, `${x.nickname} ${x.say}`); } catch (e) { log('启动前没能自动同步存档：' + e.message, 'warn'); }
      await Promise.race([loadSaves(true, true), sleep(2500)]);
      if (gone()) return false;
      if (U.page === 'save') loadSaves(true);
      const list = syLag().filter(x => syGated(svLink(x))), s = list.find(x => PG.seen[x.id] !== svLink(x).key);
      if (!s) return true;
      syHush(); Object.assign(PG, { s, text: gateText(s) });
      const r = await new Promise(res => { PG.d = openDlg({ cls: 'n', render: gateHtml, onClose: v => { PG.d = null; res(v); } }); });
      if (r === 'skip') { for (const x of list) PG.seen[x.id] = svLink(x).key; return true; } // 选过直接启动的，进度没有再变就不重复问
      if (r !== 'go' || await new Promise(res => openSync(s.id, '', res)) !== 'next') return false;
    }
  } finally { PG.on = null; end(); }
}
/** 打开窗口时就定下来，后台重新读取时说明不能跟着变 */
function gateText(s) {
  const l = svLink(s), t = svTwin(s), H = sideLabel(SV.active), L = sideLabel(l.lead), from = `服务端从${sp(H)}启动，`;
  if (!svRows(s.id).some(x => x.end === SV.active)) {
    const none = !svOf('user').length, no = svRows(s.id).find(x => x.end === l.lead)?.no ?? s.no;
    return `${from}但${sp(H)}还没有${none ? '存档' : '这个存档'}，${svName(s)} 的进度在${sp(L)}（编号 ${no}）。${syAsks(l) ? syReason(l) : ''}直接启动${none ? '要新建角色' : '的话，这次用不了它'}。`;
  }
  if (l.state === 'broken') return `${from}但${sp(H)}的存档读不出来，${L}还有一份完整的。`;
  if (['fork', 'restart'].includes(l.state)) return `${svName(s)}：${syReason(l)}${from}直接启动会接着${sp(H)}那份玩（编号 ${s.no}，${s.summary.level} 级 · ${s.raids} 局）。`;
  return `${from}但 ${svName(s)} ${l.guess ? `在${sp(L)}的进度更多（${t?.raids} 局，${H}是 ${s.raids} 局）` : `最新的进度在${sp(L)}（编号 ${t?.no}），${H}还是编号 ${s.no}`}。${syReason(l)}直接启动会接着旧的玩，以后两边的进度就没法合到一起了。`;
}
function gateHtml() {
  const l = svLink(PG.s) || {}, pick = syPicky(l);
  return `${dlgHead(pick ? '先选一份存档再启动？' : '先处理存档再启动？')}<div class="db"><p>${esc(PG.text)}</p></div>
  <footer class="df"><button type="button" class="btn gho" data-act="dlg-x">取消</button><span class="end"><button type="button" class="btn" data-act="dlg-ok" data-v="skip">直接启动</button><button type="button" class="btn pri" data-act="dlg-ok" data-v="go" data-af>${pick ? '选一份…' : '去处理…'}</button></span></footer>`;
}
/** 一个接一个同步。遇到要用户决定的就停下，返回那个存档：缺模组、有同名的 */
async function syAll(list) {
  for (const s of list) {
    const l = svLink(s); if (!l) continue;
    const r = await saves('sync', { id: s.id, from: l.lead, to: l.to });
    if (r.need) return s;
    if (!r.same) syLogged(r, s.id);
  }
  return null;
}

// ---------------- 不再使用 Fika 端 ----------------
const FO = { d: null, on: {}, bz: false, err: '', stop: null, wait: false };
/** 换掉 Fika 端目录之前先停下那边的程序。返回 false 表示先不换 */
async function fkFree() {
  if (!fkLive()) return true;
  if (!await ask({ title: '先停止 Fika 端的程序？', text: '服务端或 Headless 还在运行。换了目录以后，管理器就认不出它们，也停不掉了。', note: (guests() ? '有朋友连着，停止以后他们会断开。' : '') + (grp('game').running ? '游戏也会一起关掉，正在打的这一局不会保存。' : ''), ok: '停止并继续', danger: true })) return false;
  const err = await control('all', 'stop'); if (err) toast(err, { k: 'err' });
  return !err;
}
/** Fika 端的每个存档清掉以后怎么样。k：ok 主端已经有了 | auto 会自动带过去 | no 要在存档页决定 | ck 可以勾上带过去（朋友的、自动同步关着的） */
const foList = () => SV.st !== 'ok' ? [] : SV.list.filter(s => s.end === 'headless' && !svBot(s) && !s.error).map(s => {
  const l = svLink(s), m = svRows(s.id).find(x => x.end === 'main');
  const [k, d] = SV.shared ? ['ok', '两端用的是同一份，清掉以后接着玩']
    : !l && m ? ['ok', `主端也有，编号 ${m.error ? '—' : m.no}，这里是编号 ${s.no}`]
    : l?.state === 'same' ? ['ok', `主端也是编号 ${s.no}，清掉以后接着玩`]
    : m && l?.lead === 'main' && !syPicky(l) ? ['ok', `主端是编号 ${m.no}，比这里的编号 ${s.no} 新`]
    : l?.auto === 'wait' ? ['auto', '服务端停下以后，会自动同步到主端']
    : l?.auto === 'go' ? ['auto', '清掉之前会自动同步到主端']
    : l?.block ? ['no', 'Fika 端的 SPT 版本更新，不能带回主端']
    : syPicky(l) ? ['no', `${l.state === 'fork' && l.real ? '两边都单独玩过' : syReason(l).replace(/。$/, '')}，清掉以后在「存档」页选一份`]
    : syAsks(l) ? ['no', `${syReason(l)}清掉以后在「存档」页处理`]
    : l ? ['ck', m ? m.error ? '主端的那份读不出来。勾上就换成这份' : `主端还是编号 ${m.no}，Fika 端是编号 ${s.no}。勾上就先带过去` : `主端还没有，Fika 端是编号 ${s.no}。勾上就先带过去`]
    : ['no', '留在原来的文件夹里'];
  return { s, k, d };
});
const foPick = () => foList().filter(x => x.k === 'ck' && FO.on[x.s.id]).map(x => x.s);
on('fk-off', async () => {
  if (FO.wait || FO.d) return;
  const page = U.page; // 「联机」页的「不再使用」和「设置」页的「清除」都走这里
  Object.assign(FO, { on: {}, bz: false, err: '', stop: null, wait: true }); rerender('fika', 'set');
  // 先同步好、读好再打开，内容不会打开以后才变
  await Promise.race([(async () => { try { await syAuto(); } catch (e) { log('没能自动同步存档：' + e.message, 'warn'); } await loadSaves(true, true); })(), sleep(2500)]);
  FO.wait = false; rerender('fika', 'set');
  if (U.page !== page || !hasFika()) return; // 等的时候走开了
  FO.d = openDlg({ cls: 'n', busy: () => FO.bz, render: foHtml, onClose: () => { FO.d = null; } });
});
on('fo-sync', el => { FO.on[el.dataset.id] = el.checked; rerender('savedlg'); });
function foHtml() {
  const l = foList(), sync = foPick().length > 0, live = fkLive();
  const mark = x => x.k === 'ck' ? tick(!!FO.on[x.s.id], 'fo-sync', ` data-id="${esc(x.s.id)}"`, '', { dis: FO.bz }) : x.k === 'no' ? `<span class="flag" style="display:grid">${ic('warn')}</span>` : `<span class="ok" style="display:grid">${ic(x.k === 'ok' ? 'chk' : 'sync')}</span>`;
  return `${dlgHead('不再使用 Fika 端？')}<div class="db"><p>只是不再管理这个目录，不会删除任何文件。之后服务端从主端启动。</p>
  ${l.length ? `<div class="fl"><span>Fika 端的存档</span><div class="pan" role="group" aria-label="Fika 端的存档">${l.map(x => `<label class="pk syd" data-key="${esc(x.s.id)}">${mark(x)}<span><b>${esc(svName(x.s))}</b><small>${esc(x.d)}</small></span></label>`).join('')}</div></div>` : ''}
  ${live ? `<div class="note">${ic('warn')}<div><b>先停止 Fika 端的程序</b><p>服务端或 Headless 还在运行。清掉目录以后，管理器就认不出它们，也停不掉了。</p></div><button type="button" class="btn sm" data-act="sv-stop"${attr('disabled', PS.busy)}>停止全部</button></div>` : sync ? svStopNote('运行中的服务端会把旧内容写回来，这时同步会丢进度。') : ''}
  ${FO.err ? `<div class="note bad" role="alert">${ic('warn')}<div><b>没有同步，Fika 端还留着</b><p>${esc(FO.err)}</p></div>${FO.stop ? '<button type="button" class="btn sm" data-act="fo-fix">去处理…</button>' : ''}</div>` : ''}</div>
  <footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x"${attr('disabled', FO.bz)}>取消</button><button type="button" class="btn pri" data-act="fo-go" data-af${attr('disabled', FO.bz || live || (sync && svBusy()))}>${hold((FO.bz ? '<span class="spin on"></span>' : '') + (sync ? '同步并不再使用' : '不再使用'), ['同步并不再使用', '不再使用'], true)}</button></span></footer>`;
}
on('fo-fix', () => { const s = FO.stop; closeDlg(FO.d); openSync(s.id, '先决定下面的事，再清除 Fika 端'); });
on('fo-go', async () => {
  const list = foPick();
  Object.assign(FO, { bz: true, err: '', stop: null }); rerender('savedlg');
  try {
    FO.stop = await syAll(list);
    if (FO.stop) FO.err = `${svName(FO.stop)} 有要先决定的事。`;
  } catch (e) { FO.err = e.message; log('同步存档失败：' + e.message, 'err', { quiet: true }); }
  if (FO.err) { FO.bz = false; rerender('savedlg'); loadSaves(true, true); return; }
  const ok = await saveConfig({ headlessPath: '', headlessEnabled: false }, list.length ? '存档已同步到主端，之后从主端启动' : '已清除 Fika 端目录，之后只管理主端');
  FO.bz = false; if (ok) closeDlg(FO.d); else { FO.err = '设置没有保存成功，请再试一次'; rerender('savedlg'); }
});
