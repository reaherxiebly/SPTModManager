'use strict';
/*
 * 数据层：应用状态、配置、两端模组、压缩包与分析结果、合并后的模组列表、版本兼容判断、「安装到」偏好。
 * 逻辑沿用原版（同样的后端调用和缓存规则），只是不再直接操作页面。
 */
const D = {
  state: null,                          // /api/state
  mods: { main: null, headless: null }, // /api/mods 结果缓存，模组有变化时整体清空
  lastMods: null,                       // 重新读取期间暂时沿用的上一次结果
  archives: [],                         // 压缩包目录里的文件
  analysis: {},                         // 压缩包名 → 分析结果 | 'error'
  unified: [],                          // 合并后的模组列表
  sptVersions: [], sptListed: [],       // Forge 收录的 SPT 版本
  releases: null,                       // 官方 SPT 版本（启动页提示新版本用）
};
const { projectFamily, cmpVer, compatFits, compatLevel, seriesOf, parseSptRange } = SptCompat;
/** 比较两个模组版本号（与 updates.rs 的 cmp_mod_version 一致）：多出来的 .0 不算更新，1.2.3b、1.2.3-hotfix 比 1.2.3 新，预发布版比正式版旧 */
function cmpModVer(a, b) {
  const parse = s => {
    const [core, ...pre] = String(s || '').trim().replace(/^v/i, '').split('+')[0].split('-'), nums = [];
    let suffix = '';
    for (const part of core.split('.')) { const m = /^(\d+)(.*)$/.exec(part); if (!m) break; nums.push(Number(m[1])); if (m[2]) { suffix = m[2]; break; } }
    while (nums.at(-1) === 0) nums.pop();
    const rest = pre.join('-'), fix = /^((hotfix|hf|fix|patch)(?![a-z])|h\d+$)/i.test(rest);
    return { nums, suffix: fix ? suffix + rest : suffix, pre: fix ? '' : rest };
  };
  const x = parse(a), y = parse(b), text = (p, q) => p.localeCompare(q, 'en', { numeric: true, sensitivity: 'base' });
  for (let i = 0; i < Math.max(x.nums.length, y.nums.length); i++) { const d = (x.nums[i] ?? -1) - (y.nums[i] ?? -1); if (d) return d; }
  return text(x.suffix, y.suffix) || (!!y.pre - !!x.pre) || text(x.pre, y.pre);
}
const sameModVer = (a, b) => !!a && !!b && a !== '?' && b !== '?' && cmpModVer(a, b) === 0;
/** main 在只当服务器的电脑上叫「服务器」，读取状态时改 */
const SIDE = { main: '主端', headless: 'Fika 端', past: '以前的 Fika 端' };
const sideLabel = w => SIDE[w] || w;
const PART = { client: '客户端', server: '服务端', patcher: '预补丁', root: '根文件' };
const SKIPPED_SERVER_NOTE = '（该端没有 SPT 服务端，只装了客户端部分）';
const installedText = list => (list || []).map(i => `${i.projectName || sideLabel(i.project)} ${i.filesWritten} 个文件${i.skippedServer ? SKIPPED_SERVER_NOTE : ''}${i.note ? `（${i.note}）` : ''}`).join('、');
// 画质 / 性能类模组：不建议装到运行 Headless 的 Fika 端
const HEADLESS_BAD = [/ram\s*cleaner/i, /vram\s*cleaner/i, /de-?clutter/i, /performance/i, /graphics/i, /reshade/i, /filmlook/i, /画质/i, /滤镜/i];
const hasFika = () => !!D.state?.headlessPath;
const hasMain = () => !!D.state?.mainPath;
const hasArchiveDir = () => !!D.state?.archiveDir;
const archiveDirInvalid = () => hasArchiveDir() && D.state?.archiveDirExists === false;
const hasValidArchiveDir = () => hasArchiveDir() && D.state?.archiveDirExists !== false;
/** 需要读写压缩包目录前确认已设置且存在；未设置或失效时弹窗引导用户选择 */
async function ensureArchiveDir(hint = '下载的模组压缩包会保存在这里，不会移动原目录里的文件') {
  if (hasValidArchiveDir()) return true;
  const bad = archiveDirInvalid();
  const p = await pickFolder({
    title: '选择模组压缩包目录',
    start: D.state?.archiveDir || '',
    hint: bad ? '原目录已不存在，请重新选择一个文件夹存放模组压缩包' : hint,
  });
  if (!p) return false;
  return saveConfig({ archiveDir: p }, (hasArchiveDir() ? '压缩包目录已改为 ' : '压缩包目录已设为 ') + p);
}
/** 这台电脑只当服务器：一个目录，没有启动器和游戏 */
const srvOnly = () => !!D.state?.serverOnly;
/** 服务端在别的电脑上 */
const farOn = () => !!D.state?.remoteServer && !srvOnly();
const farAddr = () => farOn() ? D.state.remoteAddress || '' : '';
/** Headless 装在哪一端：平时是 Fika 端，只当服务器时就是服务器目录 */
const hlEnd = () => srvOnly() ? 'main' : 'headless';
const hasHl = () => !!detected(hlEnd())?.isHeadless;
const detected = w => w === 'main' ? D.state?.main?.detected : D.state?.headless?.detected;
const targetFamily = w => projectFamily(detected(w)?.sptVersion);
const targetVer = w => detected(w)?.sptVersion || '未知';

