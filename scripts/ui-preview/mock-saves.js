// 在 mock-updates.js 之上补存档数据。地址参数：svbad（有要修的）、svbroken（一个文件损坏）、svnone（没有存档）、svfail（修复时核对不上）、svslow=毫秒（检查耗时）、svleft（Fika 端没有玩家的存档）、remote（上次连的是别的服务端）
// 两端同步：svtwin=old|new|fork|same|bad（主端也有 Kestrel：旧的、更新的、分叉的、一样的、读不出来的）、svlack（主端缺模组）、svsame（主端有同名的另一份）、svpast=old|new|only（和 nofika 一起用：以前的 Fika 端有更旧的、更新的、主端没有的）、svdup（同一端两份同名）、svguess（哪边更新是推断的）、svfriend（Fika 端还有朋友的存档）、svolder（以前的 Fika 端不是最新的）、svsplit（换过主端目录，原来那边还有单独玩过的进度）、svshared（两端共用一个存档文件夹）、svfar（Fika 端没有、主端有的那份要先处理同名的）
// 自动同步：svoff=user|undo|back|who（Kestrel 的自动同步关着，以及原因）、svauto=1（像真的后台一样自己做；平时要调 __mock.tick() 才做，检查时好控制先后）、svmine=1（Marlow 也是自己的）
(function () {
  'use strict';
  const Q = new URLSearchParams(location.search), has = k => Q.has(k), F = !has('nofika'), T = Q.get('svtwin'), P = Q.get('svpast');
  const wait = ms => new Promise(r => setTimeout(r, ms)), clone = x => JSON.parse(JSON.stringify(x)), base = window.__TAURI__.core.invoke;
  const TR = ['54cb50c76803fa8b248b4571', '54cb57776803fa99248b456e', '58330581ace78e27b8b10cee', '5935c25fb3acc3127c3d8cd9', '5a7c2eca46aef81a7ca2145d', '5ac3b934156ae10c4430e83c', '5c0647fdd443bc2504c2d371', '6617beeaa9cfa777ca915b7c'], MAX = Object.fromEntries(TR.map(t => [t, 4]));
  const sum = (nickname, side, edition, level, o) => ({ nickname, side, edition, level, experience: level * 54900, items: 0, rub: 0, usd: 0, eur: 0, questsDone: 0, questsActive: 0, traders: Object.fromEntries(TR.map((t, i) => [t, i < (o.full || 0) ? 4 : 1])), traderLevels: 8 + 3 * (o.full || 0), hideoutBuilt: 0, hideoutLevels: 0, skillsMax: 0, achievements: 0, migrations: 0, ...o });
  const save = (id, at, size, summary, o) => ({ id, file: id + '.json', size, mtime: Date.now() - at * 36e5, version: '4.1.5', ready: true, mods: [], summary, login: summary.nickname, no: 1, raids: 0, lastRaid: 0, ...o });
  const played = (no, raids, h) => ({ no, raids, lastRaid: raids ? Math.floor(Date.now() / 1000 - h * 3600) : 0 });
  const kestrel = () => save('6a0000000000000000000a01', 1, 3980000, sum('Kestrel', 'Usec', 'Unheard', 27, { items: 1204, rub: 18642310, usd: 42180, eur: 9650, questsDone: 86, questsActive: 14, full: 3, hideoutBuilt: 16, hideoutLevels: 31, skillsMax: 2, achievements: 19 }), played(7, 143, 1));
  /** Kestrel 以前的样子，在另一端 */
  const kestrelOld = o => { const s = kestrel(); Object.assign(s.summary, { level: 24, experience: 1204100, rub: 15100200, questsDone: 79, items: 1121 }); return Object.assign(s, played(5, 131, 90), { mtime: Date.now() - 90 * 36e5, size: 3710000 }, o); };
  const marlow = () => save('6b02d3f18a4e7c9912ab30de', 240, 1150000, sum('Marlow', 'Bear', 'Standard', 8, { items: 212, rub: 1084200, questsDone: 11, questsActive: 6, hideoutBuilt: 2, hideoutLevels: 2, achievements: 1 }), has('svbroken') ? { error: '存档内容不完整，读不出来', summary: undefined, ready: undefined, version: undefined, ...played(0, 0, 0) } : played(2, 21, 240));
  const tern = () => save('6a0000000000000000000a04', 30, 497000, sum('Tern', 'Usec', 'Standard', 1, { items: 96, rub: 500000, questsActive: 1 }), played(2, 12, 30));
  const bot = () => save('6a0000000000000000000a02', 2, 91000, sum('headless_6a0000000000000000000a03', 'Usec', 'Standard', 1, { items: 1 }));
  const S = has('svnone') ? { main: [], headless: [] } : F ? { main: [tern()], headless: has('svleft') ? [bot()] : [kestrel(), marlow(), bot()] } : { main: [kestrel(), marlow()], headless: [] };
  S.past = [];
  if (F && T) {
    S.main = [T === 'new' ? kestrel() : T === 'same' ? kestrel() : T === 'bad' ? { ...kestrel(), summary: undefined, ready: undefined, version: undefined, error: '存档内容不完整，读不出来' } : kestrelOld(T === 'fork' ? { fork: true, ...played(6, 134, 20) } : {}), tern()];
    if (T === 'new') S.headless[0] = kestrelOld();
  }
  if (F && has('svsame')) S.main = [{ ...kestrelOld(), id: '6d77a1c0e94b2f8812cd90f4', file: '6d77a1c0e94b2f8812cd90f4.json', ...played(1, 9, 300) }];
  if (!F && P) { S.past = P === 'old' ? [kestrelOld()] : P === 'new' ? [kestrel()] : [kestrel(), marlow()]; S.main = P === 'old' ? [kestrel()] : P === 'new' ? [kestrelOld()] : []; }
  if (F && has('svfar')) { S.main = [marlow()]; S.headless = [kestrel(), { ...kestrelOld(), id: '6d77a1c0e94b2f8812cd90f4', file: '6d77a1c0e94b2f8812cd90f4.json', login: 'Marlow', summary: { ...kestrelOld().summary, nickname: 'Rook', level: 5 }, ...played(1, 9, 300) }, bot()]; }
  if (F && has('svfriend')) S.headless.splice(1, 0, save('6e10b7a2c95d4f0088aa31c7', 3, 902000, sum('Rook', 'Bear', 'Standard', 15, { items: 340, rub: 2204100, questsDone: 24 }), played(3, 48, 3)));
  if (has('svdup')) S[F ? 'headless' : 'main'].push({ ...kestrelOld(), id: '6d77a1c0e94b2f8812cd90f4', file: '6d77a1c0e94b2f8812cd90f4.json', ...played(1, 9, 300) });
  /** 以前的 Fika 端：设置里清掉以后变成只读的 */
  let off = !F, bin = [], undo = null, left = '', rev = 1;
  /** 自动同步的台账：关着的和原因、停下来问的、选过移出的模组、提醒过的、上次同步 */
  const KES = '6a0000000000000000000a01', offs = {}, asks = {}, outs = {}, told = {}, last = {}, news = [], mine = new Set(has('svnolast') ? [] : [KES, ...(has('svmine') ? ['6b02d3f18a4e7c9912ab30de'] : [])]);
  if (Q.get('svoff') === 'who') mine.delete(KES); else if (has('svoff')) offs[KES] = Q.get('svoff');
  if (T === 'same') last[KES] = { at: new Date(Date.now() - 36e5).toISOString(), auto: true };
  const active = () => off ? 'main' : 'headless', ends = () => off ? ['main', 'past'] : ['headless', 'main'], isBot = s => /^headless_/.test(s.summary?.nickname || '');
  const at = (end, id) => S[end].find(s => s.id === id), print = s => !s ? '' : s.error ? '' : `${s.no}-${s.raids}-${s.summary.items}-${s.summary.experience}`;
  function link(id) {
    const l = ends().map(e => [e, at(e, id)]).filter(x => x[1]); if (!l.length || l.some(x => isBot(x[1]))) return null;
    const key = l.map(x => print(x[1])).join(':'), out = o => ({ real: true, guess: false, lost: false, block: '', key, ...o });
    if (l.length === 1) { const [e, s] = l[0], to = e !== active() ? active() : 'main'; return s.error || to === e || has('svshared') ? null : out({ state: 'missing', lead: e, to, older: has('svolder') || has('svsplit'), apart: has('svsplit') }); }
    const [[ea, a], [eb, b]] = l;
    if (a.error || b.error) return out({ state: 'broken', lead: a.error ? eb : ea, to: a.error ? ea : eb });
    if (print(a) === print(b)) return eb === 'past' ? null : out({ state: 'same', lead: ea, to: eb, real: false });
    const [lead, to] = a.no >= b.no ? [ea, eb] : [eb, ea];
    if ((a.fork || b.fork) && left !== key) return out({ state: 'fork', lead, to, lost: true });
    return to === 'past' || left === key ? null : out({ state: 'ahead', lead, to, guess: has('svguess'), lost: has('svguess') });
  }
  const lacks = (id, to) => has('svlack') && to === 'main' && id === KES && !fixed.has(id) && !outs[id + '|' + to] ? ['WTT-ContentBackport'] : [];
  /** 自动同步现在怎么样，和 save_auto.rs 的 judge 一个顺序 */
  function judge(id, l, running) {
    if (offs[id]) return ['off', offs[id]]; if (!mine.has(id)) return ['off', 'who'];
    if (l.state === 'same') return ['on', '']; if (l.state === 'missing' && !at(l.lead, id).raids) return ['on', 'fresh'];
    if (l.older) return ['ask', 'older']; if (l.block) return ['ask', l.block];
    if (l.state !== 'missing' && l.state !== 'ahead') return ['ask', l.state]; if (l.guess || l.lost) return ['ask', l.guess ? 'guess' : 'lost'];
    return asks[id]?.key === l.key ? ['ask', asks[id].why] : [running ? 'wait' : 'go', ''];
  }
  const SAY = (why, real) => ({ fork: real ? '在两端都单独玩过，要选一份接着玩' : '两端的物品不完全相同，要选一份接着玩', fail: '没能自动同步' })[why] || '没有自动同步，要先处理一下';
  /** 在一端恢复、修改以后，另一端跟上：改之前两端一样、自动同步开着才跟。__mock.behind 为真时跟不上，为 'same' 时是进度没变、只是没跟上 */
  function followed(end, id, act) {
    const other = ends().find(e => e !== end && e !== 'past' && at(e, id)), l = link(id), pair = other && l?.state === 'same' && judge(id, l, false)[0] === 'on'; act();
    if (!pair || print(at(end, id)) === print(at(other, id))) return null;
    if (window.__mock.behind === 'same') { put(other, clone(at(end, id))); return { to: other, ok: false, same: true }; }
    if (window.__mock.behind) { offs[id] = 'back'; rev++; return { to: other, ok: false, same: false }; }
    shelve(at(other, id), other, 'rep'); put(other, clone(at(end, id))); rev++; return { to: other, ok: true, same: false };
  }
  /** 只当服务器、连着别的电脑时先不自动同步，见 save_sync.rs 的 paused */
  const paused = () => typeof farOn === 'function' && (srvOnly() || farOn());
  const more = (id, l, running) => { if (!l) return l; let [auto, why] = judge(id, l, running); if (paused() && ['go', 'wait'].includes(auto)) auto = 'rest'; return { ...l, auto, why, detail: auto === 'ask' && asks[id]?.why === why ? asks[id].detail : undefined, undo: undo?.id === id ? undo.end : null, last: last[id] || null }; };
  const live = async () => !!((await base('procs')).groups.server || {}).running;
  /** 能自动同步的都同步好 */
  async function autoRun() {
    const did = [], ask = [], fresh = [], was = JSON.stringify(Object.keys(asks)); if (paused()) return { busy: false, retry: false, did, asks: ask, news: fresh }; if (await live()) return { busy: true, retry: true, did, asks: ask, news: fresh };
    for (const id of new Set(ends().flatMap(e => S[e].filter(s => !isBot(s)).map(s => s.id)))) {
      delete asks[id];
      for (let n = 0; n < 3; n++) {
        const l = link(id); if (!l || judge(id, l, false)[0] !== 'go') break;
        const src = at(l.lead, id), dst = at(l.to, id), t = twin(l.to, id, src.login), lack = lacks(id, l.to), stop = (why, detail) => { asks[id] = { key: l.key, why, detail }; };
        if (has('svfail')) { stop('fail', { error: '写进去的内容核对不上，已换回原来的存档' }); break; }
        if (lack.length) { stop('mods', { mods: lack, to: l.to }); break; }
        if (t) { stop('same', { same: twinView(l.to, t) }); break; }
        if (dst) backup(l.to, '自动同步前'); put(l.to, { ...clone(src), mtime: Date.now() }); last[id] = { at: new Date().toISOString(), auto: true };
        did.push({ id, nickname: src.summary.nickname, from: l.lead, to: l.to, no: src.no, warn: '' });
      }
      const l = more(id, link(id), false); if (l?.auto === 'ask' && !['older', 'newer'].includes(l.why)) { const x = { ...l, id, say: SAY(l.why, l.real), nickname: ends().map(e => at(e, id)).find(s => s && !s.error)?.summary.nickname }; ask.push(x); if (told[id] !== l.why) { told[id] = l.why; fresh.push(x); } } else delete told[id];
    }
    if (did.length || fresh.length || was !== JSON.stringify(Object.keys(asks))) rev++;
    return { busy: false, retry: false, did, asks: ask, news: fresh };
  }
  /** 后台做一次，并像 monitor.rs 那样发提醒 */
  async function tick() {
    const r = await autoRun(), say = (message, type, x) => news.push({ id: `${Date.now()}-s${news.length}`, message, type, more: x }), end = e => e === 'main' ? '主端' : 'Fika 端';
    for (const x of r.did) say(`已自动把存档 ${x.nickname} 同步到${end(x.to)}（进度编号 ${x.no}）`, 'ok', { toast: `${x.nickname} 已同步到${end(x.to)}` });
    for (const x of r.news) { say(`存档 ${x.nickname} ${x.say}，在「存档」页查看`, 'warn', { toast: `${x.nickname} ${x.say}`, save: x.id, why: x.why }); }
    return r;
  }
  if (has('svauto')) setInterval(tick, 3000);
  /** 以前的 Fika 端里，主端已经有它全部进度的不列 */
  const useless = (end, s) => end === 'past' && !!at('main', s.id) && !link(s.id);
  const twin = (end, id, login) => S[end].find(s => s.id !== id && s.login === login);
  const twinView = (end, s) => ({ id: s.id, end, nickname: s.summary.nickname, level: s.summary.level, raids: s.raids, lastRaid: s.lastRaid, newName: s.login + '-2' });
  const shelve = (s, end, why) => { const b = { key: 'k' + Date.now() + bin.length, id: s.id, end: end === 'past' ? 'headless' : end, why, at: new Date().toISOString(), no: s.no, raids: s.raids, last: s.lastRaid, version: s.version, summary: s.summary, was: clone(s) }; bin.unshift(b); return b.key; };
  const put = (end, s) => { S[end] = [...S[end].filter(x => x.id !== s.id), s]; }, busy = async () => { if (await live()) throw { error: '服务端正在运行，或者没有权限确认它已关闭。请先停止服务端再改动存档' }; };
  const snap = () => clone({ S, bin });
  const old = [kestrel(), marlow()], baks = {}, fixed = new Set();
  const backup = (end, reason) => { const l = baks[end] ||= []; l.unshift({ id: 'b' + Date.now() + l.length, reason, createdAt: new Date().toISOString(), files: S[end].length, names: S[end].map(s => s.file), was: clone(S[end]), fx: [...fixed] }); return l[0].id; };
  for (const end of ['main', 'headless']) for (const [h, why] of [[720, '手动备份'], [200, '更新 SAIN 前'], [26, '安装 MoreBots 前'], [20, '安装 WTT - Content Backport 前']]) if (S[end].length) { backup(end, why); baks[end][0].createdAt = new Date(Date.now() - h * 36e5).toISOString(); }
  const AUTO = [['经验换算到新版的等级表', '每一级需要的经验变了。换算后等级和这一级的进度不变。'], ['商人好感按新版任务重算', '按完成过的任务重新计算好感，再定商人等级。'], ['补上新版才有的内容', '通行证、剧情结局和地图解锁记录，从零开始。'], ['任务物品移到单独的任务仓库', '新版把任务物品和普通物品分开放。']].map(([name, detail]) => ({ name, detail }));
  const ser = v => v.split('.').slice(0, 2).join('.');
  async function versionOf(end) { const c = await window.__mock.ver?.cur(); if (c) return end === 'headless' ? c.fikaVersion || c.version : c.version; const s = await base('app_state'); return (end === 'headless' ? s.headless : s.main).detected.sptVersion; }
  async function check(b) {
    await wait(Number(Q.get('svslow') || 120));
    const s = (b.dir ? old : S[b.end]).find(x => x.id === b.id), version = b.version || await versionOf(b.target || b.end || 'main'), cross = ser(version) !== ser(s.version), rich = s.summary.nickname === 'Kestrel', bad = (has('svbad') || (has('svlack') && b.end !== 'main' && b.target === 'main')) && rich && !fixed.has(s.id);
    const stop = cmpVer(ser(s.version).split('.').map(Number), ser(version).split('.').map(Number)) > 0 ? 'newer' : null, parks = /^5/.test(version);
    const mods = !rich || fixed.has(s.id) ? [] : [{ key: 'svm', items: 3, suites: 0, traders: 1, quests: 6, blocking: true, state: cross && parks ? 'park' : 'on' }, { key: 'WTT-ContentBackport', items: 14, suites: 2, traders: 0, quests: 0, blocking: true, state: cross && parks ? 'park' : bad ? 'none' : 'on' }].map(m => ({ ...m, stuck: m.state === 'none' }));
    const issues = bad ? [{ id: 'orphan', count: 2 }, { id: 'count', count: 1 }] : [];
    return { from: s.version, version, planned: !!b.version, cross, parks, stop, issues, mods, need: issues.length + mods.filter(m => m.stuck).length, auto: cross && !stop && /^5/.test(version) ? AUTO : [], ready: true, traderMax: MAX };
  }
  let late = 0;
  const A = {
    auto: async () => { await wait(60); return autoRun(); },
    follow: async b => { if (b.on) { delete offs[b.id]; mine.add(b.id); } else offs[b.id] = 'user'; delete asks[b.id]; delete told[b.id]; rev++; return { ok: true }; },
    list: async b => { const [run] = await Promise.all([live(), wait(100)]); if (b.dir) { if (/没有|empty/.test(b.dir)) throw { error: '这里没有 SPT 服务端。请选装着旧版 SPT 的文件夹，里面要有 SPT_Runtime 或 SPT 目录' }; return { saves: clone(old) }; } const role = s => isBot(s) ? 'bot' : s.end === active() ? 'user' : 'idle', all = ends().flatMap(end => S[end].filter(s => !useless(end, s)).map(s => ({ ...s, end, last: s.summary?.nickname === 'Kestrel' && !has('svnolast'), kept: end === 'past' && has('svkept'), odd: false, dup: !!twin(end, s.id, s.login) }))), links = Object.fromEntries(all.map(s => [s.id, more(s.id, link(s.id), run)]).filter(x => x[1]));
      return { active: active(), busy: run, remote: has('remote') ? '192.168.1.20:6969' : '', links, bin: clone(bin.map(({ was, ...b }) => b)), shared: has('svshared'), saves: clone(all.map(s => ({ ...s, role: role(s), ahead: role(s) === 'idle' && s.raids > 0 && links[s.id]?.lead === s.end && links[s.id].state !== 'same' }))) }; },
    compare: async b => {
      if (late) { const ms = late; late = 0; await wait(ms); throw { error: '正在处理存档，请稍后再试' }; }
      const l = more(b.id, link(b.id), false), out = { id: b.id, link: l, busy: false, shared: false, sides: ends().map(e => [e, at(e, b.id)]).filter(x => x[1] && !useless(...x)).map(([end, s]) => ({ end, no: s.no, summary: s.summary, raids: s.raids, lastRaid: s.lastRaid, print: print(s), error: s.error })) };
      if (!b.from) { if (!['ahead', 'missing', 'broken'].includes(l?.state)) return out; b = { ...b, from: l.lead, to: l.to }; } // 没说方向的，和后端一样按判断结果来
      const src = at(b.from, b.id), t = twin(b.to, b.id, src.login);
      return { ...out, from: b.from, to: b.to, same: t ? twinView(b.to, t) : null, drops: false, out: outs[b.id + '|' + b.to] || [], less: [], check: await check({ id: b.id, end: b.from, target: b.to }) };
    },
    sync: async b => {
      await busy(); await wait(Number(Q.get('sywait') || 500)); if (has('svfail')) throw { error: '写进去的内容核对不上，已换回原来的存档' };
      const l = link(b.id), from = b.from || l.lead, to = b.to || l.to, src = at(from, b.id), dst = at(to, b.id);
      if (b.expect && (b.expect.from !== print(src) || b.expect.to !== print(dst))) return { need: 'changed' };
      if (l.state === 'same') return { ok: true, same: true, from, to, no: src.no, nickname: src.summary.nickname };
      if (l.state === 'fork' && !b.confirm) return { need: 'confirm', link: l };
      const settle = () => { mine.add(b.id); delete asks[b.id]; delete told[b.id]; if (offs[b.id] !== 'user') delete offs[b.id]; rev++; };
      if (to === 'past') { left = l.key; settle(); const replaced = has('svkept') ? shelve(dst, 'past', 'rep') : ''; if (replaced) S.past = S.past.filter(x => x !== dst); return { ok: true, left: true, from, to, no: src.no, nickname: src.summary.nickname, replaced }; }
      const c = await check({ id: b.id, end: from, target: to }), stuck = c.mods.filter(m => m.stuck).map(m => m.key), t = twin(to, b.id, src.login);
      if (stuck.some(k => !(b.out || []).includes(k))) return { need: 'mods', mods: stuck, to };
      if (t && !b.same) return { need: 'same', same: twinView(to, t) };
      undo = { ...snap(), id: b.id, end: to }; let replaced = '';
      if (dst && (l.state === 'fork' || l.state === 'broken' || l.lost || l.lead !== from || offs[b.id] === 'back')) replaced = shelve(dst, to, 'rep');
      if (dst) backup(to, '同步存档前');
      const s = { ...clone(src), fork: false, mtime: Date.now() }; src.fork = false; put(to, s);
      const renamed = t && b.same === 'ren' ? { nickname: t.summary.nickname, raids: t.raids, login: t.login + '-2' } : null;
      if (t && b.same === 'bin') { shelve(t, to, 'same'); S[to] = S[to].filter(x => x !== t); } else if (t) t.login += '-2';
      if (stuck.length) { fixed.add(b.id); outs[b.id + '|' + to] = stuck; }
      settle(); last[b.id] = { at: new Date().toISOString(), auto: false };
      return { ok: true, auto: !offs[b.id], from, to, no: s.no, nickname: s.summary.nickname, cross: ser(await versionOf(to)) !== ser(s.version), warn: '', itemsOut: stuck.length ? 14 : 0, mailed: 0, replaced, renamed, list: stuck.length ? 'data\\save-removed' : '', backup: dst ? 'b1' : null };
    },
    unsync: async b => { await busy(); await wait(200); if (!undo) throw { error: '没有可以换回的同步' }; if (b.end !== undo.end) throw { error: '那次同步以后又自动同步过另一端，不能直接换回了' }; Object.assign(S, undo.S); bin = undo.bin; if (offs[undo.id] !== 'user') offs[undo.id] = 'undo'; undo = null; fixed.clear(); rev++; return { ok: true }; },
    remove: async b => { await busy(); await wait(200); if (b.ends.includes('past') && !has('svkept')) throw { error: '以前的 Fika 端只能查看，不会改动。不要了可以自己删掉那个文件夹' }; const removed = b.ends.map(end => { const s = at(end, b.id); const key = shelve(s, end, 'del'); S[end] = S[end].filter(x => x !== s); return { key, end }; }); if (ends().some(e => at(e, b.id))) { if (offs[b.id] !== 'user') offs[b.id] = 'del'; } else { if (offs[b.id] !== 'user') delete offs[b.id]; delete asks[b.id]; } return { removed, warn: '' }; },
    restore: async b => {
      if (b.list) { // 撤销删除：一次全部放回
        await busy(); await wait(200);
        for (const x of b.list) { const y = bin.find(z => z.key === x.key), end = off ? 'main' : x.end || y.end; if (at(end, y.id)) throw { error: '那边现在有别的存档，请到回收站里恢复' }; put(end, clone(y.was)); bin = bin.filter(z => z !== y); if (offs[y.id] === 'del') delete offs[y.id]; }
        return { ok: true, warn: '' };
      }
      await busy(); await wait(200); const y = bin.find(x => x.key === b.key); if (!y) throw { error: '回收站里没有这一份，可能已经恢复或删除了' };
      const end = off ? 'main' : b.end || y.end, has0 = at(end, y.id), t = twin(end, y.id, y.was.login), s = clone(y.was);
      if (has0 && !b.overwrite) return { need: 'exists', end, level: has0.summary?.level, raids: has0.raids, no: has0.no };
      if (has('svlack') && end !== y.end && !b.out) return { need: 'mods', end, mods: ['WTT-ContentBackport'], out: ['WTT-ContentBackport'] };
      if (t && b.same !== 'ren') return { need: 'same', end, same: { ...twinView(end, t), newName: s.login + '-2' } };
      if (t) s.login += '-2'; if (!b.out) bin = bin.filter(x => x !== y); if (has0) shelve(has0, end, 'rep'); put(end, s); if (offs[y.id] === 'del') delete offs[y.id]; if (has0 && offs[y.id] !== 'user') offs[y.id] = 'back'; return { ok: true, id: y.id, end, kept: !!b.out, itemsOut: b.out ? 14 : 0, warn: '' };
    },
    purge: b => { bin = bin.filter(x => x.key !== b.key); return { ok: true }; },
    check,
    fix: async b => {
      await wait(500); if (has('svfail')) throw { error: '修改后的存档和原来对不上，没有写入，原来的存档没有变' };
      const s = S[b.end].find(x => x.id === b.id), before = clone(s.summary), id = backup(b.end, '修复存档前');
      fixed.add(s.id); s.summary.items -= b.out.length ? 16 : 2; s.mtime = Date.now();
      return { before, after: clone(s.summary), itemsOut: b.out.length ? 14 : 0, mailed: 2, left: b.out.length ? [] : ['WTT-ContentBackport'], backup: id };
    },
    bring: async b => {
      await wait(500); const t = S[b.target], s = clone((b.dir ? old : S[b.end]).find(x => x.id === b.id)), v = await versionOf(b.target), cross = ser(v) !== ser(s.version);
      if (t.some(x => x.id === s.id) && !b.overwrite) throw { error: '那边已经有同一个存档', status: 409 };
      const tw = twin(b.target, s.id, s.login); if (tw && !b.same) return { need: 'same', same: twinView(b.target, tw) };
      if (tw && b.same === 'ren') tw.login += '-2'; else if (tw) { shelve(tw, b.target, 'same'); t.splice(t.indexOf(tw), 1); }
      if (t.length) backup(b.target, '带入旧版存档前');
      s.moved = { state: cross ? 'wait' : 'done', fine: true, before: clone(s.summary), after: clone(s.summary), version: s.version }; S[b.target] = [...t.filter(x => x.id !== s.id), s];
      return { before: s.summary, after: s.summary, itemsOut: 0, mailed: 0, cross };
    },
    moved: b => { S[b.end].find(x => x.id === b.id).moved = null; return { ok: true }; },
    backup: b => { backup(b.end, '手动备份'); return { files: S[b.end].length, reused: false, path: 'data' }; },
    peek: b => b.find ? { total: 1, hits: [{ path: '/characters/pmc/Quests/3', name: '首次亮相', value: { qid: '657315df034d76585f032e01', status: 2 } }], ids: [] } : { path: b.path, value: { Info: { Level: 27 } } },
    edit: async b => { const changes = b.ops.map(o => ({ op: o.op, path: o.path, before: 2, after: o.value })); if (!b.dry) backup(b.end, 'AI 修改存档前'); return { changes, backup: 'b1' }; },
  };
  const H = {
    app_state: async () => { const s = await base('app_state'); if (F && off) Object.assign(s, { headlessPath: '', headless: null, headlessEnabled: false, serverTarget: { label: '主端服务端', which: 'main' } }); return s; },
    procs: async () => { const p = await base('procs'); if (F && off) p.serverTarget = { label: '主端服务端', which: 'main' }; p.savesRev = rev; p.headlessServer = F && !off && !!(p.groups.server || {}).running; p.events = [...(p.events || []), ...clone(news)]; return p; },
    save_app_config: async a => { if (F && a.body.headlessPath === '') { off = true; S.past = S.headless.filter(s => !isBot(s)); S.headless = []; rev++; } return base('save_app_config', a); },
    saves: ({ action, body }) => A[action](body || {}), open_saves_dir: () => ({ ok: true }),
    profile_backups: ({ project }) => ({ hasServer: true, backups: (baks[project] || []).map(({ was, fx, ...b }) => b) }),
    restore_profile_backup: ({ body }) => {
      const b = baks[body.project].find(x => x.id === body.id), names = body.file ? [body.file] : b.names; backup(body.project, '恢复档案前');
      const f = followed(body.project, names.includes(KES + '.json') ? KES : names[0].slice(0, -5), () => { S[body.project] = S[body.project].map(s => names.includes(s.file) ? b.was.find(x => x.file === s.file) || s : s); }); fixed.clear(); b.fx.forEach(x => fixed.add(x));
      return { restored: names.length, safety: 'data', kept: [], followed: f };
    },
  };
  // window.__lag：每次调用多等的毫秒数，用来看后端慢的时候
  window.__TAURI__.core.invoke = async (cmd, args) => { if (window.__lag) await wait(window.__lag); if (!H[cmd]) return base(cmd, args); window.__calls.push([cmd === 'saves' ? 'saves:' + args.action : cmd, clone(args?.body || args || {})]); await wait(20); return H[cmd](args || {}); };
  Object.assign(window.__mock, { saves: S, bin: () => bin, link, tick, modOn: id => fixed.add(id), modOff: id => fixed.delete(id),
    /** 下一次比较过 ms 毫秒才回来，而且是失败的 */
    lateCompare: ms => { late = ms; },
    /** 在某一端又打了几局 */
    play(end, id, n = 2) { const s = at(end, id); s.raids += n; s.no += 1; s.lastRaid = Math.floor(Date.now() / 1000); s.summary.experience += 9000 * n; },
    /** 服务端把存档换算好了；lost：少了东西 */
    async converted(end, lost) { const v = await versionOf(end); for (const s of S[end]) if (s.moved) { s.version = v; s.summary.experience -= 90000; s.summary.items -= 17; if (lost) s.summary.level -= 3; s.moved = { ...s.moved, state: 'done', fine: !lost, after: clone(s.summary) }; } } });
})();
