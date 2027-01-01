'use strict';
/* 模组页：已安装（两端合并、按端开关、详情）、分类（见 tags.js）、压缩包（链接 / 拖入 / 批量安装）、安装记录；操作队列与卸载、兼容性检查 */
const MU = { sub: 'inst', q: '', f: 'all', mc: 'cur', sel: '', ed: null, aq: '', af: 'all', ac: '', asel: new Set(), url: '', urlErr: '', urlBusy: false, rec: '', dropErr: null, hq: '', hf: 'all', fresh: '', gone: '', reloading: false, arcBusy: '', top: {} };
const toEnd = end => end === 'main' ? '安装到' + sideLabel('main') : '安装到 Fika 端';
const ENDS = () => hasFika() ? ['main', 'headless'] : ['main'];
bindRoot('MU', MU);

// ---------------- 操作队列：逐项执行；开关点下去先滑到目标位置 ----------------
const MODQ = { ops: [], running: false, seq: 0 };
function queue(op) {
  op.id = ++MODQ.seq;
  MODQ.ops.push(op);
  rerender('mods', 'launch');
  if (!MODQ.running) runQueue();
}
async function runQueue() {
  MODQ.running = true;
  try {
    while (MODQ.ops.length) {
      const op = MODQ.ops[0];
      op.started = true; rerender('mods', 'launch');
      try { if (await op.run() === false) op.failed = true; } // 返回 false 表示用户取消，不提示完成
      catch (e) { log(`${op.text.replace(/^正在/, '')}失败：${e.message}`, 'err'); op.failed = true; }
      MODQ.ops.shift();
      await refreshMods();
      if (!op.failed) op.done?.();
    }
  } finally { MODQ.running = false; rerender('mods', 'launch'); }
}
on('q-cancel', () => { const out = MODQ.ops.filter(o => !o.started); MODQ.ops = MODQ.ops.filter(o => o.started); out.forEach(o => o.drop?.()); rerender('mods', 'launch'); log('已取消排队中的模组操作', 'info'); });
/** parts 是一次改多个模组的操作（见 plans.js） */
const pendingOf = (itemId, end) => MODQ.ops.filter(o => o.parts ? o.parts.some(p => p.item === itemId && (!end || p.end === end)) : o.item === itemId && (!end || o.end === end));
/** 带上排队中的开关目标：界面先显示结果，执行完再以实际文件为准 */
function partOn(itemId, end, mod) {
  let v = mod.enabled;
  const key = mod.component + ':' + mod.key;
  for (const o of MODQ.ops) {
    const p = o.parts?.find(x => x.item === itemId && x.end === end && x.key === key);
    if (p) v = p.to; else if (!o.parts && o.item === itemId && o.end === end && o.to != null && o.keys.includes(key)) v = o.to;
  }
  return v;
}
function endView(it, end) {
  const ps = endParts(it, end);
  if (!ps.length) return null;
  const on = ps.filter(p => partOn(it.id, end, p.mod)).length;
  return on === ps.length ? 'true' : on ? 'mixed' : 'false';
}
/** 一端整体开关：mixed 时全部开启 */
function flipEnd(it, end, to) {
  const ps = endParts(it, end).filter(p => !p.mod.protected);
  if (!ps.length || pendingOf(it.id, end).length) return;
  const st = endState(it, end);
  if (to === undefined) to = st !== 'true';
  const parts = ps.filter(p => p.mod.enabled !== to);
  if (!parts.length) return;
  toggleParts(it, end, parts.map(p => p.mod), to, ps.length > parts.length || ps.length > 1 ? '' : '');
}
function toggleParts(it, end, mods, to, note, silent) {
  const word = to ? '开启' : '关闭';
  const where = hasFika() ? `（${sideLabel(end)}${mods.length === 1 && endParts(it, end).length > 1 ? ' · ' + PART[mods[0].component] : ''}）` : (mods.length === 1 && endParts(it, end).length > 1 ? `（${PART[mods[0].component]}）` : '');
  queue({
    item: it.id, end, to, keys: mods.map(m => m.component + ':' + m.key), text: `正在${word} ${it.name}${where}`,
    run: async () => {
      for (const m of mods) await post('/api/mods/toggle', { project: end, component: m.component, key: m.key, enable: to });
      log(`已${word} [${sideLabel(end)} · ${mods.map(m => PART[m.component] || m.component).join('、')}] ${mods.map(m => m.key).join('、')}`, 'ok');
    },
    done: () => { if (!silent) toast(`已${word} ${it.name}${where}`, { act: '撤销', run: () => { const cur = D.unified.find(x => x.id === it.id) || it; const back = endParts(cur, end).map(p => p.mod).filter(m => mods.some(x => x.key === m.key && x.component === m.component)); if (back.length) toggleParts(cur, end, back, !to, '', true); log(`已撤销对 ${it.name} 的改动`, 'info'); } }); },
  });
}
on('mod-sw', (el, e) => { e?.stopPropagation(); const it = D.unified.find(x => x.id === el.dataset.id); if (it) flipEnd(it, el.dataset.end); });
on('part-sw', el => {
  const it = D.unified.find(x => x.id === el.dataset.id); if (!it) return;
  const m = endParts(it, el.dataset.end).map(p => p.mod).find(x => x.key === el.dataset.key && x.component === el.dataset.comp);
  if (m && !m.protected && !pendingOf(it.id, el.dataset.end).length) toggleParts(it, el.dataset.end, [m], !m.enabled);
});
// ---------------- 安装前的文件冲突：后端查到会覆盖其他模组的文件时先不写，问过再装 ----------------
/** 列出冲突文件和所属模组：返回 'overwrite' | 'skip'，取消返回 null */
function askConflicts(groups) {
  const MAX = 30, n = groups.reduce((s, g) => s + g.files.length, 0);
  const hasCore = groups.some(g => g.isCore);
  const html = `<p>这次安装会改掉${hasCore ? ' SPT 核心组件或其他模组的 ' : '其他模组的 '}<span class="num">${n}</span> 个文件。现在还没有改动任何文件。</p>
    <ul class="pan mini" style="max-height:min(340px,42vh)">${groups.map(g => `<li><div style="min-width:0"><b>${esc(g.modName)}</b> <span class="dim">装到${esc(g.projectName || sideLabel(g.project))}，和「${esc(g.owner)}」冲突，<span class="num">${g.files.length}</span> 个文件</span>${g.files.slice(0, MAX).map(f => `<div class="mono wrap" style="font-size:12px">${esc(f)}</div>`).join('')}${g.files.length > MAX ? `<div class="dim">还有 ${g.files.length - MAX} 个</div>` : ''}</div></li>`).join('')}</ul>
    <p class="dim" style="font-size:12.5px">${hasCore ? '覆盖（按模组替换处理）：自动备份原版核心文件后再替换；「核心」标签和防删除保护保持不变，列表会显示替换模组，卸载或点击「恢复原版」即可还原。' : '覆盖：换成这次安装的版本，原来的模组可能受影响。'}<br>跳过：保留原来的文件，只装其余部分，新模组可能不完整。</p>`;
  return choose({ title: hasCore ? '将替换核心组件或冲突文件' : '和其他模组的文件冲突', html, cls: '', buttons: [{ v: 'skip', t: '跳过这些文件' }, { v: 'overwrite', t: hasCore ? '按模组替换覆盖' : '全部覆盖' }] });
}
/** 提交安装；有冲突时问用户，选好后带着选择再提交一次。用户取消时结果带 cancelled */
async function installAsking(url, body) {
  const r = await post(url, body);
  if (!r.conflicts?.length) return r;
  const onConflict = await askConflicts(r.conflicts);
  return onConflict ? post(url, { ...body, onConflict }) : { ...r, cancelled: true };
}
/** 只检查不安装，用在先装前置之前：没有冲突返回 undefined，取消返回 null，否则返回选择 */
async function precheckConflicts(url, body) {
  const r = await post(url, { ...body, checkOnly: true });
  return r.conflicts?.length ? askConflicts(r.conflicts) : undefined;
}
/** 后台下载任务停在冲突上时，问过用户再从压缩包目录接着装。取消时文件留在压缩包目录 */
async function resumeInstall(r, targets) {
  const conflicts = r.conflicts || r.result?.conflicts, file = r.file || r.result?.file;
  if (!conflicts?.length) return r;
  const out = { ...r, file, installed: [], conflicts: undefined, result: undefined };
  const onConflict = await askConflicts(conflicts);
  if (!onConflict) { log(`已取消安装，没有改动任何文件，压缩包保留在：${file}`, 'warn'); return { ...out, cancelled: true }; }
  // 与下载任务原来的流程一致：Forge 链接已经查过版本，其他链接本来就不拦截
  const res = (await post('/api/archives/install', { names: [file], targets, force: true, onConflict })).results?.[0];
  if (!res?.ok) throw new Error(res?.error || '安装没有完成');
  return { ...out, ok: true, modName: res.modName || r.modName, installed: res.installed };
}
/** 选了跳过、而且所有文件都冲突时，一个文件也没写 */
const wroteAny = rows => (rows || []).some(x => x.filesWritten > 0);
const forgeHints = names => Object.fromEntries(names.map(n => [n, D.analysis[n]?.forge]).filter(([, f]) => f?.id).map(([n, f]) => [n, { id: f.id, name: f.name }]));

/** 装到某一端：有压缩包就从压缩包装，否则从另一端复制 */
async function installEnd(it, end) {
  if (pendingOf(it.id, end).length) return;
  const slots = ['server', 'client'].map(s => it.slots[`${end}-${s}`]).filter(s => s.installable);
  if (!slots.length) return;
  const c = modCompatOf(it), lv = c ? compatLevel(c, targetFamily(end)) : null;
  let force = false;
  if (lv === 'other') {
    if (!await ask({ title: `仍要安装 ${it.name}？`, text: `它适配 SPT ${c.label}，和${sideLabel(end)}的 ${targetVer(end)} 不是同一系列，通常无法使用。`, ok: '仍要安装' })) return;
    force = true;
  }
  if (end === hlEnd() && it.risky && hasHl() && !await ask({ title: `仍要装到${sp(sideLabel(end))}？`, text: `「${it.name}」看起来是画质或性能类模组。装到运行 Headless 的${sp(sideLabel(end))}没有好处，还可能导致启动失败。`, ok: '仍要安装' })) return;
  const fromArc = slots.some(s => s.installSource === 'archive');
  queue({
    item: it.id, end, keys: [], install: true, text: `正在${fromArc ? '安装' : '复制'} ${it.name} 到${sideLabel(end)}`,
    run: async () => {
      if (fromArc) {
        const arc = it.archive.name, fg = it.archive.forge;
        const forge = fg?.id ? { [arc]: { id: fg.id, name: fg.name } } : {};
        const inst = async f => { const x = await installAsking('/api/archives/install', { names: [arc], targets: [end], force: f, forge }); return x.cancelled ? x : x.results?.[0]; };
        let r = await inst(force);
        if (r?.compatMismatch && !r.ok) {
          if (!await ask({ title: '版本不是同一系列', text: `「${it.name}」与${sideLabel(end)}的 SPT 不是同一系列。\n${r.error}`, ok: '仍要强制安装' })) { log('已取消安装（版本不兼容）', 'warn'); return false; }
          r = await inst(true);
        }
        if (r?.cancelled) { log(`已取消安装 ${it.name}，没有改动任何文件`, 'warn'); return false; }
        if (!r?.ok) throw new Error(r?.error || '安装没有完成');
        log(`${it.name} 安装完成 → ${installedText(r.installed)}`, 'ok');
        if (r.profileBackup) log(r.profileBackup, 'info');
        if (!wroteAny(r.installed)) return false;
      } else {
        for (const s of slots) await post('/api/mods/copy', { from: s.copyFrom, to: end, component: s.copyComponent, key: s.copyKey });
        log(`已把 ${it.name} 从${sideLabel(end === 'main' ? 'headless' : 'main')}复制到${sideLabel(end)}`, 'ok');
      }
    },
    done: () => { MU.fresh = it.id; setTimeout(() => { MU.fresh = ''; }, 1300); toast(`已${fromArc ? '安装' : '复制'} ${it.name} 到${sideLabel(end)}`); },
  });
}
on('mod-add', (el, e) => { e?.stopPropagation(); const it = D.unified.find(x => x.id === el.dataset.id); if (it) installEnd(it, el.dataset.end); });
on('mod-inst-both', async el => { const it = D.unified.find(x => x.id === el.dataset.id); if (!it) return; for (const end of el.dataset.ends.split(',')) await installEnd(it, end); });