// ---------------- 「安装到」：全局一份偏好，所有勾选处联动 ----------------
function targetPrefs() {
  try { const v = JSON.parse(store.get('spt-mm.targets', 'null')); if (v && typeof v === 'object') return { main: v.main !== false, headless: !!v.headless }; } catch { /* 默认值 */ }
  return { main: true, headless: false };
}
function setTargetPref(side, on) { const p = targetPrefs(); p[side] = on; store.set('spt-mm.targets', JSON.stringify(p)); rerender(); }
/** 勾选了且已设置目录的端；都没勾时返回空数组（调用方报错，不悄悄装到主端） */
const selectedTargets = () => { const p = targetPrefs(); return ['main', 'headless'].filter(w => p[w] && (w === 'main' ? hasMain() : hasFika())); };
const targetChecks = () => {
  const p = targetPrefs();
  return `<span class="row" style="gap:12px">安装到<label class="lbl">${tick(p.main && hasMain(), 'tgt', ' data-side="main"', '安装到' + sideLabel('main'), { dis: !hasMain() })}${sideLabel('main')}</label><label class="lbl fk">${tick(p.headless && hasFika(), 'tgt', ' data-side="headless"', '安装到 Fika 端', { dis: !hasFika() })}Fika 端</label></span>`;
};
on('tgt', el => setTargetPref(el.dataset.side, el.checked));

