'use strict';
/* 战绩：存档切换、角色概况、最近对局，以及从侧边滑出的对局详情。数据由后端 raid_records 从存档里读出来，这里只展示 */
const RC = { st: 'load', list: [], rev: 0, busy: false, cur: store.get('spt-mm.profile', ''), h: '', n: 0 };
const R_KIND = { pmc: 'PMC', scav: 'Scav', snip: '狙击 Scav', boss: 'Boss', grd: '保镖', raid: '掠夺者', cult: '邪教徒', man: '玩家' };
const R_OUT = { ok: '生还', dead: '阵亡', run: '匆匆撤离', mia: '失踪', left: '离开', move: '转移' };
const R_MAP = { bigmap: '海关', woods: '森林', shoreline: '海岸线', interchange: '立交桥', factory4_day: '工厂', factory4_night: '夜间工厂', laboratory: '实验室', rezervbase: '储备站', lighthouse: '灯塔', tarkovstreets: '塔科夫街区', sandbox: '中心区', sandbox_high: '中心区', labyrinth: '迷宫', terminal: '码头' };
const R_PART = { Head: '头部', Chest: '胸腔', Stomach: '腹部', LeftArm: '左臂', RightArm: '右臂', LeftLeg: '左腿', RightLeg: '右腿' };
const R_ED = { standard: '标准版', left_behind: 'Left Behind 版', prepare_for_escape: 'Prepare for Escape 版', edge_of_darkness: 'Edge of Darkness 版', unheard_edition: 'Unheard 版' };
const R_RING = 2 * Math.PI * 38;
const nf = n => Math.round(n || 0).toLocaleString('en-US');
const rub = n => '₽ ' + nf(Math.abs(n)), rubS = n => (Math.round(n) > 0 ? '+' : Math.round(n) < 0 ? '−' : '') + rub(n);
const raidWin = r => ['ok', 'run', 'move'].includes(r.out);
const raidMap = r => r.map ? R_MAP[r.map.toLowerCase()] || r.map : '地图未知';
const ymd = d => `${d.getFullYear() === new Date().getFullYear() ? '' : d.getFullYear() + ' 年 '}${d.getMonth() + 1} 月 ${d.getDate()} 日`;
const hm = d => `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
const raidAt = sec => { const d = new Date(sec * 1000); return `${ymd(d)} ${hm(d)}`; };
const raidRes = r => `<span class="res${raidWin(r) ? '' : ' bad'}">${ic(raidWin(r) ? 'chk' : 'x')}${R_OUT[r.out] || '离开'}</span>`;
/** 没在用的存档默认不列，「存档」页展开了那一组才一起显示；和正在用的是同一份的，那边并成了一行，这里也不重复列 */
const profs = () => { const idle = SV.show.idle && (SV.st === 'ok' ? new Set(svOf('idle').map(s => `${s.end}/${s.id}`)) : null); return RC.list.filter(p => p.role !== 'idle' || (SV.show.idle && (!idle || idle.has(p.key)))); };
const profNow = () => { const l = profs(); return l.find(p => p.key === RC.cur) || l[0]; };

/** 存档有变化时（轮询里的 recordsRev 变了）、进入启动页时读取 */
async function loadRecords() {
  if (!hasMain()) return;
  if (RC.busy) { RC.more = true; return; }
  RC.busy = true; RC.more = false;
  try {
    const r = await api('/api/raid-records');
    RC.rev = r.rev; RC.remote = r.remote || '';
    RC.list = (r.profiles || []).filter(p => p.created);
    RC.st = r.state === 'ok' && !RC.list.length ? 'none' : r.state;
    if (r.state === 'err' && RC.err !== r.error) log('读取存档失败：' + r.error, 'warn');
    RC.err = r.state === 'err' ? r.error : '';
  } catch (e) {
    if (RC.err !== e.message) log('读取存档失败：' + e.message, 'warn');
    RC.err = e.message;
    if (!RC.list.length) RC.st = 'err';
  } finally { RC.busy = false; }
  rerender('launch');
  DLG.filter(d => d.raid).forEach(drawDlg);
  if (RC.more) loadRecords();
}
/** 每次轮询进程状态后调用 */
function watchRecords(rev) {
  if (rev == null || rev === RC.seen) return;
  RC.seen = rev;
  if (rev !== RC.rev) loadRecords();
}
on('rec-again', () => { RC.st = 'load'; RC.err = ''; rerender('launch'); loadRecords(); });
on('rec-prof', el => {
  if (el.dataset.k === profNow()?.key) return;
  RC.cur = el.dataset.k; RC.n++; RC.h = '';
  store.set('spt-mm.profile', RC.cur);
  el.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  rerender('launch');
});
// 指到哪根柱子，下面就显示哪一局
const hoverRaid = id => { if (RC.h !== id) { RC.h = id; rerender('launch'); } };
for (const ev of ['pointerover', 'focusin']) APP.addEventListener(ev, e => { const b = e.target.closest?.('.bars [data-id]'); if (b) hoverRaid(b.dataset.id); });
APP.addEventListener('pointerout', e => { const b = e.target.closest?.('.bars'); if (b && !b.contains(e.relatedTarget)) hoverRaid(''); });

const recGhost = '<div class="ph" aria-hidden="true"><i style="height:30%"></i><i style="height:55%"></i><i style="height:40%"></i><i style="height:80%"></i><i style="height:60%"></i></div>';
const recEmpty = {
  load: () => '<div class="rke" role="status"><span class="spin"></span><p>正在读取存档…</p></div>',
  none: () => `<div class="rke">${recGhost}<b>还没有存档</b><p>${srvOnly() ? '有人连进来并创建角色后' : '启动游戏并创建角色后'}，这里会显示等级、游玩时长和每一局的收益。</p></div>`,
  left: end => `<div class="rke">${recGhost}<b>${hasFika() ? `${sideLabel(end)}还没有存档` : '本机没有正在用的存档'}</b><p>${hasFika() ? `启动的是${sp(sideLabel(end))}的服务端，进度存在那边。${sideLabel(end === 'main' ? 'headless' : 'main')}里有没在用的存档，可以同步过去继续玩。` : `${farOn() ? '现在' : '上次进游戏'}连的是别的电脑上的服务端`+'，进度存在那边。'}</p><button type="button" class="btn sm" data-act="go" data-go="save">查看存档</button></div>`,
  old: () => '<div class="rke"><b>这个版本不支持显示战绩</b><p>需要 SPT <span class="num">4.0</span> 或更高版本的存档。其他功能不受影响。</p></div>',
  err: () => '<div class="rke" role="alert"><b>没有读到存档</b><p>存档文件可能正在被写入，稍等一下再试。</p><button type="button" class="btn sm" data-act="rec-again">重试</button></div>',
};
function recWho(p) {
  const l = profs(); if (l.length < 2) return '';
  return `<div class="who" data-ind role="group" aria-label="切换存档" data-key="who">${l.map(x => `<button type="button" class="wh" data-act="rec-prof" data-key="${esc(x.key)}" data-k="${esc(x.key)}" aria-current="${x === p ? 'page' : 'false'}" title="切换到存档 ${esc(x.name)}"><span class="av" aria-hidden="true">${esc([...x.name][0] || '')}</span><b>${esc(x.name)}</b><small>${x.level} 级${x.role === 'idle' ? ' · 没在用' : ''}</small></button>`).join('')}</div>`;
}
function recHead(p) {
  const span = (p.nextAt || 0) - p.levelAt, part = span > 0 ? Math.min(1, Math.max(0, (p.exp - p.levelAt) / span)) : 1;
  const mins = Math.floor(p.seconds / 60), h = Math.floor(mins / 60), since = p.since ? new Date(p.since * 1000) : null;
  return `<div class="rkh" data-key="head"><div class="ring"><svg aria-hidden="true" viewBox="0 0 92 92"><circle class="tr" cx="46" cy="46" r="38"/><circle class="pr" cx="46" cy="46" r="38" style="stroke-dasharray:${R_RING.toFixed(1)};stroke-dashoffset:${(R_RING * (1 - part)).toFixed(1)}"/></svg><div><b>${p.level}</b><small>等级</small></div></div>
    <div class="rkn"><b title="${esc(p.name)}">${esc(p.name)}</b><p>${esc([p.side.toUpperCase(), R_ED[p.edition] || p.edition].filter(Boolean).join(' · '))}</p><p>${p.nextAt ? `再得 <span class="num">${nf(p.nextAt - p.exp)}</span> 经验升到 <span class="num">${p.level + 1}</span> 级` : `累计 <span class="num">${nf(p.exp)}</span> 经验`}</p></div>
    <div class="rkt"><small>局内时长</small><b>${h ? h + ' 小时 ' : ''}${mins % 60} 分</b><small>${since ? `${since.getFullYear()} 年 ${since.getMonth() + 1} 月 ${since.getDate()} 日创建` : ''}</small></div></div>`;
}
function recCells(p) {
  const pct = (a, b) => b ? Math.round(a / b * 100) + '%' : '0%';
  return [
    ['对局', nf(p.sessions), `撤离 ${nf(p.survived)} 次`], ['生还率', pct(p.survived, p.sessions), `阵亡 ${nf(p.deaths)} 次`],
    ['击杀', nf(p.kills), `Scav ${nf(p.killsScav)}`], ['PMC 击杀', nf(p.killsPmc), `K/D ${(p.kills / Math.max(1, p.deaths)).toFixed(1)}`],
    ['最长连杀', nf(p.streak), '一局之内'], ['最远击杀', `${nf(p.far)} 米`, `爆头率 ${pct(p.heads, p.kills)}`],
    ['完成任务', nf(p.quests), '全部商人'], ['成就', nf(p.achievements), p.achievementsAll ? `共 ${p.achievementsAll} 项` : '已获得'],
  ].map(([l, v, d]) => `<div><small>${l}</small><b>${v}</b><small>${d}</small></div>`).join('');
}
const raidNet = r => r.money.net;
function recBars(p) {
  const list = p.raids.slice(0, 10), cur = list.find(r => r.id === RC.h) || list[0];
  if (!cur) return '<div class="rkr" data-key="bars"><div class="cap"><span>最近对局的击杀数</span></div><p class="dim" style="padding:14px 0">以前的对局没有留下记录，从下一局开始会显示在这里。</p></div>';
  const max = Math.max(6, ...list.map(r => r.count));
  return `<div class="rkr" data-key="bars"><div class="cap"><span>最近对局的击杀数</span><span class="end"><span class="key"><i></i>生还</span><span class="key dead"><i></i>阵亡</span></span></div>
    <div class="bars" role="group" aria-label="最近对局">${list.slice().reverse().map((r, i) => `<button type="button" data-act="rec-open" data-key="${esc(p.key + r.id)}" data-id="${esc(r.id)}" class="${raidWin(r) ? 'ok' : 'dead'}${r === cur ? ' cur' : ''}" aria-label="${esc(`${raidMap(r)}，${R_OUT[r.out] || '离开'}，${r.count} 次击杀，${raidAt(r.start)}，查看详情`)}"><span>${r.count}</span><i style="--v:${r.count ? Math.round(r.count / max * 100) : 3};--d:${i * 24}"></i></button>`).join('')}</div>
    <div class="rkl"><p><b>${esc(raidMap(cur))}</b>${raidRes(cur)}</p><p>${raidAt(cur.start)}，击杀 <span class="num">${cur.count}</span></p>
    <dl>${cur.money ? `<div><dt>带出物品</dt><dd>${rubS(cur.money.loot)}</dd></div><div><dt>总价值</dt><dd class="${raidNet(cur) < 0 ? 'bad' : 'ok'}">${rubS(raidNet(cur))}</dd></div>` : `<div><dt>收益</dt><dd class="dim">${cur.waiting ? '等待结算' : '没有记录'}</dd></div>`}</dl></div></div>`;
}
/** 启动页左半边 */
function recPanel() {
  const p = RC.st === 'ok' ? profNow() : null, can = !!p?.raids.length;
  const tip = !p ? '' : can ? '查看每一局的击杀和收益' : '这个存档还没有对局记录';
  const body = !p && RC.st === 'ok' ? recEmpty.left(RC.list[0].end === 'main' ? 'headless' : 'main')
    : !p ? (recEmpty[RC.st] || recEmpty.none)()
    : recWho(p) + recHead(p) + (p.sessions ? `<div class="rkc" data-key="cells">${recCells(p)}</div>${recBars(p)}`
      : `<div class="rke" data-key="fresh" style="border-top:1px solid var(--line)">${recGhost}<b>还没有打过一局</b><p>打完第一局后，这里会显示生还率、击杀数和每一局的收益。</p></div>`);
  return `<section aria-labelledby="h-rk"><div class="sec"><h2 id="h-rk">战绩</h2><span class="dim">${RC.remote ? `不含 ${esc(RC.remote)} 上的进度` : '来自 SPT 存档'}</span><button type="button" class="btn sm end" data-act="rec-open"${tip ? ` title="${tip}"` : ''}${attr('disabled', !can)}>对局详情</button></div>
  <div class="pan rk${RC.n ? (RC.n % 2 ? ' rk-a' : ' rk-b') : ''}">${body}</div></section>`;
}

// ---------------- 对局详情 ----------------
function raidWhy(r) {
  const k = r.killer;
  if (!k) return '';
  const who = k.name ? `${k.name}（${R_KIND[k.kind]}）` : R_KIND[k.kind];
  return `被 ${who}${k.name ? '' : ' '}${k.weapon ? `用 ${k.weapon} ` : ''}${R_PART[k.part] ? '击中' + R_PART[k.part] : '击倒'}`;
}
/** 物品清单：先列价值最高的 5 种 */
function raidGoods(d, id, title, list) {
  if (!list.length) return '';
  const all = d['all' + id];
  return `<section class="rds" aria-labelledby="rd-${id}" data-key="${id}"><header><h3 id="rd-${id}">${title}</h3><span class="end">按价值排序</span></header><ul class="il">${list.slice(0, all ? undefined : 5).map(x => `<li><span>${esc(x.name)}</span><span class="num dim">${x.count > 1 ? '×' + nf(x.count) : x.count ? '' : '损耗'}</span><span class="num">${rub(x.value)}</span></li>`).join('')}</ul>${list.length > 5 ? `<button type="button" class="more" aria-expanded="${!!all}" data-act="rec-all" data-k="${id}">${ic('chev')}${all ? '收起' : `展开全部 ${list.length} 种`}</button>` : ''}</section>`;
}
function raidMoney(r) {
  const m = r.money, scav = r.side === 'scav';
  if (!m) {
    return r.waiting ? `<div class="note info" data-key="money">${ic('info')}<div><b>正在等待结算</b><p>在游戏里处理完带出的物品、存档保存以后就会算出来，一般不超过一分钟。</p></div></div>`
      : `<div class="note info" data-key="money">${ic('info')}<div><b>没有这一局的收益</b><p>存档不保存收益，要在对局时开着管理器才能记下来。最小化也可以。</p></div></div>`;
  }
  const row = (t, v, c = '') => `<div${c}><dt>${t}</dt><dd>${v}</dd></div>`;
  return `<section class="rds" aria-label="收益" data-key="money"><div class="two2m"><div class="mny"><span>带出物品收益</span><b>${rubS(m.loot)}</b><small>不算身上穿戴的装备</small></div><div class="mny"><span>总价值收益</span><b class="${m.net < 0 ? 'bad' : 'ok'}">${rubS(m.net)}</b><small>连同装备、弹药和药品的得失</small></div></div>
    <dl class="eq">${scav ? '' : row('开局带入', rub(m.pre))}${row('得到的物品', rubS(m.gain))}${scav ? '' : row('丢失或用掉', rubS(-m.lost)) + row('耐久和药量消耗', rubS(-m.wear))}${row('离局带出', rub(m.pre + m.net), ' class="sum"')}</dl>
    ${scav ? '<p class="dim">Scav 的初始装备不是你的，所以只算带出来的。</p>' : ''}
    ${m.est ? `<div class="note info">${ic('info')}<div><b>估算值</b><p>这一局管理器没有运行，开局装备取自 <span class="num">${ymd(new Date(m.est * 1000)) === ymd(new Date(r.start * 1000)) ? hm(new Date(m.est * 1000)) : raidAt(m.est)}</span> 的存档备份。备份之后买卖或换过装备，结果会有出入。</p></div></div>` : ''}</section>`;
}
function raidKills(r) {
  const n = (...ks) => r.kills.filter(k => ks.includes(k.kind)).length;
  const types = ['scav', 'snip', 'raid', 'cult', 'grd', 'boss'].map(k => [k === 'scav' ? '普通 Scav' : R_KIND[k], n(k)]).filter(x => x[1]);
  const at = s => `${String(Math.floor(s / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`;
  const cls = k => k === 'pmc' || k === 'man' ? 'pm' : k === 'boss' ? 'bo' : '';
  return `<section class="rds" aria-labelledby="rd-k" data-key="kills"><header><h3 id="rd-k">击杀</h3></header><div class="kn"><div><b>${r.count}</b><small>全部</small></div><div><b>${n('pmc', 'man')}</b><small>PMC 和玩家</small></div><div><b>${n('scav', 'snip')}</b><small>Scav</small></div><div><b>${n('boss', 'grd', 'raid', 'cult')}</b><small>Boss 和精英</small></div></div>
    ${types.length ? `<div class="kt">${types.map(([t, v]) => `<span>${t}<b>${v}</b></span>`).join('')}</div>` : ''}
    ${r.kills.length ? `<ul class="kl">${r.kills.map(k => `<li class="${cls(k.kind)}"><span class="num">${at(k.time)}</span><div><b>${esc(k.name)}</b><small>${esc([R_KIND[k.kind] + (cls(k.kind) === 'pm' && k.level ? ` ${k.level} 级` : ''), k.weapon, R_PART[k.part]].filter(Boolean).join(' · '))}</small></div><span class="num">${nf(k.distance)} 米</span></li>`).join('')}</ul>` : r.count ? '' : '<p class="dim">这一局没有击杀。</p>'}</section>`;
}
function raidDlg(d) {
  const p = RC.list.find(x => x.key === d.prof), l = p?.raids || [], i = Math.max(0, l.findIndex(r => r.id === d.id)), r = l[i];
  if (!r) return `${dlgHead('对局详情')}<div class="db"><p class="dim">这个存档已经读不到了。</p></div>`;
  const nav = (t, to, turn) => `<button type="button" class="icb" aria-label="${t}" title="${t}" data-act="rec-to" data-id="${esc(to?.id || '')}"${attr('disabled', !to)}>${ic('chev', `transform:rotate(${turn}deg)`)}</button>`;
  const why = raidWhy(r), mins = Math.round(r.len / 60);
  const more = [['命中率', r.ammoUsed ? Math.min(100, Math.round(r.ammoHit / r.ammoUsed * 100)) + '%' : '—'], ['造成伤害', nf(r.damage)], ['搜刮尸体', nf(r.bodies)], ['获得经验', nf(r.exp)]];
  return `${dlgHead('对局详情', `${p.name}，记录了 ${l.length} 局`)}
  <div class="rdn">${nav('更早一局', l[i + 1], 90)}<select class="sel full" data-af data-change="rec-pick" aria-label="选择对局">${l.map(x => `<option value="${esc(x.id)}"${attr('selected', x === r)}>${esc(`${raidAt(x.start)}  ${raidMap(x)}  ${R_OUT[x.out] || '离开'}  ${x.count} 击杀`)}</option>`).join('')}</select>${nav('更近一局', l[i - 1], -90)}</div>
  <div class="db"><div class="rdb${d.k ? ` rd-${d.dir}${d.k % 2 ? 'a' : 'b'}` : ''}">
  <div class="rdt" data-key="top"><h3>${esc(raidMap(r))}</h3>${raidRes(r)}<p>${raidAt(r.start)}，${r.side === 'scav' ? 'Scav' : 'PMC'}${r.len ? `，用时 <span class="num">${mins || '不到 1'}</span> 分钟` : ''}</p>${why ? `<p>${esc(why)}</p>` : ''}${r.map ? '' : '<p class="dim">存档只在有击杀时记下地图。</p>'}</div>
  ${raidMoney(r)}${raidKills(r)}
  ${r.money ? raidGoods(d, 'i', '带出的物品', r.money.items) + raidGoods(d, 'g', '丢失和用掉的', r.money.gone) : ''}
  <section class="rds" aria-labelledby="rd-m" data-key="more"><header><h3 id="rd-m">其他</h3></header><div class="rdm">${more.map(([t, v]) => `<div><small>${t}</small><b>${v}</b></div>`).join('')}</div></section>
  <p class="dim" style="font-size:12px" data-key="foot">价格按 SPT 手册价，已折算耐久和剩余量。投保后寄回的装备不计入。${r.money?.unpriced ? `有 ${r.money.unpriced} 件物品没有价格（一般是模组新增的），按 0 计算。` : ''}</p>
  </div></div>`;
}
on('rec-open', el => {
  const p = profNow();
  if (!p?.raids.length || DLG.some(d => d.raid)) return;
  const d = { raid: true, side: true, prof: p.key, id: el.dataset.id || p.raids[0].id, k: 0, dir: 1, render: () => raidDlg(d) };
  openDlg(d);
});
function toRaid(id) {
  const d = topDlg(), l = RC.list.find(x => x.key === d?.prof)?.raids || [], at = x => l.findIndex(r => r.id === x);
  if (!d?.raid || at(id) < 0 || id === d.id) return;
  Object.assign(d, { dir: at(id) > at(d.id) ? 1 : 2, k: d.k + 1, id, alli: false, allg: false });
  drawDlg(d);
  const s = d.box.querySelector('.rdn select'); if (s) s.value = id; // 焦点在下拉框上时重画不会改它的值
  d.box.querySelector('.db').scrollTop = 0;
}
on('rec-to', el => toRaid(el.dataset.id));
on('rec-pick', el => toRaid(el.value));
on('rec-all', el => { const d = topDlg(); d['all' + el.dataset.k] = !d['all' + el.dataset.k]; drawDlg(d); });
