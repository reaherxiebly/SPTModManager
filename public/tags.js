'use strict';
/* 标签与分类：用户自己建标签、给模组打标签；「模组 → 分类」按标签查看，整类开关。不依赖 AI */
const TG = { tags: [], mods: [], idx: new Map(), sel: '', q: '', loaded: false };
bindRoot('TG', TG);
const TAG_COLORS = [['g', '绿'], ['b', '蓝'], ['v', '紫'], ['r', '红'], ['o', '橙'], ['y', '黄'], ['t', '青'], ['s', '灰']];

/** 归一化后什么都不剩的名字（只有俄文、假名、韩文）退回用小写原名，和后端一致 */
const tagKey = s => normModKey(s) || String(s || '').trim().toLowerCase();
/** 识别一个模组的键：来源可靠的 Forge 编号、组件名、压缩包名（没分析过的压缩包只有它） */
function modKeys(it) {
  const an = it.archive?.analysis, parts = SLOTS.flatMap(s => it.slots[s].installed);
  const names = [...parts.map(m => m.key), ...(an?.serverKeys || []), ...(an?.clientKeys || []), ...(an?.patcherKeys || [])].map(tagKey).filter(Boolean).map(k => 'k:' + k);
  // 有自己的压缩包就只认它：公共库常常是别的整合包带进来的，组件上记的是那个整合包的名字。
  // 从另一端复制过来的，记的是「从主端复制」这类说明，也不算
  const arcs = (it.archive ? [it.archive.name] : parts.map(m => m.archive)).filter(n => /\.(zip|7z|rar|tar|gz|tgz|dll)$/i.test(n || '')).map(n => 'a:' + n.trim().toLowerCase());
  if (!names.length && !arcs.length) names.push('k:' + tagKey(it.rawName));
  return [...new Set([...(it.forgeSure ? ['f:' + it.forgeSure] : []), ...names, ...arcs])];
}
const forgeKey = keys => keys.find(k => k.startsWith('f:'));
/** 一条标签记录和一个模组有多像：来源编号相同 4，压缩包相同 3，组件完全相同 2，组件一半以上相同 1.5 到 2，否则 0 */
function tagScore(keys, e) {
  const f = forgeKey(keys), ef = forgeKey(e.keys);
  if (f && ef) return f === ef ? 4 : 0; // 来源不同就不是同一个模组，哪怕文件夹同名
  if (keys.some(k => k[0] === 'a' && e.keys.includes(k))) return 3;
  const mine = keys.filter(k => k[0] === 'k'), theirs = e.keys.filter(k => k[0] === 'k'), both = mine.filter(k => theirs.includes(k)).length;
  const same = both / (mine.length + theirs.length - both);
  return same >= .5 ? 1 + same : 0;
}
function bestEntry(it) {
  const keys = modKeys(it); let best = null;
  for (const e of new Set(keys.flatMap(k => TG.idx.get(k) || []))) { const s = tagScore(keys, e); if (s > (best?.s || 0)) best = { e, s }; }
  return best;
}
/** 模组 → 标签记录，每个模组最多一条。只沾一点边的（例如自带公共库的模组和公共库本身），有更像的模组时不算 */
function matchEntries(items) {
  const got = items.map(it => [it.id, TG.mods.length ? bestEntry(it) : null]), top = new Map();
  for (const [, b] of got) if (b) top.set(b.e, Math.max(top.get(b.e) || 0, b.s));
  return new Map(got.map(([id, b]) => [id, b && (b.s >= 2 || b.s === top.get(b.e)) ? b.e : null]));
}
function tagEntries() {
  if (TG.map && TG.mapList === D.unified && TG.mapMods === TG.mods) return TG.map;
  TG.map = matchEntries(D.unified); TG.mapList = D.unified; TG.mapMods = TG.mods;
  return TG.map;
}
const entryOf = it => { const map = tagEntries(); return map.has(it.id) ? map.get(it.id) : bestEntry(it)?.e || null; };
/** 某个模组的标签，按标签列表的顺序 */
function tagsOf(it) { const e = entryOf(it); return e ? TG.tags.filter(t => e.tags.includes(t.id)) : []; }
const tagRef = it => ({ ref: entryOf(it)?.id || '', keys: modKeys(it), name: it.rawName });
function takeTags(r) {
  TG.tags = r.tags || []; TG.mods = r.mods || []; TG.loaded = true;
  TG.idx = new Map();
  for (const e of TG.mods) for (const k of e.keys) { if (!TG.idx.has(k)) TG.idx.set(k, []); TG.idx.get(k).push(e); }
  D.unified = titled(D.unified); // 改过的名称也记在这里
  if (TG.sel && TG.sel !== '-' && TG.sel !== CORE_TAG_ID && !TG.tags.some(t => t.id === TG.sel)) TG.sel = '';
  rerender('mods'); redrawDlgs();
}
async function loadTags() { try { takeTags(await api('/api/tags')); } catch (e) { log('读取标签失败：' + e.message, 'err'); } }
/** 执行一次标签操作，返回后端结果 */
async function applyTags(body) {
  let r; try { r = await post('/api/tags/apply', body); } catch (e) { throw new Error('保存标签失败：' + e.message); }
  takeTags(r); return r;
}
/** 能分类的模组：装着的，以及打过标签但暂时没装的。旧版压缩包还在目录里时，同一个模组只算一次 */
function taggable() {
  const num = v => String(v || '').split('.').map(n => parseInt(n, 10) || 0), seen = new Set(), keep = new Set();
  for (const it of [...D.unified].sort((a, b) => b.anyInstalled - a.anyInstalled || cmpVer(num(b.version), num(a.version)))) {
    const e = entryOf(it);
    if (it.anyInstalled || (e?.tags.length && !seen.has(e))) keep.add(it);
    if (e) seen.add(e);
  }
  return D.unified.filter(it => keep.has(it));
}
const CORE_TAG_ID = '__core__';
const tagChip = t => `<span class="utag tc-${esc(t.color)}">${esc(t.name)}</span>`;
const coreTagChip = () => `<span class="utag core" title="SPT 核心组件，系统强制标注，不可更改或删除">${ic('lock')}核心</span>`;
/** 当前可见端中顶替了该核心组件的替换记录摘要 */
function replacedInfo(it) {
  const ends = new Set(ENDS());
  const items = (it.replacedBy || []).filter(r => ends.has(r.end));
  const names = [...new Set(items.map(r => r.modName || r.archive || '第三方模组').filter(Boolean))];
  const files = [...new Set(items.map(r => r.rel).filter(Boolean))];
  const targets = [...new Map(items.filter(r => r.canRestore).map(r => [`${r.end}|${r.component}|${r.key}`, { end: r.end, component: r.component, key: r.key }])).values()];
  return { items, names, files, targets };
}
const replaceSub = it => {
  if (!it.core) return '';
  const rep = replacedInfo(it);
  if (!rep.names.length) return '';
  const label = `已被 ${rep.names.join('、')} 替换`;
  return `<span class="rep-sub" title="${esc(`${label}（${rep.files.join('、')}）；核心标签与防删除保护保持不变`)}">${esc(label)}</span>`;
};
/** 列表里名称后面的标签：最多两个，其余合成 +N */
function tagChips(it, max = 2) {
  const list = tagsOf(it);
  if (!list.length) return '';
  const more = list.slice(max);
  return `<span class="utags">${list.slice(0, max).map(tagChip).join('')}${more.length ? `<span class="utag tc-s" title="${esc(more.map(t => t.name).join('、'))}">+${more.length}</span>` : ''}</span>`;
}
/** 详情面板里的标签行 */
const tagLine = it => { const list = tagsOf(it); return `<div class="row" style="gap:5px;margin-top:10px">${it.core ? coreTagChip() : ''}${list.map(tagChip).join('')}<button type="button" class="btn gho xs" data-act="tag-pick" data-id="${esc(it.id)}">${ic('tag', 'width:13px;height:13px')}${list.length ? '编辑' : '添加标签'}</button></div>`; };

