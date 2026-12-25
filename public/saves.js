'use strict';
/*
 * 存档：读取两端的存档，对照现在的或新版的 SPT 检查，修复，从旧目录带过来，换算以后核对。
 * 判断和修改都在后端（saves.rs）。改动前自动备份，服务端运行时不能改。
 */
const SV = { st: '', err: '', list: [], cur: '', to: 'cur', chk: {}, run: '', baks: {}, bakAll: false, more: false, req: 0, act: '', active: '', remote: '', show: Object.fromEntries(store.get('spt-mm.savesShown', '').split(',').filter(Boolean).map(k => [k, true])) };
bindRoot('SV', SV);
const saves = (action, body) => post('/api/saves/' + action, body);
const svKey = s => `${s.end}|${s.id}`;
/** 存档归谁由后端判断（save_owner.rs）：user 玩家正在用的，idle 现在的服务端不会读的，bot 是 Headless 客户端的 */
const svOf = role => SV.list.filter(s => s.role === role);
const svUser = s => s.role === 'user', svBot = s => s.role === 'bot';
/** 列出来的存档：默认只有玩家正在用的，另外两组展开了才算 */
const svShown = () => [...svOf('user'), ...(SV.show.idle ? svOf('idle') : []), ...(SV.show.bot ? svOf('bot') : [])];
const svCur = () => { const l = svShown(); return l.find(s => svKey(s) === SV.cur) || l[0] || null; };
/** 端的名字放进中文句子里：「Fika 端」前面空一格 */
const sp = w => /^[A-Za-z]/.test(w) ? ' ' + w : w;
/** 现在用的服务端在哪一端 */
const svHome = () => hasFika() ? sideLabel(SV.active || 'main') : '';
const svName = s => svBot(s) ? 'Headless' : s.summary?.nickname || (s.error ? s.file : '还没有角色');
const svInitial = s => s.error || !s.summary?.nickname ? '?' : [...svName(s)][0].toUpperCase();
const svSide = s => String(s.summary?.side || '').toUpperCase();
const svN = n => Number(n || 0).toLocaleString('en-US');
function svWhen(ms) {
  const d = new Date(ms), day = x => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime(), ago = Math.round((day(new Date()) - day(d)) / 864e5), t = `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
  return ago === 0 ? `今天 ${t}` : ago === 1 ? `昨天 ${t}` : `${d.getFullYear() === new Date().getFullYear() ? '' : d.getFullYear() + ' 年 '}${d.getMonth() + 1} 月 ${d.getDate()} 日 ${t}`;
}
const svEdition = e => !e ? '' : `${{ Standard: '标准' }[e] || e} 版`.replace('标准 版', '标准版');
const svSub = s => s.error ? '读不出来' : !s.ready ? '还没有创建角色' : `${s.summary.level} 级 · ${svSide(s)}`;
/** 改存档之前服务端必须关着：运行中的服务端会把旧内容写回来 */
const svBusy = () => grp('server').running || !!grp('inactiveServer').count;
on('sv-stop', () => grp('server').running ? stopAll() : control('inactiveServer', 'stop'));
const svStopNote = why => svBusy() ? `<div class="note">${ic('warn')}<div><b>先停止服务端</b><p>${why}</p></div><button type="button" class="btn sm" data-act="sv-stop"${attr('disabled', PS.busy)}>停止全部</button></div>` : '';
const svDraw = () => rerender('save', 'savedlg', 'upgrade', 'launch');

// ---------------- 读取和检查 ----------------
/** quiet：已经有列表时不显示正在读取。warm：启动后先读好放着，不检查，读不到也不提示 */
async function loadSaves(quiet, warm) {
  const req = ++SV.req, dirs = `${D.state?.mainPath || ''}|${D.state?.headlessPath || ''}|${farAddr()}`;
  if (dirs !== SV.dirs) Object.assign(SV, { dirs, st: '', list: [], chk: {}, baks: {} }); // 换了目录，不能先显示原来那边的
  if (!hasMain()) { SV.st = 'ok'; SV.list = []; svDraw(); return; }
  const first = !SV.list.length;
  if (!quiet || SV.st !== 'ok') SV.st = 'load';
  svDraw();
  try {
    // 备份和列表一起读，一次显示完整，下面的内容不会晚一拍再往下长
    const [r] = await Promise.all([saves('list', {}), ...ENDS().map(end => api('/api/profile-backups?project=' + end).then(b => { SV.baks[end] = b.backups || []; }, () => {}))]);
    if (req !== SV.req) return;
    SV.list = r.saves.sort((a, b) => !!b.last - !!a.last); SV.active = r.active || ''; SV.remote = r.remote || '';
    SV.st = 'ok'; SV.err = '';
    if (!svShown().some(s => svKey(s) === SV.cur)) SV.cur = svCur() ? svKey(svCur()) : '';
  } catch (e) {
    if (req !== SV.req) return;
    if (warm) { SV.st = ''; return; }
    SV.st = 'err'; SV.err = e.message; log('读取存档失败：' + e.message, 'err', { quiet: true });
  }
  if (first) arrive('save');
  svDraw();
  if (SV.st !== 'ok' || warm) return;
  await svCheckAll(req);
}
/** 上次检查列出了几行。检查期间先把位置占好，结果出来时下面的内容不会往下掉 */
const svRowsSeen = () => { try { return JSON.parse(store.get('spt-mm.svRows', '{}')); } catch { return {}; } };
function svRowsKeep(s, to, n) { const m = svRowsSeen(), k = svKey(s) + '|' + to; if ((m[k] || 0) === n) return; if (n) m[k] = n; else delete m[k]; store.set('spt-mm.svRows', JSON.stringify(m)); }
const svChk = (s, to = 'cur') => SV.chk[svKey(s) + '|' + to];
async function svCheck(s, to = 'cur') {
  const key = svKey(s) + '|' + to, n = newSpt();
  if (!s.ready || s.error || (to === 'new' && !n)) return;
  try { SV.chk[key] = { r: await saves('check', { id: s.id, end: s.end, ...(to === 'new' ? { version: n.v } : {}) }), v: to === 'new' ? n.v : '' }; }
  catch (e) { SV.chk[key] = { err: e.message }; }
}
/** 一个一个来：每次要把模组文件翻一遍，不和别的抢磁盘 */
async function svCheckAll(req = SV.req) {
  const first = svCur(), order = svShown().sort((a, b) => (b === first) - (a === first));
  // 新版的也先查好，切换时马上有结果，下面的内容不会先收起来再展开
  for (const to of !newSpt() ? ['cur'] : SV.to === 'new' ? ['new', 'cur'] : ['cur', 'new']) for (const s of order) {
    const had = svChk(s, to);
    await svCheck(s, to);
    if (req !== SV.req) return;
    if (!had && s === svCur() && to === SV.to) arrive('save', 'side');
    svDraw();
  }
}
ENTER.save = () => loadSaves(true);
/** 启动后空下来就把列表读好，第一次打开这一页马上有内容 */
const warmSaves = () => { if (hasMain() && !SV.st) loadSaves(true, true); };
on('sv-again', async () => { if (SV.act) return; SV.act = 'load'; await loadSaves(); SV.act = ''; if (SV.st === 'ok') toast('存档列表已刷新'); rerender('save'); });
on('sv-pick', el => { if (el.dataset.k === SV.cur) return; SV.cur = el.dataset.k; SV.bakAll = false; soft('side', 0, 'side'); rerender('save'); svRecheck(true); });
/** 展开或收起一组；启动页的战绩也按这个决定列不列没在用的 */
on('sv-show', el => {
  const k = el.dataset.k; SV.show = { ...SV.show, [k]: !SV.show[k] }; store.set('spt-mm.savesShown', Object.keys(SV.show).filter(x => SV.show[x]).join());
  soft('list'); rerender('save');
  if (SV.show[k]) (async () => { for (const s of svOf(k)) if (!svChk(s)) { await svCheck(s); svDraw(); } })();
});
ACT['SV.to'] = () => { soft('side'); rerender('save'); svRecheck(true); };
/** quiet：已经有结果就不再查 */
async function svRecheck(quiet) {
  const s = svCur(), to = SV.to; if (!s || !s.ready || s.error) return;
  if (quiet && svChk(s, to) && (to === 'cur' || svChk(s, to).v === newSpt()?.v)) return;
  if (!quiet) SV.run = svKey(s);
  rerender('save');
  await svCheck(s, to);
  SV.run = ''; if (s === svCur() && to === SV.to) arrive('save', 'side'); svDraw();
  const c = svChk(s, to);
  if (!quiet && c) log(c.err ? `检查存档 ${svName(s)} 失败：${c.err}` : `检查存档 ${svName(s)}：${c.r.stop ? SVSTOP[c.r.stop][0] : c.r.need ? `${c.r.need} 处需要处理` : '没有问题'}`, c.err || c.r.need || c.r.stop ? 'warn' : 'ok');
}
on('sv-check', () => svRecheck());
// 带过来的存档在等服务端换算：开着这一页时换算完马上看得到
setInterval(() => { if (U.page === 'save' && SV.st === 'ok' && !SV.run && grp('server').running && SV.list.some(s => s.moved?.state === 'wait')) loadSaves(true); }, 4000);

// ---------------- 结果怎么说 ----------------
const SVSTOP = {
  old: ['版本太旧，不能直接带过来', '这个存档来自 SPT 3.10 以前的版本，新版服务端不会换算。'],
  newer: ['存档来自更新的 SPT', '新版的存档不能给旧版用。在新版里继续玩，或者用下面的备份恢复。'],
  early: ['先把新版更新到更新的构建', '这个 5.0 版本还不会换算旧存档的等级和商人好感，直接用会丢进度。'],
  unknown: ['认不出存档的版本', '存档里没有写它是哪个 SPT 保存的。'],
};
const SVISSUE = {
  orphan: n => [`${n} 件物品找不到所在的箱子`, '箱子已经不在存档里，游戏会读不出仓库', '用邮件寄回，进游戏后领取'],
  duplicate: n => [`${n} 件物品的编号重复了`, '两件物品用了同一个编号，服务端会出错', '一样的去掉一份，不一样的换新编号'],
  format: n => [`${n} 件物品的编号写错了`, '编号应该是 24 位，服务端认不出来', '换成新编号，里面的东西跟着改'],
  count: n => [`${n} 叠物品的数量不对`, '数量是负数，或者不是数字', '补成 1 个'],
};
const SVMOD = { on: '已安装', off: '模组关着', none: '没有安装', park: '先收起来', maybe: '没找到来源' };
/** 服务端模组的文件夹名 → 列表里的模组名；升级后还没装回来的，用清单里记的 */
function svMod(key) {
  if (!key) return '来源不明的模组';
  const k = normModKey(key);
  return D.unified.find(it => SLOTS.some(s => it.slots[s].installed.some(m => normModKey(m.key) === k)))?.name || readPlan()?.items.find(x => x.keys?.includes(k))?.name || key;
}
const svParts = m => [m.items && `物品 ${m.items} 件`, m.suites && `衣服 ${m.suites} 套`, m.traders && `商人 ${m.traders} 个`, m.quests && `任务 ${m.quests} 个`].filter(Boolean).join('、') || '零散的记录';
function svSay(s, to) {
  const c = svChk(s, to), r = c?.r;
  if (!s.ready) return { k: 'good', title: '还没有创建角色', text: '启动游戏创建角色后，这里会显示它的内容。' };
  if (!c) return { k: 'busy', title: '正在检查', text: '对照物品、任务和商人数据，不会改动存档。' };
  if (c.err) return { k: 'bad', title: '没有检查成', text: c.err };
  const tg = 'SPT ' + r.version, stuck = r.mods.some(m => m.stuck);
  if (r.stop) return { k: 'bad', title: SVSTOP[r.stop][0], text: SVSTOP[r.stop][1] };
  if (r.need) return { k: 'bad', title: `${r.need} 处需要处理`, text: stuck && !r.issues.length ? `存档里有没安装的模组留下的内容，${tg} 会拒绝读取整个存档。` : `不处理的话，${tg} 可能读不出这个存档。` };
  if (r.cross) return { k: 'good', title: r.planned ? '可以带到新版继续玩' : '可以继续玩', text: '进度和物品都会保留。第一次启动新版服务端时，它会把存档换算成新格式。' };
  return { k: 'good', title: '可以正常使用', text: `已对照 ${tg} 的物品、任务和商人数据。` };
}
const svAutoRows = r => [...r.auto.map(a => [a.name, a.detail, '自动换算']), ...r.mods.filter(m => m.state === 'park').map(m => [`${svMod(m.key)} 的内容`, `${svParts(m)}。服务端会先收起来，不会删除`, '装上后放回'])];

// ---------------- 页面 ----------------
const svAiHtml = () => { const a = aiReady(); return `${ic('spark')}<div><b>${a ? '让 AI 帮忙看懂和修改这个存档' : '接上 AI，让它帮你看懂和修改存档'}</b><small>说一句想改什么就行，比如「这个任务卡住了」。改之前会给你看清单，并自动备份。</small></div><button type="button" class="btn" data-act="sv-ai">${hold(a ? '让 AI 看看' : '接入 AI…', ['让 AI 看看', '接入 AI…'])}</button>`; };
R.save = function renderSave() {
  const el = $('#scr-save'), s = svCur();
  const head = `<header class="head"><h1>存档</h1><span class="dim">角色、物品、任务和藏身处的进度</span><div class="end"><button type="button" class="btn gho" data-act="sv-again"${attr('disabled', SV.act === 'load')}>${SV.act === 'load' ? '<span class="spin"></span>' : ''}${ic('refresh')}刷新</button></div></header>`;
  if (SV.st === '' || (SV.st === 'load' && !SV.list.length)) { morph(el, `${head}<div class="view" data-key="load"><div class="pan empty" role="status" style="padding:90px 20px"><span class="spin"></span><p>正在读取存档…</p></div></div>`); return; }
  if (SV.st === 'err') { morph(el, `${head}<div class="view"><div class="pan empty" role="alert" style="padding:80px 20px"><b>没有读到存档</b><p>${esc(SV.err)}</p><button type="button" class="btn" data-act="sv-again">重试</button></div></div>`); return; }
  if (!SV.list.length) { morph(el, `${head}<div class="view"><div class="pan empty" style="padding:80px 20px"><b>还没有存档</b><p style="max-width:46ch">${srvOnly() ? '有人连进来并创建角色后' : '启动游戏并创建角色后'}，存档会显示在这里。以前在别的 SPT 目录里玩过的话，可以把存档带过来继续玩。</p>${hasMain() ? '<button type="button" class="btn pri" data-act="sv-bring">从旧版带过来…</button>' : '<button type="button" class="btn pri" data-act="go" data-go="setup">安装 SPT</button>'}</div></div>`); return; }
  const F = hasFika(), users = svOf('user'), more = users.length > 1;
  const row = x => {
    const c = svChk(x)?.r, bad = x.error || c?.need || c?.stop, t = x.error ? '文件损坏' : !x.ready ? '' : c ? c.stop ? '用不了' : c.need ? `${c.need} 处要处理` : '正常' : svChk(x)?.err ? '没查成' : '检查中';
    return `<button type="button" class="sva" data-key="${esc(svKey(x))}" data-act="sv-pick" data-k="${esc(svKey(x))}" aria-current="${x === s ? 'page' : 'false'}"><span class="av2" aria-hidden="true">${esc(svInitial(x))}</span><b>${esc(svName(x))}</b><small>${F ? sideLabel(x.end) : ''}</small><small class="r2 row" style="gap:8px;justify-content:space-between"><span>${svBot(x) ? '专用客户端' : esc(svSub(x))}</span><span class="${bad ? 'flag' : c ? 'good' : ''}">${t}</span></small></button>`;
  };
  // 没在用的和 Headless 的默认收起来，只写有几个
  const group = (k, t) => { const l = svOf(k); return l.length ? `<button type="button" class="more svm" data-key="g-${k}" data-act="sv-show" data-k="${k}" aria-expanded="${!!SV.show[k]}">${t}<span class="num">${l.length}</span>${k === 'idle' && l.some(x => x.ahead) ? '<span class="flag">进度更多</span>' : ''}${ic('chev')}</button>${SV.show[k] ? l.map(row).join('') : ''}` : ''; };
  const home = svHome(), bring = svOf('idle').filter(x => canMove(x) && x.end !== SV.active)[0];
  const none = SV.remote && !bring ? '本机没有正在用的存档' : `${home}${home ? '' : '这里'}还没有存档`;
  const side = `<div class="svl"><div class="nav" data-ind data-blend="list" role="group" aria-label="选择存档">${users.map(row).join('') || `<p class="dim svz">${esc(none)}</p>`}${group('idle', '没在用的存档')}${group('bot', 'Headless 存档')}</div><button type="button" class="btn" data-act="sv-bring">${ic('download')}从旧版带过来…</button></div>`;
  const far = SV.remote ? `<section class="note info" data-key="far">${ic('info')}<div><b>${farOn() ? '现在连的是' : '上次进游戏连的是'} <span class="num">${esc(SV.remote)}</span></b><p>在那台服务端上玩的进度存在那边，这里只能看到本机的存档。</p></div></section>` : '';
  if (!s) {
    morph(el, `${head}<div class="split svp">${side}<div class="view"><div data-blend="side"><div class="svg2">${far}<div class="pan empty" style="padding:80px 20px"><b>${esc(none)}</b><p style="max-width:46ch">${bring ? `启动游戏并创建角色后会显示在这里。${sideLabel(bring.end)}里有没在用的存档，可以带到${sp(home)}继续玩。` : '启动游戏并创建角色后，存档会显示在这里。'}</p>${bring ? `<button type="button" class="btn pri" data-act="sv-in" data-end="${bring.end}">从${sideLabel(bring.end)}带过来…</button>` : ''}</div></div></div></div></div>`);
    return;
  }
  const idle = s.role === 'idle', own = idle && s.end === SV.active;
  const about = idle ? `<section class="note info" data-key="about">${ic('info')}<div><b>游戏现在不用这个存档</b><p>${own ? '上次玩的是别的电脑上的服务端，这个存档还没有打过一局。' : s.ahead ? `启动的是${sp(home)}的服务端，但这个${sp(sideLabel(s.end))}存档的进度比那边多。想接着玩，可以带到${sp(home)}。` : `启动的是${sp(home)}的服务端，进度都存在${sp(home)}。这个存档在${sp(sideLabel(s.end))}，改了也不会影响游戏。`}</p></div>${!own && canMove(s) ? `<button type="button" class="btn" data-act="sv-in" data-end="${s.end}">带到${sp(home)}…</button>` : ''}</section>`
    : svBot(s) ? `<section class="note info" data-key="about">${ic('info')}<div><b>这是 Headless 客户端的存档</b><p>Fika 为无头服务器自动创建，不是玩家的角色。删掉以后 Headless 会连不上服务端。</p></div></section>` : far;
  const say = s.error ? null : svSay(s, SV.to), r = s.error ? null : svChk(s, SV.to)?.r, n = newSpt();
  if (!n && SV.to === 'new') SV.to = 'cur';
  const checking = say?.k === 'busy' || SV.run === svKey(s);
  const m = s.summary, max = (svChk(s)?.r || r)?.traderMax;
  const auto = r && !r.stop ? svAutoRows(r) : [], cross = !!r?.cross && !r.stop;
  const fixable = SV.to === 'cur' ? !!r?.need && !r.stop : !!svChk(s)?.r?.need && !svChk(s).r.stop;
  const rows = r && !r.stop ? [...r.issues.map(i => { const x = SVISSUE[i.id](i.count); return [x[0], x[1], '可以修复']; }), ...r.mods.filter(x => x.stuck).map(x => [`${svMod(x.key)} 留下的内容`, svParts(x), SVMOD[x.state] === '模组关着' ? '模组关着' : '模组没有安装'])] : [];
  if (r) svRowsKeep(s, SV.to, rows.length);
  const wait = say?.k === 'busy' && !r ? svRowsSeen()[svKey(s) + '|' + SV.to] || 0 : 0;
  const note = !r || r.stop ? '检查只读取存档，不会改动它' : cross ? `服务端会自动换算 ${r.auto.length} 项${r.mods.some(x => x.state === 'park') ? `，另外收好 ${r.mods.filter(x => x.state === 'park').length} 个模组的内容` : ''}` : '检查了物品、任务、商人、衣服、邮件和藏身处';
  const li = ([a, b, t], c) => `<li><div><b>${esc(a)}</b><small>${esc(b)}</small></div><span class="${c}">${esc(t)}</span></li>`;
  const mv = s.moved, cells = m && [['物品', svN(m.items)], ['卢布', svN(m.rub)], ['美元', svN(m.usd)], ['欧元', svN(m.eur)], ['完成的任务', m.questsDone], ['进行中的任务', m.questsActive],
    ['满级商人', max ? `${Object.entries(m.traders).filter(([k, v]) => max[k] > 1 && v >= max[k]).length} / ${Object.values(max).filter(v => v > 1).length}` : '—'], ['藏身处', m.hideoutLevels ? `${m.hideoutBuilt} 个区域` : '还没有建'], ['满级技能', m.skillsMax], ['成就', m.achievements]];
  const baks = (SV.baks[s.end] || []).filter(b => b.names?.includes(s.file)), shown = SV.bakAll ? baks : baks.slice(0, 3);
  const check = say && `<section aria-labelledby="h-sv1" data-key="check"><div class="sec"><h2 id="h-sv1">检查</h2><span class="end row" style="gap:8px;flex-wrap:nowrap">${n ? sel('SV.to', [['cur', `现在的 SPT ${targetVer(s.end)}`], ['new', `新版 SPT ${n.v}`]], SV.to, '对照哪个版本') : ''}<button type="button" class="btn sm" data-act="sv-check"${attr('disabled', checking || !s.ready)}>${hold(checking ? '<span class="spin"></span>' : '重新检查', ['重新检查'], true)}</button></span></div>
    <div class="pan"><div class="svv${say.k === 'bad' ? ' wn' : ''}" role="status"><span class="ic">${say.k === 'busy' ? '<span class="spin"></span>' : ic(say.k === 'bad' ? 'warn' : 'chk')}</span><div><b>${esc(say.title)}</b><p>${esc(say.text)}</p></div>${fixable && say.k === 'bad' ? '<button type="button" class="btn pri" data-act="sv-fix">修复…</button>' : ''}</div>
    ${rows.length ? `<ul class="svr">${rows.map(x => li(x, 'flag')).join('')}</ul>` : wait ? `<ul class="svr" aria-hidden="true">${'<li><div><b><i class="ph" style="width:14ch"></i></b><small><i class="ph" style="width:30ch"></i></small></div></li>'.repeat(wait)}</ul>` : ''}
    <div class="svt"><span>${note}</span>${cross && auto.length ? `<button type="button" class="more" data-act="sv-more" aria-expanded="${SV.more}">看看换算什么${ic('chev')}</button>` : ''}</div>${fold(SV.more && cross, `<ul class="svr">${auto.map(x => li(x, 'dim')).join('')}</ul>`)}</div></section>`;
  const move = !mv ? '' : mv.state === 'wait'
    ? `<section class="pan" data-key="move"><div class="svv"><span class="ic">${ic('info')}</span><div><b>还差一步：启动一次服务端</b><p>服务端会把存档换算成新格式。换算完，这里会核对等级、物品和任务有没有少。</p></div><button type="button" class="btn" data-act="sv-start"${attr('disabled', PS.busy || LN.running || grp('server').running)}>${grp('server').running || LN.single === 'server' ? '<span class="spin on"></span>' : ''}启动服务端</button></div></section>`
    : `<section class="pan" data-key="move"><div class="svv${mv.fine ? '' : ' wn'}"><span class="ic">${ic(mv.fine ? 'chk' : 'warn')}</span><div><b>${mv.fine ? '已经带过来，进度没有变少' : '带过来以后有内容变少了'}</b><p>${mv.fine ? '已核对等级、任务、藏身处和成就。' : '先看看差在哪里。旧目录里的存档没有改动，可以重新带一次。'}</p></div><span class="row" style="gap:6px;flex-wrap:nowrap"><button type="button" class="btn" data-act="sv-cmp">前后对比</button><button type="button" class="icb bare" data-act="sv-moved" aria-label="不再显示" title="不再显示">${ic('x')}</button></span></div></section>`;
  morph(el, `${head}<div class="split svp">${side}
  <div class="view"><div data-blend="side"><div class="svh"><span class="av2" aria-hidden="true">${esc(svInitial(s))}</span><div><h2>${esc(svName(s))}</h2>${s.ready && !s.error ? `<p class="dim">${esc([svSide(s), svEdition(m.edition), m.level + ' 级'].filter(Boolean).join(' · '))}</p>` : ''}<p class="dim">${sideLabel(s.end)}${s.version ? ` · SPT <span class="num">${esc(s.version)}</span>` : ''} · <span class="num">${fmtSize(s.size)}</span> · ${svWhen(s.mtime)}保存</p></div><button type="button" class="btn gho" data-act="sv-dir">${ic('folder')}打开位置</button><button type="button" class="btn" data-act="sv-bak"${attr('disabled', SV.act === 'bak')}>立即备份</button></div>
  <div class="svg2">${about}${s.error ? `<section data-key="broken"><div class="pan"><div class="svv wn"><span class="ic">${ic('warn')}</span><div><b>这个存档读不出来</b><p>${esc(s.error)}。通常是保存时断电或程序被强行结束，用下面的备份恢复最稳妥。</p></div></div></div></section>` : check}${s.error ? '' : move}
  <section class="svs" data-key="ai">${svAiHtml()}</section>
  ${cells && s.ready ? `<section aria-labelledby="h-sv2" data-key="cells"><div class="sec"><h2 id="h-sv2">存档里有什么</h2></div><div class="pan svc">${cells.map(([a, b]) => `<div><small>${a}</small><b>${b}</b></div>`).join('')}</div></section>` : ''}
  <div class="two" data-key="two">${s.error || !s.ready ? '' : `<section aria-labelledby="h-sv3" data-key="mods"><div class="sec"><h2 id="h-sv3">模组带来的内容</h2></div><ul class="pan svr">${!r ? '<li data-key="wait"><span class="dim">正在检查…</span></li>' : r.mods.map(x => li([svMod(x.key), svParts(x), SVMOD[x.state]], x.stuck ? 'flag' : x.state === 'maybe' ? 'dim' : 'good')).join('') || '<li><span class="dim">没有模组添加的物品、任务或商人</span></li>'}</ul></section>`}
  <section aria-labelledby="h-sv4" data-key="baks"><div class="sec"><h2 id="h-sv4">备份</h2><span class="dim">改动存档前会自动备份</span></div><ul class="pan svr">${shown.map(b => `<li data-key="${esc(b.id)}"><div><b class="num">${esc(svWhen(new Date(b.createdAt)))}</b><small>${esc(b.reason)}</small></div><button type="button" class="btn sm gho" data-act="sv-restore" data-id="${esc(b.id)}">恢复…</button></li>`).join('') || '<li><span class="dim">还没有备份</span></li>'}${baks.length > 3 ? `<li><button type="button" class="more" data-act="sv-baks" aria-expanded="${SV.bakAll}">${SV.bakAll ? '收起' : `全部 ${baks.length} 份`}${ic('chev')}</button></li>` : ''}</ul></section></div>
  </div></div></div></div>`);
};
on('sv-in', el => openBring(el.dataset.end));
on('sv-more', () => { SV.more = !SV.more; rerender('save'); });
on('sv-baks', () => { SV.bakAll = !SV.bakAll; soft('side'); rerender('save'); });
on('sv-dir', async () => { try { await post('/api/saves-dir', { end: svCur().end }); } catch (e) { log('打开存档文件夹失败：' + e.message, 'err'); } });
on('sv-bak', async () => {
  const s = svCur(); SV.act = 'bak'; rerender('save');
  try { const r = await saves('backup', { end: s.end }); log(r.reused ? `${sideLabel(s.end)}的存档和最近一份备份相同，没有重复备份` : `已备份${sideLabel(s.end)}的 ${r.files} 个存档`, 'ok'); toast(r.reused ? '存档没有变化，已经有最新的备份' : '已备份存档'); }
  catch (e) { log('备份存档失败：' + e.message, 'err'); }
  SV.act = ''; await loadSaves(true);
});
async function svRestore(s, id) {
  const r = await post('/api/profile-backups/restore', { project: s.end, id, file: s.file });
  log(`已恢复${sideLabel(s.end)}的存档 ${svName(s)}${r.safety ? '，恢复前的存档备份在 ' + r.safety : ''}`, 'ok');
}
on('sv-restore', async el => {
  const s = svCur(), b = (SV.baks[s.end] || []).find(x => x.id === el.dataset.id); if (!b) return;
  if (svBusy()) { toast('先停止服务端，再恢复存档', { k: 'warn' }); return; }
  if (!await ask({ title: '用这份备份覆盖现在的存档？', text: `${svWhen(new Date(b.createdAt))}（${b.reason}）的存档会覆盖 ${svName(s)} 现在的进度。`, note: '只恢复这一个存档。覆盖前会先把现在的存档备份一份。', ok: '恢复', danger: true })) return;
  try { await svRestore(s, b.id); toast('已恢复 ' + svName(s)); } catch (e) { log('恢复存档失败：' + e.message, 'err'); }
  await loadSaves(true);
});
on('sv-start', () => startOne('server'));
on('sv-moved', async () => { const s = svCur(); await saves('moved', { id: s.id, end: s.end }); s.moved = null; rerender('save'); });

// ---------------- 交给 AI ----------------
/** 没接入模型就带去设置；接入了就开一段新对话 */
function svAsk(text) {
  while (topDlg() && closeDlg(topDlg()));
  if (!aiReady()) { if (AI.cfg?.enabled) go('ai'); else { go('set'); setTimeout(() => ACT['set-toc']({ dataset: { v: 'ai' } }), 80); } return; }
  go('ai');
  if (AC.run) { toast('AI 正在处理上一件事，做完再问', { k: 'warn' }); return; }
  resetChat(); sendAi(text);
}
const svAskText = s => s ? `看看${hasFika() ? sideLabel(s.end) + '的' : ''}存档「${svName(s)}」有没有问题，能修的帮我修好` : '看看我的存档有没有问题，能修的帮我修好';
on('sv-ai', () => svAsk(svAskText(U.page === 'save' || FX.d ? FX.s || svCur() : SV.list.find(svUser))));

// ---------------- 弹窗：修复、前后对比 ----------------
const FX = { d: null, s: null, st: '', how: {}, res: null, err: '', cmp: false };
R.savedlg = () => { if (FX.d) drawDlg(FX.d); if (BR.d) drawDlg(BR.d); };
function openFix(o) {
  Object.assign(FX, { s: svCur(), st: 'form', how: {}, res: null, err: '', cmp: false }, o);
  FX.d = openDlg({ cls: '', busy: () => FX.st === 'run', render: fixHtml, onClose: () => { FX.d = null; FX.s = null; } });
}
on('sv-fix', () => openFix());
on('sv-cmp', () => { const s = svCur(); openFix({ st: 'done', cmp: true, res: { before: s.moved.before, after: s.moved.after } }); });
const FXROWS = [['等级', m => m.level], ['经验', m => svN(m.experience)], ['卢布', m => svN(m.rub)], ['完成的任务', m => m.questsDone], ['商人等级合计', m => m.traderLevels], ['藏身处', m => `${m.hideoutBuilt} 个区域，共 ${m.hideoutLevels} 级`], ['物品', m => `${svN(m.items)} 件`]];
function fixHtml() {
  const s = FX.s, name = svName(s);
  if (FX.st === 'run') return `${dlgHead(`修复 ${name}`)}<div class="db"><div class="svw" role="status"><p>正在备份、修改并核对</p><span class="bar ind"><i></i></span><p class="dim">核对不上就不会写入，原来的存档不变。</p></div></div>`;
  if (FX.st === 'done') {
    const { before: a, after: b } = FX.res, less = a.items - b.items, { itemsOut = 0, mailed = 0, left = [] } = FX.res;
    const why = FX.cmp ? [a.experience !== b.experience && '经验按新版的等级表换算，等级没有因此降低。', less > 0 && `少的 ${svN(less)} 件多半是模组物品，服务端先收起来了，装回模组后会放回。`].filter(Boolean).join('') || '两边一致。'
      : [itemsOut && `移出了 ${itemsOut} 件模组物品，清单在备份旁边。`, mailed && `${mailed} 件普通物品用邮件寄回了，进游戏后领取。`].filter(Boolean).join('') || '存档本身的问题都处理好了，物品一件没少。';
    const bad = left.length ? `<div class="note">${ic('warn')}<div><b>装好 ${esc(left.map(svMod).join('、'))} 再进游戏</b><p>它留下的内容还在存档里，没装之前服务端会拒绝读取。</p></div></div>` : '';
    return `${FX.cmp ? dlgHead(`${name} 的前后对比`, '旧版的存档和现在的存档，逐项核对') : dlgHead(`修复 ${name}`)}<div class="db">${bad || `<div class="note info"><span class="ok" style="display:grid">${ic('chk')}</span><div><b>${FX.cmp ? s.moved?.fine === false ? '有内容变少了' : '进度都在' : '修好了，可以进游戏'}</b><p>${why}</p></div></div>`}<div class="pan tw"><table class="t kv cmp"><thead><tr><th scope="col" style="width:34%">核对</th><th scope="col">之前</th><th scope="col">现在</th></tr></thead><tbody>${FXROWS.map(([l, f]) => { const x = String(f(a)), y = String(f(b)); return `<tr><th scope="row">${l}</th><td class="num">${esc(x)}</td><td class="num">${x === y ? `<span>${esc(y)}</span>` : `<b class="warn">${esc(y)}</b>`}</td></tr>`; }).join('')}</tbody></table></div></div>
    <footer class="df">${!FX.cmp && FX.res.backup ? `<button type="button" class="btn gho" data-act="fx-undo">${ic('undo')}换回修改前</button>` : ''}<span class="end"><button type="button" class="btn pri" data-act="dlg-x" data-af>完成</button></span></footer>`;
  }
  const r = svChk(s)?.r, stuck = r?.mods.filter(m => m.stuck) || [], out = stuck.filter(m => (FX.how[m.key] || 'out') === 'out'), a = aiReady();
  return `${dlgHead(`修复 ${name}`, '先备份，再修改，改完逐项核对。等级、任务和藏身处进度不会动。')}<div class="db">${svStopNote('运行中的服务端会把旧内容写回来，改了也没用。')}
  ${FX.err ? `<div class="note bad" role="alert">${ic('warn')}<div><b>没有改动存档</b><p>${esc(FX.err)}</p></div></div>` : ''}
  ${stuck.length ? `<div class="fl"><span>没有安装的模组留下的内容</span><ul class="pan ul">${stuck.map(m => `<li class="svf"><div><b>${esc(svMod(m.key))}</b><small>${esc(svParts(m))}${m.state === 'off' ? '，模组装着但关了' : ''}</small></div><span class="selw" style="width:140px"><select class="sel" data-change="fx-how" data-k="${esc(m.key)}" aria-label="怎么处理 ${esc(svMod(m.key))} 的内容"><option value="out"${attr('selected', out.includes(m))}>从存档移出</option><option value="keep"${attr('selected', !out.includes(m))}>${m.state === 'off' ? '我会打开模组' : '我会装回模组'}</option></select></span></li>`).join('')}</ul><span class="dim">移出的内容另存一份。箱子里原来的普通物品用邮件寄回，不会丢。</span></div>` : ''}
  ${r?.issues.length ? `<div class="fl"><span>存档本身的问题</span><ul class="pan ul">${r.issues.map(i => { const x = SVISSUE[i.id](i.count); return `<li class="svf"><div><b>${x[0]}</b><small>${x[2]}</small></div></li>`; }).join('')}</ul></div>` : ''}
  ${out.length < stuck.length ? `<div class="note info">${ic('info')}<div><p>选了自己处理的内容不会改动。装好并打开模组之前，不要用这个存档进游戏。</p></div></div>` : ''}</div>
  <footer class="df"><button type="button" class="btn gho" data-act="sv-ai">${ic('spark')}${a ? '拿不准？让 AI 看看' : '拿不准？接上 AI 帮你看'}</button><span class="end"><button type="button" class="btn" data-act="dlg-x">取消</button><button type="button" class="btn pri" data-act="fx-go" data-af${attr('disabled', svBusy() || !(out.length + (r?.issues.length || 0)))}>备份并修复</button></span></footer>`;
}
on('fx-how', el => { FX.how[el.dataset.k] = el.value; rerender('savedlg'); });
on('fx-go', async () => {
  const s = FX.s, out = svChk(s).r.mods.filter(m => m.stuck && (FX.how[m.key] || 'out') === 'out').map(m => m.key);
  FX.st = 'run'; FX.err = ''; rerender('savedlg');
  try {
    FX.res = await saves('fix', { id: s.id, end: s.end, out }); FX.st = 'done';
    log(`已修复存档 ${svName(s)}${FX.res.itemsOut ? `，移出 ${FX.res.itemsOut} 件模组物品` : ''}${FX.res.mailed ? `，${FX.res.mailed} 件普通物品用邮件寄回` : ''}；修改前的存档已备份`, 'ok');
  } catch (e) { FX.st = 'form'; FX.err = e.message; log('修复存档失败：' + e.message, 'err', { quiet: true }); }
  rerender('savedlg'); await loadSaves(true);
});
on('fx-undo', async () => {
  const s = FX.s, id = FX.res.backup;
  FX.st = 'run'; rerender('savedlg');
  try { await svRestore(s, id); toast('已换回修改前的存档'); FX.st = 'done'; closeDlg(FX.d); }
  catch (e) { FX.st = 'done'; rerender('savedlg'); log('换回修改前的存档失败：' + e.message, 'err'); }
  await loadSaves(true);
});

// ---------------- 旧目录 ----------------
/** 主端换过目录时，换之前的那个。升级清单里记过的优先 */
const OLD = { dir: '', saves: [], st: '' };
function oldDir() {
  const now = pathKey(D.state?.mainPath || ''), p = readPlan();
  return [p?.fromPath, store.get('spt-mm.prevMain', '')].find(d => d && pathKey(d) !== now && pathKey(d) !== pathKey(D.state?.headlessPath || '')) || '';
}
/** 主端目录换了就记下原来的，之后可以从那里带存档过来 */
function noteMainPath() {
  const now = D.state?.mainPath, was = store.get('spt-mm.mainSeen', '');
  if (!now || now === was) return;
  if (was && pathKey(was) !== pathKey(now)) store.set('spt-mm.prevMain', was);
  store.set('spt-mm.mainSeen', now);
}
async function readOld() {
  const dir = oldDir();
  if (OLD.dir === dir) return;
  Object.assign(OLD, { dir, saves: [], st: dir ? 'load' : '' });
  if (!dir) return;
  if (!SV.st) loadSaves(true);
  try { const r = await saves('list', { dir }); if (OLD.dir === dir) { OLD.saves = r.saves; OLD.st = 'ok'; } } catch { OLD.st = 'err'; } // 旧目录可能已经删了
  rerender('launch', 'savedlg');
}
const canMove = s => s.ready && !s.error && !svBot(s);
/** 启动页「建议处理」里的一条：旧目录里有存档，现在的目录里还没有 */
function saveTodo() {
  readOld();
  if (OLD.st !== 'ok' || SV.st !== 'ok' || store.get('spt-mm.oldSavesSeen', '') === OLD.dir) return null;
  const list = OLD.saves.filter(s => canMove(s) && !SV.list.some(x => x.id === s.id) && cmpVer(verNums(s.version), verNums(targetVer('main'))) <= 0);
  if (!list.length) return null;
  return { w: false, key: 'saves', n: '旧版的存档还没有带过来', d: `${OLD.dir} 里有 ${list.length} 个存档。检查以后可以带到 SPT ${targetVer(brTarget('old'))} 继续玩。`, a: '查看存档', act: 'data-act="sv-old"', x: 'data-act="sv-old-x"', xt: '不再提示' };
}
on('sv-old', () => { go('save'); openBring('old'); });
on('sv-old-x', () => { store.set('spt-mm.oldSavesSeen', OLD.dir); rerender('launch'); toast('不再提示，可以在「存档」页带过来'); });

// ---------------- 弹窗：从旧版带过来 ----------------
const BR = { d: null, from: '', dir: '', list: [], load: false, lerr: '', pick: '', chk: null, cerr: '', st: 'form', err: '', res: null, who: '', req: 0 };
bindRoot('BR', BR);
/** 带到哪一端：现在用哪边的服务端就带到哪边；本来就在那边时，带到另一边 */
function brTarget(from = BR.from) {
  const use = hasFika() && (PS.p?.serverTarget?.which || D.state?.serverTarget?.which) === 'headless' ? 'headless' : 'main';
  return from === use ? (use === 'main' ? 'headless' : 'main') : use;
}
const brSource = () => BR.from === 'old' ? { dir: OLD.dir } : BR.from === 'dir' ? { dir: BR.dir } : { end: BR.from };
function openBring(from) {
  readOld();
  const own = hasFika() ? brTarget('') === 'headless' ? 'main' : 'headless' : '';
  Object.assign(BR, { from: from || (OLD.dir ? 'old' : own || 'dir'), dir: '', list: [], pick: '', chk: null, st: 'form', err: '', res: null });
  BR.d = openDlg({ cls: '', busy: () => BR.st === 'run', render: bringHtml, onClose: () => { BR.req++; BR.d = null; } });
  if (BR.from !== 'dir') brList();
}
on('sv-bring', () => openBring());
ACT['BR.from'] = async () => {
  if (BR.from === 'dir') { const p = await pickFolder({ title: '选择装着旧版 SPT 的文件夹', start: BR.dir || OLD.dir || '' }); if (!BR.d) return; if (p) BR.dir = p; }
  brList();
};
on('br-dir', () => ACT['BR.from']());
async function brList() {
  const req = ++BR.req;
  Object.assign(BR, { list: [], pick: '', chk: null, cerr: '', lerr: '', err: '', load: true }); rerender('savedlg');
  try {
    if (BR.from === 'dir' && !BR.dir) throw new Error('');
    const r = await saves('list', BR.from === 'old' || BR.from === 'dir' ? brSource() : {});
    if (req !== BR.req) return;
    BR.list = r.saves.filter(s => canMove(s) && (BR.from === 'old' || BR.from === 'dir' || s.end === BR.from));
  } catch (e) { if (req !== BR.req) return; BR.lerr = e.message; }
  BR.load = false;
  if (BR.list[0]) brPick(BR.list[0].id); else rerender('savedlg');
}
async function brPick(id) {
  const req = ++BR.req;
  Object.assign(BR, { pick: id, chk: null, cerr: '', err: '' }); rerender('savedlg');
  try { const r = await saves('check', { id, ...brSource(), target: brTarget() }); if (req !== BR.req) return; BR.chk = r; }
  catch (e) { if (req !== BR.req) return; BR.cerr = e.message; }
  rerender('savedlg');
}
on('br-pick', el => brPick(el.dataset.id));
function bringHtml() {
  const to = brTarget(), where = `${hasFika() ? sideLabel(to) + '的 ' : ''}SPT ${targetVer(to)}`, head = dlgHead('从旧版带存档过来', `复制到${/^主/.test(where) ? '' : ' '}${where}，旧目录里的存档不会改动`);
  if (BR.st === 'run') return `${head}<div class="db"><div class="svw" role="status"><p>正在复制并核对</p><span class="bar ind"><i></i></span><p class="dim">旧目录只读取，不会改动。</p></div></div>`;
  if (BR.st === 'done') { const can = brTarget('') === to, x = BR.res.cross; return `${head}<div class="db"><div class="note info"><span class="ok" style="display:grid">${ic('chk')}</span><div><b>${esc(BR.who)} 已经带过来</b><p>${x ? '还差一步：启动一次服务端，让它把存档换算成新格式。换算完可以在「存档」页看前后对比。' : '版本是同一系列，不用换算，进游戏就能接着玩。'}</p></div></div></div>
    <footer class="df"><span class="end"><button type="button" class="btn${x && can ? '' : ' pri'}" data-act="dlg-x">${x && can ? '以后再说' : '完成'}</button>${x && can ? '<button type="button" class="btn pri" data-act="br-start" data-af>启动服务端</button>' : ''}</span></footer>`; }
  const r = BR.chk, stuck = r?.mods.filter(m => m.stuck) || [], park = r?.mods.filter(m => m.state === 'park') || [];
  const opts = [...(OLD.dir ? [['old', '升级前的目录']] : []), ...(hasFika() ? [['main', '主端'], ['headless', 'Fika 端']] : []), ['dir', '选择别的 SPT 文件夹…']];
  const list = BR.load ? '<div class="empty"><span class="spin dim"></span></div>'
    : BR.list.length ? BR.list.map(s => `<label class="pk" data-key="${esc(s.id)}"><input type="radio" class="ck r" name="br" data-change="br-pick" data-id="${esc(s.id)}"${attr('checked', s.id === BR.pick)}><span><b>${esc(svName(s))}</b><small>${esc(svSub(s))} · ${svWhen(s.mtime)}</small></span><span class="dim num">SPT ${esc(s.version || '?')}</span></label>`).join('')
    : `<div class="empty"><b>${BR.from === 'dir' && !BR.dir ? '还没有选文件夹' : '这里没有存档'}</b><p>${esc(BR.lerr || '选装着旧版 SPT 的文件夹，里面要有 SPT_Runtime 或 SPT 目录。')}</p>${BR.from === 'dir' ? '<button type="button" class="btn sm" data-act="br-dir">选择文件夹…</button>' : ''}</div>`;
  const info = !BR.pick ? '' : BR.cerr ? `<div class="note bad" role="alert">${ic('warn')}<div><b>没有检查成</b><p>${esc(BR.cerr)}</p></div></div>`
    : !r ? '<p class="dim row" role="status" style="gap:8px"><span class="spin"></span>正在检查这个存档</p>'
    : r.stop ? `<div class="note">${ic('warn')}<div><b>${SVSTOP[r.stop][0]}</b><p>${SVSTOP[r.stop][1]}</p></div></div>`
    : `${stuck.length ? `<div class="fl"><span>这些模组在新目录里没有安装，内容会从带过去的存档移出</span><ul class="pan ul">${stuck.map(m => `<li class="svf"><div><b>${esc(svMod(m.key))}</b><small>${esc(svParts(m))}</small></div></li>`).join('')}</ul><span class="dim">旧目录里的存档不变。想保留的话，先在新目录装好模组再带。</span></div>` : ''}
      ${r.issues.length ? `<div class="fl"><span>带过去时会修好</span><ul class="tips">${r.issues.map(i => { const x = SVISSUE[i.id](i.count); return `<li>${x[0]}：${x[2]}</li>`; }).join('')}</ul></div>` : ''}
      ${r.auto.length || park.length ? `<div class="fl"><span>第一次启动服务端时会自动换算</span><ul class="tips">${r.auto.map(a => `<li>${esc(a.name)}</li>`).join('')}${park.map(m => `<li>${esc(svMod(m.key))}：${svParts(m)}，先收起来，装回模组后放回</li>`).join('')}</ul></div>` : stuck.length || r.issues.length ? '' : '<p class="dim">没有要处理的，可以直接带过来。</p>'}`;
  return `${head}<div class="db">${svStopNote('服务端运行时不能放进新的存档。')}${BR.err ? `<div class="note bad" role="alert">${ic('warn')}<div><b>没有带过来</b><p>${esc(BR.err)}</p></div></div>` : ''}
  <label class="fl"><span>从哪里带${BR.from === 'old' || (BR.from === 'dir' && BR.dir) ? `<span class="end mono">${esc(BR.from === 'old' ? OLD.dir : BR.dir)}</span>` : ''}</span>${sel('BR.from', opts, BR.from, '从哪里带', ' full')}</label>
  <div class="pan" role="radiogroup" aria-label="选择存档">${list}</div>${info}</div>
  <footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x">取消</button><button type="button" class="btn pri" data-act="br-go" data-af${attr('disabled', svBusy() || !r || !!r.stop)}>${stuck.length ? '移出并带过来' : '带过来'}</button></span></footer>`;
}
on('br-go', () => brGo(false));
async function brGo(overwrite) {
  const s = BR.list.find(x => x.id === BR.pick), to = brTarget(), out = BR.chk.mods.filter(m => m.stuck).map(m => m.key);
  BR.st = 'run'; BR.err = ''; rerender('savedlg');
  try {
    BR.res = await saves('bring', { id: s.id, ...brSource(), target: to, out, overwrite }); BR.st = 'done'; BR.who = svName(s);
    log(`已把存档 ${BR.who} 带到${sideLabel(to)}（SPT ${targetVer(to)}），旧目录里的存档没有改动`, 'ok');
    SV.cur = `${to}|${s.id}`; SV.to = 'cur'; loadSaves(true);
  } catch (e) {
    BR.st = 'form';
    if (e.status === 409) {
      rerender('savedlg');
      const have = SV.list.find(x => x.end === to && x.id === s.id);
      if (await ask({ title: '那边已经有这个存档，要覆盖吗？', text: `${hasFika() ? sideLabel(to) : '现在的目录'}里的${have && !have.error ? `是 ${svSub(have)}，${svWhen(have.mtime)}保存` : '同名存档'}。\n要带过来的是 ${svSub(s)}，${svWhen(s.mtime)}保存。`, note: '覆盖前会先备份，之后可以在「存档」页恢复。', ok: '覆盖', danger: true }) && BR.d) brGo(true);
      return;
    }
    BR.err = e.message; log('带存档过来失败：' + e.message, 'err', { quiet: true });
  }
  rerender('savedlg');
}
on('br-start', () => { closeDlg(BR.d); go('save'); startOne('server'); });

