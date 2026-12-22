'use strict';
// 用 CDP 对运行中的应用逐页截图，生成 README 引用的 docs/images/ui-*.png（1460×950，2 倍像素）。
// 输出目录可用环境变量 SPT_MM_SHOT_DIR 改到别处，试跑时避免覆盖文档配图。
//
// 只用合成数据：脚本先运行 scripts/make-demo-env.ps1 重建 .work\demo 演示环境，把应用配置指向它，
// 截完再恢复原配置。应用必须用独立的 SPT_MM_DATA_DIR 和 WEBVIEW2_USER_DATA_FOLDER 启动，
// 数据目录是默认位置时脚本直接退出。启动方法见 docs/DEVELOPMENT.md「测试环境」。
const fs = require('fs');
const path = require('path');
const { execFileSync } = require('child_process');
const { sleep, openApp, requireTestDataDir, saveConfig, reloadApp } = require('./cdp');

const ROOT = path.resolve(__dirname, '..');
const OUT = path.resolve(process.env.SPT_MM_SHOT_DIR || path.join(ROOT, 'docs', 'images'));
const DEMO = path.join(ROOT, '.work', 'demo');
const VIEW = { width: 1460, height: 950, deviceScaleFactor: 2, mobile: false }; // 与窗口默认尺寸一致
const LOOK_KEYS = ['spt-mm.theme', 'spt-mm.accent', 'spt-mm.contrast', 'spt-mm.motion', 'spt-mm.layout', 'spt-mm.log', 'spt-mm.targets'];
const LOOK_DEFAULTS = { 'spt-mm.theme': 'light', 'spt-mm.accent': 'pine', 'spt-mm.contrast': 'standard', 'spt-mm.motion': 'standard', 'spt-mm.layout': 'side', 'spt-mm.log': '0', 'spt-mm.targets': '{"main":true,"headless":false}' };

// 每页：怎么进入、等到什么时候算加载完（超时也照样截，但会提示）
const SHOTS = [
  { name: 'ui-launch', go: 'launch', ready: 'PS.p && D.state.main' },
  { name: 'ui-mods', go: 'mods', sub: 'inst', ready: 'MU.sub === "inst" && !autoAnalyzing && !MODQ.running && D.unified.length > 0', timeout: 60000 },
  { name: 'ui-mods-archives', go: 'mods', sub: 'arc', ready: 'MU.sub === "arc" && !autoAnalyzing && D.archives.length > 0 && D.archives.every(f => D.analysis[f.name] || f.size > 300 * 1048576)', timeout: 60000 },
  { name: 'ui-library', go: 'lib', ready: '!LB.load && (LB.err || (LB.res && (!LB.res.results?.length || (LB.dt && !LB.dt.load))))', timeout: 45000,
    after: '[...document.querySelectorAll("#scr-lib img.thumb")].every(i => (i.getAttribute("src") || "").startsWith("data:"))' },
  { name: 'ui-localization', go: 'lang', ready: '!!document.querySelector("#scr-lang [aria-labelledby=\\"h-lhis\\"]")', pause: 1200 },
  { name: 'ui-fika', go: 'fika', ready: 'PREP.data || PREP.err', timeout: 45000 },
  { name: 'ui-setup', go: 'setup', ready: '!SU.relLoad && (SU.rels.length || SU.warn) && SU.rt && (PREP.data || PREP.err)', timeout: 45000 },
  { name: 'ui-settings', go: 'set', ready: 'SU.rt && D.state', timeout: 20000 },
];

