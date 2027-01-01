'use strict';
/* 模组页的批量开关、更新和卸载，「方案」页签（记下一套开关状态，以后一次换过去），以及没装上的前置 */
Object.assign(MU, { msel: new Set(), mtg: { main: true, headless: true }, selIn: false });
/** 现在这个主端的方案。off 是「全部关闭」之前的状态 */
const PL = { main: '', set: null, err: '' };
/** SPT 核心组件和 Fika 不参与批量操作和方案 */
const canBatch = it => linkable(it);
const batchLocked = () => anyRunning();
const allParts = () => D.unified.filter(canBatch).flatMap(it => ENDS().flatMap(end => endParts(it, end).filter(p => !p.mod.protected).map(p => ({ it, end, mod: p.mod }))));
const partId = (end, m) => `${end}|${m.component}|${m.key.toLowerCase()}`;
const looseId = (end, comp, key) => `${end}|${comp}|${normModKey(key)}`;
const itemsIn = list => new Set(list.map(p => p.it.id)).size;
const isOn = it => ENDS().some(e => ['true', 'mixed'].includes(endState(it, e)));

// ---------------- 一次改多个开关 ----------------
/** list 每项 { it, end, mod, to }。一起交给后端，只刷新一次列表；done 收到没改成的数量 */
function toggleMany(list, text, done) {
  if (!list.length) { done?.(0); return; }
  let bad = 0;
  queue({
    text, parts: list.map(p => ({ item: p.it.id, end: p.end, key: p.mod.component + ':' + p.mod.key, to: p.to })),
    run: async () => {
      const r = await post('/api/mods/toggle-many', { items: list.map(p => ({ project: p.end, component: p.mod.component, key: p.mod.key, enable: p.to })) });
      const failed = new Map((r.failed || []).map(f => [`${f.project}|${f.component}|${f.key}`, f.error])), ok = list.filter(p => !failed.has(`${p.end}|${p.mod.component}|${p.mod.key}`));
      bad = failed.size;
      for (const to of [true, false]) {
        const names = uniq(ok.filter(p => p.to === to).map(p => p.it.name));
        if (names.length) log(`已${to ? '开启' : '关闭'} ${names.length} 个模组：${names.slice(0, 40).join('、')}${names.length > 40 ? ' 等' : ''}`, 'ok');
      }
      for (const p of list) { const why = failed.get(`${p.end}|${p.mod.component}|${p.mod.key}`); if (why) log(`没能${p.to ? '开启' : '关闭'} [${sideLabel(p.end)} · ${PART[p.mod.component] || p.mod.component}] ${p.mod.key}：${why}`, 'err', { quiet: true }); }
      if (!ok.length) { toast('一个也没有改成，原因见日志', { k: 'err', act: '查看日志', run: () => setLogOpen(true) }); return false; }
    },
    done: () => done?.(bad),
  });
}
/** 把刚才改过的那些改回去。之后又手动改过、或者已经卸载的不动 */
function toggleBack(list, text, done) {
  const now = new Map(allParts().map(p => [partId(p.end, p.mod), p]));
  toggleMany(list.map(p => ({ was: p, cur: now.get(partId(p.end, p.mod)) })).filter(x => x.cur && x.cur.mod.enabled === x.was.to).map(x => ({ ...x.cur, to: !x.was.to })), text, done);
}
const tellMany = (bad, msg, undo) => toast(bad ? `${msg}，有 ${bad} 项没有改成，原因见日志` : msg, { k: bad ? 'warn' : undefined, act: '撤销', run: undo });