// ---------------- 升级窗口里的「存档」 ----------------
/** 还没读过、或者新版本变了就查一遍 */
async function svUpNeed() {
  if (SV.st !== 'ok') await loadSaves(true);
  const n = newSpt();
  for (const s of svOf('user')) if (canMove(s) && svChk(s, 'new')?.v !== n?.v) { await svCheck(s, 'new'); rerender('upgrade'); }
}
function svUpHtml(n) {
  const list = svOf('user'), two = false, first = list.map(s => svChk(s, 'new')?.r).find(r => r?.auto.length);
  const row = s => {
    const c = svChk(s, 'new'), r = c?.r, wait = canMove(s) && !c, bad = s.error || c?.err || r?.need || r?.stop, t = s.error ? '读不出来' : !s.ready ? '没有角色' : wait ? '正在检查' : c.err ? '没查成' : r.stop ? '带不过去' : r.need ? `${r.need} 处要处理` : '可以继续用';
    return `<li class="svf" data-key="${esc(svKey(s))}"><div><b>${esc(svName(s))}</b><small>${s.error ? '文件损坏，先在「存档」页处理' : esc(svSub(s) + (two ? ' · ' + sideLabel(s.end) : '') + (r?.mods.length ? ` · 有 ${r.mods.length} 个模组的内容` : ''))}</small></div><span class="row" style="gap:14px"><span class="${wait || !s.ready ? 'dim' : bad ? 'flag' : 'good'}">${wait || !s.ready ? '' : ic(bad ? 'warn' : 'chk')}${t}</span><button type="button" class="btn sm" data-act="sv-up" data-k="${esc(svKey(s))}">查看</button></span></li>`;
  };
  return `<p class="dim">新版装在新的文件夹里，存档不会自动过去。装好以后在「存档」页带过去，旧目录里的存档不会改动。${n.same ? '' : '跨系列时官方不保证每个存档都能用，换算后会逐项核对，旧存档先留着。'}</p>
  ${SV.st !== 'ok' ? '<div class="pan empty" role="status"><span class="spin dim"></span></div>' : list.length ? `<ul class="pan ul" aria-label="升级后的存档">${list.map(row).join('')}</ul>` : '<div class="pan empty"><b>还没有存档</b></div>'}
  ${!n.same && first ? `<div class="fl"><span>新版服务端第一次启动时会自动换算</span><ul class="tips">${first.auto.map(a => `<li>${esc(a.name)}：${esc(a.detail)}</li>`).join('')}</ul></div>` : ''}<div class="svs">${svAiHtml()}</div>`;
}
on('sv-up', el => { if (SG.dlg) closeDlg(SG.dlg); SV.cur = el.dataset.k; SV.to = newSpt() ? 'new' : 'cur'; go('save'); });