// ---------------- SPT 版本与系列 ----------------
let sptVersionsPromise = null;
function loadSptVersions() {
  if (!sptVersionsPromise) sptVersionsPromise = api('/api/forge/spt-versions').then(r => {
    if (r.network?.offline) sptVersionsPromise = null;
    D.sptVersions = r.versions || []; D.sptListed = r.forgeListed || r.versions || [];
    noteLocalSptVersions(); rerender();
    return D.sptVersions;
  }).catch(e => { sptVersionsPromise = null; throw e; });
  return sptVersionsPromise;
}
/** 读不到 Forge 的版本列表时，按已经正式发布的最新系列算 */
const NEWEST_SERIES = '5.0.x';
const seriesKey = s => (/^(\d+)\.(\d+)/.exec(s || '') || []).slice(1).map(Number);
function newestStableSeries() {
  let best = '';
  for (const v of D.sptListed) { const s = seriesOf(v); if (!best || cmpVer([...seriesKey(s), 0], [...seriesKey(best), 0]) > 0) best = s; }
  return best || NEWEST_SERIES;
}
function isTestSeries(series) {
  if (!series) return false;
  const k = seriesKey(series), stable = seriesKey(newestStableSeries());
  return k.length === 2 && cmpVer([...k, 0], [...stable, 0]) > 0;
}
const currentSeries = (w = 'main') => seriesOf(detected(w)?.sptVersion) || newestStableSeries();
function knownSeries() {
  const set = new Set([...D.sptVersions.map(seriesOf), NEWEST_SERIES, currentSeries('main')].filter(Boolean));
  if (hasFika()) set.add(currentSeries('headless'));
  return [...set].sort((a, b) => cmpVer([...seriesKey(b), 0], [...seriesKey(a), 0]));
}
function noteLocalSptVersions() {
  const local = [detected('main')?.sptVersion, detected('headless')?.sptVersion].filter(v => /^\d+\.\d+\.\d+$/.test(v || ''));
  if (local.length) D.sptVersions = [...new Set([...D.sptVersions, ...local])].sort((a, b) => cmpVer(b.split('.').map(Number), a.split('.').map(Number)));
}
const compatVersionList = c => c && D.sptVersions.length ? D.sptVersions.filter(v => compatFits(c, projectFamily(v)) === true) : [];
/** 解析约束文字（含「最低 ~ 最高」与「(日志)」来源格式），失败返回 null */
function parseConstraintText(text) {
  const label = String(text || '').replace(/\s*\(日志\)\s*$/, '').trim();
  if (!label) return null;
  const m = label.match(/^(\d+\.\d+\.\d+)\s*~\s*(\d+\.\d+\.\d+)$/);
  return m ? parseSptRange(`${m[1]} - ${m[2]}`) : parseSptRange(label);
}
const modCompatOf = m => m.compatRange || parseConstraintText(m.compatLabel ?? m.compat);
/** 适配版本的简短文字：最新兼容版本（悬停列出全部）；没有收录时按约束所在系列 */
function compatShort(c) {
  const list = compatVersionList(c);
  if (list.length) return { t: list.length > 1 ? `${seriesOf(list[0]) || list[0]}` : list[0], all: list };
  if (c?.min) { const s = `${c.min[0]}.${c.min[1]}.x`; return { t: s + (isTestSeries(s) ? '（测试版）' : ''), all: [] }; }
  return { t: c?.label || '', all: [] };
}
/** 适配列：exact 正常显示，series「同系列」，other 警告色「仅 x」 */
function compatCell(c, level, fallback = '未标注') {
  if (!c) return `<span class="dim">${esc(fallback)}</span>`;
  const s = compatShort(c), tip = `SPT 约束 ${c.label || ''}${s.all.length ? `\n适配：${s.all.join('、')}` : ''}`;
  if (level === 'other') return `<span class="flag" title="${esc(tip)}">${ic('warn')}<span>仅 <span class="num">${esc(s.t)}</span></span></span>`;
  if (level === 'series') return `<span title="${esc(tip + '\n与当前版本同系列，通常可用')}"><span class="num">${esc(s.t)}</span> <span class="dim">同系列</span></span>`;
  return `<span class="num" title="${esc(tip)}">${esc(s.t)}</span>`;
}
/** 构建类型标签：BLEEDINGEDGE 为官方测试构建，DEBUG / LOCAL 为开发构建 */
function buildTag(d) {
  const t = String(d?.buildType || '').toUpperCase();
  if (/^(BLEEDINGEDGE|BE$|BETA|ALPHA|RC)/.test(t)) return `<span class="tag warn" title="官方测试构建（${esc(t)}），模组适配情况以测试社区说明为准">测试版</span>`;
  if (t === 'DEBUG' || t === 'LOCAL') return `<span class="tag warn" title="开发构建（${esc(t)}）">开发版</span>`;
  if (!t && isTestSeries(seriesOf(d?.sptVersion))) return '<span class="tag warn" title="这个系列还没有正式发布">测试版</span>';
  return '';
}