// ---------------- 已安装列表的多选 ----------------
const pickedMods = () => D.unified.filter(it => MU.msel.has(it.id) && canBatch(it));
const pickedEnds = () => hasFika() ? ENDS().filter(e => MU.mtg[e]) : ['main'];
const pickedNews = () => { const ids = new Set(pickedMods().flatMap(it => it.links.map(l => String(l.id)))); return upView().news.filter(r => ids.has(r.id) && !r.noFika); };
const modTick = it => { const ok = canBatch(it); return `<td class="w-ck"${ok ? '' : ` title="${it.anyInstalled ? '必需的组件，不能批量处理' : '还没有安装'}"`}>${tick(ok && MU.msel.has(it.id), 'ms-pick', ` data-id="${esc(it.id)}"`, '选择 ' + it.name, { dis: !ok })}</td>`; };
function modTickAll(list) {
  const can = list.filter(canBatch), n = can.filter(it => MU.msel.has(it.id)).length;
  return tick(!!n && n === can.length, 'ms-all', '', '全选当前列表', { mixed: n > 0 && n < can.length, dis: !can.length });
}
function batchBar(list) {
  for (const id of [...MU.msel]) if (!D.unified.some(it => it.id === id && canBatch(it))) MU.msel.delete(id);
  const n = MU.msel.size; if (!n) return '';
  const seen = list.filter(it => MU.msel.has(it.id)).length, lock = batchLocked(), busy = MODQ.ops.length > 0, ends = pickedEnds(), up = pickedNews().length;
  const no = lock || busy || !ends.length, why = lock ? ' title="程序正在运行，先停止"' : '';
  return `<section class="act${MU.selIn ? ' fx-in' : ''}" aria-label="批量操作"><b>已选 <span class="num">${n}</span> 个</b>${n > seen ? `<span class="dim">其中 <span class="num">${n - seen}</span> 个没有列出来</span>` : ''}<button type="button" class="lnk dim" data-act="ms-none">取消选择</button>
  ${hasFika() ? `<span class="row" style="gap:12px">处理${ENDS().map(e => `<label class="lbl">${tick(MU.mtg[e], 'ms-end', ` data-e="${e}"`, '处理' + sp(sideLabel(e)))}${sideLabel(e)}</label>`).join('')}</span>` : ''}
  <span class="end"><button type="button" class="btn del" data-act="ms-rm"${attr('disabled', no)}${why}>卸载…</button><button type="button" class="btn" data-act="ms-set" data-v="0"${attr('disabled', no)}${why}>关闭</button><button type="button" class="btn" data-act="ms-set" data-v="1"${attr('disabled', no)}${why}>开启</button><button type="button" class="btn pri" data-act="ms-up"${attr('disabled', !up || lock || busy || !!UP.run || UP.prep)}${why}>${hold(up ? `更新 ${up} 个` : '没有更新', [`更新 ${'8'.repeat(String(Math.max(10, D.unified.length)).length)} 个`])}</button></span></section>`;
}
function pickMods(ids, on) {
  const had = MU.msel.size;
  for (const id of ids) on ? MU.msel.add(id) : MU.msel.delete(id);
  MU.selIn = !had && MU.msel.size > 0; rerender('mods'); setTimeout(() => { MU.selIn = false; }, 300);
}
on('ms-pick', el => pickMods([el.dataset.id], el.checked));
on('ms-all', el => pickMods(modRows().list.filter(canBatch).map(it => it.id), el.checked));
on('ms-none', () => pickMods([...MU.msel], false));
on('ms-end', el => { MU.mtg[el.dataset.e] = el.checked; rerender('mods'); });
on('ms-set', el => {
  if (batchLocked()) return;
  const to = el.dataset.v === '1', ids = new Set(pickedMods().map(it => it.id)), ends = pickedEnds(), word = to ? '开启' : '关闭';
  const list = allParts().filter(p => ids.has(p.it.id) && ends.includes(p.end) && p.mod.enabled !== to).map(p => ({ ...p, to })), n = itemsIn(list);
  if (!n) { toast(`选中的模组本来就${to ? '开着' : '关着'}`, { k: 'warn' }); return; }
  toggleMany(list, `正在${word} ${n} 个模组`, bad => tellMany(bad, `已${word} ${n} 个模组`, () => toggleBack(list, '正在撤销')));
});
on('ms-rm', () => {
  const ends = pickedEnds();
  askRemove(pickedMods().map(it => ({ id: it.id, name: it.name, parts: ends.flatMap(end => endParts(it, end).map(p => ({ end, mod: p.mod }))) })).filter(g => g.parts.length));
});
on('ms-up', () => { const ids = pickedNews().map(r => r.id); if (!ids.length) return; MU.msel.clear(); runUpdates(ids); });