(async () => {
  fs.mkdirSync(OUT, { recursive: true });
  const app = await openApp();
  const paths = await requireTestDataDir(app);
  console.log('应用数据目录:', paths.dataDir);

  // 1. 合成演示环境：两个游戏目录（主端、带 Fika 和 Headless 的 Fika 端）与两个模组压缩包
  console.log('生成演示环境 ...');
  execFileSync('powershell.exe', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', path.join(__dirname, 'make-demo-env.ps1'), '-Root', DEMO], { stdio: ['ignore', 'ignore', 'inherit'] });

  // 2. 记下原配置和外观设置，结束时恢复
  const before = await app.evaluate(`window.api('/api/state').then(s => ({ mainPath: s.mainPath, headlessPath: s.headlessPath, headlessEnabled: s.headlessEnabled, archiveDir: s.archiveDir, headlessOnGameExit: s.headlessOnGameExit }))`);
  if (!before || before.__error) throw new Error('读取原配置失败：' + (before && before.__error));
  const looks = await app.evaluate(`Object.fromEntries(${JSON.stringify(LOOK_KEYS)}.map(k => [k, localStorage.getItem(k)]))`);

  let failed = 0;
  try {
    const demo = { mainPath: path.join(DEMO, 'game'), headlessPath: path.join(DEMO, 'headless'), headlessEnabled: true, archiveDir: path.join(DEMO, 'downloads'), headlessOnGameExit: 'stop' };
    const saved = await saveConfig(app, demo);
    if (saved !== true) throw new Error('写入演示配置失败：' + saved);
    // 先真实安装一个模组到两端，让「已安装 / 压缩包 / 安装记录」都有实际内容
    const install = await app.evaluate(`window.api('/api/archives/install', { method: 'POST', body: JSON.stringify({ names: ['MoreBots-spt4.1.5.zip'], targets: ['main', 'headless'] }) }).then(r => r.results.every(x => x.ok) || JSON.stringify(r.results))`);
    console.log('演示安装 MoreBots 到两端:', install === true ? '成功' : install);

    // 3. 固定外观：浅色、默认主题色、侧边导航、日志收起；关闭动画；视口固定为窗口默认尺寸
    await app.evaluate(`(() => { const v = ${JSON.stringify(LOOK_DEFAULTS)}; for (const k in v) localStorage.setItem(k, v[k]); })()`);
    await app.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'light' }, { name: 'prefers-reduced-motion', value: 'reduce' }] });
    await app.send('Emulation.setDeviceMetricsOverride', VIEW);
    if (!await reloadApp(app, `D.state.mainPath && D.state.headlessPath`)) console.log('  警告：刷新后没有在 30 秒内读完状态');

    for (const s of SHOTS) {
      if (s.go === 'setup') await app.evaluate(`go('setup')`); // 「安装 SPT」不在导航里
      else await app.evaluate(`document.querySelector('#nav [data-go="${s.go}"]').click()`);
      if (s.sub) {
        await app.settle();
        await app.evaluate(`document.querySelector('#scr-mods [data-act="mods-sub"][data-v="${s.sub}"]')?.click()`);
      }
      await sleep(400);
      if (!await app.waitFor(s.ready, s.timeout || 20000)) console.log(`  警告：${s.name} 在 ${(s.timeout || 20000) / 1000} 秒内没有加载完，按当前状态截图`);
      if (s.after && !await app.waitFor(s.after, 15000)) console.log(`  警告：${s.name} 的部分图片没有加载出来`);
      if (s.pause) await sleep(s.pause);
      // 截图前清掉提示条、收起下载面板、滚回顶部
      await app.evaluate(`(() => {
        document.querySelectorAll('#toasts > *').forEach(t => t.remove());
        if (DL.open) closePop();
        document.querySelectorAll('.screen:not([hidden]) .view').forEach(v => { v.scrollTop = 0; });
      })()`);
      await app.settle();
      await sleep(300);
      const info = await app.evaluate(`(() => { const el = document.querySelector('.screen:not([hidden])'); return { id: el && el.id, text: el ? el.innerText.replace(/\\s+/g, ' ').slice(0, 160) : '' }; })()`);
      const r = await app.send('Page.captureScreenshot', { format: 'png', captureBeyondViewport: false });
      const data = r.result && r.result.data;
      if (!data) { failed++; console.log('截图失败:', s.name, r.error ? r.error.message : ''); continue; }
      const buf = Buffer.from(data, 'base64');
      fs.writeFileSync(path.join(OUT, s.name + '.png'), buf);
      console.log(`已截图 ${s.name}  ${buf.readUInt32BE(16)}×${buf.readUInt32BE(20)}  ${Math.round(buf.length / 1024)} KB  [#${info && info.id}] ${info && info.text}`);
    }
  } finally {
    // 4. 恢复原配置、外观设置与视口
    const restored = await saveConfig(app, before);
    if (restored !== true) console.log('恢复原配置失败：' + restored);
    await app.evaluate(`(() => { const v = ${JSON.stringify(looks)}; for (const k in v) { if (v[k] === null) localStorage.removeItem(k); else localStorage.setItem(k, v[k]); } })()`);
    await app.send('Emulation.clearDeviceMetricsOverride');
    await app.send('Emulation.setEmulatedMedia', { features: [] });
    await reloadApp(app, 'true', 15000);
    app.close();
  }
  console.log('\n截图输出目录:', OUT);
  process.exit(failed ? 1 : 0);
})().catch(err => { console.error('截图失败:', err.message); process.exit(1); });