// ---------------- 卸载：按组件勾选 ----------------
/** groups = [{ name, parts: [{ end, mod }] }] */
function askRemove(groups, title) {
  const rows = groups.flatMap(g => g.parts.filter(p => !p.mod.protected).map(p => ({ k: `${p.end}|${p.mod.component}|${p.mod.key}`, g, ...p, on: true })));
  if (!rows.length) { toast('选中的模组没有可以卸载的组件', { k: 'warn' }); return; }
  const R0 = { rows, busy: false };
  const d = openDlg({
    busy: () => R0.busy,
    render: () => {
      const n = R0.rows.filter(r => r.on).length, many = groups.length > 1;
      return `${dlgHead(title || (many ? `卸载 ${groups.length} 个模组` : `卸载 ${groups[0].name}`), '只删除管理器装进去的文件；压缩包还在，随时可以重新安装。')}
      <div class="db"><ul class="pan">${R0.rows.map((r, i) => `<li><label class="pk">${tick(r.on, 'rm-pick', ` data-i="${i}"`, '', { dis: R0.busy })}<span><b>${many ? esc(r.g.name) + ' · ' : ''}${esc(hasFika() ? sideLabel(r.end) + ' · ' : '')}${esc(PART[r.mod.component] || r.mod.component)}</b><small class="mono">${esc(r.mod.key)}${r.mod.managed ? '' : ' · 没有安装清单，会删除这个文件或同名文件夹'}</small></span><span class="dim">${r.mod.enabled ? '已启用' : '已关闭'}</span></label></li>`).join('')}</ul>
      ${R0.rows.some(r => r.on && r.mod.component === 'server') ? '<p class="dim" style="font-size:12.5px">卸载服务端模组前会先备份 SPT 档案。</p>' : ''}</div>
      <footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x"${attr('disabled', R0.busy)}>取消</button><button type="button" class="btn dan" data-act="rm-go"${attr('disabled', !n || R0.busy)}>${hold(R0.busy ? '<span class="spin"></span>正在卸载' : `卸载 ${n} 个组件`, [`卸载 ${R0.rows.length} 个组件`, '正在卸载'], true)}</button></span></footer>`;
    },
  });
  d.R0 = R0;
}
on('rm-pick', el => { const d = topDlg(); d.R0.rows[+el.dataset.i].on = el.checked; drawDlg(d); });
on('rm-go', async () => {
  const d = topDlg(), R0 = d.R0, picked = R0.rows.filter(r => r.on);
  R0.busy = true; drawDlg(d);
  let ok = 0;
  for (const r of picked) {
    try {
      const res = await post('/api/mods/uninstall', { project: r.end, projectPath: r.end === 'main' ? D.state.mainPath : D.state.headlessPath, component: r.mod.component, key: r.mod.key, scope: 'component', enabled: r.mod.enabled, managed: !!r.mod.managed });
      ok++;
      if (res.profileBackup) log(res.profileBackup, 'info');
      if (res.remaining) log(`已卸载 ${r.mod.key}，目录里还有其他文件，已保留`, 'warn');
      else log(`已卸载 [${sideLabel(r.end)} · ${PART[r.mod.component] || r.mod.component}] ${r.mod.key}${res.removed ? `（删除 ${res.removed.length} 项）` : ''}`, 'ok');
      if (res.skippedShared?.length) log(`${res.skippedShared.length} 个文件在链接的共享目录里，为了不影响另一端已保留：${res.skippedShared.slice(0, 5).join('、')}${res.skippedShared.length > 5 ? ' 等' : ''}`, 'warn');
      if (res.keptForOthers?.length) log(`${res.keptForOthers.length} 个文件其他模组也在用，已保留：${res.keptForOthers.slice(0, 5).join('、')}${res.keptForOthers.length > 5 ? ' 等' : ''}`, 'info');
      if (res.restoredCore?.length) log(`已自动恢复 ${res.restoredCore.length} 个被替换的 SPT 核心文件：${res.restoredCore.join('、')}`, 'ok');
    } catch (e) { log(`卸载 ${r.mod.key} 失败：${e.message}`, 'err'); }
  }
  R0.busy = false;
  closeDlg(d);
  const gone = new Set(picked.map(r => r.g.id));
  if (gone.size === 1) { MU.gone = [...gone][0]; rerender('mods'); await sleep(200); MU.gone = ''; }
  soft('list');
  await refreshMods();
  if (ok) toast(ok === picked.length ? `已卸载 ${picked.length} 个组件，压缩包还在` : `卸载了 ${ok} / ${picked.length} 个组件，失败的见日志`, { k: ok === picked.length ? 'ok' : 'warn' });
  if (!D.unified.some(x => x.id === MU.sel && x.anyInstalled)) MU.sel = D.unified.find(x => x.anyInstalled)?.id || '';
});
on('mod-rm', el => { const it = D.unified.find(x => x.id === el.dataset.id); if (it) askRemove([{ id: it.id, name: it.name, parts: ENDS().flatMap(end => endParts(it, end).map(p => ({ end, mod: p.mod }))) }]); });