// ---------------- 分类页 ----------------
/** 当前分类和列出来的模组（搜索后只剩搜到的），整类开关也只作用于列出来的 */
function tagView() {
  const all = taggable(), cores = all.filter(it => it.core);
  if (!TG.sel || (TG.sel === CORE_TAG_ID && !cores.length)) TG.sel = cores.length ? CORE_TAG_ID : (TG.tags[0]?.id || '-');
  const isCore = TG.sel === CORE_TAG_ID && cores.length > 0;
  const none = all.filter(it => !it.core && !tagsOf(it).length), cur = isCore ? null : TG.tags.find(t => t.id === TG.sel), q = TG.q.trim().toLowerCase();
  const pool = isCore ? cores : cur ? all.filter(it => tagsOf(it).some(t => t.id === cur.id)) : none;
  return { all, cores, isCore, none, cur, q, pool, list: pool.filter(it => !q || [it.name, it.author, it.core ? '核心' : '', ...replacedInfo(it).names, ...tagsOf(it).map(t => t.name)].some(x => String(x || '').toLowerCase().includes(q))) };
}
function renderTags() {
  const { all, cores, isCore, none, cur, q, pool, list } = tagView(), count = id => all.filter(it => tagsOf(it).some(t => t.id === id)).length;
  const busy = list.some(it => ENDS().some(e => pendingOf(it.id, e).length));
  const can = to => !busy && list.some(it => ENDS().some(e => { const s = endState(it, e); return s && s !== String(to) && endParts(it, e).some(p => !p.mod.protected); }));
  const allBtn = to => `<button type="button" class="btn" data-act="tag-all" data-to="${to ? 1 : ''}"${attr('disabled', !can(to))}${busy ? ' title="正在处理，完成前不能再改"' : ''}>${hold(q ? `${to ? '开启' : '关闭'}这 ${list.length} 个` : to ? '全部开启' : '全部关闭', [`开启这 ${pool.length} 个`])}</button>`;
  const rows = list.map(it => {
    const others = tagsOf(it).filter(t => t.id !== cur?.id);
    const compat = modCompatOf(it);
    return `<tr data-key="${esc(it.id)}"><th scope="row"><span class="nm"><button type="button" class="tn" data-act="tag-open" data-id="${esc(it.id)}" title="${esc(it.name)}，查看详情">${esc(it.name)}</button>${!isCore && it.core ? coreTagChip() : ''}<span class="num">${esc(it.version)}</span></span>${replaceSub(it)}</th><td><span class="row" style="gap:4px">${others.map(tagChip).join('')}</span></td><td>${compatCell(compat, itemLevel(it), it.core && !compat ? '随 SPT' : (it.compatLabel || '未标注'))}</td>${ENDS().map(e => `<td class="c">${endCell(it, e)}</td>`).join('')}<td class="r"><span class="row" style="gap:2px;justify-content:flex-end;flex-wrap:nowrap"><button type="button" class="icb bare" data-act="tag-pick" data-id="${esc(it.id)}" aria-label="编辑 ${esc(it.name)} 的标签" title="编辑标签">${ic('tag')}</button>${cur ? `<button type="button" class="icb bare" data-act="tag-out" data-id="${esc(it.id)}" aria-label="把 ${esc(it.name)} 移出「${esc(cur.name)}」" title="移出这个分类">${ic('x')}</button>` : ''}</span></td></tr>`;
  }).join('');
  const ct = (id, name, n, cls, dot = '') => `<button type="button" class="ct ${cls}" data-key="${esc(id)}" data-act="tag-sel" data-v="${esc(id)}" aria-current="${TG.sel === id}"><span class="tdot"${dot}></span><span>${esc(name)}</span><span class="num">${n}</span></button>`;
  const coreCt = cores.length ? `<button type="button" class="ct" data-key="${CORE_TAG_ID}" data-act="tag-sel" data-v="${CORE_TAG_ID}" aria-current="${isCore}"><span class="clk">${ic('lock')}</span><span>核心</span><span class="num">${cores.length}</span></button><hr>` : '';
  const emptyT = q ? `没有找到「${TG.q.trim()}」` : isCore ? '当前没有核心组件' : cur ? '这个分类还没有模组' : all.length ? '每个模组都有标签了' : '还没有安装模组';
  return `<div class="split cat"><nav class="cats" aria-label="标签">${coreCt}${TG.tags.map(t => ct(t.id, t.name, count(t.id), 'tc-' + esc(t.color))).join('')}${TG.tags.length ? '<hr>' : ''}${ct('-', '没有标签', none.length, 'tc-s', ' style="background:none;border:1.5px solid var(--line2)"')}<button type="button" class="btn gho sm" style="margin-top:8px;align-self:flex-start" data-act="tag-new">${ic('plus')}新建标签</button></nav>
  <div class="view" data-blend="side"><div class="row ${cur ? 'tc-' + esc(cur.color) : ''}" style="margin-bottom:14px;gap:12px">${isCore ? `<span class="utag core">${ic('lock')}系统强制</span>` : cur ? '<span class="tdot"></span>' : ''}<h2 style="font-size:16px">${esc(isCore ? '核心' : cur?.name || '没有标签')}</h2><span class="dim">${isCore ? `<span class="num">${cores.length}</span> 个 SPT 核心组件，不可关闭或删除` : `<span class="num">${pool.length}</span> 个模组`}</span>${cur ? `<span class="row push" style="gap:6px"><button type="button" class="btn sm gho" data-act="tag-edit">编辑标签</button><button type="button" class="btn sm del" data-act="tag-del">删除标签</button></span>` : !isCore && aiReady() && none.length ? `<button type="button" class="btn sm push" data-act="tag-ai">${ic('spark')}让 AI 分类</button>` : ''}</div>
  ${!TG.tags.length && all.length && !isCore ? `<div class="note info" style="margin-bottom:14px">${ic('info')}<div><p>给模组打上标签，同一个标签的模组就归到一类，可以一起查看和开关。</p></div><button type="button" class="btn sm" data-act="tag-new">新建标签</button></div>` : ''}
  ${pool.length ? `<div class="row mf" style="margin-bottom:14px">${srch('TG.q', '在这个分类里搜索', '搜索这个分类', TG.q)}${cur ? `<span class="row push" style="gap:8px">${allBtn(true)}${allBtn(false)}<button type="button" class="btn pri" data-act="tag-add">${ic('plus')}添加模组…</button></span>` : ''}</div>` : ''}
  ${pool.length ? `<div class="pan tw"><table class="t fx mods"><thead><tr><th scope="col">模组</th><th scope="col" class="w-g">${cur ? '其他标签' : '标签'}</th><th scope="col" class="w-s">适配 SPT</th><th scope="col" class="c w-c">${sideLabel('main')}</th>${hasFika() ? '<th scope="col" class="c w-c">Fika 端</th>' : ''}<th scope="col" class="w-x"><br></th></tr></thead><tbody>${rows}</tbody></table>${rows ? '' : `<div class="empty"><b>${esc(emptyT)}</b></div>`}</div>`
    : `<div class="pan empty"><b>${esc(emptyT)}</b>${cur && !q ? '<button type="button" class="btn sm" data-act="tag-add">添加模组…</button>' : ''}</div>`}
  ${MODQ.ops[0] ? `<div class="row" style="margin-top:12px"><span class="spin dim"></span><span>${esc(MODQ.ops[0].text)}</span>${MODQ.ops.length > 1 ? `<span class="dim">另有 ${MODQ.ops.length - 1} 项在排队</span><button type="button" class="btn gho sm" data-act="q-cancel">取消排队</button>` : ''}</div>` : ''}</div></div>`;
}
const tagCur = () => TG.tags.find(t => t.id === TG.sel);
const modOf = id => D.unified.find(x => x.id === id);
on('tag-sel', el => { TG.sel = el.dataset.v; TG.q = ''; soft('side', 0, 'side'); rerender('mods'); });
ACT['TG.q'] = () => rerender('mods');
on('tag-open', el => { const it = modOf(el.dataset.id); if (!it) return; Object.assign(MU, { sub: 'inst', q: '', f: it.anyInstalled ? 'all' : 'no', mc: 'all', sel: it.id, ed: null }); soft('tab', -1); rerender('mods'); });
on('tag-all', el => { const { cur, list } = tagView(); if (cur) for (const it of list) for (const e of ENDS()) flipEnd(it, e, !!el.dataset.to); });
on('tag-out', async el => {
  const it = modOf(el.dataset.id), cur = tagCur(); if (!it || !cur) return;
  await applyTags({ op: 'assign', items: [tagRef(it)], remove: [cur.id] });
  log(`已把 ${it.name} 移出「${cur.name}」`, 'ok');
  toast(`已把 ${it.name} 移出「${cur.name}」`, { act: '撤销', run: () => applyTags({ op: 'assign', items: [tagRef(modOf(it.id) || it)], add: [cur.id] }) });
});
async function deleteTag(cur) {
  const index = TG.tags.indexOf(cur), items = TG.mods.filter(e => e.tags.includes(cur.id)).map(e => ({ ref: e.id, keys: e.keys, name: e.name }));
  await applyTags({ op: 'delete', id: cur.id });
  log(`已删除标签「${cur.name}」（${items.length} 个模组用过它）`, 'ok');
  toast(`已删除标签「${cur.name}」`, { act: '撤销', run: () => applyTags({ op: 'restore', tag: cur, index, items }).then(() => { TG.sel = cur.id; rerender('mods'); }) });
}
on('tag-del', () => { const cur = tagCur(); if (cur) return deleteTag(cur); });