// ---------------- 状态与配置 ----------------
async function loadState() {
  const prev = D.state;
  D.state = await api('/api/state');
  SIDE.main = srvOnly() ? '服务器' : '主端';
  noteMainPath(); adoptPlan();
  if (PL.main !== D.state.mainPath || !PL.set) loadPlans();
  (D.state.recoveryNotices || []).forEach(n => log(n.text, n.level)); // 上次安装中途退出的恢复结果
  if (prev?.headlessPath !== D.state.headlessPath || prev?.serverOnly !== D.state.serverOnly) HEALTH.reset?.();
  $('#appVer').textContent = D.state.appVersion ? 'v' + D.state.appVersion : '';
  APP.classList.toggle('no-fika', !hasFika());
  if (D.state.headlessOnGameExit === 'pause') saveConfig({ headlessOnGameExit: 'stop' });
  // 目录没换时（例如只是保存了设置），读完之前先按原来的显示
  if (prev && prev.mainPath === D.state.mainPath && prev.headlessPath === D.state.headlessPath) keepMods(); else D.lastMods = null;
  D.mods = { main: null, headless: null };
  await Promise.all([loadArchives(), loadAllMods()]);
  loadSptVersions().catch(() => {});
  rerender();
}
const HEALTH = {};
/** 保存配置并刷新；成功返回 true */
async function saveConfig(patch, okMsg) {
  if ('headlessPath' in patch && patch.headlessPath !== D.state?.headlessPath && !await fkFree()) return false;
  try { await post('/api/config', patch); }
  catch (e) { log('保存失败：' + e.message, 'err'); await loadState().catch(() => {}); return false; }
  if (okMsg) { log(okMsg, 'ok'); toast(okMsg); }
  await loadState();
  if (('mainPath' in patch || 'headlessPath' in patch) && SV.st) loadSaves(true, U.page !== 'save'); // 换了目录，存档要重新认
  return true;
}

// ---------------- 两端模组 ----------------
async function getMods(which) {
  if (D.mods[which]) return D.mods[which];
  const at = D.mods;
  const r = await api('/api/mods?project=' + which);
  // 组件类型以所在列表为准（旧版本后端可能没有 component 字段）
  for (const side of ['server', 'client']) for (const m of r[side] || []) m.component ||= side;
  if (at === D.mods) D.mods[which] = r; // 期间缓存被整体清空（模组有变化）时不写回旧数据
  return r;
}
async function loadAllMods() {
  const jobs = [];
  if (hasMain()) jobs.push(getMods('main').catch(e => log(`读取${sideLabel('main')}模组失败：` + e.message, 'err')));
  if (hasFika()) jobs.push(getMods('headless').catch(e => log('读取 Fika 端模组失败：' + e.message, 'err')));
  await Promise.all(jobs);
  D.lastMods = null;
  D.unified = buildUnifiedMods();
  rerender();
  modsChanged();
}
/** 重新读取之前先留一份：读完之前界面按原来的显示，列表和数量不会闪一下空白 */
const keepMods = () => { D.lastMods = { main: D.mods.main || D.lastMods?.main, headless: D.mods.headless || D.lastMods?.headless }; };
/** 某一端现在该显示的模组：正在重新读取时是上一次的结果。只用来显示，判断能不能操作要用 D.mods */
const modsAt = which => D.mods[which] || ((which === 'main' ? hasMain() : hasFika()) && D.lastMods?.[which]) || null;
/** 模组有变化：清缓存后重新读取两端模组和压缩包安装状态 */
async function refreshMods() {
  keepMods();
  D.mods = { main: null, headless: null };
  await Promise.allSettled([loadArchives(), loadAllMods()]);
  D.unified = buildUnifiedMods();
  rerender();
}