// ---------------- 已安装 ----------------
function modRows() {
  const q = MU.q.trim().toLowerCase();
  const hit = it => !q || [it.name, it.rawName, it.author, it.archive?.name, it.core ? '核心' : '', ...replacedInfo(it).names, ...tagsOf(it).map(x => x.name), ...SLOTS.flatMap(s => it.slots[s].installed.flatMap(m => [m.key, m.archive, m.name]))].some(x => x && String(x).toLowerCase().includes(q));
  const ins = D.unified.filter(it => it.anyInstalled && ENDS().some(e => endParts(it, e).length));
  const dl = D.unified.filter(it => !it.anyInstalled && it.archive && !it.archive.error && ENDS().some(e => ['server', 'client'].some(s => it.slots[`${e}-${s}`].installable)));
  const anyOn = it => ENDS().some(e => { const s = endState(it, e); return s === 'true' || s === 'mixed'; });
  const news = new Set(upView().news.map(r => r.id));
  const sets = { all: ins, on: ins.filter(anyOn), off: ins.filter(it => !anyOn(it)), bad: ins.filter(it => itemLevel(it) === 'other' && anyOn(it)), up: ins.filter(it => it.links.some(l => news.has(String(l.id)))), no: dl };
  const fits = it => { const lv = itemLevel(it); return MU.mc === 'all' || (MU.mc === 'cur' ? !(lv === 'other' && !it.anyInstalled) : MU.mc === 'near' ? lv === 'series' : lv === 'other'); };
  const pool = sets[MU.f].filter(hit), list = pool.filter(fits);
  return { list, hid: pool.length - list.length, n: Object.fromEntries(Object.entries(sets).map(([k, v]) => [k, v.filter(hit).filter(fits).length])) };
}
const compText = it => {
  const s = ['server', 'client'].filter(side => ENDS().some(e => it.slots[`${e}-${side}`].installed.length) || (it.archive?.analyzed && (side === 'server' ? it.archive.analysis.serverKeys.length : it.archive.analysis.clientKeys.length + it.archive.analysis.patcherKeys.length)));
  if (s.length === 2) return '服务端 + 客户端';
  if (!s.length) return '—';
  if (s[0] === 'client') {
    const installed = ENDS().flatMap(e => it.slots[`${e}-client`].installed);
    if (installed.length && installed.every(m => m.component === 'patcher')) return PART.patcher;
  }
  return PART[s[0]];
};
function endCell(it, end) {
  if (it.core && endParts(it, end).length) return `<span class="lk dim" title="SPT 核心组件，不能关闭或卸载">${ic('lock')}核心</span>`;
  if (it.protected && endParts(it, end).length) return `<span class="lk dim" title="联机必需，不能单独关闭">${ic('lock')}必需</span>`;
  const pend = pendingOf(it.id, end);
  const st = endView(it, end);
  if (st) {
    const real = endState(it, end), tip = pend.length ? '正在处理，完成前不能再改' : `${hasFika() ? sideLabel(end) : ''}${real === 'true' ? '已启用' : real === 'mixed' ? '部分启用' : '已关闭'}，点一下${real === 'true' ? '关闭' : real === 'mixed' ? '全部开启' : '开启'}`;
    return sw(st, 'mod-sw', `${sideLabel(end)}启用 ${it.name}`, ` data-id="${esc(it.id)}" data-end="${end}"`, { wait: pend.length, dis: pend.length, title: tip });
  }
  if (pend.length) return '<span class="spin dim" title="正在处理"></span>';
  const s = ['server', 'client'].map(x => it.slots[`${end}-${x}`]).find(x => x.installable);
  if (s) return `<button type="button" class="btn xs" data-act="mod-add" data-id="${esc(it.id)}" data-end="${end}" title="${esc(s.installSource === 'archive' ? `从 ${it.archive.name} 安装到${sideLabel(end)}` : `从${sideLabel(s.copyFrom)}复制到${sideLabel(end)}`)}">${s.installSource === 'archive' ? '安装' : '复制过来'}</button>`;
  return '<span class="dim">—</span>';
}
/** 选中的模组重装或更新后条目标识可能会变（多了压缩包、文件夹改名），按组件和关联接着选中它 */
function followSel() {
  const marks = it => [...SLOTS.flatMap(s => it.slots[s].installed.map(m => `${m.component}:${normModKey(m.key)}`)), ...it.links.map(l => 'source:' + l.id)];
  const cur = D.unified.find(x => x.id === MU.sel);
  if (cur) { MU.selMarks = marks(cur); return; }
  const next = MU.selMarks?.length && D.unified.find(x => x.anyInstalled && marks(x).some(m => MU.selMarks.includes(m)));
  if (next) MU.sel = next.id;
}
function renderInst() {
  followSel();
  const { list, hid, n } = modRows();
  if (!list.some(x => x.id === MU.sel)) MU.sel = list[0]?.id || '';
  const news = new Map(upView().news.map(r => [r.id, r.to]));
  guessSoon(D.unified.find(x => x.id === MU.sel));
  const running = typeof anyRunning === 'function' && anyRunning();
  const op = MODQ.ops[0];
  const q = MU.q.trim();
  const noneT = q ? `没有找到「${q}」` : MU.f === 'bad' ? '没有需要处理的模组' : MU.f === 'up' ? (linkedItems().length ? '已关联的模组都是最新版' : '还没有关联来源的模组') : MU.f === 'no' ? '下载好的模组都装上了' : MU.f === 'all' && !D.unified.some(x => x.anyInstalled) ? '这里还没有模组' : '没有符合条件的模组';
  const canReset = !!q || MU.f !== 'all' || MU.mc !== 'cur';
  const rows = list.map(it => {
    const lv = itemLevel(it), c = modCompatOf(it);
    const nv = it.links.map(l => news.get(String(l.id))).find(Boolean);
    const cls = [it.id === MU.sel && 'cur', it.id === MU.gone && 'fx-gone', it.id === MU.fresh && 'fx-new'].filter(Boolean).join(' ');
    return `<tr class="${cls}" data-key="${esc(it.id)}" data-act="mod-sel" data-id="${esc(it.id)}">${modTick(it)}<th scope="row"><span class="nm"><button type="button" class="tn" title="${esc(it.name)}" data-act="mod-sel" data-id="${esc(it.id)}">${esc(it.name)}</button>${it.core ? coreTagChip() : ''}<span class="num">${esc(it.version)}</span>${nv ? `<span class="num upd" title="可更新到 ${esc(nv)}">→ ${esc(nv)}</span>` : ''}${tagChips(it)}</span>${replaceSub(it)}</th><td class="dim w"${it.author ? ` title="${esc(it.author)}"` : ''}>${esc(it.author || '来源未知')}</td><td>${compText(it)}</td><td>${compatCell(c, lv, it.core && !c ? '随 SPT' : (it.compatLabel || '未标注'))}</td>${ENDS().map(e => `<td class="c${e === 'headless' ? ' fk' : ''}">${endCell(it, e)}</td>`).join('')}</tr>`;
  }).join('');
  const segF = seg([['all', '全部', n.all], ['on', '已启用', n.on], ['off', '已关闭', n.off], ['bad', '需处理', n.bad, `<span class="warn" style="display:inline-flex">${ic('warn', 'width:14px;height:14px')}</span>`], ['up', '可更新', n.up], ['no', '未安装', n.no]], MU.f, 'mf', '', D.unified.length);
  return `<div class="split"><div class="view">
  ${running ? `<div class="note" style="margin-bottom:14px">${ic('lock')}<div><b>游戏或服务端正在运行</b><p>改动要重启后才生效，正在使用的文件可能改不了。</p></div><button type="button" class="btn sm" data-act="stop-all">停止全部</button></div>` : ''}
  <div class="row mf" style="margin-bottom:14px">${srch('MU.q', '搜索模组、作者或标签', '搜索模组', MU.q)}${sel('MU.mc', [['cur', '适用于当前版本'], ['all', '全部版本'], ['near', '同系列其它补丁'], ['bad', '跨系列，不适配']], MU.mc, '按适配版本筛选')}${segF}</div>
  <div class="pan tw" data-blend="list"><table class="t fx mods pick mck"><thead><tr><th scope="col" class="w-ck">${modTickAll(list)}</th><th scope="col" class="w-n">模组</th><th scope="col" class="w w-a">作者</th><th scope="col" class="w-k">组件</th><th scope="col" class="w-s">适配 SPT</th><th scope="col" class="c w-c">${sideLabel('main')}</th>${hasFika() ? '<th scope="col" class="c w-c">Fika 端</th>' : ''}</tr></thead><tbody>${rows}</tbody></table>${rows ? '' : `<div class="empty"><b>${esc(noneT)}</b>${canReset ? '<button type="button" class="btn sm" data-act="mod-reset">清除筛选</button>' : MU.f === 'all' && !hasMain() ? '<button type="button" class="btn sm pri" data-act="go" data-go="setup">先安装 SPT</button>' : '<button type="button" class="btn sm" data-act="mods-sub" data-v="arc">添加模组</button>'}</div>`}</div>
  <div class="row" style="margin-top:12px;min-height:28px">${op ? `<span class="spin dim"></span><span>${esc(op.text)}</span>${MODQ.ops.length > 1 ? `<span class="dim">另有 ${MODQ.ops.length - 1} 项在排队</span><button type="button" class="btn gho sm" data-act="q-cancel">取消排队</button>` : ''}` : ''}${!op && MODS_UI.analyzing ? `<span class="spin dim"></span><span class="dim">正在分析 ${esc(MODS_UI.analyzing)}</span>` : ''}${hid ? `<span class="dim">有 <span class="num">${hid}</span> 个模组不适配当前版本，没有列出。</span><button type="button" class="lnk" data-act="mc-all">显示全部版本</button>` : ''}</div>
  ${batchBar(list)}</div><aside class="side" data-blend="side" aria-label="模组详情">${detailPanel(D.unified.find(x => x.id === MU.sel))}</aside></div>`;
}
function detailPanel(it) {
  if (!it) return '<div class="side-in"><p class="dim">选中一个模组查看详情。</p></div>';
  const F = hasFika(), lv = itemLevel(it), c = modCompatOf(it);
  // 组件行：同一组件在两端按规范化键对齐
  const rowsMap = new Map();
  for (const end of ENDS()) for (const p of endParts(it, end)) {
    const k = p.mod.component + ':' + normModKey(p.mod.key);
    if (!rowsMap.has(k)) rowsMap.set(k, { comp: p.mod.component, key: p.mod.key, ends: {} });
    rowsMap.get(k).ends[end] = p.mod;
  }
  const rows = [...rowsMap.values()];
  const multi = rows.filter(r => r.comp === 'client').length > 1 || rows.filter(r => r.comp === 'server').length > 1;
  const cell = (r, end) => {
    const m = r.ends[end];
    if (!m) return '<span class="dim">—</span>';
    if (m.protected) return `<span class="dim lk" title="${m.core ? 'SPT 核心组件，不能关闭或卸载' : '联机必需'}">${ic('lock')}</span>`;
    const pend = pendingOf(it.id, end).length, on = partOn(it.id, end, m);
    return sw(String(on), 'part-sw', `${sideLabel(end)}启用 ${it.name} ${PART[m.component]}`, ` data-id="${esc(it.id)}" data-end="${end}" data-key="${esc(m.key)}" data-comp="${esc(m.component)}"`, { wait: pend, dis: pend, title: pend ? '正在处理，完成前不能再改' : `${F ? sideLabel(end) + '的' : ''}${PART[m.component]}${m.enabled ? '已启用，点一下关闭' : '已关闭，点一下开启'}` });
  };
  const parts = SLOTS.flatMap(s => it.slots[s].installed);
  const managed = parts.find(m => m.managed);
  const ed = MU.ed && MU.ed.id === it.id ? MU.ed : null;
  const verT = c ? compatShort(c).t : '';
  const compatDd = !c ? `<span class="dim">${esc(it.core ? '随 SPT 版本' : (it.compatLabel || '没有标注'))}</span>`
    : lv === 'other' ? `<span class="warn">只适配 SPT <span class="num">${esc(verT)}</span></span>，和当前的 <span class="num">${esc(targetVer(ENDS().find(e => endParts(it, e).length) || 'main'))}</span> 不是同一系列`
    : lv === 'series' ? `SPT <span class="num">${esc(verT)}</span>，和当前的 <span class="num">${esc(targetVer('main'))}</span> 同系列，通常可用` : `SPT <span class="num">${esc(verT)}</span>`;
  const editor = ed ? `<div class="row" style="gap:6px;flex-wrap:nowrap;margin-top:6px"><input type="text" class="fld num" style="width:72px" aria-label="最低版本" data-bind="MU.ed.min" value="${esc(ed.min)}" placeholder="4.1.0" data-af><span class="dim">到</span><input type="text" class="fld num" style="width:72px" aria-label="最高版本" data-bind="MU.ed.max" value="${esc(ed.max)}" placeholder="4.1.5" data-enter="ed-save"></div><div class="row" style="gap:4px;margin-top:8px"><button type="button" class="btn sm pri" data-act="ed-save"${attr('disabled', ed.busy)}>保存</button><button type="button" class="btn sm gho" data-act="ed-no">取消</button><span class="dim" style="font-size:12px">都留空就是清除</span></div>` : '';
  const keys = [...new Set(parts.map(m => (m.component === 'server' ? `${detected('main')?.serverBase || 'SPT_Runtime'}\\user\\mods\\` : m.component === 'patcher' ? 'BepInEx\\patchers\\' : 'BepInEx\\plugins\\') + m.key))];
  const canInst = ENDS().filter(e => !endParts(it, e).length && ['server', 'client'].some(s => it.slots[`${e}-${s}`].installable));
  const instEnds = canInst.filter(e => !(it.risky && (e === 'headless' || (srvOnly() && hasHl()))));
  const rep = it.core ? replacedInfo(it) : { items: [], names: [], files: [], targets: [] };
  const running = typeof anyRunning === 'function' && anyRunning();
  const repCard = rep.names.length ? `<div class="ub q core-rep"><div><b>已被「${esc(rep.names.join('、'))}」替换</b><small>核心标签与防删除保护保持不变，原版文件已备份：<span class="mono wrap">${esc(rep.files.join('、'))}</span></small></div>${rep.targets.length ? `<div class="row" style="gap:8px"><button type="button" class="btn sm" data-act="core-restore" data-id="${esc(it.id)}"${attr('disabled', running)}${running ? ' title="请先停止游戏和服务端再恢复"' : ''}>恢复原版</button></div>` : ''}</div>` : '';
  return `<div class="side-in" data-key="${esc(it.id)}">
  <div><div class="nm"><h2>${esc(it.name)}</h2><span class="num" style="font-size:15px">${esc(it.version)}</span><button type="button" class="icb bare" data-act="nm-one" data-id="${esc(it.id)}" aria-label="改名" title="改名">${ic('pen')}</button></div><p class="dim">${esc(it.author || '作者未知')}</p>${it.name !== it.rawName ? `<p class="dim">原名 ${esc(it.rawName)}</p>` : ''}${tagLine(it)}</div>${introBlock(it)}
  ${it.risky && (F || (srvOnly() && hasHl())) ? `<div class="note">${ic('warn')}<div><p>画质或性能类模组，不建议装到运行 Headless 的${F ? ' Fika 端' : '服务器'}。</p></div></div>` : ''}
  ${repCard}${lostBlock(it.forgeId)}
  ${updateBlock(it)}
  ${rows.length ? `<div><p class="dim" style="margin-bottom:8px">按组件开关</p><table class="t mx"><thead><tr><th scope="col" style="width:40%"><br></th><th scope="col" class="c" style="width:30%">${sideLabel('main')}</th>${F ? '<th scope="col" class="c" style="width:30%">Fika 端</th>' : ''}</tr></thead><tbody>${rows.map(r => `<tr><th scope="row">${esc(PART[r.comp] || r.comp)}${multi ? `<small class="mono dim" style="display:block;font-weight:400">${esc(r.key)}</small>` : ''}</th><td class="c">${cell(r, 'main')}</td>${F ? `<td class="c">${cell(r, 'headless')}</td>` : ''}</tr>`).join('')}</tbody></table></div>` : ''}
  <dl class="dl"><dt>适配</dt><dd>${ed ? editor : compatDd + (managed && !ed ? ` <button type="button" class="lnk" data-act="ed-open" data-id="${esc(it.id)}">修改</button>` : '')}</dd>
  ${it.anyInstalled ? `<dt>安装</dt><dd class="num">${it.installedAt ? esc(fmtDate(it.installedAt)) : `<span class="dim">${it.core ? '随 SPT 安装' : '不是用管理器安装的'}</span>`}</dd>` : ''}
  <dt>来源</dt><dd class="mono">${esc(it.archive?.name || parts.find(m => m.archive)?.archive || (it.core ? 'SPT 内置组件' : '压缩包已不在目录里'))}</dd>
  ${linkRows(it)}${lzRow(it)}
  ${!it.core && it.replacesCore?.length ? `<dt>替换核心</dt><dd><div class="mono wrap">${it.replacesCore.map(x => `<div>${esc(x)}</div>`).join('')}</div><span class="dim">卸载本模组时会自动恢复原版核心文件</span></dd>` : ''}
  ${keys.length ? `<dt>位置</dt><dd class="mono">${keys.map(x => `<div>${esc(x)}</div>`).join('')}</dd>` : ''}</dl>
  <div class="row" style="gap:8px">${canInst.length ? `<button type="button" class="btn pri" data-act="mod-inst-both" data-id="${esc(it.id)}" data-ends="${(instEnds.length ? instEnds : canInst).join(',')}">${(instEnds.length ? instEnds : canInst).length === 2 ? '安装到两端' : toEnd((instEnds.length ? instEnds : canInst)[0])}</button>` : ''}${it.forgeId && it.anyInstalled && !it.protected ? `<button type="button" class="btn" data-act="mod-ver" data-id="${esc(it.id)}">更换版本</button>` : ''}${it.forgeId ? `<button type="button" class="btn" data-act="forge-web" data-fid="${esc(it.forgeId)}">Forge 页面${ic('ext', 'width:13px;height:13px')}</button>` : ''}${it.link && isGh(it.link.id) ? `${it.protected ? '' : `<button type="button" class="btn" data-act="mod-ver" data-id="${esc(it.id)}">更换版本</button>`}<button type="button" class="btn" data-act="gh-web" data-repo="${esc(it.link.name)}">GitHub 页面${ic('ext', 'width:13px;height:13px')}</button>` : ''}</div>
  ${it.anyInstalled && !it.protected ? `<button type="button" class="btn del" style="margin:auto 0 0 -13px;align-self:flex-start" data-act="mod-rm" data-id="${esc(it.id)}">卸载…</button>` : it.core ? '<p class="dim" style="margin-top:auto">SPT 核心组件，不能在这里关闭或卸载。</p>' : it.protected ? '<p class="dim" style="margin-top:auto">联机必需的组件，在「联机」页更新。</p>' : ''}
  </div>`;
}
on('core-restore', async el => {
  const it = D.unified.find(x => x.id === el.dataset.id); if (!it || !it.core) return;
  const rep = replacedInfo(it); if (!rep.targets.length) return;
  const ok = await ask({
    title: `恢复 ${it.name} 原版核心文件？`,
    text: `将用安装替换前自动备份的原版核心文件还原，清除「${rep.names.join('、')}」对该核心文件的替换。`,
    list: rep.items.map(r => `${r.rel}（${hasFika() ? sideLabel(r.end) + ' · ' : ''}原由 ${r.modName} 替换）`),
    ok: '恢复原版',
  });
  if (!ok) return;
  let done = 0;
  for (const t of rep.targets) {
    try {
      const r = await post('/api/mods/restore-core', { project: t.end, component: t.component, key: t.key });
      done++;
      log(`已恢复 [${sideLabel(t.end)}] ${t.key} 原版核心文件（${(r.restored || []).join('、')}）`, 'ok');
    } catch (e) {
      log(`恢复 [${sideLabel(t.end)}] ${t.key} 失败：${e.message}`, 'err');
    }
  }
  await refreshMods();
  if (done) toast(`已恢复 ${it.name} 原版核心文件`, { k: 'ok' });
});
on('mod-sel', (el, e) => { if (e.target.closest('.sw,.btn,.w-ck')) return; if (MU.sel !== el.dataset.id) { MU.sel = el.dataset.id; MU.ed = null; soft('side', 0, 'side'); rerender('mods'); } });
on('mf', el => { MU.f = el.dataset.v; soft('list'); rerender('mods'); });
ACT['MU.mc'] = () => { soft('list'); rerender('mods'); };
ACT['MU.q'] = () => rerender('mods');
on('mc-all', () => { MU.mc = 'all'; soft('list'); rerender('mods'); });
on('mod-reset', () => { MU.q = ''; MU.f = 'all'; MU.mc = 'cur'; soft('list'); rerender('mods'); });
on('ed-open', el => {
  const it = D.unified.find(x => x.id === el.dataset.id); if (!it) return;
  const c = modCompatOf(it), fmt = v => Array.isArray(v) ? v.slice(0, 3).join('.') : '';
  MU.ed = { id: it.id, min: fmt(c?.min), max: fmt(c?.max) };
  rerender('mods');
});
on('ed-no', () => { MU.ed = null; rerender('mods'); });
on('ed-save', async () => {
  const ed = MU.ed, it = D.unified.find(x => x.id === ed?.id); if (!it || ed.busy) return;
  const v = s => (String(s || '').match(/\d+\.\d+(?:\.\d+)?/) || [''])[0];
  let min = v(ed.min), max = v(ed.max);
  if (min && !max) max = min; if (max && !min) min = max;
  const targets = ENDS().flatMap(end => endParts(it, end).filter(p => p.mod.managed).map(p => ({ end, m: p.mod })));
  ed.busy = true; rerender('mods');
  try {
    for (const t of targets) await api('/api/manifests/compat', { method: 'PATCH', body: JSON.stringify({ project: t.end, key: t.m.key, component: t.m.component, min, max }) });
    log(`已更新兼容版本：${it.name} → ${min || '?'} ~ ${max || '?'}`, 'ok');
    toast(min ? `已把 ${it.name} 的适配版本改为 ${min === max ? min : min + ' ~ ' + max}` : `已清除 ${it.name} 的适配版本`);
    MU.ed = null;
    await refreshMods();
  } catch (e) { ed.busy = false; log('更新兼容版本失败：' + e.message, 'err'); rerender('mods'); }
});
on('mod-ver', el => { const it = D.unified.find(x => x.id === el.dataset.id); if (it?.link && isGh(it.link.id)) return openGet(it.link.name, { key: it.link.id }); if (it?.forgeId) openForgeFromMods(it.forgeId); });
on('forge-web', async el => {
  // 搜索结果里带着页面地址，直接打开；没有时按编号查
  try { const url = el.dataset.url || (await api('/api/forge/mod?id=' + encodeURIComponent(el.dataset.fid))).mod?.detailUrl; if (url) await post('/api/open-external', { url }); }
  catch (e) { log('打开 Forge 页面失败：' + e.message, 'err'); }
});
on('mods-refresh', async () => { MU.reloading = true; rerender('mods'); await refreshMods(); MU.reloading = false; rerender('mods'); toast('列表已刷新'); autoAnalyzeAll(); });
on('mods-export', async () => {
  let project = 'main';
  if (hasFika()) { project = await choose({ title: '导出哪一端的模组清单？', text: '清单是 JSON 文件，包含模组名、版本、来源和开关状态，不含模组文件和本机路径。', buttons: [{ v: 'headless', t: 'Fika 端' }, { v: 'main', t: '主端', pri: true }] }); if (!project) return; }
  try { const r = await post('/api/mods/export', { project }); if (r.path) { log(`已导出 ${r.count} 个模组的清单：${r.path}`, 'ok'); toast(`已导出 ${r.count} 个模组的清单`); } }
  catch (e) { log('导出模组清单失败：' + e.message, 'err'); }
});
const SUBS = ['inst', 'tag', 'arc', 'his', 'plan'];
on('mods-sub', el => { const v = el.dataset.v; if (v !== MU.sub) soft('tab', SUBS.indexOf(v) - SUBS.indexOf(MU.sub)); MU.sub = v; rerender('mods'); if (MU.sub === 'arc') autoAnalyzeAll(); if (el.dataset.focus) setTimeout(() => $('#arcUrl')?.focus(), 80); });

