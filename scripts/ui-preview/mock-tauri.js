// 模拟的 Tauri 后端：返回与真实命令结构一致的示例数据，只供界面预览使用。
(function () {
  'use strict';
  const range = t => (window.SptCompat ? SptCompat.parseSptRange(t) : null);
  const state = {
    appVersion: '2.10.0', mainPath: 'E:\\Games\\SPT', headlessPath: 'E:\\Games\\SPT-Headless', headlessEnabled: true,
    headlessOnGameExit: 'stop', archiveDir: 'E:\\Games\\SPT\\downloads', archiveDirExists: true, displayMode: '', prefsSnapshot: { keys: 42 },
    downloadProxy: '', githubMirror: '',
    serverTarget: { label: 'Fika 端服务端', path: 'E:\\Games\\SPT-Headless', isFika: true },
    main: { detected: { sptVersion: '4.1.5', isFika: true } },
    headless: { detected: { sptVersion: '4.1.5', isFika: true, isHeadless: true } },
  };
  const group = (status, procs = []) => ({ status, running: status === 'running', count: procs.length, pausedCount: 0, processes: procs });
  let serverOn = true;
  const procs = () => ({
    serverTarget: state.serverTarget, game: 0, server: serverOn ? 1 : 0, events: [],
    groups: {
      game: group('stopped'), server: serverOn ? group('running', [{ kind: 'server', pid: 12840 }]) : group('stopped'),
      inactiveServer: group('stopped'), launcher: group('stopped'), headless: group('stopped'),
      session: group(serverOn ? 'running' : 'stopped'), all: group(serverOn ? 'running' : 'stopped', serverOn ? [{ kind: 'server', pid: 12840 }] : []),
    },
  });
  const mod = (key, name, enabled, extra) => Object.assign({ key, name, version: '1.2.0', enabled, author: 'Community', files: 4, size: 182000, compat: '4.1.0 ~ 4.1.5', managed: true, protected: false, otherEnd: { enabled } }, extra);
  const mods = {
    server: [mod('morebots', 'MoreBots', true), mod('svm', 'Server Value Modifier', true, { version: '1.6.3' }), mod('fika-server', 'Fika.Server', true, { protected: true, isFikaServer: true })],
    client: [mod('MoreBots', 'MoreBots', true), mod('Waypoints', 'Waypoints', false, { otherEnd: null }), mod('SAIN', 'SAIN', true, { version: '4.1.2' })],
    manifests: [{ name: 'MoreBots', version: '1.2.0', compat: '4.1.0 ~ 4.1.5', archive: 'MoreBots-spt4.1.5.zip', files: 8, installedAt: '2026-11-28T15:56:21Z', forgeId: 101 }],
    pair: { name: 'Fika / Headless 端' },
  };
  const wait = ms => new Promise(r => setTimeout(r, ms));
  // 两端各一份，安装 / 启停只改对应的端
  const modsBy = { main: JSON.parse(JSON.stringify(mods)), headless: JSON.parse(JSON.stringify(mods)) };
  // 2.13：Fika 端装着一个只适配 4.0 的旧模组（跨系列，已安装的始终显示）
  modsBy.headless.client.push(mod('OldRaidTimer', 'Old Raid Timer', true, { compat: '~4.0.0', managed: false }));
  const archives = [
    { name: 'MoreBots-spt4.1.5.zip', size: 1024, mtime: 1 },
    { name: 'Waypoints-spt4.1.5.zip', size: 461, mtime: 2 },
    { name: 'SAIN-4.1.2.7z', size: 2400000, mtime: 3 },
    { name: 'RealismMod-1.5.zip', size: 8800000, mtime: 4 },
    // 2.13：从测试社区下载的 5.0 测试版模组（只下载未安装，默认收起）
    { name: 'BetterSpawns-spt5.0.0.zip', size: 52000, mtime: 5 },
  ];
  // 压缩包标注的兼容版本：SAIN 写死 4.1.3（与主端 4.1.5 同系列）、Realism 为 3.11、BetterSpawns 为 5.0 测试版
  const compatOf = name => /spt5\.0/i.test(name) ? '5.0.0' : name.startsWith('Realism') ? '~3.11.0' : name.startsWith('SAIN') ? '4.1.3' : '~4.1.0';
  const analysis = name => ({
    name, forge: name.startsWith('SAIN') ? { id: 7, name: 'SAIN', category: 'AI', latestVersion: '4.1.2', constraint: '4.1.3', fika: true, confidence: 'exact' } : null,
    analysis: { name: name.replace(/[-.].*/, ''), serverKeys: name.startsWith('MoreBots') ? ['morebots'] : [], clientKeys: [name.replace(/[-.].*/, '')], patcherKeys: [], compat: range(compatOf(name)), parts: [] },
    installed: { main: { client: { [name.replace(/[-.].*/, '')]: /^(Realism|BetterSpawns)/.test(name) ? null : '启用' } }, headless: { client: { [name.replace(/[-.].*/, '')]: null } } },
  });
  const forgeMod = (id, name, cat, dl) => ({ id, name, teaser: name + ' 的简介：让游戏体验更好。', category: cat, downloads: dl, updated: '2026-11-20', thumbnail: '', detailUrl: 'https://sp-mod.com/mod/' + id, latest: { version: '1.0.' + id, constraint: '~4.1.0', compat: range('~4.1.0'), fika: 'compatible' }, local: { downloads: [], installations: [] } });
  const handlers = {
    app_state: () => JSON.parse(JSON.stringify(state)),
    save_app_config: ({ body }) => { Object.assign(state, body); if ('archiveDir' in body) state.archiveDirExists = !!body.archiveDir; return { ok: true }; },
    procs, procs_control: () => { serverOn = false; return { state: procs() }; },
    launch: () => { serverOn = true; return { alreadyRunning: false }; },
    server_ready_state: () => ({ ready: true, address: '127.0.0.1:6969' }),
    list_mods: ({ project }) => JSON.parse(JSON.stringify(modsBy[project] || modsBy.main)),
    // 2.13：模组管理勾选即生效（带延时，便于看到「执行中 / 排队中」状态）
    install_archives: async ({ body }) => {
      await wait(1200);
      const results = [];
      for (const name of body.names) {
        if (/^Realism|spt5\.0/i.test(name) && !body.force) { results.push({ ok: false, compatMismatch: true, name, error: `版本不兼容: 模组适配 SPT [${compatOf(name)}]，与目标端不是同一系列` }); continue; }
        const key = name.replace(/[-.].*/, '');
        for (const t of body.targets) {
          const sides = body.component === 'all' ? ['server', 'client'] : [body.component === 'server' ? 'server' : 'client'];
          for (const side of sides) {
            const list = modsBy[t][side];
            const k = side === 'server' ? key.toLowerCase() : key;
            const old = list.find(m => m.key === k);
            if (old) old.enabled = true; else list.push(mod(k, key, true, { archive: name }));
          }
        }
        results.push({ ok: true, name });
      }
      return { results };
    },
    toggle_mod: async ({ body }) => {
      await wait(500);
      const m = modsBy[body.project][body.component === 'server' ? 'server' : 'client'].find(x => x.key === body.key);
      if (!m) throw { error: '找不到模组 ' + body.key };
      m.enabled = !!body.enable;
      return { to: body.enable ? 'BepInEx\\plugins' : 'BepInEx\\plugins_disabled' };
    },
    copy_mod_to_project: async ({ body }) => {
      await wait(700);
      const side = body.component === 'server' ? 'server' : 'client';
      const src = modsBy[body.from][side].find(x => x.key === body.key);
      if (!src) throw { error: '找不到模组 ' + body.key };
      modsBy[body.to][side].push(JSON.parse(JSON.stringify({ ...src, enabled: true })));
      return { ok: true };
    },
    uninstall_mod: async ({ body }) => {
      await wait(400);
      const side = body.component === 'server' ? 'server' : 'client';
      modsBy[body.project][side] = modsBy[body.project][side].filter(x => x.key !== body.key);
      return { removed: [body.key] };
    },
    restore_core_file: async ({ body }) => {
      await wait(200);
      return { restored: [body.key] };
    },
    list_archives: () => ({ dir: state.archiveDir, exists: !!state.archiveDir && state.archiveDirExists !== false, files: (!state.archiveDir || state.archiveDirExists === false) ? [] : archives }),
    archives_status: () => ({ statuses: {} }),
    // AI 助手没启用、没有标签和译文时的样子
    ai_config: () => ({ enabled: false, providers: [] }),
    mod_tags: () => ({ tags: [], mods: [] }),
    translations: () => ({}),
    analyze_archive: ({ body }) => analysis(body.name),
    forge_spt_versions: () => ({ versions: ['4.1.6', '4.1.5', '4.1.4', '4.1.3', '4.0.14', '4.0.13'], forgeListed: ['4.1.6', '4.1.5', '4.1.4', '4.1.3', '4.0.14', '4.0.13'] }),
    forge_categories: () => ({ categories: [{ id: 1, title: 'AI' }, { id: 2, title: 'Gameplay' }, { id: 3, title: 'Graphics' }] }),
    // 2.13：按系列筛选（4.1.x）；5.0 测试版 Forge 尚未收录，返回空列表
    forge_browse: ({ query }) => {
      const spt = (query && query.sptVersion) || '';
      if (/^5.0/.test(spt)) return { page: 1, lastPage: 1, total: 0, sptVersion: spt, results: [] };
      const rows = [forgeMod(7, 'SAIN', 'AI', 421000), forgeMod(8, 'Waypoints', 'AI', 380000), forgeMod(9, 'UI Fixes', 'Gameplay', 120000)];
      rows[0].latest = { ...rows[0].latest, constraint: '4.1.3', compat: range('4.1.3') };
      rows[2].latest = { ...rows[2].latest, constraint: '~4.0.0', compat: range('~4.0.0') };
      return { page: 1, lastPage: 3, total: spt === '4.1.x' ? 957 : 650, sptVersion: spt, results: rows.map(m => ({ ...m, matchingVersion: spt ? m.latest : null })) };
    },
    forge_local: () => ({ mods: {} }),
    forge_download: async ({ body }) => { await wait(200); return { ok: true, file: `Mod-${body.id}-${body.version}.zip`, reused: false }; },
    // 2.14：Forge 版本选择弹窗（安装目标复选卡片 + 版本列表）
    forge_mod: ({ id }) => ({
      mod: { id: Number(id) || 7, name: 'SAIN', teaser: 'SAIN 的简介：让游戏体验更好。', author: 'Solarint', fika: true, detailUrl: 'https://sp-mod.com/mod/7', description: '<p>预览用的模组介绍。</p>', thumbnail: '' },
      versions: [
        { version: '4.1.2', constraint: '4.1.3', compat: range('4.1.3'), fika: 'compatible', size: 2400000, published: '2026-11-20T00:00:00Z', description: '<p>修复若干问题。</p>', local: { downloads: [], installations: [] } },
        { version: '4.1.0', constraint: '~4.1.0', compat: range('~4.1.0'), fika: 'compatible', size: 2350000, published: '2026-09-02T00:00:00Z', local: { downloads: [], installations: [] } },
        { version: '3.9.8', constraint: '~4.0.0', compat: range('~4.0.0'), fika: '', size: 2300000, published: '2026-03-12T00:00:00Z', local: { downloads: [], installations: [] } },
      ],
    }),
    forge_dependencies: () => ({ deps: [] }),
    // 2.14：拖入安装确认弹窗
    upload_archive: async ({ path }) => {
      await wait(500);
      const name = String(path || '').split(/[\\/]/).pop() || 'Example.zip';
      return {
        uploadId: 'u' + Date.now(), forge: null,
        analysis: { name: name.replace(/[-.].*/, ''), version: '4.1.2', notes: [], parts: [], serverKeys: [], clientKeys: [name.replace(/[-.].*/, '')], patcherKeys: [], compat: Object.assign(range('4.1.3') || {}, { source: '压缩包文件名' }) },
      };
    },
    forge_compat: () => ({ results: [
      { end: 'main', endName: '主端', component: 'server', key: '[SVM] Server Value Modifier', name: '[SVM] Server Value Modifier', forge: { id: 9, name: "Server Value Modifier [SVM] - Solarint's Full Configuration Suite", latestVersion: '1.6.3', constraint: '>=4.1.3 <=4.1.7', fits: true, level: 'exact', endVersion: '4.1.5', latestFika: 'compatible', confidence: 'partial', detailUrl: '' } },
      { end: 'main', endName: '主端', component: 'client', key: 'SAIN', name: 'SAIN', forge: { id: 7, name: 'SAIN', latestVersion: '4.1.2', constraint: '4.1.3', fits: false, level: 'series', endVersion: '4.1.5', latestFika: 'compatible', confidence: 'exact', detailUrl: 'https://sp-mod.com/mod/7' } },
      { end: 'main', endName: '主端', component: 'client', key: 'MoreBots', name: 'MoreBots', forge: { id: 101, name: 'MoreBots', latestVersion: '1.2.0', constraint: '~4.1.0', fits: true, level: 'exact', endVersion: '4.1.5', latestFika: 'compatible', confidence: 'exact', detailUrl: 'https://sp-mod.com/mod/101' } },
      { end: 'headless', endName: 'Fika 端', component: 'client', key: 'OldRaidTimer', name: 'Old Raid Timer', forge: { id: 55, name: 'Old Raid Timer', latestVersion: '0.9.0', constraint: '~4.0.0', fits: false, level: 'other', endVersion: '4.1.5', latestFika: '', confidence: 'high', detailUrl: 'https://sp-mod.com/mod/55' } },
    ] }),
    download_tasks: () => ({ tasks: [] }),
    // 2.13：官方安装器清单 + GitHub 发布页合并，origins 标明来源
    spt_releases: () => ({
      releases: [
        { version: '4.1.6', gameVersion: '0.16.9.5.40743', bytes: 154768026, checkedAt: '2026-09-18', origins: ['official', 'github'], channel: 'stable', series: '4.1', runtimeChannel: '10.0', runtimeMin: '10.0.9', notes: '#### Requires EFT 0.16.9.5.40743', url: 'https://example.invalid/spt-4.1.6.7z', runtimes: [] },
        { version: '4.1.5', gameVersion: '0.16.9.5.40743', bytes: 154686006, checkedAt: '2026-09-05', origins: ['github'], channel: 'stable', series: '4.1', runtimeChannel: '10.0', runtimeMin: '10.0.9', notes: '', url: 'https://example.invalid/spt-4.1.5.7z', runtimes: [] },
        { version: '4.0.14', gameVersion: '40087', bytes: 0, checkedAt: '', origins: ['official'], channel: 'stable', series: '4.0', runtimeChannel: '9.0', runtimeMin: '9.0.10', notes: '', url: 'https://example.invalid/spt-4.0.14.7z', runtimes: [] },
      ],
      sources: { official: { ok: true, count: 2, error: '' }, github: { ok: true, count: 2, error: '' } },
      source: 'online', offline: false, warning: '',
    }),
    localization_files: () => ({ files: ['SPT_Runtime\\user\\mods\\Example\\locales\\ch.json'] }),
    localization_history: () => ({ records: [] }),
    community_folders: () => ({ targets: [] }),
    community_history: () => ({ records: [] }),
    // 2.14：返回示例报错，便于预览带复选框的问题模组表格
    headless_issues: () => ({
      projectPath: state.headlessPath, status: 'connected', checks: [], issues: [], stale: false,
      logFiles: ['BepInEx/LogOutput.log'],
    }),
    browse_directory: ({ path }) => ({ current: path || '', parent: '', entries: [{ name: 'C:', path: 'C:\\' }, { name: 'E:', path: 'E:\\' }] }),
    network_test: () => new Promise(r => setTimeout(() => r({ mode: '系统代理', results: [{ name: 'Forge API', host: 'forge.sp-tarkov.com', ok: true, ms: 182, status: 200 }, { name: 'GitHub', host: 'github.com', ok: false, error: '连接超时' }] }), 600)),
    prefs_snapshot: () => ({ keys: 42 }),
    // 2.13：安装 SPT ① 运行库检测、③ 可选组件目录
    prep_runtimes: ({ channel }) => runtimes(channel || '10.0'),
    prep_catalog: () => ({
      runtimes: runtimes('10.0'),
      items: [
        catalogItem('spt-installer', '官方 SPT 安装器', 'spt', 'SP-Tushonka/installer', 'exe', 'tools', '从正版 EFT 自动复制游戏、处理降级补丁并安装匹配版本 SPT', '未下载'),
        catalogItem('fika-server', 'Fika 服务端', 'fika', 'project-fika/Fika-Server-CSharp', 'mod', 'headless', 'Fika 联机服务端模组（按目录结构安装到服务端 user/mods）', '已安装（Fika 端）'),
        catalogItem('fika-plugin', 'Fika 客户端插件', 'fika', 'project-fika/Fika-Plugin', 'mod', 'main', 'Fika 联机客户端插件（按目录结构安装到 BepInEx/plugins）', '已安装（主端 / Fika 端）'),
        catalogItem('fika-headless', 'Fika Headless 插件', 'fika', 'project-fika/Fika-Headless', 'mod', 'headless', '无头客户端插件，用于分担 AI 与战局运算（安装到 Headless 端）', '已在 Fika 端安装'),
        catalogItem('fika-headless-manager', 'Fika Headless 管理器', 'fika', 'project-fika/Fika-Headless-Manager', 'root-zip', 'headless', 'FikaHeadlessManager.exe 守护进程（自动解压到 Headless 端根目录）', '未安装'),
        catalogItem('fika-installer', 'Fika 官方安装器', 'fika', 'project-fika/Fika-Installer', 'exe', 'tools', 'Fika 社区自动安装程序（下载到本地目录并可直接运行）', '未下载'),
        catalogItem('suntion-core', 'SuntionCore 核心库', 'library', 'SunYanbox/SuntionCore', 'mod', 'main', 'SPT 模组 I18N 与公共扩展库（部分社区与汉化模组的前置依赖）', '未安装'),
      ],
    }),
  };
  function runtimes(channel) {
    const major = channel.split('.')[0];
    return {
      channel,
      desktop: { name: `.NET ${major} Desktop Runtime`, installed: channel === '10.0', version: channel === '10.0' ? '10.0.15' : '' },
      aspnetcore: { name: `ASP.NET Core ${major} Runtime`, installed: false, version: '' },
    };
  }
  function catalogItem(id, name, category, repo, kind, defaultTarget, description, localStatus) {
    return { id, name, category, repo, kind, defaultTarget, description, repoUrl: 'https://github.com/' + repo, localStatus, remote: { version: 'v1.' + id.length + '.0', size: 1048576 * id.length } };
  }
  async function invoke(cmd, args) {
    await new Promise(r => setTimeout(r, 60));
    const h = handlers[cmd];
    if (!h) throw { error: '预览环境未模拟该命令：' + cmd };
    return h(args || {});
  }
  window.__TAURI__ = {
    core: { invoke },
    event: { listen: () => Promise.resolve(() => { }) },
    window: { getCurrentWindow: () => ({ setTheme: t => { console.info('[mock] setTheme', t); return Promise.resolve(); } }) },
  };
})();