// ---------------- 压缩包 ----------------
async function loadArchives() {
  try {
    const r = await api('/api/archives');
    if (D.state && typeof r.exists === 'boolean') D.state.archiveDirExists = r.exists;
    for (const old of D.archives) {
      const next = r.files.find(f => f.name === old.name);
      if (!next || next.size !== old.size || next.mtime !== old.mtime) delete D.analysis[old.name];
    }
    D.archives = r.files || [];
    for (const f of D.archives) if (f.cached) D.analysis[f.name] = f.cached;
    const items = D.archives.filter(f => D.analysis[f.name]?.analysis).map(f => {
      const a = D.analysis[f.name];
      const rootKeys = [...new Set(Object.values(a.installed || {}).flatMap(st => Object.keys(st.root || {})))];
      return { name: f.name, analysis: { ...a.analysis, rootKeys } };
    });
    if (items.length) {
      const s = await post('/api/archives/status', { items });
      for (const [name, installed] of Object.entries(s.statuses || {})) if (D.analysis[name]?.analysis) D.analysis[name].installed = installed;
    }
    D.archErr = '';
  } catch (e) {
    D.archErr = e.message;
    log('读取压缩包列表失败：' + e.message, 'err');
  }
  D.unified = buildUnifiedMods();
  rerender();
}
async function analyzeOne(name, enrich = false) {
  try { D.analysis[name] = await post('/api/archives/analyze', { name, enrich }); }
  catch (e) { D.analysis[name] = 'error'; log(`分析失败（${name}）：${e.message}`, 'err', { quiet: true }); }
}
// 在模组页时自动逐个分析还没分析过的压缩包（跳过超过 300 MB 的）
let autoAnalyzing = false;
async function autoAnalyzeAll() {
  if (autoAnalyzing) return;
  autoAnalyzing = true;
  try {
    // 每次从当前列表里取下一个：分析期间换了压缩包目录，就接着分析新目录里的
    const tried = new Set();
    while (U.page === 'mods') {
      const f = D.archives.find(x => !tried.has(x.name) && !D.analysis[x.name] && x.size <= 300 * 1048576);
      if (!f) break;
      tried.add(f.name);
      MODS_UI.analyzing = f.name; rerender('mods');
      await analyzeOne(f.name);
      D.unified = buildUnifiedMods(); rerender('mods');
    }
  } finally { autoAnalyzing = false; MODS_UI.analyzing = ''; rerender('mods'); }
}
const MODS_UI = {};
/** 安装状态：按所选目标汇总 */
function archiveInstallState(rec, targets = selectedTargets()) {
  if (!rec?.installed || !targets.length || targets.some(t => !rec.installed[t])) return 'unknown';
  const values = targets.flatMap(t => Object.values(rec.installed[t]).flatMap(Object.values));
  return !values.length ? 'unknown' : values.every(Boolean) ? 'installed' : values.some(Boolean) ? 'partial' : 'absent';
}