// ---------------- 兼容性检查（对照 Forge） ----------------
on('mods-check', () => {
  const C = { busy: true, res: null, err: '' };
  const d = openDlg({
    cls: 'w',
    render: () => {
      const lvOf = x => x.forge ? (x.forge.level || (x.forge.fits === true ? 'exact' : x.forge.fits === false ? 'other' : null)) : null;
      const list = (C.res || []).filter(x => !C.only || lvOf(x) === 'other' || lvOf(x) === 'series' || !x.forge);
      const body = C.busy ? '<div class="empty"><span class="spin"></span>正在和 Forge 匹配已安装的模组，模组多时要一会儿…</div>'
        : C.err ? `<div class="note bad">${ic('warn')}<div><b>检查失败</b><p>${esc(C.err)}</p></div></div>`
        : `<div class="pan tw"><table class="t"><thead><tr>${hasFika() ? '<th scope="col">端</th>' : ''}<th scope="col">本地模组</th><th scope="col">Forge 匹配</th><th scope="col">最新版本</th><th scope="col">适配当前</th><th scope="col">Fika</th></tr></thead><tbody>${list.map(x => {
            const f = x.forge, lv = lvOf(x);
            const fit = !f ? '<span class="dim">没有匹配到</span>' : lv === 'exact' ? `<span class="good">${ic('chk')}适配</span>` : lv === 'series' ? '<span>同系列，通常可用</span>' : lv === 'other' ? `<span class="flag">${ic('warn')}跨系列</span>` : '<span class="dim">未知</span>';
            const fika = !f ? '' : f.latestFika === 'compatible' ? '<span class="ok">兼容</span>' : f.latestFika === 'incompatible' ? '<span class="bad">不兼容</span>' : '<span class="dim">未标注</span>';
            return `<tr>${hasFika() ? `<td>${sideLabel(x.end)}</td>` : ''}<td class="wrap"><b>${esc(x.name)}</b><small class="mono dim" style="display:block">${esc(PART[x.component] || x.component)} · ${esc(x.key)}</small></td><td class="wrap">${f ? `${esc(f.name)}${f.confidence === 'partial' ? ' <span class="tag warn">模糊匹配，请核对</span>' : ''}` : ''}</td><td class="num">${f ? 'v' + esc(f.latestVersion || '?') : ''}${f?.constraint ? `<small class="dim" style="display:block">SPT ${esc(f.constraint)}</small>` : ''}</td><td>${fit}</td><td>${fika}</td></tr>`;
          }).join('') || '<tr><td colspan="6" class="dim">没有需要注意的模组</td></tr>'}</tbody></table></div>`;
      return `${dlgHead('兼容性检查', '对照 Forge 上的版本，检查已安装的模组是否适配当前 SPT 和 Fika')}<div class="db">${C.res ? `<label class="lbl">${tick(!!C.only, 'chk-only', '', '只看需要注意的')}只看需要注意的</label>` : ''}${body}</div><footer class="df"><span class="end"><button type="button" class="btn" data-act="mods-check-again"${attr('disabled', C.busy)}>重新检查</button><button type="button" class="btn pri" data-act="dlg-x" data-af>关闭</button></span></footer>`;
    },
  });
  d.C = C;
  const run = async () => {
    C.busy = true; C.err = ''; drawDlg(d);
    try {
      const r = await api('/api/forge/compat-check');
      C.res = r.results || [];
      const lv = x => x.forge.level || (x.forge.fits === true ? 'exact' : x.forge.fits === false ? 'other' : null);
      const matched = C.res.filter(x => x.forge).length, bad = C.res.filter(x => x.forge && lv(x) === 'other').length, near = C.res.filter(x => x.forge && lv(x) === 'series').length;
      log(`兼容性检查完成：${C.res.length} 个模组，匹配到 Forge 的 ${matched} 个，其中 ${bad} 个没有适配当前 SPT 系列的版本${near ? `、${near} 个为同系列其它补丁版本（通常可用）` : ''}`, bad ? 'warn' : 'ok');
    } catch (e) { C.err = e.message; log('兼容性检查失败：' + e.message, 'err', { quiet: true }); }
    C.busy = false; drawDlg(d);
  };
  d.run = run; run();
});
on('chk-only', el => { const d = topDlg(); d.C.only = el.checked; drawDlg(d); });
on('mods-check-again', () => topDlg()?.run?.());

