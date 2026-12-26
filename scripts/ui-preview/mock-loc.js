// 在 mock-github.js 之上补「模组汉化」的数据，和后端 mod_loc.rs 返回的结构一致。地址参数：
//   ai=1 接入了 AI（假的，照词表翻译）；aiwait=毫秒 每次请求的耗时；aifail=1 第二次请求起断网；aibad=1 第一次总有几条译错
//   locfront=none|off|old|bad 是 F12 中文插件的情况；locfresh=1 什么都没翻译、插件也没装；locslow=毫秒 读取耗时；locnone=1 没有带设置界面的模组
//   locmore=1 多两个模组：一部分是中文的、自带中文语言文件的；aiweb=1 接入的模型能上网搜索
//   lookwait=毫秒 查找时每一步的耗时；looklimit=1 第一次查时 GitHub 次数用完；window.__pick 是选文件时返回的路径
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
  if (has('locmore')) {
    P.push(['com.demo.hud', 'Demo HUD', '2.1.0', 'DemoHud', [['显示', ''], ['Position', '位置']], [[0, '显示血量', '', '在屏幕左下角显示血量。', ''], [0, '显示弹药', '', '', ''], [1, 'Offset X', '水平偏移', 'Pixels', '单位为像素'], [1, 'Offset Y', '垂直偏移', '', '']], []]);
    P.push(['com.demo.tasks', 'Demo Tasks', '1.0.3', 'DemoTasks', [['General', '通用']], [[0, 'Show Hints', '显示提示', '', ''], [0, 'Hint Size', '提示大小', '', '']], []]);
    for (const [key, name, version] of [['DemoHud', 'Demo HUD', '2.1.0'], ['DemoTasks', 'Demo Tasks', '1.0.3']]) MODS.main.push({ ...clone(MODS.main[1]), component: 'client', key, name, version, author: '演示', enabled: true, link: null, archive: '' });
  }
  const words = {}, han = s => /[\u4e00-\u9fff]/.test(s), foreign = s => !/[\u4e00-\u9fff]/.test(s) && /[a-z]{2}/i.test(s);
  const items = p => { const out = []; (p[4] || []).forEach(([a], c) => { out.push({ id: 'c:' + a, kind: 'cat', cat: a, a, da: '' }); for (const [i, n, , d] of p[5]) if (i === c) out.push({ id: `s:[${a}]${n}`, kind: 'set', cat: a, a: n, da: d }); }); for (const [t, m] of p[6]) out.push({ id: `o:${t}.${m}`, kind: 'opt', cat: t, a: m, da: '' }); return out.map(i => ({ ...i, need: foreign(i.a) || foreign(i.da), own: han(i.a + i.da) })); };
  for (const p of P) { for (const [a, z] of p[4] || []) if (z) words[a] ||= z; for (const [, a, z, d, dz] of p[5]) { if (z) words[a] = z; if (d) words[d] = dz; } for (const [, a, z] of p[6]) words[a] = z; }
  const all = p => Object.fromEntries(items(p).filter(i => i.need).map(i => [i.id, { z: words[i.a] || '', dz: i.da ? words[i.da] || '' : '', by: 'ai' }]));
  // 译文库（两端共用）、已安装的文件（按端）、社区汉化
  const LIB = {}, INS = { main: {}, headless: {} }, HIS = { main: [], headless: [] }, seen = {}, at = '2026-12-20T13:40:00Z', by = g => P.find(p => p[0] === g);
  if (!fresh) {
    const s = LIB['me.sol.sain'] = all(by('me.sol.sain')); delete s['s:[Debug]Draw Debug Lines']; delete s['s:[Debug]Toggle Overlay']; s['s:[Vision]Flashlight Blinding'] = { z: '手电筒致盲', dz: '', by: 'me' }; seen['me.sol.sain'] = new Set(items(by('me.sol.sain')).filter(i => !/Debug L|Toggle O/.test(i.a)).map(i => i.id));
    LIB['com.lootingbots'] = all(by('com.lootingbots')); LIB['com.fika.core'] = all(by('com.fika.core'));
    INS.main['me.sol.sain'] = { on: true, doc: clone(s) }; INS.main['com.fika.core'] = { on: true, doc: clone(LIB['com.fika.core']) }; INS.main['com.tyfon.uifixes'] = { on: true, pack: all(by('com.tyfon.uifixes')) };
  }
  // 按 F6 打开的英文窗口、语言文件、装好的汉化插件、查找的结果
  const WIN = { 'me.sol.sain': 'F6' }, LANG = { 'com.demo.tasks': ['BepInEx/plugins/DemoTasks/locales/ch.json'] }, PLUG = { main: {}, headless: {} }, FIND = {}, TOK = {}, UNDO = {}, REDO = {}, limited = new Set();
  const web = has('aiweb'), pf = (from, mark, text) => ({ from, mark, text }), noWeb = pf('web', 'unknown', '没有查，要用能上网搜索的模型');
  function lookup(guid, mode) {
    const p = by(guid), en = '设置文件是英文，没有语言文件', o = { kind: 'none', at: new Date().toISOString(), mode, installed: p[2], since: '', title: '', text: '', url: '', unlinked: false, until: 0 };
    if (has('looklimit') && !limited.has(guid) && /sain|uifixes/.test(guid)) { limited.add(guid); return { ...o, kind: 'fail', text: 'GitHub 每小时能查的次数用完了', until: Date.now() + 40 * 60000, proofs: [pf('local', 'no', en), pf('forge', 'no', '介绍和更新日志没有提到中文'), pf('github', 'unknown', 'GitHub 每小时能查的次数用完了'), noWeb] }; }
    if (items(p).length && items(p).filter(i => i.need).length * 5 <= items(p).length) return { ...o, kind: 'own', text: '设置文件里已经是中文', proofs: [pf('local', 'yes', '设置文件里已经是中文')] };
    if (LANG[guid]) return { ...o, kind: 'own', text: '模组目录里有中文语言文件 ch.json，跟着游戏语言走', proofs: [pf('local', 'yes', '模组目录里有中文语言文件 ch.json'), pf('forge', 'no', '介绍和更新日志没有提到中文'), pf('github', 'yes', '语言文件里有 ch.json'), mode === 'web' ? pf('web', 'no', '没有找到社区汉化') : noWeb] };
    if (/waypoints/.test(guid)) return { ...o, kind: 'new', since: '1.3.0', text: '更新日志里写了「加入简体中文」', proofs: [pf('local', 'no', en), pf('forge', 'yes', '1.3.0 的更新日志写了加入简体中文'), pf('github', 'yes', '1.3.0 多了 zh-cn.json'), noWeb] };
    if (/raidtimer/.test(guid)) return { ...o, kind: 'fail', unlinked: true, text: '没有关联 Forge 或 GitHub，不知道该查哪个项目', proofs: [pf('local', 'no', '还没有设置文件，没有语言文件'), pf('forge', 'unknown', '没有关联'), pf('github', 'unknown', '没有关联'), pf('web', 'unknown', '先关联来源再查，免得查到同名的模组')] };
    const base = [pf('local', 'no', WIN[guid] ? en + '；按 F6 打开的窗口文字写在程序里' : en), pf('forge', 'no', '介绍和更新日志没有提到中文'), pf('github', 'no', '没有中文语言文件')];
    if (/sain/.test(guid) && mode === 'web') return { ...o, kind: 'pack', title: 'SAIN 汉化补丁 v3', text: '独立插件，写明适配 4.1.2，12 月 7 日更新', url: 'https://example.com/sain-zh', proofs: [...base, pf('web', 'yes', '有一份社区汉化，12 月 7 日更新')] };
    return { ...o, text: mode === 'web' ? 'Forge、GitHub 和网上都没有找到' : 'Forge 和 GitHub 上没有，论坛没有查', proofs: [...base, mode === 'web' ? pf('web', 'no', '没有找到社区汉化') : noWeb] };
  }
  /** 用文件名代替真的内容 */
  function recognize(source, guid) {
    const f = source.split(/[\\/]/).pop(), t = (g, o) => { const p = by(g); return { ...o, guid: g, name: p[1], version: p[2] }; };
    if (/^https?:/i.test(source) && !/\.(zip|7z|rar|jsonc?)$/i.test(f)) return { kind: 'web', host: new URL(source).host, url: source };
    if (/坏/.test(f)) throw { error: '压缩包损坏，解不开：' + f };
    if (/readme/i.test(f)) return { kind: 'bad', why: '', files: ['说明.txt', '截图 1.png', '截图 2.png'], more: 0 };
    if (/waypoints/i.test(f) && guid !== 'xyz.drakia.waypoints') return { kind: 'other', guid: 'xyz.drakia.waypoints', name: 'Waypoints', docs: 1 };
    if (/debug/i.test(f) && guid === 'com.lootingbots') return { kind: 'other', guid: 'com.lootingbots.debug', name: 'Looting Bots Debug', docs: 1 };
    if (/汉化版/.test(f)) { const v = (/\d+(\.\d+)+/.exec(f) || [''])[0]; return t(guid || 'me.sol.sain', { kind: 'swap', theirs: v, same: v === by(guid || 'me.sol.sain')[2], files: [{ name: 'SAIN.dll', path: 'BepInEx\\plugins\\SAIN\\SAIN.dll', add: false }] }); }
    if (/ZhCN/i.test(f)) return t(guid || 'me.sol.sain', { kind: 'plug', title: 'SAIN 汉化补丁', patch: '3.0.0', stated: true, needs: '4.1.0', enough: true, old: PLUG.main['me.sol.sain']?.name || null, files: [{ name: 'SAIN.ZhCN.dll', path: 'BepInEx\\plugins\\SAIN.ZhCN\\SAIN.ZhCN.dll', add: true }, { name: 'zh-cn.tsv', path: 'BepInEx\\plugins\\SAIN.ZhCN\\zh-cn.tsv', add: true }] });
    if (!guid) return { kind: 'bad', why: '里面是放进游戏目录的语言文件，请在「添加汉化」里安装。', files: ['zh-cn/translations/a.jsonc'], more: 0 };
    const need = items(by(guid)).filter(i => i.need), rows = need.map((i, n) => { const ok = n < need.length - 2 || need.length < 3; return { kind: i.kind, cat: i.cat, a: i.a, da: i.da, z: ok ? words[i.a] || '' : '', dz: ok ? words[i.da] || '' : '', ok }; });
    return t(guid, { kind: 'text', n: rows.length, hit: rows.filter(r => r.ok).length, cfg: !!by(guid)[4], rows, file: `BepInEx/plugins/zh-cn/translations/${guid}_Manual.jsonc`, others: 0, keep: !!LIB[guid] });
  }
  let front = Q.get('locfront') || (fresh ? 'none' : 'ok');
  const DLL = 'ConfigurationManager.zh-cn.dll', plug = (on, e = 'main') => { for (const [key, name] of [[DLL, 'ConfigurationManager.zh-cn'], ['zh-cn', 'zh-cn']]) { const m = MODS[e].find(x => x.key === key); if (m) m.enabled = on; else MODS[e].push({ ...clone(MODS.main[1]), component: 'client', key, name, version: '2.14.2', author: 'VolcanoVVV', enabled: on, link: null, archive: '' }); } };
  if (front !== 'none') plug(front !== 'off');
  const shown = (g, i, e) => { const pack = INS[e][g]?.pack?.[i.id], l = LIB[g]?.[i.id], d = INS[e][g]?.doc?.[i.id]; if (pack && (pack.z || pack.dz)) return { z: pack.z, dz: pack.dz, by: 'pack' }; return l ? { z: l.z, dz: l.dz, by: l.z || l.dz ? l.by : '' } : d ? { z: d.z, dz: d.dz, by: 'ai' } : { z: '', dz: '', by: '' }; };
  const ok = (i, s) => (!foreign(i.a) || !!s.z) && (!foreign(i.da) || !!s.dz);
  function describe(p, e) {
    const [guid, name, version, key, cats] = p, m = MODS[e].find(x => x.key === key), list = items(p), need = list.filter(i => i.need), ins = INS[e][guid], S = new Map(list.map(i => [i.id, shown(guid, i, e)])), left = need.filter(i => !ok(i, S.get(i.id)));
    return { guid, name, version, key, enabled: m.enabled, cfg: !!cats, self: !!list.length && need.length * 5 <= list.length, part: need.length * 5 > list.length && list.filter(i => i.own).length * 10 >= list.length, zh: list.filter(i => i.own && !i.need).length, langs: LANG[guid] || [], window: WIN[guid] || '', plug: clone(PLUG[e][guid] || null), find: clone(FIND[guid] || null), n: need.length, done: need.length - left.length, some: need.filter(i => S.get(i.id).by).length, fresh: seen[guid] ? left.filter(i => !seen[guid].has(i.id)).length : 0, chars: left.reduce((n, i) => n + i.a.length + i.da.length, 0),
      sets: p[5].length, opts: p[6].length, cats: list.filter(i => i.kind === 'cat').map(c => ({ a: c.a, z: S.get(c.id).z, ok: ok(c, S.get(c.id)), n: list.filter(i => i.kind === 'set' && i.cat === c.a).length })), by: [...new Set([...S.values()].map(s => s.by).filter(Boolean))], model: LIB[guid] ? '演示模型 mini' : '', savedAt: LIB[guid] ? at : '',
      fixed: need.filter(i => ['me', 'pack', 'game'].includes(S.get(i.id).by)).length, installed: !!ins, on: !!ins?.on, installedAt: ins ? Date.parse(at) : 0, dirty: !!ins?.doc && JSON.stringify(Object.entries(LIB[guid] || {}).map(([k, v]) => [k, v.z, v.dz]).sort()) !== JSON.stringify(Object.entries(ins.doc).map(([k, v]) => [k, v.z, v.dz]).sort()),
      files: ins ? [ins.pack && `translations/${guid}_Manual.jsonc`, ins.doc && `translations/${guid}_API.jsonc`].filter(Boolean).map(f => ins.on ? f : f + '.disabled') : [] };
  }
  const stopped = () => { if (window.__mock.running?.()) throw { error: '请先停止游戏、服务端和启动器，再改动汉化插件' }; };
  const record = (e, source, kind, was) => { const id = 'h' + Date.now() + HIS[e].length; HIS[e].unshift({ id, source, kind, files: Object.keys(was).length || 1, appliedAt: new Date().toISOString(), restoredAt: null, was }); return id; };
  let asked = 0; const stops = new Set();
  const H = {
    mod_loc_list: async ({ body }) => { await wait(Number(Q.get('locslow') || 60)); const e = body.project, own = has('locnone') ? [] : P.filter(p => MODS[e].some(m => m.key === p[3] && m.component === 'client')); return { front: { state: front, want: 'Mono', version: front === 'none' ? '' : front === 'old' ? '1.9.0' : '2.14.2', key: front === 'none' ? '' : DLL }, items: own.map(p => describe(p, e)), plain: has('locnone') ? [] : ['BigBrain.dll', 'ClassicMovement'] }; },
    mod_loc_content: async ({ body }) => { await wait(120); return { guid: body.guid, items: items(by(body.guid)).map(i => { const s = shown(body.guid, i, body.project); return { ...i, ...s, ok: ok(i, s) }; }) }; },
    mod_loc_save: async ({ body }) => { await wait(80); const l = LIB[body.guid] ||= {}; for (const x of body.items) { const old = l[x.id]; if (body.by === 'ai' && old?.by === 'me') continue; if (!x.z && !x.dz && body.by === 'me') l[x.id] = { z: '', dz: '', by: 'me' }; else l[x.id] = body.by === 'ai' ? { z: x.z || old?.z || '', dz: x.dz || old?.dz || '', by: 'ai' } : { z: x.z, dz: x.dz, by: 'me' }; } seen[body.guid] = new Set(items(by(body.guid)).map(i => i.id)); return { saved: body.items.length }; },
    mod_loc_install: async ({ body }) => { await wait(500); const e = body.project, was = {}; if (front === 'off') throw { error: 'F12 中文插件已关闭，先开启它再安装译文' }; for (const { guid } of body.items) { was[guid] = clone(INS[e][guid] || null); INS[e][guid] = { ...INS[e][guid], on: true, doc: clone(LIB[guid]) }; } return { id: record(e, body.label, 'mods', was), count: body.items.length }; },
    mod_loc_toggle: async ({ body }) => { await wait(200); for (const g of body.guids) INS[body.project][g].on = body.on; return { count: body.guids.length, on: body.on }; },
    mod_loc_remove: async ({ body }) => { await wait(300); const e = body.project, was = {}; for (const g of body.guids) { was[g] = clone(INS[e][g]); delete INS[e][g]; } return { id: record(e, body.label, 'mods-remove', was), count: body.guids.length }; },
    mod_loc_find: async ({ body, onEvent }) => { const mode = !body.provider ? 'key' : web ? 'web' : 'ai'; for (let i = 0; i < (mode === 'web' ? 4 : 3); i++) { onEvent?.onmessage?.({ step: i }); for (let t = 0; t < Number(Q.get('lookwait') || 120); t += 40) { await wait(40); if (stops.has(body.runId)) throw { error: '已停止' }; } } const r = FIND[body.guid] = lookup(body.guid, mode); return { ...clone(r), guid: body.guid }; },
    mod_loc_find_stop: ({ runId }) => { stops.add(runId); return { ok: true }; },
    pick_archive: () => ({ path: window.__pick || '' }),
    mod_loc_read: async ({ body }) => { await wait(400); const source = body.token ? TOK[body.token].source : body.source, r = recognize(source, body.guid); if (r.kind === 'web') return r; const token = 't' + Object.keys(TOK).length; TOK[token] = { source, r }; return { ...clone(r), token, source: source.split(/[\\/]/).pop() }; },
    mod_loc_import: async ({ body }) => {
      const e = body.project, { r } = TOK[body.token], g = r.guid; await wait(400);
      if (r.kind === 'text') { const was = { [g]: clone(INS[e][g] || null) }; INS[e][g] = { ...INS[e][g], on: true, pack: Object.fromEntries(items(by(g)).filter(i => i.need).flatMap((i, n) => r.rows[n].ok ? [[i.id, { z: r.rows[n].z, dz: r.rows[n].dz }]] : [])) }; return { id: record(e, body.label, 'mods', was), guid: g }; }
      stopped(); const was = PLUG[e][g] || null, id = record(e, body.label, r.kind === 'swap' ? 'swap' : 'patch', {}), now = PLUG[e][g] = { name: r.kind === 'swap' ? r.name + ' 汉化版' : r.title, version: r.kind === 'swap' ? r.theirs : r.patch, swap: r.kind === 'swap', on: true, seen: false, at: new Date().toISOString(), id };
      UNDO[id] = () => { PLUG[e][g] = was; }; REDO[id] = () => { PLUG[e][g] = now; }; return { id, guid: g };
    },
    mod_loc_patch_toggle: async ({ body }) => { await wait(250); stopped(); PLUG[body.project][body.guid].on = body.on; return { on: body.on }; },
    mod_loc_patch_remove: async ({ body }) => { await wait(250); stopped(); const e = body.project, was = PLUG[e][body.guid]; PLUG[e][body.guid] = null; if (was.swap) { HIS[e].find(h => h.id === was.id).restoredAt = new Date().toISOString(); return { id: was.id, redo: true }; } const id = record(e, body.label, 'patch-remove', {}); UNDO[id] = () => { PLUG[e][body.guid] = was; }; return { id, redo: false }; },
    community_redo: async ({ body }) => { await wait(200); HIS[body.project].find(h => h.id === body.id).restoredAt = null; REDO[body.id](); return { ok: true }; },
    community_history: ({ project }) => ({ records: HIS[project].map(({ was, ...h }) => h) }),
    community_restore: async ({ body }) => { const h = HIS[body.project].find(x => x.id === body.id); h.restoredAt = new Date().toISOString(); UNDO[h.id]?.(); for (const [g, v] of Object.entries(h.was)) if (v) INS[body.project][g] = v; else delete INS[body.project][g]; return { ok: true }; },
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
  if (has('ai')) { const cfg = { enabled: true, confirm: 'change', providers: [{ id: 'demo', name: '演示服务', format: web ? 'claude' : 'openai', base: 'http://127.0.0.1', models: [{ id: 'mini', name: '演示模型 mini', input: ['text'], effort: '' }] }], chat: { provider: 'demo', model: 'mini' } }; H.ai_config = () => clone(cfg); H.ai_save = ({ body }) => clone(Object.assign(cfg, body)); H.ai_chats = () => ({ chats: [] }); }
  else { delete H.ai_chat; delete H.ai_cancel; } // 没有加 ai=1 时，AI 由别的演示数据回答
  window.__TAURI__.core.Channel ||= class { };
  window.__TAURI__.core.invoke = async (cmd, args) => { if (!H[cmd]) return base(cmd, args); if (!/^github_|toggle_mod/.test(cmd)) window.__calls.push([cmd, args?.body ? clone(args.body) : args]); return H[cmd](args || {}); };
})();