// ---------------- 方案：读写、对比、切换 ----------------
async function loadPlans() {
  const main = D.state?.mainPath || '';
  if (PL.main !== main) Object.assign(PL, { main, set: null, err: '' });
  if (!main) return;
  try { const r = await post('/api/mods/plans', {}); if (PL.main === main) { PL.set = r.set; PL.err = ''; } }
  catch (e) { if (PL.main === main) { PL.err = e.message; log('读取模组方案失败：' + e.message, 'err', { quiet: true }); } }
  rerender('mods');
}
/** 先换上新的，没存成再退回 */
async function savePlans(next) {
  const was = PL.set; PL.set = next; rerender('mods');
  try { await post('/api/mods/plans', { main: PL.main, set: next }); return true; }
  catch (e) { if (PL.set === next) PL.set = was; rerender('mods'); log('保存模组方案失败：' + e.message, 'err'); return false; }
}
const planNow = () => Object.fromEntries(allParts().map(p => [partId(p.end, p.mod), p.mod.enabled]));
/** 现在的开关和 map 差在哪里。文件改过名的按名称对；gone 是已经卸载的，rest 是里面没有的 */
function planDiff(map) {
  const loose = new Map(Object.entries(map).map(([k, v]) => { const [end, comp, key] = k.split('|'); return [looseId(end, comp, key), v]; }));
  const list = [], here = new Set(), rest = new Set();
  for (const p of allParts()) {
    const k = partId(p.end, p.mod), l = looseId(p.end, p.mod.component, p.mod.key), to = Object.hasOwn(map, k) ? map[k] : loose.get(l);
    here.add(l);
    if (to === undefined) rest.add(p.it.id); else if (to !== p.mod.enabled) list.push({ ...p, to });
  }
  return { list, n: itemsIn(list), gone: new Set([...loose.keys()].filter(k => ENDS().includes(k.split('|')[0]) && !here.has(k)).map(k => k.split('|')[2])).size, rest: rest.size };
}
/** 「全部关闭」之前的状态；已经和它一样时不用再提 */
const planOff = () => { const o = PL.set?.off; return o && planDiff(o.map).list.length ? o : null; };
/** 换成某个方案，不问。done 在换好之后调用 */
function planApply(p, done) {
  const d = planDiff(p.map), cur = PL.set.cur, off = PL.set.off;
  toggleMany(d.list, `正在换成「${p.name}」`, async bad => {
    await savePlans({ ...PL.set, cur: p.id, off: null, plans: PL.set.plans.map(x => x.id === p.id ? { ...x, usedAt: new Date().toISOString() } : x) });
    log(`已换成方案「${p.name}」`, bad ? 'warn' : 'ok');
    tellMany(bad, `已换成「${p.name}」`, () => toggleBack(d.list, '正在撤销', () => savePlans({ ...PL.set, cur, off })));
    done?.(bad);
  });
}
/** 一个模组会怎么变：「开启，两端」 */
function planRows(list) {
  const by = new Map();
  for (const p of list) { const k = p.it.id + p.to; if (!by.has(k)) by.set(k, { it: p.it, to: p.to, ends: new Set() }); by.get(k).ends.add(p.end); }
  return [...by.values()].map(x => ({ on: x.to, t: x.it.name, d: (x.to ? '开启' : '关闭') + (hasFika() ? '，' + (x.ends.size > 1 ? '两端' : sideLabel([...x.ends][0])) : '') }));
}
function planAskText(d) {
  const rows = planRows(d.list), on = new Set(rows.filter(r => r.on).map(r => r.t)).size, off = new Set(rows.filter(r => !r.on).map(r => r.t)).size;
  return `会${[on && `开启 ${on} 个`, off && `关闭 ${off} 个`].filter(Boolean).join('、')}模组，重新启动后生效。${d.gone ? `方案里有 ${d.gone} 个已经卸载，会跳过。` : ''}${d.rest ? `方案里没有的 ${d.rest} 个保持原样。` : ''}`;
}
const planOf = id => PL.set?.plans.find(p => p.id === id);
const planBusy = () => batchLocked() || MODQ.ops.length > 0;
on('pl-go', async el => {
  const p = planOf(el.dataset.id); if (!p || planBusy()) return;
  const d = planDiff(p.map), again = PL.set.cur === p.id && !planOff();
  if (d.list.length && !await ask({ title: `${again ? '还原成' : '换成'}「${p.name}」？`, text: planAskText(d), list: planRows(d.list), ok: again ? '还原' : '换过去' })) return;
  if (!planBusy()) planApply(p);
});
on('pl-keep', async el => { const p = planOf(el.dataset.id); if (p && await savePlans({ ...PL.set, plans: PL.set.plans.map(x => x.id === p.id ? { ...x, map: planNow() } : x) })) toast(`已存进「${p.name}」`); });
on('pl-del', async el => {
  const p = planOf(el.dataset.id), at = PL.set.plans.indexOf(p), was = PL.set.cur; if (!p) return;
  if (!await savePlans({ ...PL.set, cur: was === p.id ? '' : was, plans: PL.set.plans.filter(x => x.id !== p.id) })) return;
  log(`已删除方案「${p.name}」`, 'ok');
  toast(`已删除方案「${p.name}」，模组不受影响`, { act: '撤销', run: () => savePlans({ ...PL.set, cur: PL.set.cur || (was === p.id ? was : ''), plans: PL.set.plans.toSpliced(at, 0, p) }) });
});
const onParts = () => allParts().filter(p => p.mod.enabled).map(p => ({ ...p, to: false }));
/** 全部关闭，不问。分批开回来试的时候会再次全部关闭，记下的仍是最开始那一次 */
function planAllOff(done) {
  const list = onParts(), n = itemsIn(list), keep = planOff() || { count: n, map: planNow() };
  toggleMany(list, `正在关闭 ${n} 个模组`, async bad => { await savePlans({ ...PL.set, off: keep }); tellMany(bad, `已关闭 ${n} 个模组，关闭前的状态记下来了`, () => toggleBack(list, '正在撤销')); done?.(bad); });
}
function planBack(done) {
  const o = planOff(); if (!o) { done?.(0); return; }
  toggleMany(planDiff(o.map).list, '正在恢复关闭前的状态', async bad => { await savePlans({ ...PL.set, off: bad ? PL.set.off : null }); toast(bad ? `恢复了一部分，有 ${bad} 项没有改成，原因见日志` : '已恢复关闭前的状态', { k: bad ? 'warn' : undefined }); done?.(bad); });
}
/** 把现在的开关状态存成方案，同名的换掉 */
const planStore = name => { const id = 'p' + Date.now().toString(36); return savePlans({ ...PL.set, cur: id, off: null, plans: [{ id, name, usedAt: new Date().toISOString(), map: planNow() }, ...PL.set.plans.filter(p => p.name !== name)] }); };
on('pl-off', async () => {
  const n = itemsIn(onParts());
  if (!n || planBusy() || !PL.set) return;
  if (!await ask({ title: '关闭全部模组？', text: `会关闭现在开着的 ${n} 个模组，用来排查是不是模组的问题：先全部关掉，确认能进游戏，再恢复，或者一批一批开回来。Fika 和 SPT 核心组件不受影响。`, ok: '全部关闭' }) || planBusy()) return;
  planAllOff();
});
on('pl-back', () => { if (!planBusy()) planBack(); });
/** 存成方案，或者改名 */
on('pl-edit', el => {
  if (!PL.set) return;
  const old = planOf(el.dataset.id), S = { n: old?.name || '', busy: false };
  const count = D.unified.filter(canBatch).length, same = () => PL.set.plans.find(p => p.name === S.n.trim() && p.id !== old?.id);
  const d = openDlg({
    cls: 'n', busy: () => S.busy,
    render: () => `${dlgHead(old ? '给方案改名' : '存成方案', old ? '只改名称，记下的开关状态不变' : `会记下这 ${count} 个模组现在的开关状态，不复制文件`)}
      <div class="db" style="gap:12px"><label class="fl"><span>名称</span><input type="text" class="fld" data-af maxlength="20" placeholder="比如：联机" value="${esc(S.n)}" data-bind="PLX.n" data-input="pl-name" data-enter="pl-ok"></label>${old ? '' : `<div class="row" style="gap:6px">${['单机', '联机', '排错'].map(t => `<button type="button" class="chip" data-act="pl-word" data-v="${t}" aria-pressed="${S.n.trim() === t}">${lb(t)}</button>`).join('')}</div>`}<p class="warn" style="min-height:20px">${same() ? '已经有叫这个名字的方案，保存会换掉它。' : ''}</p></div>
      <footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x">取消</button><button type="button" class="btn pri" data-act="pl-ok"${attr('disabled', !S.n.trim() || S.busy)}>${hold(same() ? '换掉它' : '保存', ['换掉它', '保存'])}</button></span></footer>`,
  });
  d.S = S;
  d.save = async () => {
    const name = S.n.trim(); if (!name || S.busy) return;
    const out = same(), plans = PL.set.plans.filter(p => p !== out);
    S.busy = true; drawDlg(d);
    const ok = !old ? await planStore(name) : await savePlans({ ...PL.set, cur: out && PL.set.cur === out.id ? '' : PL.set.cur, plans: plans.map(p => p.id === old.id ? { ...p, name } : p) });
    S.busy = false; drawDlg(d);
    if (!ok) return;
    closeDlg(d); log(old ? `方案「${old.name}」已改名为「${name}」` : `已把现在的开关状态存成方案「${name}」`, 'ok'); toast(old ? '已改名' : `已存成「${name}」`);
  };
});
bindRoot('PLX', {});
on('pl-name', el => { const d = topDlg(); d.S.n = el.value; drawDlg(d); });
on('pl-word', el => { const d = topDlg(); d.S.n = el.dataset.v; drawDlg(d); $('.fld', d.box).value = d.S.n; });
on('pl-ok', () => topDlg()?.save?.());
on('pl-load', () => loadPlans());