// ---------------- 压缩包 ----------------
function arcRows() {
  const q = MU.aq.trim().toLowerCase(), T = selectedTargets();
  const all = D.archives.map(f => ({ f, a: D.analysis[f.name], st: archiveInstallState(D.analysis[f.name], T.length ? T : ['main']) }));
  const hit = x => (!q || x.f.name.toLowerCase().includes(q) || (x.a?.forge?.name || '').toLowerCase().includes(q) || (x.a?.analysis?.name || '').toLowerCase().includes(q)) && (!MU.ac || x.a?.forge?.category === MU.ac);
  const sets = { all: all.filter(hit), in: all.filter(x => hit(x) && (x.st === 'installed' || x.st === 'partial')), no: all.filter(x => hit(x) && x.st === 'absent'), wait: all.filter(x => hit(x) && (!x.a || x.a === 'error' || x.st === 'unknown')) };
  return { list: sets[MU.af], n: Object.fromEntries(Object.entries(sets).map(([k, v]) => [k, v.length])), cats: [...new Set(all.map(x => x.a?.forge?.category).filter(Boolean))].sort() };
}
/** 一端的安装状态文字 */
function endInstallText(a, end) {
  const st = a?.installed?.[end];
  if (!st) return { t: '—', c: 'dim' };
  const vals = Object.entries(st).filter(([k]) => k !== 'root').flatMap(([, m]) => Object.values(m || {}));
  if (!vals.length) { const r = Object.values(st.root || {}); return r.length && r.every(Boolean) ? { t: '文件已存在', c: 'good' } : { t: '未安装', c: 'dim' }; }
  if (vals.every(v => v === '启用')) return { t: '已启用', c: 'good' };
  if (vals.every(v => v === '禁用')) return { t: '已关闭', c: 'dim' };
  if (vals.every(v => !v)) return { t: '未安装', c: 'dim' };
  return vals.every(Boolean) ? { t: '部分关闭', c: 'warn' } : { t: '部分安装', c: 'warn' };
}
function renderArc() {
  const { list, n, cats } = arcRows();
  const names = new Set(list.map(x => x.f.name));
  for (const s of [...MU.asel]) if (!D.archives.some(f => f.name === s)) MU.asel.delete(s);
  const selN = MU.asel.size, allOn = list.length && list.every(x => MU.asel.has(x.f.name)), mix = !allOn && list.some(x => MU.asel.has(x.f.name));
  const T = selectedTargets();
  const rows = list.map(({ f, a }) => {
    const an = a && a !== 'error' ? a.analysis : null, fg = a && a !== 'error' ? a.forge : null, gh = a && a !== 'error' ? a.github : null;
    const risky = HEADLESS_BAD.some(re => re.test(f.name));
    const bz = MU.arcBusy === f.name || MODS_UI.analyzing === f.name;
    const parts = an ? [an.serverKeys.length && '服务端', (an.clientKeys.length || an.patcherKeys.length) && '客户端'].filter(Boolean).join(' + ') || '根目录文件' : '';
    const c = an?.compat || null, worst = c ? T.reduce((w, t) => { const lv = compatLevel(c, targetFamily(t)); return lv === 'other' || (lv === 'series' && w !== 'other') ? lv : w || lv; }, null) : null;
    const end = e => { const x = endInstallText(a, e); return x.c === 'good' ? `<span class="good">${ic('chk')}${x.t}</span>` : `<span class="${x.c}">${x.t}</span>`; };
    return `<tr class="${MU.asel.has(f.name) ? 'cur' : ''}" data-key="${esc(f.name)}" data-act="arc-row" data-n="${esc(f.name)}"><td>${tick(MU.asel.has(f.name), 'arc-pick', ` data-n="${esc(f.name)}"`, '选择 ' + f.name, { dis: MU.installing })}</td>
    <th scope="row"><span class="nm"><b title="${esc(fg?.name || an?.name || f.name)}">${esc(fg?.name || an?.name || f.name.replace(/\.(zip|7z|rar|tar\.gz|tgz|dll)$/i, ''))}</b><span class="num">${esc(an?.version || '')}</span></span><span class="sub"><span class="mono">${esc(f.name)}</span>${fg ? ` · Forge ${esc(fg.name)}${fg.latestVersion ? ' ' + esc(fg.latestVersion) : ''}${fg.confidence === 'partial' ? '（模糊匹配）' : ''}` : gh ? ` · GitHub ${esc(gh.name)} ${esc(gh.version)}` : ''}${risky ? '<span class="warn"> · 画质类，不建议装到 Headless</span>' : ''}</span></th>
    <td>${bz ? '<span class="lk dim"><span class="spin"></span>分析中</span>' : a === 'error' ? '<span class="bad">无法识别</span>' : an ? esc(parts) : f.size > 300 * 1048576 ? '<span class="dim">未分析</span><span class="sub">大于 300 MB，需要手动分析</span>' : '<span class="dim">待分析</span>'}</td>
    <td>${an ? compatCell(c, worst, '本包没有标注') : '<span class="dim">—</span>'}</td><td>${end('main')}</td>${hasFika() ? `<td>${end('headless')}</td>` : ''}<td class="r num">${fmtSize(f.size)}</td></tr>`;
  }).join('');
  const busyInstall = MU.installing;
  const picked = [...MU.asel];
  const canUn = picked.some(nm => { const a = D.analysis[nm]; return a?.installed && Object.values(a.installed).some(st => Object.entries(st).some(([k, m]) => k !== 'root' && Object.values(m || {}).some(Boolean))); });
  const instT = !T.length ? '先勾选安装到哪一端' : T.length === 2 ? '安装到两端' : toEnd(T[0]);
  const dir = D.state?.archiveDir || '', noDir = !dir, badDir = archiveDirInvalid();
  const dirText = noDir ? '未设置压缩包目录' : dir;
  const dirCls = badDir ? 'mono bad pth' : noDir ? 'dim pth' : 'mono dim pth';
  const dirTip = noDir ? '尚未设置压缩包目录' : badDir ? '压缩包目录不存在：' + dir : '压缩包目录：' + dir;
  const emptyBox = noDir ? `<div class="pan empty"><b>还没有设置模组压缩包目录</b><p>选一个文件夹用来存放已下载和本地的模组压缩包。原文件夹里的文件不会被移动或删除。</p><button type="button" class="btn pri sm" data-act="arc-dir"${attr('disabled', busyInstall || !!MU.urlBusy)}>选择压缩包目录…</button></div>`
    : badDir ? `<div class="pan empty"><b>压缩包目录不存在</b><p>找不到 <span class="mono">${esc(dir)}</span>，可能已被移动、删除，或所在磁盘未连接。重新选择一个文件夹即可，不影响已安装的模组。</p><button type="button" class="btn pri sm" data-act="arc-dir"${attr('disabled', busyInstall || !!MU.urlBusy)}>重新选择目录…</button></div>`
    : '<div class="pan empty"><b>压缩包目录是空的</b><p>把模组压缩包拖进窗口，或者到模组库下载。</p><button type="button" class="btn sm" data-act="go" data-go="lib">去模组库找</button></div>';
  return `<div class="view col">
  ${MU.dropErr ? `<div class="note bad" role="alert" style="margin-bottom:14px">${ic('warn')}<div><b>${esc(MU.dropErr.name)} 装不了</b><p>${esc(MU.dropErr.msg)}</p>${MU.dropErr.top?.length ? `<p class="mono">压缩包里有：${esc(MU.dropErr.top.slice(0, 8).join('、'))}</p>` : ''}</div>${isArc(MU.dropErr.name) && MU.dropErr.path ? '<button type="button" class="btn sm" data-act="td-open">整理目录结构…</button>' : ''}<button type="button" class="btn sm" data-act="drop-err-x">知道了</button></div>` : ''}
  <section class="drop" aria-label="添加模组">${MU.rec ? `<div class="recing" role="status"><span class="spin"></span><div><b>正在识别 ${esc(MU.rec)}</b><p class="dim">识别完成后会请你确认安装位置。</p></div></div>`
    : `<input type="text" class="fld big${MU.urlErr ? ' no' : ''}" id="arcUrl" placeholder="粘贴链接，或把压缩包、DLL、模组文件夹拖进窗口任意位置" aria-label="模组链接" data-bind="MU.url" value="${esc(MU.url)}" data-enter="url-install"${attr('disabled', MU.urlBusy)}><button type="button" class="btn" data-act="url-install"${attr('disabled', MU.urlBusy)}>${MU.urlBusy === 'install' ? '<span class="spin"></span>' : ''}下载并安装</button><button type="button" class="btn" data-act="url-dl"${attr('disabled', MU.urlBusy)}>${MU.urlBusy === 'dl' ? '<span class="spin"></span>' : ''}仅下载</button><button type="button" class="btn" data-act="arc-pick-file"${attr('disabled', MU.urlBusy)}>选择文件…</button>${MU.urlErr ? `<p class="bad" role="alert">${esc(MU.urlErr)}</p>` : ''}${MU.urlProg ? `<pre class="prog">${esc(MU.urlProg)}</pre>` : ''}<p class="tip">支持 GitHub 项目、Forge、Google Drive、Dropbox、Pixeldrain、MediaFire，以及 zip / 7z / rar / dll 直链。下载并安装会装到下方勾选的端。</p>`}</section>
  <div class="row mf" style="margin-bottom:14px">${srch('MU.aq', '搜索压缩包', '搜索压缩包', MU.aq)}${sel('MU.ac', [['', '全部分类'], ...cats.map(c => [c, c])], MU.ac, '按分类筛选', '', 160)}${seg([['all', '全部', n.all], ['in', '已装', n.in], ['no', '未装', n.no], ['wait', '待分析', n.wait]], MU.af, 'af', '', D.archives.length)}
  <span class="${dirCls}" title="${esc(dirTip)}">${esc(dirText)}</span><button type="button" class="btn" data-act="arc-dir" title="${noDir ? '选择模组压缩包目录' : '更改压缩包目录'}"${attr('disabled', busyInstall || !!MU.urlBusy)}>${hold(noDir ? '选择目录…' : '更改…', ['选择目录…', '更改…'])}</button><button type="button" class="icb bare" data-act="arc-refresh" aria-label="刷新列表" title="刷新列表"${attr('disabled', noDir)}>${MU.reloading ? '<span class="spin"></span>' : ic('refresh')}</button></div>
  ${D.archErr ? `<div class="note bad" style="margin-bottom:14px">${ic('warn')}<div><b>读取压缩包目录失败</b><p>${esc(D.archErr)}</p></div><button type="button" class="btn sm" data-act="arc-refresh">重试</button></div>` : ''}
  ${!noDir && !badDir && D.archives.length ? `<div class="pan tw" data-blend="list"><table class="t fx pick arcs"><thead><tr><th scope="col" class="w-ck">${tick(allOn, 'arc-all', '', '全选当前列表', { mixed: mix })}</th><th scope="col" style="width:34%">压缩包</th><th scope="col" style="width:16%">包含</th><th scope="col" style="width:15%">适配 SPT</th><th scope="col" style="width:11%">${sideLabel('main')}</th>${hasFika() ? '<th scope="col" style="width:11%">Fika 端</th>' : ''}<th scope="col" class="r" style="width:9%">大小</th></tr></thead><tbody>${rows}</tbody></table>${rows ? '' : '<div class="empty"><b>没有符合条件的压缩包</b><button type="button" class="btn sm" data-act="arc-reset">清除筛选</button></div>'}</div>`
    : emptyBox}
  ${selN ? `<section class="act${MU.actIn ? ' fx-in' : ''}" aria-label="批量操作"><b>已选 <span class="num">${selN}</span> 个</b><button type="button" class="lnk dim" data-act="arc-none">取消选择</button>${targetChecks()}<span class="end"><button type="button" class="btn del" data-act="arc-del"${attr('disabled', busyInstall)}>删除</button><button type="button" class="btn gho" data-act="arc-un"${attr('disabled', !canUn || busyInstall)}>卸载…</button><button type="button" class="btn gho" data-act="nm-arc" data-v="pick"${attr('disabled', busyInstall || !!MU.arcBusy)}>命名…</button><button type="button" class="btn gho" data-act="arc-link" title="${selN === 1 ? '选择它来自 Forge 上的哪个模组或哪个 GitHub 项目，装好后就能检查更新' : '一次只能关联一个压缩包'}"${attr('disabled', selN !== 1 || busyInstall)}>关联来源…</button><button type="button" class="btn gho" data-act="arc-enrich"${attr('disabled', busyInstall || !!MU.arcBusy)}>查询 Forge</button><button type="button" class="btn gho" data-act="arc-analyze"${attr('disabled', busyInstall || !!MU.arcBusy)}>重新分析</button><button type="button" class="btn pri" data-act="arc-install"${attr('disabled', !T.length || busyInstall)}>${hold(busyInstall ? '<span class="spin"></span>正在安装' : instT, ['先勾选安装到哪一端', '正在安装'], true)}</button></span></section>` : ''}
  </div>`;
}
const pickArc = (name, on) => { const had = MU.asel.size; if (on) MU.asel.add(name); else MU.asel.delete(name); MU.actIn = !had && MU.asel.size > 0; rerender('mods'); setTimeout(() => { MU.actIn = false; }, 300); };
on('arc-row', (el, e) => { if (e.target.closest('input,button,a')) return; pickArc(el.dataset.n, !MU.asel.has(el.dataset.n)); });
on('arc-pick', el => pickArc(el.dataset.n, el.checked));
on('arc-all', el => { const { list } = arcRows(); const had = MU.asel.size; for (const x of list) if (el.checked) MU.asel.add(x.f.name); else MU.asel.delete(x.f.name); MU.actIn = !had && MU.asel.size > 0; rerender('mods'); });
on('arc-none', () => { MU.asel.clear(); rerender('mods'); });
on('af', el => { MU.af = el.dataset.v; soft('list'); rerender('mods'); });
ACT['MU.aq'] = () => rerender('mods');
ACT['MU.ac'] = () => { soft('list'); rerender('mods'); };
on('arc-reset', () => { MU.aq = ''; MU.af = 'all'; MU.ac = ''; soft('list'); rerender('mods'); });
on('arc-dir', async () => {
  const had = hasArchiveDir(), bad = archiveDirInvalid();
  const hint = bad ? '原目录已不存在，请重新选择一个文件夹存放模组压缩包' : had ? '下载的模组保存在这里，不会移动原目录里的文件' : '下载的模组压缩包会保存在这里，不会移动原目录里的文件';
  const p = await pickFolder({ title: '选择模组压缩包目录', start: D.state?.archiveDir || '', hint });
  if (!p || (p === D.state?.archiveDir && !bad)) return;
  // 换了目录，之前勾选的压缩包就不算数了；选文件夹期间开始的安装仍按原目录进行
  if (await saveConfig({ archiveDir: p }, (had ? '压缩包目录已改为 ' : '压缩包目录已设为 ') + p)) { MU.asel.clear(); rerender('mods'); autoAnalyzeAll(); }
});
on('arc-refresh', async () => { MU.reloading = true; rerender('mods'); await loadArchives(); MU.reloading = false; rerender('mods'); autoAnalyzeAll(); });
on('drop-err-x', () => { MU.dropErr = null; rerender('mods'); });
async function analyzeSelected(enrich) {
  const names = [...MU.asel].filter(n => D.archives.some(f => f.name === n));
  const big = names.filter(n => (D.archives.find(f => f.name === n)?.size || 0) > 300 * 1048576);
  if (!enrich && big.length && !await ask({ title: '有压缩包比较大', text: '下面的压缩包大于 300 MB，分析可能要一段时间。', list: big, ok: '继续分析' })) return;
  for (const n of names) {
    MU.arcBusy = n; rerender('mods');
    log(`${enrich ? '查询 Forge' : '分析'}：${n} …`);
    await analyzeOne(n, enrich);
  }
  MU.arcBusy = ''; D.unified = buildUnifiedMods(); rerender('mods');
  toast(enrich ? `已查询 ${names.length} 个压缩包的 Forge 信息` : `已重新分析 ${names.length} 个压缩包`);
}
on('arc-analyze', () => analyzeSelected(false));
on('arc-enrich', () => analyzeSelected(true));
on('arc-del', async () => {
  const names = [...MU.asel];
  if (!await ask({ title: `删除 ${names.length} 个压缩包？`, text: '从磁盘删除这些文件，不能恢复。已经装好的模组不受影响。', list: names, ok: '删除', danger: true })) return;
  for (const name of names) {
    try { await post('/api/archives/delete', { name }); delete D.analysis[name]; D.archives = D.archives.filter(x => x.name !== name); MU.asel.delete(name); log('已删除压缩包：' + name, 'ok'); }
    catch (e) { log(`删除压缩包失败（${name}）：${e.message}`, 'err'); }
  }
  D.unified = buildUnifiedMods(); rerender('mods');
  toast(`已删除 ${names.length} 个压缩包`);
});
on('arc-un', () => {
  const groups = [...MU.asel].map(name => {
    const it = D.unified.find(x => x.archive?.name === name);
    return it ? { id: it.id, name: it.name, parts: ENDS().flatMap(end => endParts(it, end).map(p => ({ end, mod: p.mod }))) } : null;
  }).filter(g => g && g.parts.length);
  askRemove(groups, groups.length > 1 ? `卸载 ${groups.length} 个压缩包装进去的组件` : undefined);
});
// 批量安装：确认 → 已安装覆盖确认 → 前置依赖 → 安装 → 跨系列的再确认强制安装
on('arc-install', async () => {
  if (MU.installing) return;
  const names = [...MU.asel].filter(n => D.archives.some(f => f.name === n));
  const targets = selectedTargets();
  if (!names.length) return;
  if (!targets.length) { log('请在「安装到」至少勾选一个已设置目录的端', 'err'); return; }
  MU.installing = true; rerender('mods');
  try {
    const already = [];
    for (const n of names) {
      const rec = D.analysis[n];
      if (!rec?.installed) continue;
      const present = targets.flatMap(t => Object.entries(rec.installed[t] || {}).flatMap(([comp, m]) => Object.entries(m || {}).filter(([, v]) => v).map(([k]) => `${sideLabel(t)} · ${PART[comp] || comp}：${k}`)));
      if (present.length) already.push(`${n}：${present.join('；')}`);
    }
    if (!await ask({ title: `安装 ${names.length} 个压缩包到${targets.map(sideLabel).join('和')}？`, text: '安装前请先关闭游戏、服务端和启动器。' + (already.length ? '\n\n下面这些已经装过同名组件，继续会覆盖文件：' : ''), list: already, ok: already.length ? '覆盖安装' : '安装' })) return;
    const plan = await planArchiveDeps(names);
    let flat = [];
    if (plan.length) {
      const seen = new Set();
      for (const p of plan) for (const d of p.deps) { if (seen.has(String(d.id))) continue; seen.add(String(d.id)); flat.push({ ...d, parentId: p.parent.id, parentName: p.parent.name }); }
      const choice = await askDeps(`所选压缩包需要 ${flat.length} 个前置模组`, flat);
      if (choice === 'cancel') { log('已取消安装', 'warn'); return; }
      if (choice !== 'with') flat = [];
    }
    let onConflict;
    if (flat.length) {
      // 先问完所选压缩包的冲突，再开始装前置：取消时前置也还没装
      onConflict = await precheckConflicts('/api/archives/install', { names, targets, forge: forgeHints(names) });
      if (onConflict === null) { log('已取消安装，没有改动任何文件', 'warn'); return; }
      const failed = await installDepsSequential(flat.map(d => ({ dep: d, parent: { id: d.parentId, name: d.parentName } })), targets);
      if (failed.length && !await ask({ title: '有前置没有装上', text: '仍要继续安装所选压缩包吗？已经装好的前置会保留。', list: failed.map(d => d.name), ok: '继续安装' })) { log('已取消安装所选压缩包（已装好的前置保留）', 'warn'); return; }
    }
    for (const n of names) MU.asel.delete(n); // 先取消选择，安装期间的勾选不会被覆盖
    if (await batchInstall(names, targets, false, onConflict) === false) for (const n of names) MU.asel.add(n); // 取消后恢复选择
  } finally { MU.installing = false; await refreshMods(); }
});
async function planArchiveDeps(names) {
  const chosen = new Set(names.map(n => D.analysis[n]?.forge?.id).filter(Boolean).map(String));
  const plan = [];
  for (const name of names) {
    const rec = D.analysis[name], fid = rec?.forge?.id;
    if (!fid) continue;
    try {
      const r = await api('/api/forge/dependencies?id=' + fid + '&version=' + encodeURIComponent(rec.analysis?.version || rec.forge.latestVersion || ''));
      const deps = (r.deps || []).filter(d => !chosen.has(String(d.id)));
      if (deps.length) plan.push({ name, parent: { id: fid, name: rec.forge.name }, deps });
    } catch { /* 查不到前置不阻止安装 */ }
  }
  return plan;
}
async function installDepsSequential(items, targets) {
  const failed = [], lose = (dep, parent, error) => { failed.push(dep); noteLost(parent, [{ ...dep, error }], [], targets); };
  for (const { dep, parent } of items) {
    if (!dep.downloadable || dep.conflict) { lose(dep, parent, dep.conflict ? '版本约束冲突' : '没有适配当前 SPT 版本的发布'); log(`前置 ${dep.name}：${dep.conflict ? '版本约束冲突' : '没有适配当前 SPT 版本的发布'}，请手动安装`, 'warn'); continue; }
    log(`正在安装前置 ${dep.name} v${dep.version}（${parent.name} 需要）…`);
    watchDownloads();
    try {
      const r = await installAsking('/api/forge/install', { id: dep.id, version: dep.version, targets, depFor: parent, confirmExisting: true });
      if (r.cancelled) { lose(dep, parent, '安装时取消了'); log(`已取消安装前置 ${dep.name}`, 'warn'); }
      else if (r.ok) { noteLost(parent, [], [dep], targets); log(`前置 ${dep.name} v${r.version} 安装完成 → ${installedText(r.installed)}`, 'ok'); }
      else { const why = r.compatMismatch ? '版本不兼容（' + r.modCompat + '）' : (r.error || '安装失败'); lose(dep, parent, why); log(`前置 ${dep.name}：${why}`, 'warn'); }
    } catch (e) { lose(dep, parent, e.message); log(`前置 ${dep.name} 安装失败：${e.message}`, 'err', { quiet: !!LOST.busy }); } // 点「重试」时，做完会统一提示一次
  }
  return failed;
}
/** 用户在冲突提示里取消时返回 false */
async function batchInstall(names, targets, force, onConflict) {
  log(`开始安装 ${names.length} 个压缩包${force ? '（强制，跳过版本校验）' : ''}…`);
  try {
    const r = await installAsking('/api/archives/install', { names, targets, force, forge: forgeHints(names), onConflict });
    if (r.cancelled) { log('已取消安装，没有改动这些压缩包涉及的任何文件', 'warn'); return false; }
    const bad = [];
    let ok = 0;
    for (const res of r.results || []) {
      if (res.ok) { if (wroteAny(res.installed)) ok++; log(`${res.name}${res.modName ? '（' + res.modName + '）' : ''}${res.compat ? ' 适配 ' + res.compat : ''} → ${installedText(res.installed)}`, 'ok'); if (res.profileBackup) log(res.profileBackup, 'info'); }
      else if (res.compatMismatch) { bad.push(res.name); log(`${res.name}：${res.error}`, 'warn'); }
      else log(`${res.name}：${res.error}${res.topEntries?.length ? '（压缩包顶层：' + res.topEntries.join('、') + '）' : ''}`, 'err');
    }
    if (bad.length && !force && await ask({ title: `${bad.length} 个模组的版本和目标不是同一系列`, text: '跨系列的模组通常无法使用。仍要强制安装吗？', list: bad, ok: '仍要安装' })) { await batchInstall(bad, targets, true); return; }
    if (ok) toast(`已安装 ${ok} 个压缩包到${targets.map(sideLabel).join('和')}`);
  } catch (e) { log('安装失败：' + e.message, 'err'); }
}
/** 前置依赖确认：返回 'with' | 'skip' | 'cancel' */
async function askDeps(title, deps, skip = '只装本模组') {
  const ok = deps.filter(d => d.downloadable && !d.conflict).length;
  const html = `<p class="dim">缺少前置时模组不能正常运行。可以从 Forge 下载适配当前 SPT 版本的最新前置一起安装。</p><ul class="pan mini">${deps.map(depRow).join('')}</ul>`;
  const v = await choose({ title, html, buttons: [{ v: 'skip', t: skip }, { v: 'with', t: `一起安装前置（${ok}/${deps.length}）`, pri: true }] });
  return v || 'cancel';
}
const depRow = d => `<li><span><b>${d.depth ? '└ ' : ''}${esc(d.name)}</b>${d.parentName ? ` <span class="dim">${esc(d.parentName)} 需要</span>` : ''}</span><span class="dim">${d.version ? 'v' + esc(d.version) : '<span class="bad">没有适配版本</span>'}${d.size ? ' · ' + fmtSize(d.size) : ''}${d.conflict ? ' · <span class="bad">版本冲突</span>' : ''}${d.fika === 'compatible' ? ' · Fika 兼容' : ''}</span></li>`;

