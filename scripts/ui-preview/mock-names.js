// AI 命名与整理目录的演示数据，叠在其他模拟数据之上。加 names=1 才生效，另外的参数：
//   noai=1 没有接入 AI；fmt=openai 接口格式没有自带搜索；slow=1 放慢；nmbad=1 模型回答不对；nmmiss=1 漏掉一个；nmweb=1 上网搜索失败；locked=1 有一个文件被占用
(function () {
  'use strict';
  const Q = new URLSearchParams(location.search), has = k => Q.has(k);
  if (!has('names')) return;
  const wait = ms => new Promise(r => setTimeout(r, has('slow') ? ms * 5 : ms)), base = window.__TAURI__.core.invoke, clone = x => JSON.parse(JSON.stringify(x));
  const file = (name, size, version, server, client, forge, github) => ({ name, size, mtime: 1, version, server, client, forge, github });
  let ARCS = [
    file('SAIN-4.1.2.7z', 2400000, '4.1.2', [], ['SAIN'], 7), file('MoreBots-1.2.0.zip', 1800000, '1.2.0', ['morebots'], ['MoreBots'], null, 'GrooveypenguinX/MoreBots'),
    file('LootingBots_v1.4.2.zip', 640000, '1.4.2', [], ['LootingBots'], 31), file('Tyfon-UIFixes-5.0.1.zip', 310000, '5.0.1', [], ['Tyfon.UIFixes'], 12),
    file('BigBrain (SPT 4.1).zip', 90000, '', [], ['DrakiaXYZ-BigBrain'], 20), file('配装整合包-Loadout Pack v2.0.zip', 5200000, '2.0', ['loadout'], ['Loadout'], null),
    file('CombatSounds-main.zip', 6200000, '', [], [], null), file('xpack_final.rar', 42000, '', [], ['XPack'], null), file('动态地图-Dynamic Maps v1.0.6.zip', 9100000, '1.0.6', [], ['DynamicMaps'], null),
  ];
  const NAMES = [[/sain/i, 'AI 战斗系统', 'SAIN', 'forge'], [/morebots/i, '更多 AI 角色', 'MoreBots', 'github'], [/looting/i, 'AI 搜刮', 'Looting Bots', 'forge'], [/uifixes|ui fixes/i, '界面修复', 'UI Fixes', 'forge'], [/bigbrain/i, 'AI 决策框架', 'BigBrain', 'forge'], [/loadout/i, '配装整合包', 'Loadout Pack', 'guess'],
    [/combatsounds/i, '战斗音效', 'Combat Sounds', 'web'], [/dynamic/i, '动态地图', 'Dynamic Maps', 'web'], [/waypoints/i, 'AI 导航网格', 'Waypoints', 'forge'], [/value modifier|svm/i, '服务端数值修改', 'Server Value Modifier', 'forge'], [/raid timer/i, '战局计时', 'Raid Timer', 'forge'], [/fika/i, '联机框架', 'Fika', 'github']];
  const TREE = ['CombatSounds-main\\client\\CombatSounds.dll  [客户端插件]', 'CombatSounds-main\\client\\sounds\\  （36 个文件，例如 hit.wav）', 'CombatSounds-main\\server\\package.json  [服务端模组的 package.json]', 'CombatSounds-main\\server\\src\\mod.ts', 'CombatSounds-main\\LICENSE'];
  const FIX = [{ from: 'CombatSounds-main\\client\\CombatSounds.dll', to: 'BepInEx\\plugins\\CombatSounds\\CombatSounds.dll', files: 1 }, { from: 'CombatSounds-main\\client\\sounds\\', to: 'BepInEx\\plugins\\CombatSounds\\sounds\\', files: 36 }, { from: 'CombatSounds-main\\server\\', to: 'SPT\\user\\mods\\CombatSounds\\', files: 5 }, { from: 'CombatSounds-main\\LICENSE', to: 'LICENSE', files: 1 }];
  const model = { id: 'demo', name: '演示模型', input: ['text'], output: ['text'], effort: '', efforts: [], thinking: [], tools: true }, of = p => String(p).split('\\').pop();
  let meta = null; const tags = async () => meta ||= clone(await base('mod_tags'));
  const stops = new Map(), kept = new Map(), ready = new Set(); let seq = 0;
  const arc = name => ARCS.find(f => f.name === name);
  const rec = f => /-main\.zip$/.test(f.name) && !f.tidy ? null : { name: f.name, forge: f.forge ? { id: f.forge, name: window.__mock.FORGE[f.forge].name, latestVersion: '', confidence: 'exact' } : null, github: f.github ? { name: f.github, version: f.version } : null, analysis: { name: f.name.replace(/[-_ .].*/, ''), version: f.version, author: '', serverKeys: f.server, clientKeys: f.client, patcherKeys: [], compat: window.SptCompat.parseSptRange('~4.1.0'), parts: [] }, installed: { main: { client: { x: null } }, headless: { client: { x: null } } } };
  const H = {
    ai_config: () => has('noai') ? { enabled: false, providers: [], confirm: 'change' } : { enabled: true, confirm: 'change', chat: { provider: 'p', model: 'demo' }, translate: null, providers: [{ id: 'p', name: '演示服务', format: Q.get('fmt') || 'claude', baseUrl: 'https://example.invalid/v1', hasKey: true, keyTail: '0000', models: [model] }] },
    ai_cancel: ({ runId }) => { stops.get(runId)?.(); return { ok: true }; },
    ai_chat: async ({ body, onEvent }) => {
      const stop = new Promise(r => stops.set(body.runId, () => r('stop'))), text = body.messages[0].parts[0].text;
      if (await Promise.race([wait(900), stop]) === 'stop') return { text: '', thinking: '', calls: [], images: [], stop: 'cancel' };
      const turn = t => ({ text: t, thinking: '', calls: [], images: [], stop: 'end', cut: false });
      if (has('nmweb') && body.web) throw { error: '服务商返回错误 500' };
      if (has('nmbad')) return turn('好的，我来起名。');
      const input = JSON.parse(text);
      if (/安排到规范的安装位置/.test(body.system)) return turn(JSON.stringify({ moves: input.problem || !has('tdtwice') ? [{ from: 'CombatSounds-main/client', to: 'BepInEx/plugins/CombatSounds' }, { from: 'CombatSounds-main/server', to: 'SPT/user/mods/CombatSounds' }] : [{ from: 'x', to: 'BepInEx' }], zh: '战斗音效', en: 'Combat Sounds', version: '' }));
      onEvent?.onmessage?.({ t: 'text', d: '…' });
      const names = Object.fromEntries(input.items.map(i => { const s = JSON.stringify(i), n = NAMES.find(x => x[0].test(s)); return [i.id, n ? { zh: n[1], en: n[2], version: i.versions?.[0] || '', source: n[3] } : { zh: '', en: i.name.replace(/\.\w+$|[-_].*/g, ''), version: '', source: 'guess' }]; }));
      if (has('nmmiss')) delete names[1];
      return turn((body.web ? '查到了，结果如下：\n' : '') + '```json\n' + JSON.stringify({ join: '-', ver: ' v', names }) + '\n```');
    },
    github_about: async ({ body }) => { await wait(150); return { results: Object.fromEntries(body.queries.map(q => [q, [{ name: q.includes('/') ? q : 'someone/' + q.replace(/\W/g, ''), description: 'SPT mod', stars: 12 }]])), warning: '' }; },
    list_archives: () => ({ dir: 'E:\\Games\\SPT\\downloads', files: ARCS.map(f => ({ name: f.name, size: f.size, mtime: f.mtime, cached: rec(f) || undefined })) }),
    archives_status: () => ({ statuses: {} }),
    analyze_archive: ({ body }) => { const r = rec(arc(body.name)); if (!r) throw { error: '没有识别到模组文件', topEntries: ['CombatSounds-main'] }; return r; },
    rename_archives: async ({ body }) => {
      await wait(300); const renamed = [], failed = [];
      for (const x of body.items) {
        const f = arc(x.from), why = !f ? '文件不存在' : has('locked') && /SAIN/.test(x.from) ? '改名失败，可能正被别的程序使用' : arc(x.to) && x.to.toLowerCase() !== x.from.toLowerCase() ? `目录里已经有「${x.to}」了` : '';
        if (why) { failed.push({ from: x.from, error: why }); continue; }
        for (const end of ['main', 'headless']) for (const m of window.__mock.MODS[end]) if (m.archive === x.from) m.archive = x.to;
        f.name = x.to; renamed.push(x);
      }
      return { renamed, failed };
    },
    tidy_scan: async ({ body }) => {
      await wait(350); const name = body.name || of(body.path), id = 'td' + ++seq;
      if (/locked/.test(name)) throw { error: '找不到文件: ' + name };
      if (/empty/i.test(name)) return { id, state: 'none' };
      if (/^CombatSounds/.test(name)) return { id, state: 'ask', reason: '压缩包里有多个可选版本', tree: TREE };
      if (/xpack/.test(name)) { ready.add(id); return { id, state: 'fix', moves: [{ from: 'xpack\\', to: '（最外层）', files: 7 }] }; }
      return { id, state: 'ok' };
    },
    tidy_plan: async ({ body }) => { await wait(200); if (body.moves.some(m => m.to === 'BepInEx')) throw { error: '「BepInEx」不在模组可以放的位置里' }; ready.add(body.id); return { id: body.id, state: 'fix', moves: FIX }; },
    tidy_apply: async ({ body }) => {
      await wait(700); if (!ready.has(body.id)) throw { error: '还没有排好目录，请重新开始' };
      const old = arc(body.name); if (arc(body.to) && arc(body.to) !== old) throw { error: `目录里已经有「${body.to}」了` };
      const f = file(body.to, 6100000, '', ['combatsounds'], ['CombatSounds'], null); f.tidy = true;
      if (old) { kept.set(old.name, old); ARCS = ARCS.map(x => x === old ? f : x); } else ARCS.unshift(f);
      return { name: body.to, kept: old ? '整理前的压缩包\\' + old.name : '', path: 'E:\\Games\\SPT\\downloads\\' + body.to, cached: rec(f) };
    },
    tidy_undo: async ({ body }) => { await wait(300); ARCS = ARCS.map(x => x.name === body.name ? kept.get(body.old) : x); return { name: body.old }; },
    mod_tags: async () => clone(await tags()),
    mod_tags_apply: async ({ body }) => {
      await wait(120); await tags(); if (body.op !== 'title') return base('mod_tags_apply', { body });
      for (const i of body.items) { let e = meta.mods.find(m => m.id === i.ref || m.keys.some(k => i.keys.includes(k))); if (!e) meta.mods.push(e = { id: 'n' + ++seq, keys: i.keys, tags: [] }); Object.assign(e, { keys: i.keys, name: i.name, title: i.title }); }
      meta.mods = meta.mods.filter(m => m.title || m.tags.length); return clone(meta);
    },
    upload_archive: async ({ path }) => { if (/^(CombatSounds-main|empty|xpack)/.test(of(path))) { await wait(300); throw { error: '没有识别到模组文件', topEntries: ['CombatSounds-main'] }; } return base('upload_archive', { path }); },
  };
  window.__TAURI__.core.Channel = class { };
  window.__TAURI__.core.invoke = async (cmd, args) => {
    if (!H[cmd]) return base(cmd, args);
    window.__calls.push([cmd, args?.body ? clone(args.body) : args]);
    await new Promise(r => setTimeout(r, 25)); return H[cmd](args || {});
  };
  window.__names = { list: () => ARCS.map(f => f.name) };
})();