// ---------------- 弹窗：给一个模组选标签 ----------------
on('tag-pick', (el, e) => {
  e?.stopPropagation();
  const it = modOf(el.dataset.id); if (!it) return;
  const P = { q: '', id: it.id };
  const d = openDlg({
    cls: 'n',
    render: () => {
      const cur = modOf(P.id) || it, mine = tagsOf(cur), q = P.q.trim().toLowerCase();
      const list = TG.tags.filter(t => !q || t.name.toLowerCase().includes(q)), exact = q === '核心' || TG.tags.some(t => t.name.toLowerCase() === q);
      const coreRow = cur.core && (!q || '核心'.includes(q)) ? `<li data-key="${CORE_TAG_ID}"><label class="pk sys">${tick(true, '', '', '核心（系统强制）', { dis: true })}<span>核心 <small class="dim">系统强制，不可更改</small></span><span class="utag core">核心</span></label></li>` : '';
      return `${dlgHead(`${cur.name} 的标签`)}<div class="db" style="gap:10px"><input type="text" class="fld" data-af maxlength="24" placeholder="搜索，或输入新标签的名字" aria-label="搜索或新建标签" data-bind="TGX.q" data-input="tp-q" data-enter="tp-new" value="${esc(P.q)}"><div class="pan" style="min-height:210px;max-height:300px;overflow:auto"><ul>${coreRow}${list.map(t => `<li data-key="${esc(t.id)}"><label class="pk tc-${esc(t.color)}">${tick(mine.includes(t), 'tp-t', ` data-id="${esc(t.id)}"`)}<span>${esc(t.name)}</span><span class="tdot"></span></label></li>`).join('')}</ul>${q && !exact ? `<button type="button" class="more" style="padding:11px 14px" data-act="tp-new">${ic('plus')}新建标签「${esc(P.q.trim())}」</button>` : ''}${!TG.tags.length && !q && !coreRow ? '<div class="empty" style="padding:30px 20px">输入名字，建第一个标签</div>' : ''}</div></div><footer class="df"><span class="end"><button type="button" class="btn pri" data-act="dlg-x">完成</button></span></footer>`;
    },
  });
  d.P = P; d.it = it;
});
on('tp-q', el => { const d = topDlg(); d.P.q = el.value; drawDlg(d); });
on('tp-t', el => applyTags({ op: 'assign', items: [tagRef(modOf(topDlg().P.id) || topDlg().it)], [el.checked ? 'add' : 'remove']: [el.dataset.id] }));
on('tp-new', async () => {
  const d = topDlg(), name = d.P.q.trim(); if (!name) return;
  if (name === '核心') { toast('「核心」为系统强制标签，不能手动创建', { k: 'warn' }); return; }
  const old = TG.tags.find(t => t.name.toLowerCase() === name.toLowerCase());
  const item = tagRef(modOf(d.P.id) || d.it);
  await applyTags(old ? { op: 'assign', items: [item], add: [old.id] } : { op: 'create', name, items: [item] });
  d.P.q = ''; const i = d.box.querySelector('input'); if (i) i.value = '';
  drawDlg(d);
});

