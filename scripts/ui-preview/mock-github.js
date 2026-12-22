// 在 mock-updates.js 之上补 GitHub 项目的示例数据。
// 地址参数：gh（几个模组已经关联到 GitHub）、limit（GitHub 限制查询）、ghoff（连不上 GitHub）；粘贴 github.com/demo/limited 也能看到限制查询的样子
(function () {
  'use strict';
  const Q = new URLSearchParams(location.search), has = k => Q.has(k), wait = ms => new Promise(r => setTimeout(r, has('slow') ? ms * 4 : ms));
  const base = window.__TAURI__.core.invoke, clone = x => JSON.parse(JSON.stringify(x)), { MODS } = window.__mock;
  const until = Date.now() + 26 * 60e3, isGh = id => String(id).startsWith('github:'), repoOf = id => id.slice(7).split('#')[0];
  // 文件：[名称, 种类, 大小, 说明, 不能用的原因]
  const rel = (repo, tag, version, constraint, day, files, notes, prerelease) => ({ tag, version, constraint, published: day + 'T08:00:00Z', prerelease: !!prerelease, notes: notes || '', files: files.map(([name, key, size, note, no]) => ({ name, key, size, id: `github:${repo.toLowerCase()}#${key}`, pattern: name.replace(/v?\d+(\.\d+)+/g, '*').replace(/\*-SPT\*/, '*'), version, constraint, note: note || '', extra: note === '附加包', no: no || '', task: `github-${repo.toLowerCase()}-${tag}-${name}` })) });
  const REPOS = [
    ['TacticalToaster/MoreBotsAPI', '给 SPT 增加更多可用的 AI 类型', [
      ['v1.2.1', '1.2.1', '4.1.x', '2026-12-19', [['MoreBots-1.2.1-SPT4.1.zip', 'morebots', 1052000], ['MoreBots-FikaSync-1.2.1.zip', 'morebots-fikasync', 18400, '附加包'], ['MoreBots-Debug.dll', 'morebots-debug', 96000, '', '调试用的文件']], '- 修复刷新点重复\n- 新增波次设置'],
      ['v1.2.0', '1.2.0', '4.1.x', '2026-12-11', [['MoreBots-1.2.0-SPT4.1.zip', 'morebots', 1049000], ['MoreBots-FikaSync-1.2.0.zip', 'morebots-fikasync', 18200, '附加包']]],
      ['v1.1.4', '1.1.4', '', '2026-10-22', [['MoreBots-1.1.4.zip', 'morebots', 1012000]]]]],
    ['Skwizzy/SPT-LootingBots', '让 AI 在战局里搜刮容器、尸体和散落的物资', [
      ['v1.4.2', '1.4.2', '4.1.x', '2026-11-28', [['Skwizzy-LootingBots-1.4.2.zip', 'skwizzy-lootingbots', 214000], ['LootingBots-Symbols.zip', 'lootingbots-symbols', 88000, '', '调试用的文件']]],
      ['v1.4.1', '1.4.1', '', '2026-10-30', [['Skwizzy-LootingBots-1.4.1.zip', 'skwizzy-lootingbots', 212000]]],
      ['v1.3.5', '1.3.5', '4.0.x', '2026-06-02', [['Skwizzy-LootingBots-1.3.5.zip', 'skwizzy-lootingbots', 208000]]]]],
    ['DrakiaXYZ/SPT-BigBrain', '给其他 AI 模组用的行为框架', [
      ['1.4.1', '1.4.1', '', '2026-12-20', [['DrakiaXYZ-BigBrain-1.4.1.7z', 'drakiaxyz-bigbrain', 24000], ['DrakiaXYZ-BigBrain-Debug.dll', 'drakiaxyz-bigbrain-debug', 51000, '', '调试用的文件']], '- 修复行为层切换时的报错\n- 减少每帧分配的内存'],
      ['1.4.0', '1.4.0', '4.1.x', '2026-08-03', [['DrakiaXYZ-BigBrain-1.4.0.7z', 'drakiaxyz-bigbrain', 23900]]]]],
    ['dwesterwick/SPTQuestingBots', '让 AI 去做任务点', [
      ['1.3.0', '1.3.0', '4.1.x', '2026-12-21', [['DanW-SPTQuestingBots-Full-1.3.0.7z', 'danw-sptquestingbots-full', 351000], ['QBFikaSync-1.3.0.7z', 'qbfikasync', 9800, '附加包']], '- 合并成一个完整包'],
      ['1.2.0', '1.2.0', '4.1.x', '2026-10-24', [['QuestingBots-1.2.0.7z', 'questingbots', 342000]]]]],
    ['Lacyway/OldRaidTimer', '战局里显示旧版的倒计时', []],
  ].map(([repo, description, rels]) => ({ repo, description, releases: rels.map(r => rel(repo, ...r)) }));
  const find = name => REPOS.find(r => r.repo.toLowerCase() === String(name).toLowerCase());
  const row = (component, key, name, version, link) => ({ component, key, name, version, enabled: true, author: 'Community', files: 4, size: 182000, compat: '4.1.0 ~ 4.1.5', compatRange: SptCompat.parseSptRange('~4.1.0'), managed: true, protected: false, installedAt: '2026-11-28T15:56:21Z', archive: '', link });
  const ghl = (repo, key, file, version, auto) => ({ id: `github:${repo.toLowerCase()}#${key}`, name: repo, file, version, auto: !!auto });
  if (has('gh')) MODS.main.push(
    row('client', 'DrakiaXYZ-BigBrain.dll', 'BigBrain', '1.4.0', ghl('DrakiaXYZ/SPT-BigBrain', 'drakiaxyz-bigbrain', 'DrakiaXYZ-BigBrain-*.7z', '1.4.0', true)),
    row('client', 'QuestingBots', 'Questing Bots', '1.2.0', ghl('dwesterwick/SPTQuestingBots', 'questingbots', 'QuestingBots-*.7z', '1.2.0')),
    row('client', 'TacticalToaster.BotTypes', 'Bot Types', '1.2.0', ghl('TacticalToaster/MoreBotsAPI', 'morebots', 'MoreBots-*.zip', '1.2.0')));
  const each = fn => { for (const end of ['main', 'headless']) for (const m of MODS[end]) fn(m, end); };
  const arcs = {}; let tasks = [];
  /** 与后端 github.rs 的判断结果一致的几种情形 */
  function judge(id, cur) {
    const r = find(repoOf(id)), newer = v => cur === '?' || cmpModVer(v, cur) > 0;
    for (const x of r.releases) {
      if (!newer(x.version)) continue;
      const f = x.files.find(y => y.id === id && !y.no), t = y => ({ version: x.version, constraint: x.constraint, level: x.constraint ? 'exact' : null, published: x.published, size: y?.size || 0, fika: '', notes: x.notes, task: y?.task || '' });
      if (!f) return x.files.some(y => !y.no) ? { status: 'ask', target: t(), ask: { why: 'file', was: '', spt: '' } } : { status: 'latest' };
      if (x.constraint) return { status: SptCompat.compatLevel(SptCompat.parseSptRange(x.constraint), SptCompat.projectFamily('4.1.5')) === 'other' ? 'far' : 'update', target: t(f), newest: { version: x.version, constraint: x.constraint } };
      const was = r.releases.find(y => y.constraint && y.files.some(z => z.id === id));
      return { status: 'ask', target: t(f), ask: { why: 'spt', was: was?.version || '', spt: was?.constraint || '' } };
    }
    return { status: 'latest' };
  }
  async function download(key, label, total) {
    const t = { key, label, status: 'running', received: 0, total, speed: 900000, host: 'github.com', pageUrl: 'https://github.com/' };
    tasks = tasks.filter(x => x.key !== key).concat(t);
    for (let i = 1; i <= 6; i++) { await wait(160); t.received = total * i / 6; }
    t.status = 'done'; t.file = label;
  }
  const H = {
    github_project: async ({ url }) => {
      await wait(500);
      const m = /^(?:(?:https?:\/\/)?(?:www\.)?github\.com\/)?([\w.-]+)\/([\w.-]+?)(?:\.git)?(?:[/?#].*)?$/i.exec(String(url).trim());
      if (!m) return { status: 'bad' };
      const name = `${m[1]}/${m[2]}`, r = find(name);
      if (has('limit') || name === 'demo/limited') return { status: 'limited', repo: name, until };
      if (has('ghoff')) return { status: 'error', repo: name, error: '连接超时' };
      if (!r) return { status: 'missing', repo: name };
      return { status: r.releases.length ? 'ok' : 'none', repo: r.repo, url: 'https://github.com/' + r.repo, description: r.description, releases: clone(r.releases) };
    },
    github_download: async ({ body }) => {
      const r = find(body.repo), x = r.releases.find(y => y.tag === body.tag), results = [];
      if (has('clash') && body.install && !body.onConflict) return { results: [], conflicts: window.__clash(r.repo, body.targets) };
      for (const name of body.files) {
        const f = x.files.find(y => y.name === name); await download(f.task, name, f.size);
        if (body.install && !body.force && x.version === '1.4.1' && /Looting/.test(name)) { results.push({ name, file: name, ok: false, compatMismatch: true, modCompat: '4.0.13', id: f.id }); continue; }
        const key = name.replace(/[-_]?v?\d+(\.\d+)+.*$/, '');
        if (body.install) { await wait(400); for (const t of body.targets) { const old = MODS[t].filter(m => normModKey(m.key) === normModKey(key)), link = { id: f.id, name: r.repo, file: f.pattern, version: x.version, auto: false }; for (const m of old) Object.assign(m, { version: x.version, link: { ...link } }); if (!old.length) MODS[t].push(Object.assign(row('client', key, key, x.version, link), { archive: name })); } }
        results.push({ name, file: name, ok: true, modName: key, id: f.id, installed: (body.targets || []).map(project => ({ project, filesWritten: 4 })) });
      }
      return { results };
    },
    download_tasks: async () => { const r = await base('download_tasks'); return { tasks: [...r.tasks, ...clone(tasks)] }; },
    download_dismiss: async a => { tasks = tasks.filter(t => t.key !== a.body.key); return base('download_dismiss', a); },
    mod_updates: async a => {
      const r = await base('mod_updates', a), by = {};
      each((m, end) => { if (m.link && isGh(m.link.id)) (by[m.link.id] ||= {})[end] ||= m; });
      for (const [id, e] of Object.entries(by)) { const x = find(repoOf(id)), any = Object.values(e)[0]; r.mods.push({ id, source: 'github', name: x.repo, file: any.link.file, url: 'https://github.com/' + x.repo, checked: true, missing: false, auto: any.link.auto, ends: Object.entries(e).map(([project, m]) => ({ project, sptVersion: '4.1.5', version: m.link.version, components: [], target: null, newest: null, ...judge(id, m.link.version) })) }); }
      r.github = { limitedUntil: has('limit') ? until : 0, warning: has('ghoff') ? '连接 GitHub 超时' : '' };
      return r;
    },
    mod_update_needs: a => base('mod_update_needs', { body: { items: a.body.items.filter(i => !isGh(i.id)) } }),
    suggest_mod_links: async a => { const r = await base('suggest_mod_links', a); r.github = Object.fromEntries(a.body.items.filter(i => /Raid/.test(i.name)).map(i => [i.tag, 'Skwizzy/SPT-LootingBots'])); return r; },
    mod_update: async a => {
      const { id, ends } = a.body; if (!isGh(id)) return base('mod_update', a);
      const j = judge(id, '0'), r = find(repoOf(id)), x = r.releases.find(y => y.version === ends[0].version), f = x.files.find(y => y.id === id) || x.files[0];
      if (has('clash') && !a.body.onConflict) return { ok: false, conflicts: window.__clash(r.repo, ends.map(e => e.project)) };
      await download(f.task, f.name, f.size); await wait(900);
      each((m, end) => { if (ends.some(e => e.project === end) && m.link?.id === id) { m.version = m.link.version = x.version; m.installedAt = new Date().toISOString(); m.archive = f.name; } });
      return { ok: true, version: j && x.version, installed: ends.map(e => ({ project: e.project, filesWritten: 4 })) };
    },
    link_mod: async a => { const r = await base('link_mod', a); each(m => { if (m.link && String(m.link.id) === String(a.body.id)) m.link.file = a.body.file || ''; }); return r; },
    analyze_archive: async a => { const r = await base('analyze_archive', a), g = arcs[a.body.name]; return g ? Object.assign(r, { forge: null, github: g }) : r; },
    forge_link_archive: async a => { const b = a.body; if (!isGh(b.id)) { delete arcs[b.name]; return base('forge_link_archive', a); } arcs[b.name] = { id: b.id, name: b.modName, version: b.version, file: b.file }; return { ok: true, consistent: true }; },
  };
  window.__TAURI__.core.invoke = async (cmd, args) => {
    if (!H[cmd]) return base(cmd, args);
    if (!['download_tasks', 'download_dismiss', 'mod_updates', 'mod_update_needs', 'suggest_mod_links', 'link_mod', 'analyze_archive'].includes(cmd) && !(args?.body && 'id' in args.body && !isGh(args.body.id))) window.__calls.push([cmd, args && args.body ? clone(args.body) : args]);
    return H[cmd](args || {});
  };
})();
