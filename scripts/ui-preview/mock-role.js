// 在 mock-records.js 之上补「服务器在另一台电脑上」的数据。地址参数：
//   ?srv=1 这台电脑只当服务器（srv=lite 没有 Headless，srv=off 服务端没有启动）；?far=地址 服务端在别的电脑上（far=1 是 192.168.1.20:6969）；
//   ?guest=1 自己玩又开服，四个程序都在运行，有朋友连着；?empty=1 还没有设置目录；?noadr=1 没有连上网络；
//   ?pages=none 没有带网页的模组（pages=many 很多）；?pagewait=1 服务端启动后一直没就绪，直到把 ROLE.web 设成 true
// 连接结果看地址：.20 一致、.21 版本不同、.22 有回应但不是 SPT，其他没有回应（等 700 毫秒）。
// Z: 是映射到别的电脑的网络盘。D:\SPT-Server 有 Headless，D:\SPT-Lite 没有，D:\Games 里没有服务端。
(function () {
  'use strict';
  const Q = new URLSearchParams(location.search), core = window.__TAURI__.core, base = core.invoke;
  const wait = ms => new Promise(r => setTimeout(r, ms)), copy = v => JSON.parse(JSON.stringify(v));
  const near = '192.168.1.20:6969', det = hl => ({ sptVersion: '4.1.5', isFika: true, isHeadless: hl, valid: true, hasServerExe: true });
  const dirs = { 'D:\\SPT-Server': det(true), 'D:\\SPT-Lite': det(false), 'E:\\Games\\SPT': det(false), 'E:\\Games\\SPT-Headless': det(true) };
  const role = { serverOnly: false, remoteServer: false, remoteAddress: '' };
  let main = null, head = null, on = { server: false, headless: false, launcher: false, game: false }, touched = false;
  const srv = Q.get('srv'), far = Q.get('far');
  const setMain = p => { main = p; }, active = () => role.serverOnly || role.remoteServer || touched;
  let arcOverride = Q.has('noarc') ? { dir: '', exists: false } : Q.has('badarc') ? { dir: 'E:\\Missing\\downloads', exists: false } : null;
  if (srv) { role.serverOnly = true; main = srv === 'lite' ? 'D:\\SPT-Lite' : 'D:\\SPT-Server'; head = ''; on.server = srv === '1'; on.headless = srv === '1'; }
  if (far) { role.remoteServer = true; role.remoteAddress = far === '1' ? near : far === 'none' ? '' : far; }
  if (Q.has('guest')) { touched = true; Object.keys(on).forEach(k => { on[k] = true; }); }
  if (Q.has('empty')) { main = ''; head = ''; }
  const need = (ok, error) => { if (!ok) throw { error }; };
  const parse = a => { const t = String(a || '').trim().replace(/^[a-z]+:\/\//i, '').split('/')[0]; if (!t) return ''; need(/^[\w.-]+(:\d+)?$/.test(t) && !/^\d+(\.\d+){0,2}(:|$)/.test(t), '地址写法不对。填服务器的 IP 或主机名，例如 192.168.1.20:6969'); return /:\d+$/.test(t) ? t : t + ':6969'; };
  const shareOf = p => p.startsWith('\\\\') ? p : /^Z:/i.test(p) ? '\\\\GAME-SERVER\\Games' + p.slice(2) : '';
  const tree = { '': ['D:\\', 'E:\\', 'Z:\\'], 'D:\\': ['Denied', 'Games', 'SPT-Lite', 'SPT-Server'], 'Z:\\': ['SPT'], 'E:\\': ['Games'], 'E:\\Games': ['SPT', 'SPT-Headless'] };
  const group = (k, pids) => ({ status: pids.length ? 'running' : 'stopped', running: !!pids.length, count: pids.length, pausedCount: 0, processes: pids.map(pid => ({ kind: k, pid, side: 'main', suspended: false })) });
  const PID = { server: [12840], headless: [13116, 13288], launcher: [14020], game: [15012] };
  const handlers = {
    app_state: async () => {
      const s = await base('app_state');
      if (main != null) { s.mainPath = main; s.main = main ? { path: main, detected: dirs[main] || det(false) } : null; }
      if (head != null) { s.headlessPath = head; s.headless = head ? { path: head, detected: dirs[head] || det(true) } : null; }
      Object.assign(s, role);
      if (role.serverOnly) s.serverTarget = { which: 'main', label: '服务端', path: main, isFika: true, error: '', remote: '' };
      else s.serverTarget = { which: s.headlessPath ? 'headless' : 'main', error: '', ...s.serverTarget, remote: role.remoteServer ? role.remoteAddress : '' };
      if (role.serverOnly && main === 'D:\\SPT-Lite') s.headlessEnabled = false;
      if (arcOverride) { s.archiveDir = arcOverride.dir; s.archiveDirExists = arcOverride.exists; }
      return s;
    },
    list_archives: async () => {
      if (arcOverride) return { dir: arcOverride.dir, exists: arcOverride.exists, files: [] };
      return base('list_archives');
    },
    save_app_config: async ({ body }) => {
      if (body.remoteAddress != null) role.remoteAddress = parse(body.remoteAddress);
      if (body.remoteServer != null) { role.remoteServer = body.remoteServer; touched = true; }
      if (body.mainPath != null) { need(!shareOf(body.mainPath), '这个文件夹在别的电脑上'); if (main != null) main = body.mainPath; }
      if (body.headlessPath != null && head != null) head = body.headlessPath;
      if ('archiveDir' in body) arcOverride = null;
      return base('save_app_config', { body });
    },
    set_role: async ({ body }) => {
      await wait(200);
      const s = await handlers.app_state(); touched = true;
      if (body.role === 'server') { role.serverOnly = true; role.remoteServer = false; main = body.path; head = ''; }
      else { head = s.mainPath === body.path ? '' : s.mainPath; main = body.path; role.serverOnly = false; }
      return { ok: true };
    },
    check_game_folder: async ({ path }) => ({ share: shareOf(path) }),
    inspect_server_folder: async ({ path }) => { await wait(150); const d = dirs[path]; return { path, share: '', problem: d ? '' : '没有找到 SPT 服务端', sptVersion: d?.sptVersion || '', buildType: '', fika: d ? '2.4.2' : null, headless: d?.isHeadless ? '1.5.1' : null }; },
    remote_test: async ({ address }) => {
      const a = parse(address); need(a, '先填服务器的地址'); await wait(700);
      const v = /\.20:/.test(a) ? '4.1.5' : /\.21:/.test(a) ? '4.1.6' : '';
      return { address: a, state: v ? 'ok' : /\.22:/.test(a) ? 'other' : 'down', version: v, local: '4.1.5', same: v ? v === '4.1.5' : null };
    },
    server_addresses: async () => { await wait(120); return { addresses: Q.has('noadr') ? [] : [{ name: '局域网', who: '同一个路由器下的朋友', ip: '192.168.1.20', url: 'https://192.168.1.20:6969' }, { name: 'Tailscale', who: '加入了同一个虚拟局域网的朋友', ip: '100.101.102.103', url: 'https://100.101.102.103:6969' }] }; },
    mod_pages: async ({ up }) => {
      await wait(150);
      const kind = Q.get('pages'), far = role.remoteServer, base = 'https://' + (far ? role.remoteAddress : '127.0.0.1:6969');
      let pages = kind === 'none' ? [] : [{ key: 'svm', name: 'SVM Server', path: '/svm', about: '' }, { key: '', name: "Acid's Bot Placement System", path: '/botplacementsystem', about: 'Configure ABPS' }, { key: 'morebots', name: 'server', path: '/morebots', about: '' }];
      if (kind === 'many') for (let i = 1; i < 7; i++) pages.push({ key: '', name: 'Very Long Mod Name With Its Own Settings Page ' + i, path: '/very-long-mod-name/settings/page-' + i, about: '' });
      if (far) pages = up ? pages.map(p => ({ ...p, key: '' })) : [];
      if (Q.has('pagewait') && !window.ROLE.web) up = false;
      return { ready: !!up, base: far && !up ? '' : base, pages };
    },
    browse_directory: async ({ path, fallback }) => {
      const p = path || '';
      if (p === 'D:\\Denied') throw { error: '拒绝访问。 (os error 5)' };
      const mk = cur => {
        const list = tree[cur];
        if (!list) return null;
        const up = cur.replace(/\\$/, '').split('\\').slice(0, -1).join('\\');
        return { current: cur, parent: /^[A-Z]:$/.test(up) ? up + '\\' : up, fallback: false, entries: list.map(n => ({ name: n, path: !cur ? n : cur.replace(/\\$/, '') + '\\' + n })) };
      };
      if (p && /Missing/i.test(p)) {
        if (!fallback) throw { error: '系统找不到指定的路径。 (os error 3)' };
        const fb = mk('E:\\');
        return { ...fb, fallback: true };
      }
      const hit = mk(p);
      if (!hit) return base('browse_directory', { path, fallback });
      return hit;
    },
  };
  // 只当服务器、连别的电脑时，程序的启停由这里模拟；平时仍用 mock-tauri.js 的
  const procs = async () => {
    const r = await base('procs'); if (!active()) return r;
    const s = await handlers.app_state(), g = {};
    for (const k of ['server', 'headless', 'launcher', 'game']) g[k] = group(k, on[k] ? PID[k] : []);
    const all = Object.keys(g).flatMap(k => on[k] ? PID[k] : []);
    return { ...r, guests: ROLE.guests && on.server, serverTarget: s.serverTarget, groups: { ...g, inactiveServer: group('server', []), session: group('all', all), all: group('all', all) } };
  };
  Object.assign(handlers, {
    procs,
    launch: async ({ body }) => { if (!active()) return base('launch', { body }); need(!(role.remoteServer && body.target === 'server'), '现在连的是别的电脑上的服务端'); await wait(300); on[body.target] = true; return { alreadyRunning: false }; },
    procs_control: async ({ body }) => { if (!active()) return base('procs_control', { body }); await wait(400); for (const k of Object.keys(on)) if (['all', 'session', k].includes(body.target)) on[k] = false; return { ok: true, state: await procs() }; },
    server_ready_state: async () => { if (!active()) return base('server_ready_state'); await wait(500); return { ready: on.server, address: '127.0.0.1:6969 (日志)' }; },
    // 只有一个目录时，组件状态不写装在哪一端
    prep_catalog: async a => { const r = await base('prep_catalog', a); if (role.serverOnly) for (const x of r.items) { const hl = /headless/.test(x.id); x.localStatus = hl ? (dirs[main]?.isHeadless ? '已安装' : '未安装') : /^已/.test(x.localStatus) ? '已安装' : x.localStatus; } return r; },
    // 存档：只当服务器时只有一端，演示数据里 Fika 端的那些就是它的
    saves: async ({ action, body }) => {
      const b = { ...body };
      if (role.serverOnly) for (const k of ['end', 'target']) if (b[k] === 'main') b[k] = 'headless';
      const r = await base('saves', { action, body: b });
      if (action !== 'list' || !r.active) return r;
      if (role.serverOnly) { r.active = 'main'; r.saves = r.saves.filter(x => x.end === 'headless').map(x => ({ ...x, end: 'main' })); r.remote = ''; }
      else if (role.remoteServer) r.remote = role.remoteAddress;
      return r;
    },
    profile_backups: a => base('profile_backups', role.serverOnly ? { ...a, project: 'headless' } : a),
    restore_profile_backup: ({ body }) => base('restore_profile_backup', { body: role.serverOnly ? { ...body, project: 'headless' } : body }),
    raid_records: async () => { const r = await base('raid_records'); if (role.remoteServer) r.remote = role.remoteAddress; else if (role.serverOnly) r.remote = ''; return r; },
  });
  core.invoke = async (cmd, args) => {
    if (!handlers[cmd]) return base(cmd, args);
    if (window.__calls && !['procs', 'app_state', 'raid_records', 'save_app_config', 'launch', 'procs_control', 'server_ready_state', 'saves', 'profile_backups', 'restore_profile_backup'].includes(cmd)) __calls.push([cmd, copy(args || {})]);
    return handlers[cmd](args || {});
  };
  /** 检查时用：关掉或打开某个程序、让朋友离开（guests），像在外面操作一样 */
  window.ROLE = { on, dirs, guests: Q.has('guest') };
})();