function renderPlans() {
  const ins = D.unified.filter(canBatch), on = ins.filter(isOn).length, off = planOff(), lock = batchLocked(), busy = MODQ.ops[0];
  if (!PL.set) return `<div class="view">${PL.err ? `<div class="pan empty" role="alert"><b>没能读取模组方案</b><p>${esc(PL.err)}</p><button type="button" class="btn sm" data-act="pl-load">重试</button></div>` : ''}</div>`;
  const cur = off ? null : planOf(PL.set.cur), moved = cur ? planDiff(cur.map).n : 0;
  const counts = map => {
    const known = new Map(), loose = new Map(Object.entries(map).map(([k, v]) => { const [end, comp, key] = k.split('|'); return [looseId(end, comp, key), v]; }));
    for (const p of allParts()) { const v = loose.get(looseId(p.end, p.mod.component, p.mod.key)); if (v !== undefined) known.set(p.it.id, known.get(p.it.id) || v); }
    const list = [...known.values()]; return `开 <span class="num">${list.filter(Boolean).length}</span> 个，关 <span class="num">${list.filter(v => !v).length}</span> 个`;
  };
  const now = busy ? `<span class="lk"><span class="spin"></span>${esc(busy.text)}</span>` : off ? `全部关闭之前开着的 <span class="num">${off.count}</span> 个已经记下来，随时可以恢复。` : !cur ? '没有在用方案。' : moved ? `在方案「${esc(cur.name)}」的基础上改动过 <span class="num">${moved}</span> 个模组。` : `和方案「${esc(cur.name)}」一样。`;
  const dis = attr('disabled', lock || !!busy);
  const row = p => {
    const me = p === cur;
    return `<li class="opt plr" data-key="${esc(p.id)}"><div><b>${esc(p.name)}</b><small>${counts(p.map)}${p.usedAt ? ` · ${esc(dayClock(p.usedAt))} 用过` : ''}</small></div><span class="row">${me && !moved ? `<span class="good">${ic('chk')}现在用的</span>` : ''}${me && moved ? `<span class="flag">${ic('warn')}<span>改动过 <span class="num">${moved}</span> 个</span></span><button type="button" class="btn sm gho" data-act="pl-keep" data-id="${esc(p.id)}"${attr('disabled', !!busy)}>存进方案</button>` : ''}${!me || moved ? `<button type="button" class="btn sm" data-act="pl-go" data-id="${esc(p.id)}"${dis}>${me ? '还原…' : '换成这个…'}</button>` : ''}<button type="button" class="icb bare" data-act="pl-edit" data-id="${esc(p.id)}" aria-label="给「${esc(p.name)}」改名" title="改名">${ic('pen')}</button><button type="button" class="icb bare" data-act="pl-del" data-id="${esc(p.id)}" aria-label="删除「${esc(p.name)}」" title="删除方案">${ic('x')}</button></span></li>`;
  };
  return `<div class="view">
  ${lock ? `<div class="note" style="margin-bottom:14px">${ic('lock')}<div><b>程序正在运行，暂时不能换方案</b></div><button type="button" class="btn sm" data-act="stop-all"${attr('disabled', PS.busy)}>停止全部</button></div>` : ''}
  <section class="pan ln" aria-label="现在的状态" style="margin-bottom:26px"><div style="flex:1 1 320px"><h2>${!ins.length ? '还没有装模组' : on ? `开着 <span class="num">${on}</span> 个，关着 <span class="num">${ins.length - on}</span> 个` : '模组都关着'}</h2><p class="dim" role="status">${now}</p></div>${on ? `<button type="button" class="btn" data-act="pl-off"${dis}>全部关闭…</button>` : ''}${off ? `<button type="button" class="btn pri" data-act="pl-back"${dis}>恢复关闭前的状态</button>` : ''}</section>
  <section aria-labelledby="h-pl"><div class="sec"><h2 id="h-pl">方案</h2><span class="dim">记下哪些模组开着、哪些关着，换着玩的时候一次切过去</span>${PL.set.plans.length ? `<button type="button" class="btn sm end" data-act="pl-edit"${attr('disabled', !ins.length || !!busy)}>把现在的存成方案…</button>` : ''}</div>
  ${PL.set.plans.length ? `<ul class="pan">${PL.set.plans.map(row).join('')}</ul>` : `<div class="pan empty"><b>还没有方案</b><p style="max-width:440px">比如「单机」和「联机」各存一份，以后点一下就能换。只记开关状态，不复制文件。</p><button type="button" class="btn sm" data-act="pl-edit"${attr('disabled', !ins.length || !!busy)}>把现在的存成方案…</button></div>`}
  <p class="dim" style="margin-top:12px">换方案只开关模组，不安装也不删除。Fika 和 SPT 核心组件不受影响，方案里没有的模组保持原样。</p></section></div>`;
}