// ---------------- 合并模组列表：已下载的压缩包 + 两端已安装的组件 ----------------
const SLOTS = ['main-server', 'main-client', 'headless-server', 'headless-client'];
const normModKey = s => String(s || '').toLowerCase().replace(/\.(dll|disabled)$/g, '').replace(/[^a-z0-9\u4e00-\u9fff]/g, '');
const buildUnifiedMods = () => titled(mergeMods());
function mergeMods() {
  const pool = [];
  for (const which of ['main', 'headless']) {
    const mc = modsAt(which);
    if (!mc) continue;
    for (const m of mc.server || []) pool.push({ slot: `${which}-server`, which, side: 'server', mod: m, claimed: false });
    for (const m of mc.client || []) pool.push({ slot: `${which}-client`, which, side: 'client', mod: m, claimed: false });
  }
  const emptySlots = () => Object.fromEntries(SLOTS.map(s => [s, { installed: [], installable: false, installSource: null, copyFrom: null, copyKey: '', copyComponent: '', applicable: false }]));
  const manifests = which => modsAt(which)?.manifests || [];
  const items = [];
  // 1. 已下载的压缩包，归并能对上的已安装组件
  for (const f of D.archives) {
    const rec = D.analysis[f.name];
    const analyzed = !!(rec && rec !== 'error' && rec.analysis);
    const an = analyzed ? rec.analysis : null, fg = analyzed ? rec.forge : null;
    const sKeys = new Set((an?.serverKeys || []).map(normModKey).filter(Boolean));
    const cKeys = new Set([...(an?.clientKeys || []), ...(an?.patcherKeys || [])].map(normModKey).filter(Boolean));
    const hasServer = !analyzed || an.serverKeys.length > 0 || (an.parts || []).some(p => p.relBase?.includes('<服务端目录>'));
    const hasClient = analyzed ? (an.clientKeys.length > 0 || an.patcherKeys.length > 0 || (an.parts || []).some(p => !String(p.relBase || '').includes('<服务端目录>'))) : true;
    const slots = emptySlots();
    for (const p of pool) {
      if (p.claimed || p.mod.core) continue;
      const nk = normModKey(p.mod.key);
      if ((p.mod.archive && p.mod.archive === f.name) || (p.side === 'server' ? sKeys.has(nk) : cKeys.has(nk))) { p.claimed = true; slots[p.slot].installed.push(p.mod); }
    }
    const any = SLOTS.flatMap(s => slots[s].installed)[0] || null;
    const name = fg?.name || an?.name || any?.name || f.name.replace(/\.(tar\.gz|zip|7z|rar|tgz|tar)$/i, '');
    items.push({ id: 'arc:' + f.name, name, version: an?.version || any?.version || '', author: an?.author || any?.author || '',
      compatLabel: an?.compat?.label || any?.compat || '', compatRange: an?.compat || any?.compatRange || null,
      risky: HEADLESS_BAD.some(re => re.test(f.name) || re.test(name)),
      archive: { name: f.name, size: f.size, analyzed, error: rec === 'error', analysis: an, forge: fg, hasServer, hasClient }, slots });
  }
  // 2. 其余已安装、没对上本地压缩包的（按来源压缩包名或规范化键合并）
  const groups = new Map();
  for (const p of pool) {
    if (p.claimed) continue;
    const g = p.mod.core
      ? `core:${p.mod.component}:${normModKey(p.mod.key) || p.mod.key.toLowerCase()}`
      : p.mod.archive ? 'm_arc:' + p.mod.archive.toLowerCase() : 'm_key:' + (normModKey(p.mod.key) || p.mod.key.toLowerCase());
    if (!groups.has(g)) groups.set(g, []);
    groups.get(g).push(p);
  }
  for (const [g, list] of groups) {
    const slots = emptySlots();
    for (const p of list) slots[p.slot].installed.push(p.mod);
    const primary = list.find(p => p.mod.nameSource === 'package')?.mod || list.find(p => p.mod.nameSource === 'log')?.mod || list[0].mod;
    const name = primary.name || primary.key;
    items.push({ id: g, name, version: list.find(p => p.mod.version)?.mod.version || '', author: list.find(p => p.mod.author)?.mod.author || '',
      compatLabel: list.find(p => p.mod.compat)?.mod.compat || '', compatRange: list.find(p => p.mod.compatRange)?.mod.compatRange || null,
      risky: HEADLESS_BAD.some(re => re.test(name) || re.test(primary.key)), archive: null, slots });
  }
  // 3. 每个槽位：可安装来源（压缩包 / 从另一端复制）
  for (const it of items) {
    for (const slotKey of SLOTS) {
      const [which, side] = slotKey.split('-');
      const slot = it.slots[slotKey], other = it.slots[`${which === 'main' ? 'headless' : 'main'}-${side}`];
      const hasProject = which === 'main' ? hasMain() : hasFika();
      if (slot.installed.length) { slot.applicable = true; continue; }
      const arcSupports = it.archive && !it.archive.error && (side === 'server' ? it.archive.hasServer : it.archive.hasClient);
      const canCopy = other.installed.length > 0 && !other.installed.every(m => m.protected);
      slot.applicable = !!(arcSupports || canCopy);
      if (hasProject && arcSupports) { slot.installable = true; slot.installSource = 'archive'; }
      else if (hasProject && canCopy) {
        const src = other.installed.find(m => !m.protected) || other.installed[0];
        Object.assign(slot, { installable: true, installSource: 'copy', copyFrom: which === 'main' ? 'headless' : 'main', copyKey: src.key, copyComponent: src.component || side });
      }
    }
    const parts = SLOTS.flatMap(s => it.slots[s].installed);
    it.anyInstalled = parts.length > 0;
    it.core = parts.some(m => m.core);
    it.protected = parts.some(m => m.protected || m.core);
    it.isFikaServer = parts.some(m => m.isFikaServer);
    it.replacedBy = ['main', 'headless'].flatMap(end => endParts(it, end).flatMap(p => (p.mod.replacedBy || []).map(r => ({ ...r, end, component: p.mod.component, key: p.mod.key }))));
    it.replacesCore = [...new Set(parts.flatMap(m => m.replacesCore || []))];
    if (it.core && !it.author) it.author = 'SPT 核心';
    it.managed = parts.some(m => m.managed);
    it.installedAt = parts.map(m => m.installedAt).filter(Boolean).sort().at(-1) || '';
    // Forge 上的对应模组：压缩包匹配结果，或安装清单里记下的 forgeId。关联到 GitHub 项目的不算
    const arcs = new Set([it.archive?.name, ...parts.map(m => m.archive)].filter(Boolean));
    const mf = ['main', 'headless'].flatMap(manifests).find(x => x.forgeId && arcs.has(x.archive));
    // 确认过的来源：可以检查更新。只按名称匹配到的不算
    it.links = [...new Map(parts.filter(m => m.link).map(m => [String(m.link.id), m.link])).values()];
    it.link = it.links[0] || null;
    if (!it.version && it.link && it.link.version !== '?') it.version = it.link.version;
    const gh = !!it.link && isGh(it.link.id);
    it.forgeId = gh ? null : it.link?.id || it.archive?.forge?.id || mf?.forgeId || null;
    it.forgeName = gh ? '' : it.link?.name || it.archive?.forge?.name || mf?.forgeName || '';
    // 来源可靠的编号：名称完全一致、手动关联，或从 Forge 下载时记下的；按名称猜的不算，不能拿来认模组
    it.forgeSure = gh ? null : it.link?.id || (['exact', 'manual'].includes(it.archive?.forge?.confidence) ? it.archive.forge.id
      : ['main', 'headless'].flatMap(manifests).find(x => x.forgeId && x.forgeVersion && (it.archive ? x.archive === it.archive.name : arcs.has(x.archive)))?.forgeId || null);
  }
  return items;
}
/**
 * 定下显示的名称并排序。rawName 是模组自己的名称，拿来认模组、查资料；name 只用来显示。
 * 先用用户改过的（title），再用 Forge 上的名称，都没有才用模组自己的。Forge 上一个模组在这里分成几项时分不清谁是谁，仍用各自的名称
 */
