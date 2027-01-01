// 批量开关、模组方案、GitHub 访问令牌、以前的日志、上报记录、联机组件的本地版本。地址参数：
//   plans=1 已经存了方案；planerr=1 读不到方案；swfail=键名 这个模组开关时失败；tok=1 已填令牌，tok=bad 令牌失效；
//   norcpt=1 没有上报过；ghfail=limit / net 查不到组件的最新版本；fikaver=4.1.4 Fika 端的 SPT 版本和主端不一样；zhok=1 官方中文语言库已经是最新的
(function () {
  'use strict';
  const Q = new URLSearchParams(location.search), has = k => Q.has(k), wait = ms => new Promise(r => setTimeout(r, ms)), clone = x => JSON.parse(JSON.stringify(x));
  const base = window.__TAURI__.core.invoke, M = window.__mock, F = !has('nofika'), day = 86400e3;
  const at = (ago, h, m) => { const d = new Date(Date.now() - ago * day); d.setHours(h, m, 0, 0); return d.toISOString(); };
  const ymd = ago => { const d = new Date(Date.now() - ago * day); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`; };

  const snap = () => Object.fromEntries(['main', ...(F ? ['headless'] : [])].flatMap(e => M.MODS[e].filter(m => !m.protected && !/fika/i.test(m.key)).map(m => [`${e}|${m.component}|${m.key.toLowerCase()}`, m.enabled])));
  const sets = {};
  if (has('plans')) {
    const map = snap();
    sets['E:\\Games\\SPT'] = { cur: 'co', off: null, plans: [
      { id: 'co', name: '联机', usedAt: at(0, 0, 5), map }, { id: 'solo', name: '单机', usedAt: at(8, 21, 30), map: { ...map, 'main|client|sain': false, 'main|client|raidtimer.dll': false, 'main|client|gonemod.dll': true } },
      { id: 'min', name: '排错：只留前置', usedAt: at(15, 5, 10), map: Object.fromEntries(Object.keys(map).map(k => [k, false])) }] };
  }
  let tok = has('tok') ? { tail: 'x7Qa', bad: Q.get('tok') === 'bad' } : null, gone = null;
  const tokState = () => tok ? { saved: true, tail: tok.tail, bad: !!tok.bad, limit: tok.bad ? 60 : 5000, remaining: tok.bad ? 41 : 4968, reset: Date.now() + 1800e3 } : { saved: false, tail: '', bad: false, limit: 0, remaining: 0, reset: 0 };
  const LINES = {
    [ymd(0)]: [['08:02:11', 'info', '启动 SPT 模组管理器 v2.28.0 (便携模式=true)'], ['08:02:12', 'ok', '就绪。'], ['08:06:40', 'ok', '已关闭 1 个模组：Raid Timer']],
    [ymd(1)]: [['21:40:02', 'ok', '就绪。'], ['21:40:36', 'ok', '服务器加载完成 (127.0.0.1:6969)'], ['21:58:20', 'warn', '主端游戏异常退出，退出码 -1073741819'], ['21:58:21', 'err', 'BepInEx 日志里有 1 个错误：SAIN 加载失败，缺少 BigBrain 1.4.0'], ['22:01:47', 'ok', 'BigBrain v1.4.0 安装完成 → 主端 3 个文件、Fika 端 3 个文件']],
    [ymd(3)]: Array.from({ length: 60 }, (_, i) => [`11:${String(i).padStart(2, '0')}:08`, i % 9 ? 'info' : 'warn', `正在检查第 ${i + 1} 个文件`]),
  };
  const receipts = has('norcpt') ? [] : [{ id: '20261219-140512-4be0d7a6', title: '更新 SAIN 后卡在 Loading', at: at(1, 22, 5), files: 9 }, { id: '20261211-213204-91cc2f5e', title: 'Headless 启动后马上退出', at: at(20, 5, 32), files: 7 }];
  // 各端装着的组件：版本写空是读不到
  const LOCAL = { 'fika-server': { main: '2.4.1', headless: '2.4.1' }, 'fika-plugin': { main: '2.4.8', headless: '2.4.7' }, 'fika-headless': { headless: '1.5.4' }, 'fika-headless-manager': { headless: '' } };
  const LATEST = { 'fika-server': '2.4.2', 'fika-plugin': '2.4.8', 'fika-headless': '1.5.4', 'fika-headless-manager': '1.1.4', 'fika-installer': '2.0.1' };
  let fetched = Date.now() - 9 * 3600e3, seq = 0;
  const jobs = {}, job = fn => { const id = 'mp' + ++seq, j = jobs[id] = { status: 'running', logs: [] }; (async () => { try { j.result = await fn(t => j.logs.push(t)); j.status = 'done'; } catch (e) { j.status = 'error'; j.error = e.error || String(e); } })(); return { jobId: id }; };

  const H = {
    app_state: async () => { const s = { ...await base('app_state'), githubToken: tokState() }; if (has('fikaver') && s.headless?.detected) s.headless = { ...s.headless, detected: { ...s.headless.detected, sptVersion: Q.get('fikaver') } }; return s; },
    job_state: ({ id }) => jobs[id] ? clone(jobs[id]) : base('job_state', { id }),
    ai_logs: () => ({ logs: [{ id: 'server', name: '服务端日志', modified: '今天 08:06' }] }),
    prep_official_zh: () => job(async log => { log('正在读取官方仓库'); await wait(300); return { upToDate: has('zhok'), files: has('zhok') ? 0 : 3 }; }),
    prep_download_url: ({ body }) => body.mode !== 'language' ? base('prep_download_url', { body }) : job(async log => { log('正在下载'); await wait(300); return { kind: 'text', file: 'zh-pack.zip', path: 'E:\\Games\\SPT\\downloads\\zh-pack.zip' }; }),
    community_preview: ({ body }) => job(async () => { await wait(200); return { token: 'pv1', source: body.sourcePath, ignored: ['README.md'], files: [{ relativePath: 'SPT_Runtime\\user\\mods\\Example\\locales\\ch.json', action: '覆盖' }, { relativePath: 'BepInEx\\plugins\\SimpleTranslator\\zh\\SAIN.json', action: '新增' }] }; }),
    community_apply: async () => { await wait(200); return { ok: true }; },
    toggle_mods: async ({ body }) => {
      await wait(500); const failed = [];
      for (const i of body.items) {
        const m = M.MODS[i.project]?.find(x => x.component === i.component && x.key === i.key);
        if (!m || Q.get('swfail') === i.key) failed.push({ ...i, error: m ? '文件正在被另一个程序使用' : '未找到: ' + i.key }); else m.enabled = i.enable;
      }
      return { done: body.items.length - failed.length, failed };
    },
    mod_plans: async ({ body }) => {
      const main = (await base('app_state')).mainPath;
      if (has('planerr') && !body.set && !window.__planok) throw { error: '模组方案文件损坏，没有读出来' };
      if (!body.set) return { main, set: clone(sets[main] || { cur: '', off: null, plans: [] }) };
      if (body.main !== main) throw { error: '主端目录已经换了，请刷新后再试' };
      sets[main] = clone(body.set); return { ok: true };
    },
    github_token: async ({ body }) => {
      await wait(500);
      if (body.op === 'save') { if (body.token.length < 20) throw { error: 'GitHub 不认这个令牌，可能没有复制全，或者已经过期。' }; tok = { tail: body.token.slice(-4) }; }
      else if (body.op === 'clear') { gone = tok; tok = null; } else if (body.op === 'undo') { tok = gone; gone = null; }
      return tokState();
    },
    app_log_days: () => ({ days: Object.keys(LINES).sort().reverse(), today: ymd(0) }),
    app_log_read: ({ day: d }) => { if (!LINES[d]) throw { error: '日期不对' }; return { lines: LINES[d].map(([t, k, m]) => ({ t, k, m })), cut: d === ymd(3) }; },
    report_receipts: () => ({ items: clone(receipts) }),
    diagnostics_upload: async a => { const r = await base('diagnostics_upload', a); receipts.unshift({ id: r.reportId, title: a.body.title, at: new Date().toISOString(), files: r.fileCount || 0 }); return r; },
    prep_catalog: async a => {
      const r = await base('prep_catalog', a), fail = tok && !tok.bad ? '' : Q.get('ghfail') || '';
      if (a.refresh && !fail) fetched = Date.now();
      if (a.refresh) await wait(500);
      for (const x of r.items) {
        if (LATEST[x.id] && x.remote) x.remote.version = 'v' + LATEST[x.id];
        const srv = /^已安装$/.test(x.localStatus), L = LOCAL[x.id] || {};
        const end = e => { const on = srv ? e === 'main' && x.id in LOCAL : e in L && (e === 'main' || F), version = on ? L[srv ? 'headless' : e] || '' : ''; return { on, version, newer: !!version && version !== LATEST[x.id] }; };
        x.local = { main: end('main'), headless: end('headless') };
      }
      r.github = { failed: fail === 'net' ? 'api.github.com 连接超时' : fail === 'limit' ? 'GitHub 的查询次数用完了' : '', limitedUntil: fail === 'limit' ? Date.now() + 1500e3 : 0, checkedAt: fetched };
      return r;
    },
  };
  window.__TAURI__.core.invoke = async (cmd, args) => { if (!H[cmd]) return base(cmd, args); if (!/^app_state$|^prep_catalog$|^job_state$/.test(cmd)) window.__calls.push([cmd, clone(args?.body || args || {})]); await wait(15); return H[cmd](args || {}); };
})();
