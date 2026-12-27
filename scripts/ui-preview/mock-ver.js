// 在 mock-loc.js 之上补「版本」页的数据：更新、换一套、退回、另外装一套。地址参数：
//   ?spt5=1 另有大版本 5.0.0（在 mock-updates.js）；?upfail=net|lock 下载失败、换文件时失败；?upbad=1 更新前没检查成；
//   ?vstep=毫秒 第 1 步每一小步的耗时；?mix=1 补丁更新时有不适配的、说不准的；?oldpc=1 本机还有别的 SPT、有更新前的备份；
//   ?low=1 磁盘空间不够；?nort=1 缺 ASP.NET Core；?norel=1 读不到官方版本
// __mock.ver：late() 让等着的 SAIN 发布适配 5.0 的新版；found() 让安装器装好
(function () {
  'use strict';
  const Q = new URLSearchParams(location.search), has = k => Q.has(k), core = window.__TAURI__.core, base = core.invoke;
  const wait = ms => new Promise(r => setTimeout(r, ms)), clone = x => JSON.parse(JSON.stringify(x)), ser = v => v.split('.').slice(0, 2).join('.');
  const M = window.__mock, step = Number(Q.get('vstep') || 260), F = !has('nofika');
  const same = (a, b) => String(a || '').toLowerCase() === String(b || '').toLowerCase();
  const MB = 1048576, jobs = {}; let seq = 0, late = false, ready = false, stop = false, writing = false;
  // 现在用的这一套；null 表示还是别的模拟文件给的样子
  let cur = null;
  const SETS = has('oldpc') ? [{ main: 'D:\\SPT-Backup', version: '4.0.14', fika: '', fikaVersion: '' }] : [], store = {};
  let backs = has('oldpc') ? [{ id: 'b0', from: '4.1.3', to: '4.1.5', at: '2026-11-02T12:20:00Z', bytes: 412 * MB, can: true, here: true, saves: true, path: 'E:\\Games\\SPT' }] : [];
  const now = async () => { const s = await H.app_state(); return { main: s.mainPath, version: s.main?.detected?.sptVersion, fika: s.headlessPath || '', fikaVersion: s.headless?.detected?.sptVersion || '' }; };
  const job = run => { const id = 'v' + ++seq, j = jobs[id] = { id, status: 'running', logs: [] }; (async () => { try { j.result = await run(t => j.logs.push(t)); j.status = 'done'; } catch (e) { j.status = 'error'; j.error = e.error || e.message; } })(); return { jobId: id }; };
  const spt = mods => mods.filter(m => m.protected);
  async function use(next) {
    const was = await now(); if (same(was.main, next.main)) return;
    store[was.main.toLowerCase()] = { mods: clone(M.MODS), saves: { main: clone(M.saves.main), headless: clone(M.saves.headless) } };
    const kept = store[next.main.toLowerCase()] || { mods: { main: spt(M.MODS.main).map(m => ({ ...m, version: next.version })), headless: [] }, saves: { main: [], headless: [] } };
    for (const e of ['main', 'headless']) { M.MODS[e].splice(0, M.MODS[e].length, ...clone(kept.mods[e])); M.saves[e] = clone(kept.saves[e]); }
    const i = SETS.findIndex(x => same(x.main, next.main)); if (i >= 0) SETS.splice(i, 1);
    SETS.unshift({ main: was.main, version: was.version, fika: was.fika, fikaVersion: was.fikaVersion }); cur = next;
  }
  const put = (name, key, id, version, ends) => { for (const e of ends) { M.MODS[e] = M.MODS[e] || []; const at = M.MODS[e].findIndex(m => m.link?.id === id || m.key === key); if (at >= 0) M.MODS[e].splice(at, 1); M.MODS[e].push({ component: 'client', key, name, version, enabled: true, author: 'Community', files: 4, size: 182000, compat: '~5.0.0', compatRange: SptCompat.parseSptRange('~5.0.0'), managed: true, protected: false, installedAt: new Date().toISOString(), archive: '', link: { id, name, version, auto: false } }); } };
  const KEYS = { 101: ['MoreBots', 'MoreBots'], 7: ['SAIN', 'SAIN'], 9: ['Server Value Modifier', 'svm'], 12: ['UI Fixes', 'Tyfon.UIFixes.dll'], 8: ['Waypoints', 'DrakiaXYZ-Waypoints'], 31: ['Quest Roamers', 'QuestRoamers'], 32: ['Black Division', 'BlackDivision'] };
  const H = {
    app_state: async () => {
      const s = await base('app_state'); if (!cur) return s;
      Object.assign(s, { mainPath: cur.main, headlessPath: cur.fika, main: { detected: { sptVersion: cur.version, isFika: !!cur.fika } }, headless: cur.fika ? { detected: { sptVersion: cur.fikaVersion || cur.version, isFika: true, isHeadless: true } } : null });
      if (!cur.fika) Object.assign(s, { headlessEnabled: false, serverTarget: { label: '主端服务端', which: 'main', path: cur.main } });
      return s;
    },
    procs: async () => { const p = await base('procs'); if (cur && !cur.fika) p.serverTarget = { label: '主端服务端', which: 'main', path: cur.main }; return p; },
    saves: async a => { const r = await base('saves', a); if (cur && !cur.fika && a.action === 'list' && r.saves && !a.body?.dir) { r.active = 'main'; r.saves = r.saves.filter(s => s.end === 'main').map(s => ({ ...s, role: /^headless_/.test(s.summary?.nickname || '') ? 'bot' : 'user' })); } return r; },
    prep_runtimes: async a => { const r = await base('prep_runtimes', a); if (!has('nort')) Object.assign(r.aspnetcore, { installed: true, version: r.desktop.version || '10.0.15' }); return r; },
    job_state: ({ id }) => jobs[id] ? clone(jobs[id]) : base('job_state', { id }),
    spt_releases: async a => {
      if (has('norel')) throw { error: '连接超时' };
      const r = await base('spt_releases', a);
      const l = r.releases.find(x => x.version === '4.1.6'); if (l) Object.assign(l, { version: '4.1.7', checkedAt: '2026-12-18', bytes: 173539328, source: 'https://github.com/SP-Tushonka/build/releases/tag/4.1.7', notes: '## 更新\n- 删掉模组以后，它的内容会收在存档里，装回模组就还给你\n- 启动器换了新框架，不再需要 WebView2\n\n## 修复\n- 修复跳蚤市场价格偏高、过期报价不退回\n- 修复头目还活着时的卡顿' });
      return r;
    },
    spt_upgrade_check: async ({ body }) => {
      const r = await base('spt_upgrade_check', { body });
      if (late) for (const m of r.mods) if (body.items.find(i => i.tag === m.tag)?.name === 'SAIN' && !r.same) Object.assign(m, { fate: 'up', why: 'written', target: { version: '5.0.0', constraint: '~5.0.0', published: '2026-12-26T08:00:00Z', fika: 'compatible' } });
      if (has('mix') && r.same) for (const m of r.mods) {
        const n = body.items.find(i => i.tag === m.tag)?.name;
        if (n === 'Raid Timer') Object.assign(m, { fate: 'no', why: 'other', constraint: '~4.0.0' });
        if (n === 'Looting Bots') Object.assign(m, { fate: 'ask', why: 'unlinked' });
      }
      return r;
    },
    spt_overview: async () => { const c = await now(); return clone({ sets: SETS.filter(x => !same(x.main, c.main)), backups: backs.map(b => ({ ...b, here: same(b.path, c.main), can: b.to === c.version || !same(b.path, c.main) })) }); },
    spt_update_check: async ({ version }) => {
      await wait(400); if (has('upbad')) throw { error: '没有读到官方版本列表：连接超时' };
      const c = await now(), big = ser(version) !== ser(c.version), out = { version, from: c.version, need: big ? '1.3.5.1.48982' : '0.16.9.5.40743', have: '0.16.9.5.40743', freeBytes: has('low') ? 2e9 : 312 * 1073741824 };
      if (big) return { ...out, kind: 'big', dir: `E:\\Games\\SPT-${version}` };
      return { ...out, kind: 'fix', fits: true, bytes: 173539328, edited: ['bot.json'], ends: [{ id: 'main', name: '主端', path: c.main, version: c.version }, ...(c.fika ? [{ id: 'headless', name: 'Fika 端', path: c.fika, version: c.fikaVersion }] : [])] };
    },
    spt_update_apply: ({ body }) => job(async log => {
      const c = await now(), v = body.version, fail = Q.get('upfail'); stop = false;
      const pause = async () => { await wait(step); if (stop && !writing) { stop = false; throw { error: '已取消，没有改动任何文件' }; } };
      log(`第 1 步：下载 SPT ${v}`); await pause(); if (fail === 'net') throw { error: '下载 SPT 失败：连接超时' };
      log('第 2 步：核对文件'); await pause(); log('第 3 步：备份要替换的文件'); await pause();
      writing = true;
      try {
        log(`第 4 步：换成 ${v} 的文件`); await wait(step); if (fail === 'lock') throw { error: `SPT.Launcher.exe 正被别的程序占用。已经换回 ${c.version}` };
        log('第 5 步：检查能不能用'); await wait(step);
      } finally { writing = false; }
      const id = 'b' + Date.now(); backs.unshift({ id, from: c.version, to: v, at: new Date().toISOString(), bytes: (c.fika ? 836 : 418) * MB, can: true, here: true, saves: true, path: c.main });
      cur = { ...c, version: v, fikaVersion: c.fika ? v : '' }; for (const e of ['main', 'headless']) for (const m of M.MODS[e]) if (m.key === 'spt') m.version = v;
      return { version: v, from: c.version, backup: id, kept: ['http.json'], edited: ['bot.json'] };
    }),
    spt_update_cancel: () => { if (writing) return { stopped: false }; stop = true; return { stopped: true }; },
    spt_update_undo: async ({ body }) => { await wait(400); const b = backs.find(x => x.id === body.id), c = await now(); cur = { ...c, version: b.from, fikaVersion: c.fika ? b.from : '' }; backs = backs.filter(x => x !== b); return { version: b.from, from: b.to, saves: body.saves === 'old' ? 2 : 0, warning: '' }; },
    spt_update_drop: ({ id }) => { backs = backs.filter(b => b.id !== id); return { ok: true }; },
    spt_switch: async ({ main }) => { await wait(300); const x = SETS.find(s => same(s.main, main)); const ver = x?.version || (/5\.0/.test(main) ? '5.0.0' : /Backup/.test(main) ? '4.0.14' : '4.1.5'), c = await now(); await use({ main, version: ver, fika: x?.fika || '', fikaVersion: x?.fikaVersion || '' }); return { version: ver, main, fika: x?.fika || '', left: c.fika && !x?.fika ? c.fika : '' }; },
    spt_find_installs: async ({ dir }) => { await wait(200); const c = await now(), row = (path, sptVersion, o = {}) => ({ path, legacy: false, sptVersion, buildType: '', isFika: false, isHeadless: false, createdMs: 0, ...o }); return { items: [row(c.main, c.version), ...(has('oldpc') ? [row('D:\\SPT-Test', '4.1.3')] : []), ...(ready && dir ? [row(dir, '5.0.0', { createdMs: Date.now() })] : [])] }; },
    inspect_server_folder: async a => { const c = await now(); if (same(a.path, c.main)) return { path: a.path, share: '', problem: '', sptVersion: c.version, buildType: '' }; return /D:\\SPT-(Backup|Test)/i.test(a.path) ? { path: a.path, share: '', problem: '', sptVersion: '4.0.14', buildType: '' } : base('inspect_server_folder', a); },
    prep_install_item: ({ body }) => job(async log => { log('正在下载'); await wait(step); if (Q.get('upfail') === 'net') throw { error: '连接超时' }; return { path: 'E:\\downloads\\' + body.id + '.exe', version: '1.0' }; }),
    spt_auto_install: ({ body }) => job(async log => {
      log('正在核对游戏来源'); await wait(step); log(`正在下载 SPT ${body.version}（不含 EFT 游戏文件）…`); await wait(step); log('检查文件清单…'); log('已复制 12000 个文件'); await wait(step); if (Q.get('upfail') === 'lock') throw { error: '游戏文件不是 SPT 要的版本' }; log('文件安装完成。'); await wait(step);
      const c = await now(); await use({ main: body.targetPath, version: body.version, fika: '', fikaVersion: '' }); return { target: body.targetPath, mainSet: true, previousMain: c.main };
    }),
    toggle_mod: async a => { const b = a.body, m = M.MODS[b.project]?.find(x => x.key === b.key && x.component === b.component); try { return await base('toggle_mod', a); } catch (e) { if (!m) throw e; } m.enabled = !!b.enable; return { to: '' }; },
    forge_install: async a => { const { body } = a, k = KEYS[body.id]; if (!cur || !k || body.checkOnly) return base('forge_install', a); await wait(300); if (has('modfail') && String(body.id) === Q.get('modfail')) throw { error: '下载失败：连接超时' }; put(k[0], k[1], Number(body.id), body.version, body.targets); return { ok: true, version: body.version, installed: body.targets.map(t => ({ project: t, filesWritten: 3 })) }; },
  };
  core.invoke = async (cmd, args) => { if (!H[cmd]) return base(cmd, args); if (cmd !== 'toggle_mod') window.__calls.push([cmd, clone(args?.body || args || {})]); await wait(15); return H[cmd](args || {}); };
  M.ver = { late: () => { late = true; }, found: () => { ready = true; }, sets: SETS, cur: now };
})();