// ---------------- 链接下载 ----------------
async function downloadByUrl({ url, mode, targets, autoInstall, onProg }) {
  onProg('正在解析链接并下载…（进度见下方下载任务）');
  watchDownloads();
  const job = await post('/api/prep/download-url', { url, mode, targets, autoInstall });
  return resumeInstall(await watchJob(job.jobId, onProg), targets);
}
async function watchJob(id, onProg) {
  for (;;) {
    const j = await api('/api/jobs?id=' + encodeURIComponent(id));
    onProg?.((j.logs || []).join('\n'));
    if (j.status === 'error') throw new Error(j.error);
    if (j.status === 'done') return j.result;
    await sleep(900);
  }
}
async function runUrl(autoInstall) {
  if (MU.urlBusy) return;
  const url = MU.url.trim();
  MU.urlErr = '';
  if (!url) { MU.urlErr = '先粘贴一个链接'; rerender('mods'); $('#arcUrl')?.focus(); return; }
  if (!/^https?:\/\//i.test(url)) { MU.urlErr = '链接要以 http:// 或 https:// 开头'; rerender('mods'); return; }
  // GitHub 项目主页或发布页：先看有哪些版本和文件，再决定下载哪个
  const page = ghPage(url);
  if (page) { rerender('mods'); return openGet(url, { tag: page.tag }); }
  const targets = autoInstall ? selectedTargets() : [];
  if (autoInstall && !targets.length) { MU.urlErr = '先在批量操作栏或下方勾选要安装到哪一端'; rerender('mods'); return; }
  if (!await ensureArchiveDir()) return;
  MU.urlBusy = autoInstall ? 'install' : 'dl'; MU.urlProg = ''; rerender('mods');
  try {
    const r = await downloadByUrl({ url, mode: 'mod', targets, autoInstall, onProg: t => { MU.urlProg = t.split('\n').slice(-4).join('\n'); rerender('mods'); } });
    const msg = r.installed?.length ? `已下载并安装 ${r.modName || r.file} → ${installedText(r.installed)}` : r.result?.installed?.length ? `已从 Forge 下载并安装 v${r.version} → ${installedText(r.result.installed)}` : `已下载到压缩包目录：${r.file || ''}`;
    log(msg, 'ok'); toast(msg);
    MU.url = ''; MU.urlProg = '';
    if (autoInstall) await loadState(); else await loadArchives();
  } catch (e) { MU.urlErr = e.message; log('链接下载失败：' + e.message, 'err', { quiet: true }); }
  finally { MU.urlBusy = false; rerender('mods'); }
}
on('url-install', () => runUrl(true));
on('url-dl', () => runUrl(false));

// ---------------- 拖入或选择文件：识别后确认安装 ----------------
on('arc-pick-file', async () => {
  try { const r = await post('/api/pick-archive', { kind: 'mod' }); if (r?.path) await handleFiles([r.path]); }
  catch (e) { log(e.message, 'err'); }
});
window.__handleDroppedPaths = paths => { handleFiles(paths).catch(e => log(e.message, 'err')); };
async function handleFiles(paths) {
  if (!hasMain()) { log('请先设置主端目录', 'err'); toast('先设置主端目录，再拖入模组', { k: 'err', act: '去设置', run: () => go('setup') }); return; }
  for (const p of paths) await uploadAndAnalyze(p);
}
async function uploadAndAnalyze(filePath) {
  const name = String(filePath).split(/[\\/]/).pop();
  MU.dropErr = null; MU.rec = name;
  if (U.page !== 'mods') go('mods');
  MU.sub = 'arc'; rerender('mods');
  log(`正在识别：${name} …`);
  try {
    const r = await api('/api/upload', { method: 'POST', filePath });
    MU.rec = ''; rerender('mods');
    await openInstallDialog(name, r);
  } catch (e) {
    MU.rec = '';
    MU.dropErr = { name, path: String(filePath), msg: e.topEntries ? '没有识别到模组文件。支持压缩包、插件 DLL 或模组文件夹；整合包要先解压再把里面的模组拖进来。' : e.message, top: e.topEntries || [] };
    log(`识别失败（${name}）：${e.message}${e.topEntries ? '（顶层内容：' + e.topEntries.join('、') + '）' : ''}`, 'err', { quiet: true });
    rerender('mods');
  }
}
function openInstallDialog(archive, upload) {
  return new Promise(res => {
    const a = upload.analysis;
    const I = { up: upload, archive, name: a.name || archive.replace(/\.(zip|7z|rar|tar|gz|tgz|dll)$/i, ''), tg: { main: hasMain(), headless: false }, deps: [], depsOn: true, busy: false, force: false, err: '', link: null, was: null };
    if (upload.forge?.id) {
      api('/api/forge/dependencies?id=' + upload.forge.id + '&version=' + encodeURIComponent(a.version || upload.forge.latestVersion || '')).then(r => {
        if (!r.deps?.length || !d.box.isConnected) return; I.deps = r.deps; drawDlg(d);
      }).catch(() => {});
    }
    const d = openDlg({
      busy: () => I.busy,
      render: () => {
        const T = ['main', 'headless'].filter(t => I.tg[t]);
        const warn = [];
        if (T.includes('headless') && detected('headless')?.isHeadless) warn.push(`<div class="note">${ic('warn')}<div><p>Fika 端运行 Headless 客户端，只建议装 AI、刷怪这类明确支持 Headless 的模组。${HEADLESS_BAD.some(re => re.test(archive)) ? '<b>这个压缩包看起来是画质或性能类模组，不要装到 Fika 端。</b>' : ''}</p></div></div>`);
        if (a.compat) for (const t of T) {
          const lv = compatLevel(a.compat, targetFamily(t));
          if (lv === 'other') warn.push(`<div class="note bad">${ic('warn')}<div><p>跨系列：模组适配 SPT ${esc(a.compat.label)}，${sideLabel(t)}是 ${esc(targetVer(t))}，通常无法使用。安装时会再确认一次。</p></div></div>`);
          else if (lv === 'series') warn.push(`<div class="note info">${ic('info')}<div><p>模组标注 SPT ${esc(a.compat.label)}，${sideLabel(t)}是 ${esc(targetVer(t))}。同一系列内通常可以直接使用。</p></div></div>`);
        }
        const items = [...a.parts.map(p => `<li><span>${esc(p.label)}</span><span class="mono dim">${esc(p.relBase)}</span></li>`),
          a.serverKeys.length ? `<li><span>服务端模组</span><span class="mono dim">${esc(a.serverKeys.join('、'))}</span></li>` : '',
          a.clientKeys.length ? `<li><span>客户端插件</span><span class="mono dim">${esc(a.clientKeys.join('、'))}</span></li>` : '',
          a.patcherKeys.length ? `<li><span>预补丁</span><span class="mono dim">${esc(a.patcherKeys.join('、'))}</span></li>` : ''].join('');
        return `${dlgHead('安装 ' + I.name, archive)}<div class="db">
        <label class="fl"><span>模组名称</span><input type="text" class="fld" data-bind="INST.name" data-input="inst-name" value="${esc(I.name)}"${attr('disabled', I.busy)}></label>
        <div class="fl"><span>识别到的内容</span><ul class="pan mini">${items}</ul></div>
        ${(a.notes || []).length ? `<div class="note info">${ic('info')}<div>${a.notes.map(n => `<p>${esc(n)}</p>`).join('')}</div></div>` : ''}
        <dl class="dl"><dt>适配</dt><dd>${a.compat ? `SPT <span class="num">${esc(a.compat.label)}</span> <span class="dim">（来自${esc(a.compat.source)}）</span>` : '<span class="dim">没有识别到适配的 SPT 版本</span>'}</dd>${installLinkRow(I)}</dl>
        ${I.deps.length ? `<div class="fl"><span>前置模组</span><ul class="pan mini">${I.deps.map(depRow).join('')}</ul><label class="lbl">${tick(I.depsOn, 'inst-deps', '', '一起安装前置')}从 Forge 下载并一起安装前置</label></div>` : ''}
        <div class="fl"><span>安装到</span><div class="row" style="gap:18px">${['main', 'headless'].filter(t => t === 'main' ? hasMain() : hasFika()).map(t => `<label class="lbl">${tick(I.tg[t], 'inst-tg', ` data-t="${t}"`, '', { dis: I.busy })}${sideLabel(t)} <span class="dim num">SPT ${esc(targetVer(t))}</span></label>`).join('')}</div></div>
        ${warn.join('')}${I.err ? `<div class="note bad" role="alert">${ic('warn')}<div><p>${esc(I.err)}</p></div></div>` : ''}</div>
        <footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x"${attr('disabled', I.busy)}>取消</button><button type="button" class="btn pri" data-act="inst-go"${attr('disabled', !T.length || I.busy)} data-af>${hold(I.busy ? '<span class="spin"></span>正在安装' : '安装', ['正在安装'], true)}</button></span></footer>`;
      },
      onClose: async r => { if (r !== 'done') await post('/api/upload/' + upload.uploadId + '/cancel', {}).catch(() => {}); res(r); },
    });
    window.INST = I; d.I = I;
    keepInstallLink(d, I);
  });
}
on('inst-name', el => { topDlg().I.name = el.value; });
on('inst-tg', el => { const d = topDlg(); d.I.tg[el.dataset.t] = el.checked; drawDlg(d); });
on('inst-deps', el => { topDlg().I.depsOn = el.checked; });
on('inst-go', async () => {
  const d = topDlg(), I = d.I;
  const targets = ['main', 'headless'].filter(t => I.tg[t]);
  if (!targets.length || I.busy) return;
  I.busy = true; I.err = ''; drawDlg(d);
  try {
    const body = { uploadId: I.up.uploadId, targets, name: I.name.trim(), archive: I.archive, force: I.force, ...(I.link ? { forgeId: I.link.id, forgeName: I.link.name, forgeFile: I.link.file || '', forgeVersion: I.link.version } : {}) };
    const cancelled = () => { I.busy = false; drawDlg(d); log('已取消安装，没有改动这个模组涉及的任何文件', 'warn'); };
    if (I.deps.length && I.depsOn) {
      const c = await precheckConflicts('/api/install', body);
      if (c === null) { cancelled(); return; }
      body.onConflict = c;
      const failed = await installDepsSequential(I.deps.map(dep => ({ dep, parent: { id: I.up.forge.id, name: I.up.forge.name } })), targets);
      I.deps = [];
      if (failed.length) { I.busy = false; drawDlg(d); if (!await ask({ title: '有前置没有装上', text: '仍要继续安装这个模组吗？', list: failed.map(x => x.name), ok: '继续安装' })) return; I.busy = true; drawDlg(d); }
    }
    const r = await installAsking('/api/install', body);
    if (r.cancelled) { cancelled(); return; }
    if (I.link) await post('/api/links/auto', { id: I.link.id, on: !!I.link.auto }).catch(e => log('保存自动更新设置失败：' + e.message, 'warn'));
    for (const x of r.results || []) log(`${I.archive} → ${sideLabel(x.project)}：写入 ${x.filesWritten} 个文件${x.skippedServer ? SKIPPED_SERVER_NOTE : ''}${x.serverKeys?.length ? ' | 服务端：' + x.serverKeys.join('、') : ''}${x.clientKeys?.length ? ' | 客户端：' + x.clientKeys.join('、') : ''}${x.note ? ' | ' + x.note : ''}`, 'ok');
    if (r.profileBackup) log(r.profileBackup, 'info');
    I.busy = false;
    closeDlg(d, 'done');
    if (!wroteAny(r.results)) toast(`${I.name} 没有安装：文件都被跳过`, { k: 'warn' });
    else toast(`已安装 ${I.name} 到${targets.map(sideLabel).join('和')}`, { act: '查看', run: () => { MU.sub = 'inst'; MU.q = I.name; go('mods'); rerender('mods'); } });
    await refreshMods();
  } catch (e) {
    I.busy = false;
    if (e.status === 409 && e.mismatches) {
      drawDlg(d);
      if (await ask({ title: '版本不是同一系列', text: '同一系列内的补丁版本不会拦截，跨系列的模组通常无法使用。仍要强制安装吗？', list: e.mismatches.map(m => `${m.projectName}：SPT ${m.projectVersion}，模组适配 ${m.modCompat}`), ok: '仍要安装' })) { I.force = true; ACT['inst-go'](); return; }
      log('已取消安装（版本不兼容）', 'warn');
    } else { I.err = '安装失败：' + e.message; log('安装失败：' + e.message, 'err', { quiet: true }); }
    drawDlg(d);
  }
});

// ---------------- 安装记录：按日期分组，前置挂在主模组下 ----------------
function renderHis() {
  const q = MU.hq.trim().toLowerCase(), F = hasFika();
  const time = it => Date.parse(it.installedAt) || 0;
  const groups = [];
  for (const w of ENDS()) {
    if (MU.hf !== 'all' && MU.hf !== w) continue;
    const ms = modsAt(w)?.manifests || [];
    const byFid = new Map(ms.filter(m => m.forgeId).map(m => [String(m.forgeId), m]));
    const kids = new Map(), isKid = new Set();
    for (const m of ms) { if (!m.depFor) continue; const p = byFid.get(String(m.depFor.id)); if (p && p !== m) { if (!kids.has(p)) kids.set(p, []); kids.get(p).push(m); isKid.add(m); } }
    for (const p of ms.filter(m => !isKid.has(m))) groups.push({ end: w, p, kids: (kids.get(p) || []).sort((a, b) => time(a) - time(b)) });
  }
  groups.sort((a, b) => time(b.p) - time(a.p));
  const match = it => !q || [it.name, it.archive, it.version].some(x => String(x || '').toLowerCase().includes(q));
  // 同一模组同时装到两端（10 分钟内、同名同版本）合并成一行
  const merged = [];
  for (const g of groups) {
    if (!match(g.p) && !g.kids.some(match)) continue;
    const twin = merged.find(x => x.p.name === g.p.name && x.p.version === g.p.version && x.ends.size === 1 && !x.ends.has(g.end) && Math.abs(time(x.p) - time(g.p)) < 600000);
    if (twin) { twin.ends.add(g.end); continue; }
    merged.push({ ...g, ends: new Set([g.end]) });
  }
  const days = new Map();
  for (const g of merged) { const d = new Date(time(g.p)), k = isNaN(d) ? '未知日期' : `${d.getMonth() + 1} 月 ${d.getDate()} 日`; if (!days.has(k)) days.set(k, []); days.get(k).push(g); }
  const row = (m, ends, kid) => `<tr><td class="num dim" style="width:8%">${esc(fmtDate(m.installedAt).split(' ')[1] || '')}</td><th scope="row" style="width:31%"><span class="nm">${kid ? '<span class="dim" style="padding-left:8px">└</span>' : ''}<b title="${esc(m.name)}">${esc(m.name)}</b><span class="num">${esc(m.version || '')}</span>${kid ? '<span class="dim">前置</span>' : m.depFor ? `<span class="dim">${esc(m.depFor.name || '')} 的前置</span>` : m.dependencies?.length ? `<span class="dim">含 ${m.dependencies.length} 个前置</span>` : ''}</span></th><td class="num" style="width:12%">${esc(m.compat || '')}</td><td class="mono dim w" style="width:24%" title="${esc(m.archive || '')}">${esc(m.archive || '')}</td><td style="width:9%"><span class="num">${m.files}</span> 个文件</td><td style="width:16%">${['main', 'headless'].filter(e => ends.has(e)).map((e, i) => `<span class="good"${i ? ' style="margin-left:14px"' : ''}>${ic('chk')}${sideLabel(e)}</span>`).join('')}</td></tr>`;
  const n = merged.length;
  return `<div class="view"><div class="row mf" style="margin-bottom:22px">${srch('MU.hq', '搜索模组或压缩包', '搜索安装记录', MU.hq)}${F ? seg([['all', '全部'], ['main', '主端'], ['headless', 'Fika 端']], MU.hf, 'hf') : ''}<span class="dim push"><span class="num">${n}</span> 次安装</span></div>
  <div data-blend="list">${n ? [...days].map(([d, gs]) => `<section class="day" data-key="${esc(d)}"><h2>${esc(d)}</h2><div class="pan tw"><table class="t fx"><tbody>${gs.map(g => row(g.p, g.ends, false) + g.kids.filter(k => !q || match(k) || match(g.p)).map(k => row(k, g.ends, true)).join('')).join('')}</tbody></table></div></section>`).join('')
    : q || MU.hf !== 'all' ? '<div class="pan empty"><b>没有符合条件的记录</b><button type="button" class="btn sm" data-act="his-reset">清除筛选</button></div>' : '<div class="pan empty"><b>还没有安装记录</b><p>通过管理器安装的模组和它们的前置会记在这里。</p></div>'}</div></div>`;
}
on('hf', el => { MU.hf = el.dataset.v; soft('list'); rerender('mods'); });
ACT['MU.hq'] = () => rerender('mods');
on('his-reset', () => { MU.hq = ''; MU.hf = 'all'; soft('list'); rerender('mods'); });

// ---------------- 模组页 ----------------
R.mods = function renderMods() {
  const el = $('#scr-mods');
  const nIns = D.unified.filter(x => x.anyInstalled).length;
  const tab = (v, t, n) => `<button type="button" class="tab" data-act="mods-sub" data-v="${v}"${MU.sub === v ? ' aria-current="page"' : ''}>${lb(t)}${n != null ? `<span class="num">${n}</span>` : ''}</button>`;
  const end = MU.sub === 'inst' ? `<div class="end">${updateButton()}<button type="button" class="icb bare" data-act="mods-refresh" aria-label="刷新列表" title="刷新列表">${MU.reloading ? '<span class="spin"></span>' : ic('refresh')}</button>${aiReady() && nIns ? `<button type="button" class="btn gho" data-act="nm-mod" aria-label="AI 命名模组" title="给已安装的模组起便于辨认的名称">${ic('spark')}<span>AI 命名…</span></button>` : ''}<button type="button" class="btn gho" data-act="mods-export">导出清单</button><button type="button" class="btn gho" data-act="mods-check">检查兼容性</button><button type="button" class="btn pri" data-act="mods-sub" data-v="arc" data-focus="1">${ic('plus')}添加模组</button></div>`
    : MU.sub === 'arc' ? `<div class="end">${aiReady() && D.archives.length ? `<button type="button" class="btn" data-act="nm-arc" aria-label="AI 命名压缩包" title="给压缩包起便于辨认的文件名">${ic('spark')}AI 命名…</button>` : ''}<button type="button" class="btn" data-act="go" data-go="lib">去模组库找</button></div>` : '';
  const body = !hasMain() && MU.sub !== 'arc' ? `<div class="view"><div class="empty" style="padding-top:110px"><b>还没有设置主端</b><p>设置好装有 SPT 的游戏目录后，这里会列出两端的模组。</p><button type="button" class="btn pri" data-act="go" data-go="setup">安装 SPT</button></div></div>`
    : MU.sub === 'inst' ? renderInst() : MU.sub === 'tag' ? renderTags() : MU.sub === 'arc' ? renderArc() : MU.sub === 'plan' ? renderPlans() : renderHis();
  // 换页签时整块换新，不复用上一页的控件，否则选中条、搜索框会从上一页的位置「飞」过来；各页的滚动位置分别记住
  const was = el.dataset.sub, swap = was && was !== MU.sub;
  if (swap) { MU.top[was] = $('.view', el)?.scrollTop || 0; }
  el.dataset.sub = MU.sub;
  morph(el, `<header class="head"><h1>模组</h1><nav class="tabs" data-ind aria-label="模组" style="${digits(Math.max(10, nIns, D.archives.length))}">${tab('inst', '已安装', nIns)}${tab('tag', '分类')}${tab('arc', '压缩包', D.archives.length)}${tab('his', '安装记录')}${tab('plan', '方案')}</nav>${end}</header><div class="body-${MU.sub}" data-key="sub-${MU.sub}" style="display:contents">${body}</div>`);
  if (swap && MU.top[MU.sub]) $('.view', el)?.scrollTo(0, MU.top[MU.sub]);
  if (toastBox.childElementCount) placeToasts(); // 批量操作栏出现或收起时，提示跟着让位
};
ENTER.mods = () => { refreshMods().then(() => autoAnalyzeAll()); };
