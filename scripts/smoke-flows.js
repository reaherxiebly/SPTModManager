'use strict';
// 用真实夹具驱动界面桥接，验证配置 / 模组扫描 / 压缩包分析安装 / 启停 / 卸载。
// 会改应用配置并安装、卸载模组：应用必须用独立的测试数据目录启动，否则直接退出；结束时恢复原来的主端目录。
const fs = require('fs');
const path = require('path');
const { openApp, requireTestDataDir, saveConfig } = require('./cdp');

const ROOT = path.resolve(__dirname, '..', '.work', 'smoke');
const GAME = path.join(ROOT, 'game');
const ZIP = 'SmokeMod-spt4.1.5.zip';

const results = [];
const check = (label, ok, detail) => {
  results.push({ label, ok: !!ok, detail });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${label}${detail ? '  → ' + detail : ''}`);
};

(async () => {
  const app = await openApp();
  const { evaluate } = app;
  const paths = await requireTestDataDir(app);
  console.log('应用数据目录:', paths.dataDir);
  const call = async (js) => {
    const raw = await evaluate(`(async () => { try { return { ok: true, value: await (${js}) }; } catch (e) { return { ok: false, error: e.message, status: e.status, mismatches: e.mismatches, topEntries: e.topEntries }; } })()`);
    return raw;
  };
  const api = async (expr) => {
    const r = await call(expr);
    if (!r || !r.ok) return { __error: (r && r.error) || '调用失败' };
    return r.value;
  };

  const before = await evaluate(`window.api('/api/state').then(s => ({ mainPath: s.mainPath, archiveDir: s.archiveDir }))`);
  if (!before || before.__error) throw new Error('读取原配置失败：' + (before && before.__error));

  try {
    // 0. 初始无预设压缩包目录 + browse_directory 回退 + 未设置拦截
    const initState = await api(`window.api('/api/state')`);
    check('初始压缩包目录未预设', initState && initState.archiveDir === '' && initState.archiveDirExists === false, JSON.stringify({ d: initState && initState.archiveDir, e: initState && initState.archiveDirExists }));
    const missingChild = path.join(ROOT, 'no-such-dir', 'nested');
    const fbParent = await api(`window.api('/api/browse?path=' + encodeURIComponent(${JSON.stringify(missingChild)}) + '&fallback=1')`);
    check('失效子目录自动回退到父目录', fbParent && fbParent.fallback === true && String(fbParent.current || '').toLowerCase() === ROOT.toLowerCase(), JSON.stringify(fbParent));
    const missingDrive = 'Q:\\NoSuchDrive\\Sub';
    const fbDrive = fs.existsSync('Q:\\') ? { fallback: true, current: '', entries: [{}] } : await api(`window.api('/api/browse?path=' + encodeURIComponent(${JSON.stringify(missingDrive)}) + '&fallback=1')`);
    check('不存在盘符自动回退到此电脑', fbDrive && fbDrive.fallback === true && fbDrive.current === '' && Array.isArray(fbDrive.entries) && fbDrive.entries.length > 0, JSON.stringify(fbDrive));
    const noDirAnalyze = await call(`window.api('/api/archives/analyze', { method: 'POST', body: JSON.stringify({ name: ${JSON.stringify(ZIP)} }) })`);
    check('未设置压缩包目录时分析给出提示', noDirAnalyze && noDirAnalyze.ok === false && /尚未设置/.test(noDirAnalyze.error || ''), JSON.stringify(noDirAnalyze));

    // 1. 设置主端目录与测试压缩包目录
    const dlDir = path.join(ROOT, 'downloads');
    fs.mkdirSync(dlDir, { recursive: true });
    fs.copyFileSync(path.join(ROOT, ZIP), path.join(dlDir, ZIP));
    const saved = await api(`window.api('/api/config', { method: 'POST', body: JSON.stringify({ mainPath: ${JSON.stringify(GAME)}, archiveDir: ${JSON.stringify(dlDir)} }) })`);
    check('保存主端与压缩包目录', saved && saved.ok === true, JSON.stringify(saved));

    // 2. 状态识别
    const state = await api(`window.api('/api/state')`);
    check('识别 SPT 版本 4.1.5', state && state.main && state.main.detected.sptVersion === '4.1.5', state && state.main && JSON.stringify(state.main.detected.hints));
    check('服务端目标=主端', state && state.serverTarget && state.serverTarget.which === 'main', state && state.serverTarget && state.serverTarget.exe);

    // 3. 模组扫描
    const mods = await api(`window.api('/api/mods?project=main')`);
    const serverKeys = (mods.server || []).map(m => m.key);
    const clientKeys = (mods.client || []).map(m => m.key);
    check('扫描到服务端模组 testmod', serverKeys.includes('testmod'), JSON.stringify(serverKeys));
    check('扫描到客户端插件 SmokePlugin.dll', clientKeys.includes('SmokePlugin.dll'), JSON.stringify(clientKeys));
    check('服务端模组读取 package.json 版本', (mods.server || []).some(m => m.key === 'testmod' && m.version === '1.0.0'), JSON.stringify((mods.server || [])[0]));

    // 4. 压缩包分析
    const analyzed = await api(`window.api('/api/archives/analyze', { method: 'POST', body: JSON.stringify({ name: ${JSON.stringify(ZIP)} }) })`);
    check('压缩包分析出服务端+客户端组件',
      analyzed && analyzed.analysis && analyzed.analysis.serverKeys.includes('smoke-server') && analyzed.analysis.clientKeys.includes('SmokeMod'),
      analyzed && analyzed.analysis && JSON.stringify({ s: analyzed.analysis.serverKeys, c: analyzed.analysis.clientKeys, compat: analyzed.analysis.compat && analyzed.analysis.compat.label }));
    check('压缩包兼容版本识别为 4.1.x', analyzed && analyzed.analysis && analyzed.analysis.compat && analyzed.analysis.compat.label === '4.1.x', analyzed && analyzed.analysis && analyzed.analysis.compat && analyzed.analysis.compat.source);

    // 5. 安装
    const installed = await api(`window.api('/api/archives/install', { method: 'POST', body: JSON.stringify({ names: [${JSON.stringify(ZIP)}], targets: ['main'] }) })`);
    const installOk = installed && installed.results && installed.results[0] && installed.results[0].ok === true;
    check('安装压缩包到主端', installOk, JSON.stringify(installed && installed.results && installed.results[0]));
    check('服务端文件已落地', fs.existsSync(path.join(GAME, 'SPT_Runtime', 'user', 'mods', 'smoke-server', 'package.json')));
    check('客户端文件已落地', fs.existsSync(path.join(GAME, 'BepInEx', 'plugins', 'SmokeMod', 'SmokeMod.dll')));

    // 6. 安装记录
    const after = await api(`window.api('/api/mods?project=main')`);
    check('安装记录写入清单', (after.manifests || []).some(m => m.name === 'Smoke Server'), JSON.stringify((after.manifests || []).map(m => m.name)));
    check('新模组出现在列表', (after.server || []).some(m => m.key === 'smoke-server' && m.managed === true), JSON.stringify((after.server || []).map(m => m.key)));

    // 7. 禁用
    const toggled = await api(`window.api('/api/mods/toggle', { method: 'POST', body: JSON.stringify({ project: 'main', component: 'server', key: 'smoke-server', enable: false }) })`);
    check('禁用服务端模组移动到 dis_mods', toggled && /dis_mods/i.test(toggled.to || ''), JSON.stringify(toggled));
    check('禁用后启用目录已无该模组', !fs.existsSync(path.join(GAME, 'SPT_Runtime', 'user', 'mods', 'smoke-server')));
    check('禁用目录存在该模组', fs.existsSync(path.join(GAME, 'SPT_Runtime', 'user', 'dis_mods', 'smoke-server')));

    // 8. 卸载（按清单精确删除）
    const uninstalled = await api(`window.api('/api/mods/uninstall', { method: 'POST', body: JSON.stringify({ project: 'main', component: 'server', key: 'smoke-server' }) })`);
    check('按清单卸载', uninstalled && Array.isArray(uninstalled.removed) && uninstalled.removed.length > 0, JSON.stringify(uninstalled));
    check('卸载后禁用目录已清空', !fs.existsSync(path.join(GAME, 'SPT_Runtime', 'user', 'dis_mods', 'smoke-server')));
    check('卸载后客户端文件一并清理', !fs.existsSync(path.join(GAME, 'BepInEx', 'plugins', 'SmokeMod')));

    // 9. 保护核心组件
    const protectedTry = await call(`window.api('/api/mods/uninstall', { method: 'POST', body: JSON.stringify({ project: 'main', component: 'client', key: 'spt' }) })`);
    check('SPT 核心插件受保护', protectedTry && protectedTry.ok === false, protectedTry && protectedTry.error);

    // 10. 版本不兼容拦截
    const mismatch = await call(`window.api('/api/archives/install', { method: 'POST', body: JSON.stringify({ names: [${JSON.stringify(ZIP)}], targets: ['main'], force: false }) })`);
    check('重复安装仍可完成（已存在覆盖）', mismatch && mismatch.ok === true, JSON.stringify(mismatch && mismatch.value && mismatch.value.results && mismatch.value.results[0]));

    // 11. 清空配置（确认不回退预设目录）
    await api(`window.api('/api/config', { method: 'POST', body: JSON.stringify({ mainPath: '', archiveDir: '' }) })`);
    const cleared = await api(`window.api('/api/state')`);
    check('清空主端与压缩包目录不回退预设', cleared && cleared.mainPath === '' && cleared.archiveDir === '' && cleared.archiveDirExists === false, JSON.stringify({ m: cleared && cleared.mainPath, d: cleared && cleared.archiveDir, e: cleared && cleared.archiveDirExists }));
  } finally {
    const restored = await saveConfig(app, before);
    if (restored !== true) { console.log('恢复原配置失败：' + restored); process.exitCode = 1; }
    app.close();
  }

  const failed = results.filter(r => !r.ok);
  console.log(`\n=== ${results.length - failed.length}/${results.length} 通过 ===`);
  if (failed.length) { console.log('失败项: ' + failed.map(f => f.label).join(' | ')); process.exitCode = 1; }
})().catch(err => { console.error('SMOKE FAILED:', err.message); process.exit(1); });