// ---------------- 弹窗：新建、编辑标签 ----------------
function editTag(tag) {
  const used = c => TG.tags.filter(t => t.color === c).length;
  const E = { name: tag?.name || '', color: tag?.color || [...TAG_COLORS].sort((a, b) => used(a[0]) - used(b[0]))[0][0], err: '', busy: false };
  const d = openDlg({
    cls: 'n',
    render: () => `${dlgHead(tag ? '编辑标签' : '新建标签')}<div class="db"><label class="fl"><span>名称</span><input type="text" class="fld${E.err ? ' no' : ''}" data-af maxlength="24" placeholder="例如：画面、联机必备" data-bind="TGX.n" data-input="te-n" data-enter="te-ok" value="${esc(E.name)}">${E.err ? `<span class="bad" role="alert">${esc(E.err)}</span>` : ''}</label><div class="fl"><span>颜色</span><div class="cols" role="group" aria-label="颜色">${TAG_COLORS.map(([c, n]) => `<button type="button" class="tc-${c}" data-act="te-c" data-v="${c}" aria-pressed="${E.color === c}" aria-label="${n}" title="${n}"><i></i></button>`).join('')}</div></div></div><footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x">取消</button><button type="button" class="btn pri" data-act="te-ok"${attr('disabled', !E.name.trim() || E.busy)}>${tag ? '保存' : '新建'}</button></span></footer>`,
  });
  d.E = E; d.tag = tag;
}
on('te-n', el => { const d = topDlg(); d.E.name = el.value; d.E.err = ''; drawDlg(d); });
on('te-c', el => { const d = topDlg(); d.E.color = el.dataset.v; drawDlg(d); });
on('te-ok', async () => {
  const d = topDlg(), { E, tag } = d, name = E.name.trim();
  if (!name || E.busy) return;
  if (name === '核心') { E.err = '「核心」为系统强制标签，不能手动创建或修改'; drawDlg(d); return; }
  if (TG.tags.some(t => t.id !== tag?.id && t.name.toLowerCase() === name.toLowerCase())) { E.err = `已经有「${name}」这个标签了`; drawDlg(d); return; }
  E.busy = true;
  try {
    const r = await applyTags(tag ? { op: 'update', id: tag.id, name, color: E.color } : { op: 'create', name, color: E.color });
    if (r.created) { TG.sel = r.created; rerender('mods'); }
    closeDlg(d);
  } catch (e) { E.err = e.message; } finally { E.busy = false; drawDlg(d); }
});
on('tag-new', () => editTag(null));
on('tag-edit', () => { const cur = tagCur(); if (cur) editTag(cur); });

