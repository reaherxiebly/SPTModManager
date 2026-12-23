// 在 mock-updates.js 之上补存档数据。地址参数：svbad（有要修的）、svbroken（一个文件损坏）、svnone（没有存档）、svfail（修复时核对不上）、svslow=毫秒（检查耗时）、svleft（Fika 端没有玩家的存档）、remote（上次连的是别的服务端）
(function () {
  'use strict';
  const Q = new URLSearchParams(location.search), has = k => Q.has(k), F = !has('nofika');
  const wait = ms => new Promise(r => setTimeout(r, ms)), clone = x => JSON.parse(JSON.stringify(x)), base = window.__TAURI__.core.invoke;
  const TR = ['54cb50c76803fa8b248b4571', '54cb57776803fa99248b456e', '58330581ace78e27b8b10cee', '5935c25fb3acc3127c3d8cd9', '5a7c2eca46aef81a7ca2145d', '5ac3b934156ae10c4430e83c', '5c0647fdd443bc2504c2d371', '6617beeaa9cfa777ca915b7c'], MAX = Object.fromEntries(TR.map(t => [t, 4]));
  const sum = (nickname, side, edition, level, o) => ({ nickname, side, edition, level, experience: level * 54900, items: 0, rub: 0, usd: 0, eur: 0, questsDone: 0, questsActive: 0, traders: Object.fromEntries(TR.map((t, i) => [t, i < (o.full || 0) ? 4 : 1])), traderLevels: 8 + 3 * (o.full || 0), hideoutBuilt: 0, hideoutLevels: 0, skillsMax: 0, achievements: 0, migrations: 0, ...o });
  const save = (id, at, size, summary, o) => ({ id, file: id + '.json', size, mtime: Date.now() - at * 36e5, version: '4.1.5', ready: true, mods: [], summary, ...o });
  const kestrel = () => save('6a0000000000000000000a01', 1, 3980000, sum('Kestrel', 'Usec', 'Unheard', 27, { items: 1204, rub: 18642310, usd: 42180, eur: 9650, questsDone: 86, questsActive: 14, full: 3, hideoutBuilt: 16, hideoutLevels: 31, skillsMax: 2, achievements: 19 }));
  const marlow = () => save('6b02d3f18a4e7c9912ab30de', 240, 1150000, sum('Marlow', 'Bear', 'Standard', 8, { items: 212, rub: 1084200, questsDone: 11, questsActive: 6, hideoutBuilt: 2, hideoutLevels: 2, achievements: 1 }), has('svbroken') ? { error: '存档内容不完整，读不出来', summary: undefined, ready: undefined, version: undefined } : {});
  const tern = () => save('6a0000000000000000000a04', 30, 497000, sum('Tern', 'Usec', 'Standard', 1, { items: 96, rub: 500000, questsActive: 1 }));
  const bot = () => save('6a0000000000000000000a02', 2, 91000, sum('headless_6a0000000000000000000a03', 'Usec', 'Standard', 1, { items: 1 }));
  const S = has('svnone') ? { main: [], headless: [] } : F ? { main: [tern()], headless: has('svleft') ? [bot()] : [kestrel(), marlow(), bot()] } : { main: [kestrel(), marlow()], headless: [] };
  const old = [kestrel(), marlow()], baks = {}, fixed = new Set();
  const backup = (end, reason) => { const l = baks[end] ||= []; l.unshift({ id: 'b' + Date.now() + l.length, reason, createdAt: new Date().toISOString(), files: S[end].length, names: S[end].map(s => s.file), was: clone(S[end]), fx: [...fixed] }); return l[0].id; };
  for (const end of ['main', 'headless']) for (const [h, why] of [[720, '手动备份'], [200, '更新 SAIN 前'], [26, '安装 MoreBots 前'], [20, '安装 WTT - Content Backport 前']]) if (S[end].length) { backup(end, why); baks[end][0].createdAt = new Date(Date.now() - h * 36e5).toISOString(); }
  const AUTO = [['经验换算到新版的等级表', '每一级需要的经验变了。换算后等级和这一级的进度不变。'], ['商人好感按新版任务重算', '按完成过的任务重新计算好感，再定商人等级。'], ['补上新版才有的内容', '通行证、剧情结局和地图解锁记录，从零开始。'], ['任务物品移到单独的任务仓库', '新版把任务物品和普通物品分开放。']].map(([name, detail]) => ({ name, detail }));
  const ser = v => v.split('.').slice(0, 2).join('.');
  async function versionOf(end) { const s = await base('app_state'); return (end === 'headless' ? s.headless : s.main).detected.sptVersion; }
  async function check(b) {
    await wait(Number(Q.get('svslow') || 120));
    const s = (b.dir ? old : S[b.end]).find(x => x.id === b.id), version = b.version || await versionOf(b.target || b.end || 'main'), cross = ser(version) !== ser(s.version), rich = s.summary.nickname === 'Kestrel', bad = has('svbad') && rich && !fixed.has(s.id);
    const stop = cmpVer(ser(s.version).split('.').map(Number), ser(version).split('.').map(Number)) > 0 ? 'newer' : null, parks = /^5/.test(version);
    const mods = !rich || fixed.has(s.id) ? [] : [{ key: 'svm', items: 3, suites: 0, traders: 1, quests: 6, blocking: true, state: cross && parks ? 'park' : 'on' }, { key: 'WTT-ContentBackport', items: 14, suites: 2, traders: 0, quests: 0, blocking: true, state: cross && parks ? 'park' : bad ? 'none' : 'on' }].map(m => ({ ...m, stuck: m.state === 'none' }));
    const issues = bad ? [{ id: 'orphan', count: 2 }, { id: 'count', count: 1 }] : [];
    return { from: s.version, version, planned: !!b.version, cross, parks, stop, issues, mods, need: issues.length + mods.filter(m => m.stuck).length, auto: cross && !stop && /^5/.test(version) ? AUTO : [], ready: true, traderMax: MAX };
  }
  const A = {
    list: async b => { await wait(120); if (b.dir) { if (/没有|empty/.test(b.dir)) throw { error: '这里没有 SPT 服务端。请选装着旧版 SPT 的文件夹，里面要有 SPT_Runtime 或 SPT 目录' }; return { saves: clone(old) }; } const active = F ? 'headless' : 'main', role = s => /^headless_/.test(s.summary?.nickname || '') ? 'bot' : s.end === active ? 'user' : 'idle'; return { active, remote: has('remote') ? '192.168.1.20:6969' : '', saves: clone([...S.main.map(s => ({ ...s, end: 'main' })), ...(F ? S.headless.map(s => ({ ...s, end: 'headless' })) : [])].map(s => ({ ...s, role: role(s), ahead: role(s) === 'idle' && has('svleft') }))) }; },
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
    saves: ({ action, body }) => A[action](body || {}), open_saves_dir: () => ({ ok: true }),
    profile_backups: ({ project }) => ({ hasServer: true, backups: (baks[project] || []).map(({ was, fx, ...b }) => b) }),
    restore_profile_backup: ({ body }) => {
      const b = baks[body.project].find(x => x.id === body.id), names = body.file ? [body.file] : b.names; backup(body.project, '恢复档案前');
      S[body.project] = S[body.project].map(s => names.includes(s.file) ? b.was.find(x => x.file === s.file) || s : s); fixed.clear(); b.fx.forEach(x => fixed.add(x));
      return { restored: names.length, safety: 'data', kept: [] };
    },
  };
  // window.__lag：每次调用多等的毫秒数，用来看后端慢的时候
  window.__TAURI__.core.invoke = async (cmd, args) => { if (window.__lag) await wait(window.__lag); if (!H[cmd]) return base(cmd, args); window.__calls.push([cmd === 'saves' ? 'saves:' + args.action : cmd, clone(args?.body || args || {})]); await wait(20); return H[cmd](args || {}); };
  Object.assign(window.__mock, { saves: S,
    /** 服务端把存档换算好了；lost：少了东西 */
    async converted(end, lost) { const v = await versionOf(end); for (const s of S[end]) if (s.moved) { s.version = v; s.summary.experience -= 90000; s.summary.items -= 17; if (lost) s.summary.level -= 3; s.moved = { ...s.moved, state: 'done', fine: !lost, after: clone(s.summary) }; } } });
})();
