// 在 mock-tauri.js 之上补一套有状态的模组 / 更新 / 关联数据。地址参数：nofika、running、offline、auto、nolink、dep、fail、clash、many=数量（多装一批模组，看长列表）、tags（带几个标签）、scan=毫秒（扫描模组的耗时，看重新读取时会不会闪）
(function () {
  'use strict';
  const Q = new URLSearchParams(location.search), has = k => Q.has(k), F = !has('nofika');
  const wait = ms => new Promise(r => setTimeout(r, has('slow') ? ms * 4 : ms));
  const base = window.__TAURI__.core.invoke;
  const clone = x => JSON.parse(JSON.stringify(x));
  const vs = (...l) => l.map(([version, constraint, published, notes, fika]) => ({ version, constraint, published: published + 'T08:00:00Z', description: notes || '', fika: fika || 'compatible', size: 1200000 + version.length * 310000, compat: SptCompat.parseSptRange(constraint), local: { downloads: [], installations: [] } }));
  const FORGE = {
    101: { name: 'MoreBots API', author: 'GrooveypenguinX', downloads: 182000, versions: vs(['1.3.0', '~4.1.0', '2026-12-08', '## 新增\n- 支持自定义刷新点\n- 新增 **波次** 设置\n\n## 修复\n- 修复 `Labs` 不刷新的问题\n- 参考 [说明](https://example.com)'], ['1.2.0', '~4.1.0', '2026-10-01', '首个 4.1 版本'], ['1.0.0', '~4.0.0', '2026-03-01', '']) },
    7: { name: 'SAIN 4.0 - Solarint\'s AI Modifications', author: 'Solarint', downloads: 1421000, versions: vs(['4.2.0', '4.1.3', '2026-12-01', '修复若干问题。'], ['4.1.2', '4.1.3', '2026-11-20', ''], ['3.9.8', '~4.0.0', '2026-03-12', '']) },
    8: { name: 'Waypoints - Expanded Navmesh', author: 'DrakiaXYZ', downloads: 980000, versions: vs(['1.8.0', '~4.1.0', '2026-11-02', ''], ['1.2.0', '~4.1.0', '2026-09-02', '']) },
    9: { name: 'Server Value Modifier', author: 'GhostFenixx', downloads: 760000, versions: vs(['2.0.0', '~5.0.0', '2026-12-15', '适配 5.0'], ['1.6.3', '~4.1.0', '2026-10-11', '']) },
    12: { name: 'UI Fixes', author: 'Tyfon', downloads: 640000, versions: vs(['5.1.0', '~4.1.0', '2026-12-10', '', 'incompatible'], ['5.0.1', '~4.1.0', '2026-09-30', '']) },
    20: { name: 'BigBrain', author: 'DrakiaXYZ', downloads: 1100000, versions: vs(['1.4.0', '~4.1.0', '2026-10-30', '']) },
    31: { name: 'Looting Bots', author: 'Skwizzy', downloads: 530000, versions: vs(['1.5.0', '~4.1.0', '2026-11-30', ''], ['1.4.2', '~4.1.0', '2026-10-30', '']) },
    55: { name: 'Raid Timer Plus', author: 'someone', downloads: 3200, versions: vs(['1.0.0', '~4.1.0', '2026-10-30', '']) },
  };
  const link = (id, version, auto) => has('nolink') ? null : { id, name: FORGE[id].name, version, auto: !!auto || (has('auto') && id !== 12) };
  const row = (component, key, name, version, extra) => Object.assign({ component, key, name, version, enabled: true, author: 'Community', files: 4, size: 182000, compat: '4.1.0 ~ 4.1.5', compatRange: SptCompat.parseSptRange('~4.1.0'), managed: true, protected: false, installedAt: '2026-11-28T15:56:21Z', archive: '', link: null }, extra);
  const MODS = {
    main: [
      row('server', 'morebots', 'MoreBots', '1.2.0', { link: link(101, '1.2.0'), archive: 'MoreBots-1.2.0.zip' }), row('client', 'MoreBots', 'MoreBots', '1.2.0', { link: link(101, '1.2.0'), archive: 'MoreBots-1.2.0.zip' }),
      row('client', 'SAIN', 'SAIN', '4.1.2', { link: link(7, '4.1.2', true) }), row('server', 'svm', 'Server Value Modifier', '1.6.3', { link: link(9, '1.6.3') }),
      row('client', 'Tyfon.UIFixes.dll', 'UI Fixes', '5.0.1', { link: link(12, '5.0.1') }),
      row('client', 'DrakiaXYZ-Waypoints', 'Waypoints', '1.2.0', { managed: false, installedAt: '' }), row('client', 'LootingBots', 'Looting Bots', '', { managed: false, installedAt: '', author: '' }),
      row('client', 'RaidTimer.dll', 'Raid Timer', '0.9', { managed: false, installedAt: '' }), row('client', 'spt', 'SPT', '4.1.5', { protected: true, core: true, author: 'SPT 核心', managed: false }),
      ...(has('core') ? [
        row('patcher', 'sptushonka-prepatch.dll', 'sptushonka-prepatch', '', {
          protected: true, core: true, managed: false, author: 'SPT 核心', compat: '', compatRange: null, installedAt: '',
          replacedBy: [{ rel: 'BepInEx\\patchers\\sptushonka-prepatch.dll', modName: 'Chinese PrePatch Fix', archive: 'Chinese-PrePatch-Fix.zip', manifestId: 'm-core-fix', replacedAt: '2026-12-31T10:15:00Z', canRestore: true }],
        }),
        row('client', 'ChinesePrePatchFix', 'Chinese PrePatch Fix', '1.0.0', {
          author: 'Community', archive: 'Chinese-PrePatch-Fix.zip',
          replacesCore: ['BepInEx\\patchers\\sptushonka-prepatch.dll'],
        }),
      ] : []),
      ...(F ? [row('client', 'Fika.Core.dll', 'Fika.Core', '2.0.1', {})] : []),
    ],
    headless: F ? [row('server', 'morebots', 'MoreBots', '1.2.0', { link: link(101, '1.2.0'), archive: 'MoreBots-1.2.0.zip' }), row('server', 'fika-server', 'Fika.Server', '2.0.1', { isFikaServer: true }), row('client', 'SAIN', 'SAIN', '4.1.2', { link: link(7, '4.1.2', true) }), ...(has('core') ? [row('patcher', 'sptushonka-prepatch.dll', 'sptushonka-prepatch', '', { protected: true, core: true, managed: false, author: 'SPT 核心', compat: '', compatRange: null, installedAt: '', replacedBy: [{ rel: 'BepInEx\\patchers\\sptushonka-prepatch.dll', modName: 'Chinese PrePatch Fix', archive: 'Chinese-PrePatch-Fix.zip', manifestId: 'm-core-fix', replacedAt: '2026-12-31T10:15:00Z', canRestore: true }] })] : [])] : [],
  };
  // 长列表：名字、版本号、适配情况长短不一，用来看滚动条和列宽
  for (let i = 1; i <= Number(Q.get('many') || 0); i++) {
    const name = ['Bot Placement', 'Classic Movement', 'Cooking Grenades', 'Dynamic Maps', "Acid's Very Long Progressive Bot System"][i % 5] + ' ' + i;
    MODS.main.push(row(i % 3 ? 'client' : 'server', name.replace(/\W/g, ''), name, i % 4 ? `1.${i}.0` : '', { enabled: i % 6 > 0, author: i % 2 ? 'acidphantasm' : '', managed: i % 2 > 0, ...(i % 7 ? {} : { compat: '~4.0.0', compatRange: SptCompat.parseSptRange('~4.0.0') }) }));
  }
  let running = has('running'), oldOn = false, checkedAt = Date.now() - 3 * 3600e3, start = true, tasks = [], pathF = 'E:\\Games\\SPT-Headless';
  const ARCS = ['MoreBots-1.2.0.zip', 'SAIN-4.1.2.7z', 'LootingBots-1.4.2.zip'].map((name, i) => ({ name, size: 2400000 * (i + 1), mtime: i + 1 }));
  const arcLinks = {};
  const each = fn => { for (const end of ['main', 'headless']) for (const m of MODS[end]) fn(m, end); };
  const pickItems = items => { const out = []; each((m, end) => { if (items.some(i => i.project === end && i.component === m.component && i.key === m.key)) out.push(m); }); return out; };
  const LOG = window.__calls = [];
  // clash=1：安装会覆盖其他模组的文件
  window.__clash = (modName, ends) => ends.map(project => ({ archive: modName + '.zip', modName, project, projectName: project === 'main' ? '主端' : 'Fika 端', owner: 'Other Mod', files: ['BepInEx\\plugins\\Shared\\Lib.dll'] }));
  const H = {
    app_state: async () => { const s = await base('app_state'); s.appVersion = '2.28.1'; s.headlessPath = F ? pathF : ''; if (!F) { s.headless = null; s.main.detected.isFika = false; s.serverTarget = { label: '主端服务端', which: 'main' }; } s.checkModUpdates = start; return s; },
    save_app_config: ({ body }) => { if ('checkModUpdates' in body) start = body.checkModUpdates; return base('save_app_config', { body }); },
    procs: async () => { const p = await base('procs'); const off = { status: 'stopped', running: false, count: 0, pausedCount: 0, processes: [] }, onn = { status: 'running', running: true, count: 1, pausedCount: 0, processes: [{ pid: 12840, side: 'main' }] }; for (const k of Object.keys(p.groups)) p.groups[k] = off; if (running) p.groups.server = p.groups.session = p.groups.all = onn; if (oldOn) p.groups.inactiveServer = p.groups.all = onn; return p; },
    procs_control: async () => { running = oldOn = false; return { state: await H.procs() }; },
    launch: () => { running = true; return { alreadyRunning: false }; },
    list_mods: async ({ project }) => { await wait(Number(Q.get('scan') || 0)); const l = clone(MODS[project] || []); return { server: l.filter(m => m.component === 'server'), client: l.filter(m => m.component !== 'server'), manifests: l.filter(m => m.managed && m.archive).map(m => ({ id: m.key, name: m.name, version: m.version, archive: m.archive, files: 4, installedAt: m.installedAt, forgeId: m.link?.id })) }; },
    list_archives: () => ({ dir: 'E:\\Games\\SPT\\downloads', exists: true, files: clone(ARCS) }),
    archives_status: ({ body }) => ({ statuses: Object.fromEntries(body.items.map(i => [i.name, { main: { client: { x: null } } }])) }),
    analyze_archive: ({ body }) => ({ name: body.name, forge: arcLinks[body.name] || null, analysis: { name: body.name.replace(/[-.].*/, ''), version: '', serverKeys: /More/.test(body.name) ? ['morebots'] : [], clientKeys: [body.name.replace(/[-.].*/, '')], patcherKeys: [], compat: SptCompat.parseSptRange('~4.1.0'), parts: [] }, installed: { main: { client: { x: null } } } }),
    forge_link_archive: ({ body }) => { arcLinks[body.name] = { id: Number(body.id), name: body.modName, latestVersion: body.version, confidence: 'manual' }; return { ok: true, consistent: true }; },
    download_tasks: () => ({ tasks: clone(tasks) }), download_dismiss: ({ body }) => { tasks = tasks.filter(t => t.key !== body.key); return { ok: true }; },
    forge_mod: ({ id }) => { const f = FORGE[id]; if (has('offline')) throw { error: '连接超时' }; if (!f) throw { error: '找不到模组 ' + id }; return { mod: { id: Number(id), name: f.name, author: f.author, teaser: '示例简介', fika: true, detailUrl: 'https://forge.sp-tarkov.com/mod/' + id }, versions: clone(f.versions) }; },
    open_external: () => ({ ok: true }),
    forge_search: async ({ query }) => { await wait(300); if (has('offline')) throw { error: '连接超时' }; const q = query.trim().toLowerCase(), n = (/\/mod\/(\d+)|^(\d+)$/.exec(q) || []).slice(1).find(Boolean); if (!n && q.length < 2) return { results: [] }; return { results: Object.entries(FORGE).filter(([id, f]) => n ? id === n : f.name.toLowerCase().includes(q) || f.name.toLowerCase().replace(/[^a-z0-9]/g, '').includes(q.replace(/[^a-z0-9]/g, '') || '-') || q.split(/\s+/).some(w => w.length > 3 && f.name.toLowerCase().includes(w))).map(([id, f]) => ({ id: Number(id), name: f.name, author: f.author, downloads: f.downloads, detailUrl: id === '55' ? '' : 'https://forge.sp-tarkov.com/mod/' + id })) }; },
    suggest_mod_links: async ({ body }) => { await wait(700); return { found: Object.fromEntries(body.items.map(i => { const nk = s => s.toLowerCase().replace(/[^a-z0-9]/g, ''); const hit = Object.entries(FORGE).map(([id, f]) => ({ id: Number(id), name: f.name, author: f.author, confidence: nk(f.name) === nk(i.name) ? 'exact' : nk(f.name).startsWith(nk(i.name)) ? 'high' : '' })).find(x => x.confidence); return [i.tag, hit || null]; })) }; },
    mod_updates: async ({ body }) => {
      await wait(body.maxAge ? 120 : 900);
      if (!body.maxAge && !has('offline')) checkedAt = Date.now();
      const by = {}; each((m, end) => { if (m.link && FORGE[m.link.id]) (by[m.link.id] ||= {})[end] ||= m; });
      return { checkedAt, warning: has('offline') ? '连接 Forge 超时' : '', mods: Object.entries(by).map(([id, e]) => ({ id: Number(id), name: FORGE[id].name, author: FORGE[id].author, checked: true, missing: false, auto: Object.values(e).some(m => m.link.auto), ends: Object.entries(e).map(([project, m]) => {
        const fam = SptCompat.projectFamily('4.1.5'), cur = m.link.version, newer = v => cur === '?' || cmpModVer(v.version, cur) > 0, lv = v => SptCompat.compatLevel(v.compat, fam), all = FORGE[id].versions;
        const t = all.find(v => newer(v) && ['exact', 'series'].includes(lv(v))), n = all[0];
        return { project, sptVersion: '4.1.5', version: cur, status: t ? 'update' : newer(n) ? 'far' : 'latest', components: [], target: t ? { version: t.version, constraint: t.constraint, level: lv(t), published: t.published, size: t.size, fika: t.fika, notes: t.description } : null, newest: { version: n.version, constraint: n.constraint } };
      }) })) };
    },
    mod_update_needs: async ({ body }) => { await wait(has('dep') ? 1300 : 200); if (has('blind')) return { needs: [], unknown: body.items.map(i => i.id) }; return { unknown: [], needs: has('dep') && body.items.some(i => i.id === 101) ? body.items.filter(i => i.id === 101).map(i => ({ id: 20, name: 'BigBrain', version: '1.4.0', size: 260000, downloadable: true, conflict: false, depth: 0, fika: 'compatible', project: i.project, parentId: 101 })) : [] }; },
    forge_install: async ({ body }) => {
      await wait(900); const installed = body.targets.map(t => ({ project: t, filesWritten: 3 }));
      const net = Q.get('deplost') === 'net';
      const dependencies = !has('deplost') || !body.withDependencies ? undefined : net ? [{ id: '20', name: 'BigBrain', version: '1.4.0', ok: false, error: '下载失败：连接被重置，已重试 5 次' }] : [{ id: '20', name: 'BigBrain', version: '1.4.0', ok: true, installed }, { id: '998', name: 'Gone Lib', version: '', ok: false, error: '没有适配当前 SPT 版本的发布' }];
      if (net && String(body.id) === '20') { if (!window.__depok) throw { error: '下载失败：连接被重置，已重试 5 次' }; for (const t of body.targets) MODS[t].push(row('client', 'DrakiaXYZ-BigBrain', 'BigBrain', '1.4.0', { link: link(20, '1.4.0') })); }
      return { ok: true, version: body.version, installed, dependencies };
    },
    mod_update: async ({ body }) => {
      if (has('clash') && !body.onConflict) { await wait(300); return { ok: false, conflicts: window.__clash(FORGE[body.id].name, body.ends.map(e => e.project)) }; }
      if (running) throw { error: '请先关闭游戏、服务端和启动器，再更新模组' };
      const f = FORGE[body.id], v = body.ends[0].version, t = { key: `forge-${body.id}-${v}`, label: `${f.name} v${v}`, status: 'running', received: 0, total: 3000000, speed: 900000, host: 'github.com' };
      await wait(250); tasks = tasks.filter(x => x.key !== t.key).concat(t);
      for (let i = 1; i <= 8; i++) { await wait(180); t.received = t.total * i / 8; }
      if (has('fail') && body.id === 7) { t.status = 'error'; t.error = '下载中断'; throw { error: '下载失败：连接被重置，已重试 5 次' }; }
      t.status = 'done'; t.file = f.name + '.zip'; await wait(has('dep') ? 1800 : 700); // 进度约每秒查一次，要比它长才看得到「正在安装」
      each((m, end) => { const e = body.ends.find(x => x.project === end); if (e && m.link?.id === body.id) { m.version = m.link.version = e.version; m.managed = true; m.installedAt = new Date().toISOString(); m.archive = f.name + '-' + e.version + '.zip'; } });
      return { ok: true, version: v, installed: body.ends.map(e => ({ project: e.project, filesWritten: 6 })) };
    },
    link_mod: ({ body }) => { for (const m of pickItems(body.items)) m.link = { id: body.id, name: body.name, version: body.version, auto: m.link?.id === body.id ? m.link.auto : false }; if ('auto' in body) each(m => { if (m.link?.id === body.id) m.link.auto = body.auto; }); return { ok: true }; },
    unlink_mod: ({ body }) => { for (const m of pickItems(body.items)) m.link = null; return { ok: true }; },
    set_mod_auto_update: ({ body }) => { each(m => { if (m.link?.id === body.id) m.link.auto = body.on; }); return { ok: true }; },
    upload_archive: async ({ path }) => { await wait(400); const name = String(path).split(/[\\/]/).pop(), t = name.replace(/[-.].*/, ''); return { uploadId: 'u1', forge: null, analysis: { name: t, version: '', notes: [], parts: [], serverKeys: [], clientKeys: [t], patcherKeys: [], compat: Object.assign(SptCompat.parseSptRange('~4.1.0'), { source: '压缩包文件名' }) } }; },
    install_upload: ({ body }) => { for (const t of body.targets) { const k = 'SAIN'; const old = MODS[t].find(m => m.key === k); if (old) { old.version = '4.2.0'; old.link = body.forgeVersion ? { id: body.forgeId, name: body.forgeName, version: body.forgeVersion, auto: false } : null; } } return { ok: true, results: body.targets.map(project => ({ project, filesWritten: 5 })) }; },
    cancel_upload: () => ({ ok: true }), append_client_log: () => ({ ok: true }), profile_backups: () => ({ backups: [] }), forge_icon: () => { throw { error: 'x' }; },
  };
  // 升级 SPT：spt5=1 时最新正式版是 5.0.0（跨系列），否则是 4.1.6（同系列）；upslow=毫秒 是检查的耗时
  if (has('spt5')) {
    H.spt_releases = async () => {
      const r = await base('spt_releases');
      r.releases.unshift({ version: '5.0.0', gameVersion: '1.0.1.0.42817', bytes: 168000000, checkedAt: '2026-12-20', origins: ['github'], channel: 'stable', series: '5.0', runtimeChannel: '10.0', runtimeMin: '10.0.9', source: 'https://github.com/SP-Tushonka/build/releases/tag/5.0.0', url: 'https://example.invalid/spt-5.0.0.7z', runtimes: [],
        notes: '## Changes\n- 适配 EFT 1.0，新增剧情任务和结局流程\n- 客户端改用 **BepInEx 6**，旧的客户端插件需要作者重新编译\n- 服务端模组接口有变动，4.1 的服务端模组不能直接使用\n- 旧存档第一次启动服务端时会换算成新格式' });
      return r;
    };
    const alts = [[31, 'Quest Roamers', 'Community', 1, 14000, '1.0.2', '让 AI 在任务点之间走动'], [32, 'Black Division', 'WTT', 1, 150000, '2.1.0', '新增一支敌对的 AI 小队'], [33, 'Raid Clock', 'Community', 2, 9000, '1.3.0', '在屏幕上方显示战局倒计时'], [34, 'Mini Map Plus', 'Community', 2, 26000, '1.1.0', '右下角的小地图，显示撤离点']];
    H.forge_browse = async a => {
      const q = a.query || {}; if (!/^5\.0/.test(q.sptVersion || '')) return base('forge_browse', a);
      await wait(300); if (has('offline')) throw { error: '连接超时' };
      const rows = alts.filter(x => (!q.category || String(x[3]) === String(q.category)) && (!q.q || (x[1] + x[6]).toLowerCase().includes(q.q.toLowerCase())));
      return { page: 1, lastPage: 1, total: rows.length, sptVersion: q.sptVersion, results: rows.sort((x, y) => y[4] - x[4]).map(([id, name, author, , downloads, version, teaser]) => ({ id, name, author, teaser, category: '', downloads, detailUrl: 'https://forge.sp-tarkov.com/mod/' + id, latest: { version }, matchingVersion: { version } })) };
    };
  }
  H.spt_upgrade_check = async ({ body }) => {
    await wait(Number(Q.get('upslow') || 900));
    const same = SptCompat.seriesOf(body.version) === SptCompat.seriesOf(body.from), off = has('offline');
    // 名称 → [结果, 原因, 目标版本, 目标约束, 最新版本, 最新约束]
    const plan = { MoreBots: ['up', 'written', '2.0.0', '~5.0.0', '2.0.0', '~5.0.0'], SAIN: ['no', 'other', '', '', '4.2.0', '4.1.3'], 'Server Value Modifier': ['up', 'written', '2.0.0', '~5.0.0', '2.0.0', '~5.0.0'], 'UI Fixes': ['ok', 'written', '', '', '5.1.0', '>=4.1.0 <6.0.0'], Waypoints: ['ask', 'open', '', '', '1.8.0', '>=4.1.0'] };
    const mods = body.items.map(i => {
      if (same) return { tag: i.tag, id: i.id, guess: false, fate: 'ok', why: 'series', target: null, newest: null, constraint: i.compat ? i.compat.label : '' };
      const p = off ? null : plan[i.name], v = (version, constraint) => version ? { version, constraint, published: '2026-12-21T08:00:00Z', fika: 'compatible' } : null;
      if (!p) return { tag: i.tag, id: i.id, guess: false, fate: 'ask', why: i.id == null ? 'unlinked' : 'unread', target: null, newest: null, constraint: '' };
      return { tag: i.tag, id: i.id ?? { MoreBots: 101, SAIN: 7, 'Server Value Modifier': 9, 'UI Fixes': 12, Waypoints: 8 }[i.name] ?? null, guess: i.id == null, name: i.name === 'Waypoints' ? FORGE[8].name : i.name, category: i.name === 'SAIN' ? 1 : 2, fate: p[0], why: p[1], target: v(p[2], p[3]), newest: v(p[4], p[5]), constraint: p[1] === 'open' ? '>=4.1.0' : '~4.1.0' };
    });
    return { version: body.version, from: body.from, same, mods, fika: body.fika ? { ok: same, version: same ? '2.4.1' : null } : null, warning: off ? '连接 forge.sp-tushonka.com 超时' : '', githubLimited: false, checkedAt: Date.now() };
  };
  if (has('tags')) H.mod_tags = () => ({ tags: [{ id: 't1', name: '画面', color: 'b' }, { id: 't2', name: '联机必备', color: 'g' }, { id: 't3', name: 'AI 与刷怪', color: 'r' }], mods: [{ id: 'e1', name: 'SAIN', keys: ['k:sain'], tags: ['t3', 't2'] }, { id: 'e2', name: 'MoreBots', keys: ['k:morebots'], tags: ['t3'] }, { id: 'e3', name: 'UI Fixes', keys: ['k:tyfonuifixes'], tags: ['t1'] }] });
  H.restore_core_file = async ({ body }) => {
    await wait(120);
    if (running) throw { error: '游戏或服务端正在运行，请先停止再恢复核心文件' };
    const list = MODS[body.project] || [];
    const target = list.find(m => m.component === body.component && m.key.toLowerCase() === String(body.key || '').toLowerCase());
    const rels = (target?.replacedBy || []).map(r => r.rel);
    if (target) target.replacedBy = [];
    for (const m of list) if (m.replacesCore) m.replacesCore = m.replacesCore.filter(r => !rels.includes(r));
    return { restored: rels };
  };
  window.__TAURI__.core.invoke = async (cmd, args) => {
    LOG.push([cmd, args && args.body ? clone(args.body) : args]);
    if (H[cmd]) { await new Promise(r => setTimeout(r, 25)); return H[cmd](args || {}); }
    return base(cmd, args);
  };
  window.__mock = { MODS, FORGE, setRunning: v => { running = v; }, running: () => running, setOld: v => { oldOn = v; },
    // 假装已经把 SPT 装到新文件夹：主端换成新版本，只剩 SPT 自带的组件
    async upgraded(version, mainPath, keep = []) {
      const s = await H.app_state(); s.mainPath = mainPath; s.main.detected.sptVersion = version;
      H.app_state = () => clone(s);
      MODS.main.splice(0, MODS.main.length, ...MODS.main.filter(m => m.protected || keep.includes(m.name)));
      await loadState();
    } };
})();