function titled(items) {
  const same = new Map(), map = matchEntries(items);
  for (const it of items) { it.rawName ??= it.name; if (it.forgeSure && it.anyInstalled) same.set(String(it.forgeSure), (same.get(String(it.forgeSure)) || 0) + 1); }
  for (const it of items) {
    const sure = it.forgeSure && it.forgeName && String(it.forgeSure) === String(it.forgeId) && same.get(String(it.forgeSure)) === 1;
    it.title = map.get(it.id)?.title || '';
    it.plainName = sure && !it.core ? it.forgeName : it.rawName;
    it.name = it.title || it.plainName;
  }
  return [...items].sort((a, b) => a.anyInstalled !== b.anyInstalled ? (a.anyInstalled ? -1 : 1) : a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
}
/** 某个模组在某一端的组件：[{ part(服务端/客户端), mod }] */
const endParts = (it, end) => ['server', 'client'].flatMap(side => it.slots[`${end}-${side}`].installed.map(mod => ({ side: mod.component || side, mod })));
/** 一端的开关状态：true / false / mixed / null(没装) */
function endState(it, end) {
  const ps = endParts(it, end);
  if (!ps.length) return null;
  const on = ps.filter(p => p.mod.enabled).length;
  return on === ps.length ? 'true' : on ? 'mixed' : 'false';
}
/** 兼容级别：按已安装端（没装时按主端）判断，取最严重的 */
function itemLevel(it) {
  const c = modCompatOf(it);
  if (!c) return null;
  const ends = ['main', 'headless'].filter(e => endParts(it, e).length);
  const rank = { other: 3, series: 2, exact: 1 };
  let worst = null;
  for (const e of ends.length ? ends : ['main']) { const lv = compatLevel(c, targetFamily(e)); if (lv && (!worst || rank[lv] > rank[worst])) worst = lv; }
  return worst;
}