// ---------------- 弹窗：往一个标签里加模组 ----------------
on('tag-add', () => {
  const cur = tagCur(); if (!cur) return;
  const A = { q: '', pick: new Set() };
  const d = openDlg({
    render: () => {
      const q = A.q.trim().toLowerCase(), pool = D.unified.filter(it => it.anyInstalled && !tagsOf(it).some(t => t.id === cur.id));
      const list = pool.filter(it => !q || [it.name, it.author].some(x => String(x || '').toLowerCase().includes(q)));
      return `${dlgHead(`添加模组到「${cur.name}」`)}<div class="db" style="gap:10px"><input type="text" class="fld" data-af placeholder="搜索已安装的模组" aria-label="搜索已安装的模组" data-bind="TGX.a" data-input="ta-q" value="${esc(A.q)}"><ul class="pan" style="height:330px;overflow:auto">${list.map(it => `<li data-key="${esc(it.id)}"><label class="pk">${tick(A.pick.has(it.id), 'ta-t', ` data-id="${esc(it.id)}"`)}<b>${esc(it.name)}</b><span class="dim">${esc(tagsOf(it).map(t => t.name).join('、') || it.author || '')}</span></label></li>`).join('') || `<li><div class="empty">${pool.length ? '没有找到' : '已安装的模组都在这个分类里了'}</div></li>`}</ul></div><footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x">取消</button><button type="button" class="btn pri" data-act="ta-ok"${attr('disabled', !A.pick.size)}>添加 <span class="num">${A.pick.size}</span> 个</button></span></footer>`;
    },
  });
  d.A = A; d.tag = cur;
});
on('ta-q', el => { const d = topDlg(); d.A.q = el.value; drawDlg(d); });
on('ta-t', el => { const d = topDlg(), s = d.A.pick; el.checked ? s.add(el.dataset.id) : s.delete(el.dataset.id); drawDlg(d); });
on('ta-ok', async () => {
  const d = topDlg(), items = [...d.A.pick].map(modOf).filter(Boolean).map(tagRef);
  await applyTags({ op: 'assign', items, add: [d.tag.id] });
  closeDlg(d); toast(`已添加 ${items.length} 个模组到「${d.tag.name}」`);
});