// ---------------- 没装上的前置：一直提示到装上为止 ----------------
/** 模组的 Forge 编号 → { name, deps: [{ id, name, version, targets, why, can }] } */
const LOST = { busy: '', map: (() => { try { const v = JSON.parse(store.get('spt-mm.lostDeps', '{}')); return v && typeof v === 'object' ? v : {}; } catch { return {}; } })() };
const byForge = id => D.unified.filter(it => it.anyInstalled && [it.forgeId, ...it.links.map(l => l.id)].some(x => x != null && String(x) === String(id)));
const keepLost = () => store.set('spt-mm.lostDeps', JSON.stringify(LOST.map));
/** failed：没装上的前置；ok：这次装好的 */
function noteLost(parent, failed, ok, targets) {
  const id = String(parent.id), done = new Set(ok.map(d => String(d.id))), again = new Set(failed.map(d => String(d.id)));
  const deps = (LOST.map[id]?.deps || []).filter(d => !done.has(String(d.id)) && !again.has(String(d.id)));
  for (const d of failed) deps.push({ id: String(d.id), name: d.name, version: d.version || '', targets, why: d.error || '', can: d.downloadable !== false && !d.conflict && !!d.version && !/约束冲突|没有适配/.test(d.error || '') });
  if (deps.length) LOST.map[id] = { name: parent.name, deps }; else delete LOST.map[id];
  keepLost(); rerender('mods', 'lib');
}
/** 这个模组现在还缺的。已经用别的办法装上的不算 */
const lostOf = id => id == null || !byForge(id).length ? [] : (LOST.map[String(id)]?.deps || []).filter(d => { const has = byForge(d.id); return !d.targets.every(t => has.some(it => endParts(it, t).length)); });
/** 有没有重试一次就可能装上的。要在记下之后、列表刷新之前用，所以只看记录 */
const canRetry = id => !!LOST.map[String(id)]?.deps.some(d => d.can);
function lostBlock(id) {
  const list = lostOf(id); if (!list.length) return '';
  const one = list.length === 1 ? list[0] : null, can = list.some(d => d.can), busy = LOST.busy === String(id), why = one?.why ? one.why.replace(/[。.]\s*$/, '') + '。' : '';
  return `<div class="ub q" role="status"><div><b>${one ? `前置 ${esc(one.name)} 没有装上` : `有 <span class="num">${list.length}</span> 个前置没有装上`}</b><small>${one ? esc(why) : esc(list.map(d => d.name).join('、')) + '。'}装好之前，这个模组不能正常运行。</small></div><div class="row" style="gap:6px">${can ? `<button type="button" class="btn sm" data-act="dep-again" data-id="${esc(id)}"${attr('disabled', busy || batchLocked())}>${hold(busy ? '<span class="spin"></span>正在安装' : '重试', ['正在安装'], true)}</button>` : ''}${one && !one.can ? `<button type="button" class="btn sm" data-act="dep-see" data-id="${esc(one.id)}">在模组库里看</button>` : ''}</div></div>`;
}
async function retryDeps(id) {
  if (LOST.busy) return;
  if (!byForge(id).length) await refreshMods(); // 刚装完就点时，列表里可能还没有这个模组
  const parent = { id: String(id), name: LOST.map[String(id)]?.name || '' }, list = lostOf(id).filter(d => d.can);
  if (!list.length || LOST.busy || !await ensureArchiveDir() || LOST.busy) return;
  LOST.busy = String(id); rerender('mods', 'lib');
  let bad = [];
  try { for (const d of list) bad.push(...await installDepsSequential([{ dep: { ...d, downloadable: true }, parent }], d.targets)); await refreshMods(); }
  finally { LOST.busy = ''; rerender('mods', 'lib'); }
  if (bad.length) toast(`前置 ${bad.map(d => d.name).join('、')} 还是没有装上，原因见日志`, { k: 'warn', act: '查看日志', run: () => setLogOpen(true) });
  else toast(`前置 ${list.map(d => d.name).join('、')} 已装好`);
}
on('dep-again', el => retryDeps(el.dataset.id));
on('dep-see', el => openForgeFromMods(el.dataset.id));
