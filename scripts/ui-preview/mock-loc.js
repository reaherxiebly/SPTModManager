// 在 mock-github.js 之上补「模组汉化」的数据，和后端 mod_loc.rs 返回的结构一致。地址参数：
//   ai=1 接入了 AI（假的，照词表翻译）；aiwait=毫秒 每次请求的耗时；aifail=1 第二次请求起断网；aibad=1 第一次总有几条译错
//   locfront=none|off|old|bad 是 F12 中文插件的情况；locfresh=1 什么都没翻译、插件也没装；locslow=毫秒 读取耗时；locnone=1 没有带设置界面的模组
(function () {
  'use strict';
  const Q = new URLSearchParams(location.search), has = k => Q.has(k), wait = ms => new Promise(r => setTimeout(r, ms)), clone = x => JSON.parse(JSON.stringify(x));
  const base = window.__TAURI__.core.invoke, MODS = window.__mock.MODS, F = !has('nofika'), fresh = has('locfresh');
  // 插件：[GUID, 名称, 版本, 组件, 分类, 设置（分类序号、名称、译名、说明、说明译文）, 选项（类型、成员、译名）]
  const P = [
    ['me.sol.sain', 'SAIN', '4.1.2', 'SAIN', [['General', '通用'], ['Hearing', '听觉'], ['Vision', '视觉'], ['Talk', '语音'], ['Debug', '调试']], [
      [0, 'Performance Mode', '性能模式', 'Limits bot decisions per frame to improve FPS with many bots.', '限制每帧处理的 AI 决策数量，AI 较多时可以提高帧数。'], [0, 'Bot Difficulty Preset', 'AI 难度预设', 'Applies to all bots. Requires a new raid.', '对所有 AI 生效，下一局开始起作用。'], [0, 'Max Active Bots', '同时活动的 AI 上限', 'Bots beyond 24 stay idle until you get close.', '超过 24 个的 AI 会保持静止，靠近后才行动。'],
      [1, 'Footstep Hearing Range', '脚步声听觉距离', 'Meters. Affected by surface and movement speed.', '单位为米，受地面材质和移动速度影响。'], [1, 'Rain Reduces Hearing', '雨天降低听力', '', ''], [2, 'Vision Distance', '视野距离', '', ''], [2, 'Flashlight Blinding', '手电致盲', '', ''],
      [3, 'Bots Taunt Players', 'AI 会挑衅玩家', '', ''], [3, 'Global Talk Limit', '全局语音间隔', 'Seconds between two voice lines from any bot.', '任意 AI 两次说话之间的间隔，单位为秒。'], [4, 'Draw Debug Lines', '显示调试线', '', ''], [4, 'Toggle Overlay', '切换悬浮窗', 'Default key: F6', '默认按键：F6']],
      [['Preset', 'Easy', '简单'], ['Preset', 'Hard', '困难'], ['Preset', 'Impossible', '不可能']]],
    ['com.morebots', 'MoreBots', '1.2.0', 'MoreBots', [['通用', '']], [[0, '生成数量', '', '每一波生成多少个', ''], [0, '启用', '', '', '']], []],
    ['com.tyfon.uifixes', 'UI Fixes', '5.0.1', 'Tyfon.UIFixes.dll', [['Inventory', '仓库'], ['Weapons', '武器改装']], [[0, 'Multiselect', '多选', 'Hold Shift to select several items.', '按住 Shift 选中多件物品。'], [0, 'Swap Items', '交换物品', '', ''], [1, 'Modify Equipped Weapons', '改装身上的武器', '', '']], [['Mode', 'Never', '从不'], ['Mode', 'Always', '始终']]],
    ['xyz.drakia.waypoints', 'Waypoints', '1.2.0', 'DrakiaXYZ-Waypoints', [['Debug', '调试'], ['Export', '导出']], [[0, 'Show Gizmos', '显示路径点', 'Draws every navmesh node around the player.', '画出玩家周围的每个导航节点。'], [0, 'Draw Radius', '绘制半径', 'Meters', '单位为米'], [1, 'Export Navmesh', '导出导航网格', 'Writes to {0} after loading a map.', '载入地图后写入 {0}。']], []],
    ['com.lootingbots', 'Looting Bots', '1.4.2', 'LootingBots', [['Loot Settings', '搜刮设置'], ['Value', '价值']], [[0, 'Enable Looting', '启用搜刮', '', ''], [0, 'Loot Distance', '搜刮距离', 'Meters', '单位为米'], [1, 'Minimum Item Value', '最低物品价值', 'In roubles, 5000 by default.', '单位为卢布，默认 5000。']], [['LootFrom', 'Corpses', '尸体'], ['LootFrom', 'Containers', '容器']]],
    ['com.lootingbots.debug', 'Looting Bots Debug', '1.4.2', 'LootingBots', [['Value', '数值']], [[0, 'Log Level', '日志级别', '', '']], []],
    ['com.raidtimer', 'Raid Timer', '0.9', 'RaidTimer.dll', null, [], []],
    ['com.fika.core', 'Fika.Core', '2.0.1', 'Fika.Core.dll', [['Coop', '联机'], ['Network', '网络']], [[0, 'Show Player Name Plates', '显示玩家名牌', '', ''], [1, 'Force IP', '指定 IP', 'Leave empty to detect it automatically.', '留空会自动检测。'], [1, 'UDP Port', 'UDP 端口', '', '']], []],
  ];
  for (let i = 1; i <= Number(Q.get('many') || 0); i++) { const m = MODS.main.find(x => x.name.endsWith(' ' + i) && x.component === 'client'); if (m) P.push(['com.many.' + m.key.toLowerCase(), m.name, m.version, m.key, [['General', '通用'], ['Advanced', '高级']], [[0, 'Enable ' + m.name, '启用 ' + i, 'Turns the whole mod on or off.', '打开或关闭整个模组。'], [1, 'Update Interval', '更新间隔', '', '']], []]); }
  const words = {}, foreign = s => !/[\u4e00-\u9fff]/.test(s) && /[a-z]{2}/i.test(s);
  const items = p => { const out = []; (p[4] || []).forEach(([a], c) => { out.push({ id: 'c:' + a, kind: 'cat', cat: a, a, da: '' }); for (const [i, n, , d] of p[5]) if (i === c) out.push({ id: `s:[${a}]${n}`, kind: 'set', cat: a, a: n, da: d }); }); for (const [t, m] of p[6]) out.push({ id: `o:${t}.${m}`, kind: 'opt', cat: t, a: m, da: '' }); return out.map(i => ({ ...i, need: foreign(i.a) || foreign(i.da) })); };
  for (const p of P) { for (const [a, z] of p[4] || []) if (z) words[a] ||= z; for (const [, a, z, d, dz] of p[5]) { if (z) words[a] = z; if (d) words[d] = dz; } for (const [, a, z] of p[6]) words[a] = z; }
  const all = p => Object.fromEntries(items(p).filter(i => i.need).map(i => [i.id, { z: words[i.a] || '', dz: i.da ? words[i.da] || '' : '', by: 'ai' }]));
  // 译文库（两端共用）、已安装的文件（按端）、社区汉化
  const LIB = {}, INS = { main: {}, headless: {} }, HIS = { main: [], headless: [] }, seen = {}, at = '2026-12-20T13:40:00Z', by = g => P.find(p => p[0] === g);
  if (!fresh) {
    const s = LIB['me.sol.sain'] = all(by('me.sol.sain')); delete s['s:[Debug]Draw Debug Lines']; delete s['s:[Debug]Toggle Overlay']; s['s:[Vision]Flashlight Blinding'] = { z: '手电筒致盲', dz: '', by: 'me' }; seen['me.sol.sain'] = new Set(items(by('me.sol.sain')).filter(i => !/Debug L|Toggle O/.test(i.a)).map(i => i.id));
    LIB['com.lootingbots'] = all(by('com.lootingbots')); LIB['com.fika.core'] = all(by('com.fika.core'));
    INS.main['me.sol.sain'] = { on: true, doc: clone(s) }; INS.main['com.fika.core'] = { on: true, doc: clone(LIB['com.fika.core']) }; INS.main['com.tyfon.uifixes'] = { on: true, pack: all(by('com.tyfon.uifixes')) };
  }
  let front = Q.get('locfront') || (fresh ? 'none' : 'ok');
  const DLL = 'ConfigurationManager.zh-cn.dll', plug = (on, e = 'main') => { for (const [key, name] of [[DLL, 'ConfigurationManager.zh-cn'], ['zh-cn', 'zh-cn']]) { const m = MODS[e].find(x => x.key === key); if (m) m.enabled = on; else MODS[e].push({ ...clone(MODS.main[1]), component: 'client', key, name, version: '2.14.2', author: 'VolcanoVVV', enabled: on, link: null, archive: '' }); } };
  if (front !== 'none') plug(front !== 'off');
  const shown = (g, i, e) => { const pack = INS[e][g]?.pack?.[i.id], l = LIB[g]?.[i.id], d = INS[e][g]?.doc?.[i.id]; if (pack && (pack.z || pack.dz)) return { z: pack.z, dz: pack.dz, by: 'pack' }; return l ? { z: l.z, dz: l.dz, by: l.z || l.dz ? l.by : '' } : d ? { z: d.z, dz: d.dz, by: 'ai' } : { z: '', dz: '', by: '' }; };
  const ok = (i, s) => (!foreign(i.a) || !!s.z) && (!foreign(i.da) || !!s.dz);
  function describe(p, e) {
    const [guid, name, version, key, cats] = p, m = MODS[e].find(x => x.key === key), list = items(p), need = list.filter(i => i.need), ins = INS[e][guid], S = new Map(list.map(i => [i.id, shown(guid, i, e)])), left = need.filter(i => !ok(i, S.get(i.id)));
    return { guid, name, version, key, enabled: m.enabled, cfg: !!cats, self: !!list.length && need.length * 5 <= list.length, n: need.length, done: need.length - left.length, some: need.filter(i => S.get(i.id).by).length, fresh: seen[guid] ? left.filter(i => !seen[guid].has(i.id)).length : 0, chars: left.reduce((n, i) => n + i.a.length + i.da.length, 0),
      sets: p[5].length, opts: p[6].length, cats: list.filter(i => i.kind === 'cat').map(c => ({ a: c.a, z: S.get(c.id).z, ok: ok(c, S.get(c.id)), n: list.filter(i => i.kind === 'set' && i.cat === c.a).length })), by: [...new Set([...S.values()].map(s => s.by).filter(Boolean))], model: LIB[guid] ? '演示模型 mini' : '', savedAt: LIB[guid] ? at : '',
      fixed: need.filter(i => ['me', 'pack', 'game'].includes(S.get(i.id).by)).length, installed: !!ins, on: !!ins?.on, installedAt: ins ? Date.parse(at) : 0, dirty: !!ins?.doc && JSON.stringify(Object.entries(LIB[guid] || {}).map(([k, v]) => [k, v.z, v.dz]).sort()) !== JSON.stringify(Object.entries(ins.doc).map(([k, v]) => [k, v.z, v.dz]).sort()),
      files: ins ? [ins.pack && `translations/${guid}_Manual.jsonc`, ins.doc && `translations/${guid}_API.jsonc`].filter(Boolean).map(f => ins.on ? f : f + '.disabled') : [] };
  }
  const record = (e, source, kind, was) => { const id = 'h' + Date.now() + HIS[e].length; HIS[e].unshift({ id, source, kind, files: Object.keys(was).length || 1, appliedAt: new Date().toISOString(), restoredAt: null, was }); return id; };
  let asked = 0; const stops = new Set();
  const H = {
    mod_loc_list: async ({ body }) => { await wait(Number(Q.get('locslow') || 60)); const e = body.project, own = has('locnone') ? [] : P.filter(p => MODS[e].some(m => m.key === p[3] && m.component === 'client')); return { front: { state: front, want: 'Mono', version: front === 'none' ? '' : front === 'old' ? '1.9.0' : '2.14.2', key: front === 'none' ? '' : DLL }, items: own.map(p => describe(p, e)), plain: has('locnone') ? [] : ['BigBrain.dll', 'ClassicMovement'] }; },
    mod_loc_content: async ({ body }) => { await wait(120); return { guid: body.guid, items: items(by(body.guid)).map(i => { const s = shown(body.guid, i, body.project); return { ...i, ...s, ok: ok(i, s) }; }) }; },
    mod_loc_save: async ({ body }) => { await wait(80); const l = LIB[body.guid] ||= {}; for (const x of body.items) { const old = l[x.id]; if (body.by === 'ai' && old?.by === 'me') continue; if (!x.z && !x.dz && body.by === 'me') l[x.id] = { z: '', dz: '', by: 'me' }; else l[x.id] = body.by === 'ai' ? { z: x.z || old?.z || '', dz: x.dz || old?.dz || '', by: 'ai' } : { z: x.z, dz: x.dz, by: 'me' }; } seen[body.guid] = new Set(items(by(body.guid)).map(i => i.id)); return { saved: body.items.length }; },
    mod_loc_install: async ({ body }) => { await wait(500); const e = body.project, was = {}; if (front === 'off') throw { error: 'F12 中文插件已关闭，先开启它再安装译文' }; for (const { guid } of body.items) { was[guid] = clone(INS[e][guid] || null); INS[e][guid] = { ...INS[e][guid], on: true, doc: clone(LIB[guid]) }; } return { id: record(e, body.label, 'mods', was), count: body.items.length }; },
    mod_loc_toggle: async ({ body }) => { await wait(200); for (const g of body.guids) INS[body.project][g].on = body.on; return { count: body.guids.length, on: body.on }; },
    mod_loc_remove: async ({ body }) => { await wait(300); const e = body.project, was = {}; for (const g of body.guids) { was[g] = clone(INS[e][g]); delete INS[e][g]; } return { id: record(e, body.label, 'mods-remove', was), count: body.guids.length }; },
    community_history: ({ project }) => ({ records: HIS[project].map(({ was, ...h }) => h) }),
    community_restore: async ({ body }) => { const h = HIS[body.project].find(x => x.id === body.id); h.restoredAt = new Date().toISOString(); for (const [g, v] of Object.entries(h.was)) if (v) INS[body.project][g] = v; else delete INS[body.project][g]; return { ok: true }; },
    toggle_mod: async a => { const b = a.body; if (b.key !== DLL && b.key !== 'zh-cn') return base('toggle_mod', a); window.__calls.push(['toggle_mod', clone(b)]); await wait(300); MODS[b.project].find(m => m.key === b.key).enabled = b.enable; if (b.key === DLL) front = b.enable ? 'ok' : 'off'; return { ok: true }; },
    github_project: async a => { if (!/VolcanoVVV/.test(a.url)) return base('github_project', a); await wait(400); const f = (t, w) => ({ name: `ConfigurationManager.zh-cn-2.14.2-${t}-zh-CN.zip`, size: 412000, id: 'github:x#' + w, version: '2.14.2', constraint: '', extra: false, note: '', no: '', task: 'gh-cm-' + w }); return { status: 'ok', repo: 'VolcanoVVV/ConfigurationManager.zh-cn', description: '', releases: [{ tag: 'v2.14.2', version: '2.14.2', constraint: '', published: '2026-11-30T08:00:00Z', prerelease: false, files: [f('IL2CPP-SPT5.0be', 'i'), f('Mono-SPT4x', 'm'), { ...f('x', 'w'), name: 'WebWorkbench-2.14.2.zip', no: '不是模组' }] }] }; },
    github_download: async a => { if (!/VolcanoVVV/.test(a.body.repo)) return base('github_download', a); window.__calls.push(['github_download', clone(a.body)]); await wait(900); front = 'ok'; for (const e of a.body.targets) plug(true, e); return { results: [{ ok: true, name: a.body.files[0], file: a.body.files[0], modName: 'ConfigurationManager.zh-cn', installed: a.body.targets.map(t => ({ project: t, filesWritten: 9 })) }] }; },
    ai_cancel: ({ runId, body }) => { stops.add(runId || body?.runId); return { ok: true }; },
    // 照词表翻译；词表里没有的加「译」字，好认出来
    ai_chat: async ({ body }) => {
      const n = ++asked, turn = o => ({ text: '', stop: 'stop', cut: false, ...o });
      for (let t = 0; t < Number(Q.get('aiwait') || 300); t += 50) { await wait(50); if (stops.has(body.runId)) return turn({ stop: 'cancel' }); }
      if (has('aifail') && n > 1) throw { error: '连不上模型服务' };
      let q; try { q = JSON.parse(body.messages[0].parts[0].text); } catch { return turn({ text: '好的' }); }
      const tr = s => words[s] || '译 ' + s, bad = has('aibad') && n === 1, out = Object.fromEntries(Object.entries(q.items || {}).map(([k, v], i) => [k, { ...(v.name && { name: bad && i % 4 === 1 ? v.name : tr(v.name) }), ...(v.about && { about: bad ? tr(v.about).replace('{0}', '') : tr(v.about) }) }]));
      return turn({ text: '```json\n' + JSON.stringify(out) + '\n```' });
    },
  };
  if (has('ai')) { const cfg = { enabled: true, providers: [{ id: 'demo', name: '演示服务', format: 'openai', base: 'http://127.0.0.1', models: [{ id: 'mini', name: '演示模型 mini', input: ['text'], effort: '' }] }], chat: { provider: 'demo', model: 'mini' } }; H.ai_config = () => clone(cfg); H.ai_chats = () => ({ chats: [] }); }
  window.__TAURI__.core.Channel ||= class { };
  window.__TAURI__.core.invoke = async (cmd, args) => { if (!H[cmd]) return base(cmd, args); if (!/^github_|toggle_mod/.test(cmd)) window.__calls.push([cmd, args?.body ? clone(args.body) : args]); return H[cmd](args || {}); };
})();
