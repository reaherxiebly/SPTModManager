// Uses the shared API, state and navigation from index.html.
let setupPlan = null, setupBusy = false, languagePlan = null, languageData = null, languageFileName = '';
const post = (url, body) => api(url, { method: 'POST', body: JSON.stringify(body) });
async function watchJob(id, progress = '#setupProgress') {
  for (;;) {
    const j = await api('/api/jobs?id=' + encodeURIComponent(id));
    const el = $(progress);
    if (el) { el.textContent = j.logs.join('\n'); el.scrollTop = el.scrollHeight; }
    if (j.status === 'error') throw new Error(j.error);
    if (j.status === 'done') return j.result;
    await new Promise(r => setTimeout(r, 900));
  }
}

// ---------------- 安装 SPT：① 前置要求（运行库）→ ② 安装方式（官方安装器 / 手动 / 已有目录）----------------
function setupButtons() {
  $('#setupCheck').disabled = setupBusy;
  $('#setupInstall').disabled = setupBusy || !setupPlan;
  $('#setupDiscard').disabled = setupBusy || !setupPlan;
  $('#setupAutoInstall').disabled = $('#setupDownload').disabled = setupBusy || !$('#setupRelease').value;
  $('#setupRelease').disabled = $('#setupReleaseRefresh').disabled = $('#setupReleaseSource').disabled = setupBusy;
  $('#setupRunInstaller').disabled = $('#setupDlInstaller').disabled = setupBusy;
  for (const id of ['setupSource', 'setupSpt', 'setupTarget']) $('#' + id).disabled = setupBusy;
  document.querySelectorAll('[data-browse^="setup"], [data-local-file], [data-install-runtime]').forEach(b => b.disabled = setupBusy);
}
async function discardSetup() {
  if (setupPlan) await post('/api/spt/discard', { token: setupPlan.token });
  setupPlan = null; $('#setupPreview').textContent = ''; setupButtons();
}
['setupSource', 'setupSpt', 'setupTarget'].forEach(id => $('#' + id).addEventListener('input', () => { discardSetup().catch(e => log(e.message, 'err')); }));
$('#setupDiscard').addEventListener('click', () => discardSetup().catch(e => log(e.message, 'err')));
$('#setupCheck').addEventListener('click', async () => {
  if (setupBusy) return;
  setupBusy = true; setupButtons();
  try {
    await discardSetup();
    const j = await post('/api/spt/prepare', { sourcePath: $('#setupSource').value.trim(), sptPath: $('#setupSpt').value.trim(), targetPath: $('#setupTarget').value.trim() });
    setupPlan = await watchJob(j.jobId);
    $('#setupPreview').textContent = '目标：' + setupPlan.target + ' · ' + setupPlan.files + ' 个文件 · ' + fmtSize(setupPlan.bytes) + ' · SPT ' + setupPlan.sptVersion + (setupPlan.freeBytes === null ? ' · 未能读取剩余空间，请自行确认' : ' · 可用 ' + fmtSize(setupPlan.freeBytes)) + '\n' + setupPlan.notes.join('\n');
  } catch (e) { $('#setupProgress').textContent += '\n' + e.message; log('安装检查失败: ' + e.message, 'err'); }
  finally { setupBusy = false; setupButtons(); }
});
$('#setupInstall').addEventListener('click', async () => {
  if (!setupPlan || setupBusy) return;
  setupBusy = true; setupButtons();
  try {
    const j = await post('/api/spt/install', { token: setupPlan.token });
    const r = await watchJob(j.jobId); setupPlan = null;
    $('#setupPreview').textContent = '已安装到 ' + r.target + '，前往「概览 / 启动」开始游戏。';
    await loadState(); log('SPT 文件安装完成，已设为主端', 'ok');
  } catch (e) { log('SPT 安装失败: ' + e.message, 'err'); $('#setupProgress').textContent += '\n' + e.message; setupPlan = null; }
  finally { setupBusy = false; setupButtons(); }
});
document.querySelectorAll('[data-local-file]').forEach(b => b.addEventListener('click', async () => {
  try {
    const r = await post('/api/pick-archive', {});
    if (r.path) { $('#' + b.dataset.localFile).value = r.path; await discardSetup(); }
  } catch (e) { log(e.message, 'err'); }
}));

let setupReleases = [], setupReleaseLoading = false, setupRuntimes = null, setupWarning = '', setupRuntimeLoading = '';
let setupSources = {}, setupRuntimeMin = '';
function renderSetupRuntimes(rt) {
  const box = $('#setupRuntimesBox');
  if (!box) return;
  if (!rt) { box.innerHTML = ''; return; }
  const rows = [
    { kind: 'desktop', info: rt.desktop },
    { kind: 'aspnetcore', info: rt.aspnetcore },
  ];
  // 最低版本优先用所选 SPT 版本自带的（官方清单 / 发布说明），否则用内置表
  const min = (setupRuntimeMin && setupRuntimeMin.startsWith(rt.channel + '.') ? setupRuntimeMin : '') || RUNTIME_MIN[rt.channel] || '';
  box.innerHTML = rows.map(x => {
    const installed = !!x.info?.installed;
    const tooOld = installed && min && versionLess(x.info.version, min);
    const ok = installed && !tooOld;
    const badge = ok
      ? `<span class="badge on">已安装 ${esc(x.info.version)}</span>`
      : tooOld ? `<span class="badge warn">版本过低 ${esc(x.info.version)}</span>` : '<span class="badge warn">未安装</span>';
    const btnText = ok ? '重新下载安装' : tooOld ? '一键升级' : '一键下载并安装';
    const btnCls = ok ? 'small' : 'small primary';
    return `<div class="prep-row">
      <div class="prep-row-info">
        <div class="prep-row-title">${esc(x.info?.name || x.kind)} ${badge}</div>
        <div class="prep-row-desc">SPT 服务端与启动器必需的运行库${min ? `，需要 ${esc(min)} 或更高` : `（.NET ${esc(rt.channel)}）`}。从 Microsoft 官方直链下载，带 SHA-512 校验，安装时需要管理员权限。</div>
      </div>
      <div class="prep-row-actions">
        <button class="${btnCls}" data-install-runtime="${x.kind}" data-channel="${esc(rt.channel)}">${btnText}</button>
      </div>
    </div>`;
  }).join('');
  setupButtons();
}

async function refreshSetupRuntimes(channel) {
  const ch = channel || '10.0';
  if (setupRuntimeLoading === ch) return;
  setupRuntimeLoading = ch;
  try {
    const rt = await api('/api/prep/runtimes?channel=' + encodeURIComponent(ch));
    if (setupRuntimeLoading !== ch) return; // 期间又切换了目标版本
    setupRuntimes = rt;
    renderSetupRuntimes(setupRuntimes);
  } catch { /* ignore */ }
  finally { if (setupRuntimeLoading === ch) setupRuntimeLoading = ''; }
}

// 各版本前置对照表（2026-12-01 核对）：客户端构建号、运行库最低版本与服务端目录取自官方安装器的版本清单
// patcher.sp-tushonka.com/release.json，Fika 版本取自 project-fika 发布页；详见 docs/FEATURES.md「各版本前置要求」
// 5.0 尚未发布（2026-12-13 核对）：只有 Bleeding Edge（BE）测试构建，在官方 Discord 的 #be-testing 频道分发，
// 不提供安装器和降级补丁；直接使用当前正式服 EFT 客户端（IL2CPP，每个 BE 包对应一个正式服构建号），
// 客户端加载器为 BepInEx 6（IL2CPP），SPT 插件目录改名为 BepInEx\plugins\sptushonka。
// 官方安装器清单、GitHub 发布页与 Forge 都还没有 5.0；Fika 只有 dev-5.0 开发分支，没有正式版
const SPT_REQUIREMENTS = [
  { family: '5.0.x', test: true, eft: '当前正式服客户端（不降级；每个测试包对应一个正式服构建号，正式服更新后旧包失效）', runtime: '.NET 10（正式要求以发布说明为准）', fika: '暂无官方版本（仅有开发分支）', note: '仅限测试者，官方不提供支持：只在官方 Discord 的 #be-testing 频道分发，没有安装器；4.x 存档与模组不保证可用。客户端改用 BepInEx 6，SPT 插件目录为 BepInEx\\plugins\\sptushonka' },
  { family: '4.1.x', eft: '0.16.9.5.40743（4.1.6）', runtime: '.NET 10 Desktop Runtime + ASP.NET Core 10 Runtime，均需 10.0.9 或更高', fika: 'Fika 2.4.x，Headless 1.5.x', note: '当前正式版本；服务端在 SPT_Runtime 文件夹' },
  { family: '4.0.x', eft: '0.16.9.0.40087（4.0.14）', runtime: '.NET 9 Desktop Runtime + ASP.NET Core 9 Runtime，均需 9.0.10 或更高', fika: 'Fika 2.0 – 2.3.x', note: '服务端在 SPT 文件夹' },
  { family: '3.11.x', eft: '0.16.1.3.35392（3.11.5）', runtime: '.NET 8 Runtime（8.0.0 或更高）', fika: 'Fika 插件 1.2.x', note: '旧版（Legacy）；服务端在游戏根目录，本管理器面向 SPT 4.x' },
  { family: '3.10.x', eft: '0.15.5.1.33420（3.10.6）', runtime: '.NET 8 Runtime（8.0.0 或更高）', fika: 'Fika 插件 1.0.x', note: '旧版（Legacy）' },
  { family: '3.9.x', eft: '0.14.9.1.30626（3.9.9）', runtime: '.NET 8 Runtime（8.0.0 或更高）', fika: '未核实', note: '旧版（Legacy）' },
];
// 官方版本清单要求的运行库最低补丁版本（同一大版本内不低于此版本）
const RUNTIME_MIN = { '10.0': '10.0.9', '9.0': '9.0.10' };
const versionLess = (a, b) => {
  const x = String(a || '').split('.').map(n => parseInt(n, 10) || 0), y = String(b || '').split('.').map(n => parseInt(n, 10) || 0);
  for (let i = 0; i < 3; i++) if ((x[i] || 0) !== (y[i] || 0)) return (x[i] || 0) < (y[i] || 0);
  return false;
};
function renderSetupReqTable(highlight) {
  const body = $('#setupReqTable');
  if (!body) return;
  body.innerHTML = SPT_REQUIREMENTS.map(r => `<tr${r.family === highlight ? ' class="is-current"' : ''}>
    <td><b>SPT ${esc(r.family)}</b>${r.test ? ' <span class="badge test">测试版</span>' : ''}${r.family === highlight ? ' <span class="badge on">当前</span>' : ''}</td>
    <td>${esc(r.eft)}</td><td>${esc(r.runtime)}</td><td>${esc(r.fika)}</td><td>${esc(r.note)}</td>
  </tr>`).join('');
}

const setupMethod = () => document.querySelector('[data-tabs="setupMethod"] [data-tab].active')?.dataset.tab || 'installer';
// 与后端 runtime_channel_for 的兜底一致：4.0.x 用 .NET 9，其余（4.1、开发中的 5.0）用 .NET 10
const runtimeChannelOf = version => /^4\.0\./.test(version || '') ? '9.0' : '10.0';
const sptFamilyOf = version => { const m = /^(\d+)\.(\d+)\./.exec(version || ''); return m ? `${m[1]}.${m[2]}.x` : ''; };
// 官方清单只给客户端构建号（如 40087），GitHub 发布说明给完整版本号
const eftLabel = v => /\./.test(v || '') ? 'EFT ' + v : 'EFT 构建 ' + v;

// ---- 版本来源：官方安装器清单（每个系列的最新稳定版，含 4.0.14）/ GitHub 发布页（4.1 各补丁版本与预发布）/ 测试版 ----
const SOURCE_LABEL = { official: '官方安装器清单', github: 'GitHub 发布页', builtin: '内置离线记录' };
const SOURCE_OPTION = { all: '全部来源', official: '官方安装器清单', github: 'GitHub 发布页', test: '测试版' };
const releaseSource = () => $('#setupReleaseSource')?.value || 'all';
function releasesForSource(src = releaseSource()) {
  if (src === 'all') return setupReleases;
  if (src === 'test') return setupReleases.filter(r => r.channel === 'test');
  // 离线时只有内置记录，任一来源都显示它们
  return setupReleases.filter(r => (r.origins || []).includes(src) || (r.origins || []).includes('builtin'));
}
function renderSourceOptions() {
  const sel = $('#setupReleaseSource');
  if (!sel) return;
  for (const o of sel.options) o.textContent = `${SOURCE_OPTION[o.value] || o.value}（${releasesForSource(o.value).length}）`;
}
function renderReleaseOptions() {
  const sel = $('#setupRelease'), previous = sel.value;
  const list = releasesForSource();
  sel.innerHTML = list.length
    ? list.map(x => `<option value="${esc(x.version)}">SPT ${esc(x.version)}${x.gameVersion ? '（' + esc(eftLabel(x.gameVersion)) + '）' : ''}${x.channel === 'test' ? ' · 测试版' : ''}</option>`).join('')
    : '<option value="">该来源暂无可下载的版本</option>';
  if (list.some(x => x.version === previous)) sel.value = previous;
  renderSourceOptions();
  renderSptRelease();
}
const newestStableRelease = () => setupReleases.find(r => r.channel !== 'test') || setupReleases[0];

/** ① 前置要求按哪个 SPT 版本检查：手动安装看所选版本，官方安装器看最新正式版，已有目录看主端探测到的版本 */
function setupTargetVersion() {
  const method = setupMethod();
  if (method === 'existing') {
    const v = state?.main?.detected?.sptVersion || '';
    const rel = setupReleases.find(x => x.version === v);
    // 运行库最低版本按系列取（同系列的发布要求相同）
    const sameSeries = rel || setupReleases.find(x => sptFamilyOf(x.version) === sptFamilyOf(v) && x.runtimeMin);
    return v ? { version: v, gameVersion: rel?.gameVersion || '', channel: rel?.runtimeChannel || runtimeChannelOf(v), runtimeMin: sameSeries?.runtimeMin || '', source: '主端' } : null;
  }
  const rel = method === 'manual'
    ? (setupReleases.find(x => x.version === $('#setupRelease').value) || newestStableRelease())
    : newestStableRelease();
  return rel ? { version: rel.version, gameVersion: rel.gameVersion || '', channel: rel.runtimeChannel || runtimeChannelOf(rel.version), runtimeMin: rel.runtimeMin || '', source: method === 'installer' ? '最新正式版' : '所选版本' } : null;
}
function syncSetupRequirements() {
  const t = setupTargetVersion();
  const el = $('#setupReqFor');
  if (t) el.textContent = `按${t.source} SPT ${t.version}${t.gameVersion ? '（' + eftLabel(t.gameVersion) + '）' : ''}检查`;
  else el.textContent = setupReleaseLoading ? '正在读取官方版本…' : (setupMethod() === 'existing' ? '选择 SPT 目录后按其版本检查' : '');
  const ch = t?.channel || '10.0';
  setupRuntimeMin = t?.runtimeMin || '';
  if (!setupRuntimes || setupRuntimes.channel !== ch) refreshSetupRuntimes(ch);
  else renderSetupRuntimes(setupRuntimes);
  renderSetupReqTable(sptFamilyOf(t?.version));
}
/** ② 卡片右上角显示当前主端，已装好的用户一眼就能确认（loadState 后调用） */
function renderSetupState() {
  const el = $('#setupMainState');
  if (!el) return;
  const d = state?.main?.detected;
  el.innerHTML = state?.mainPath
    ? `<span class="badge on">已设置主端</span> <span class="mono" title="${esc(state.mainPath)}">${esc(state.mainPath)}</span>${d?.sptVersion ? ` · SPT ${esc(d.sptVersion)}` : ''}${d ? ' ' + buildTypeBadge(d) : ''}`
    : '还没有设置主端目录';
  syncSetupRequirements();
}
window.renderSetupState = renderSetupState;
$('[data-tabs="setupMethod"]').addEventListener('tabchange', syncSetupRequirements);

function renderSptRelease() {
  const r = setupReleases.find(x => x.version === $('#setupRelease').value);
  const notesBtn = $('#setupReleaseNotesBtn'), notesBox = $('#setupReleaseNotes');
  if (!r) {
    // 测试版（如 5.0）不在官方安装器清单和 GitHub 发布页提供：说明去哪里获取、怎么安装
    $('#setupReleaseInfo').innerHTML = releaseSource() === 'test' && setupReleases.length
      ? '目前没有公开发布的测试版。SPT 5.0 仅有 Bleeding Edge 测试构建，只在官方 Discord 的 #be-testing 频道向测试者分发，官方不提供支持；它直接使用当前正式服 EFT 客户端，不走降级流程。按测试版说明装好后，在「已装好 SPT」中指定目录即可管理模组。'
      : setupReleases.length ? '这个来源没有可下载的版本，可以切换「版本来源」。' : '未找到官方下载信息，请点击「刷新版本列表」，或改用「使用本地 SPT 包」。';
    notesBtn.hidden = true; notesBox.hidden = true;
    syncSetupRequirements();
    setupButtons();
    return;
  }
  const bits = [
    'SPT ' + r.version,
    r.gameVersion ? eftLabel(r.gameVersion) : '',
    r.bytes ? fmtSize(r.bytes) : '',
    r.checkedAt ? '发布于 ' + r.checkedAt : '',
    r.runtimeMin ? '.NET ' + r.runtimeMin + ' 或更高' : '',
  ].filter(Boolean).join(' · ');
  const origins = (r.origins || []).map(o => SOURCE_LABEL[o] || o).join('、');
  const warnHtml = setupWarning ? `<br><span style="color:var(--warn)">${esc(setupWarning)}</span>` : '';
  const testHtml = r.channel === 'test' ? '<br><span class="badge test">测试版</span> 预发布版本可能不稳定，模组适配情况以测试社区说明为准。' : '';
  $('#setupReleaseInfo').innerHTML = `${esc(bits)}${origins ? '<br>来源：' + esc(origins) : ''}${testHtml}${warnHtml}<br>从官方镜像 / GitHub Release 下载，自动校验完整性；游戏文件的 EFT 版本必须与此一致。`;
  if (r.notes) {
    notesBtn.hidden = false;
    notesBox.textContent = r.notes;
    notesBox.hidden = true;
    notesBtn.textContent = '查看版本说明 ▾';
  } else {
    notesBtn.hidden = true;
    notesBox.hidden = true;
  }
  syncSetupRequirements();
  setupButtons();
}

$('#setupReleaseNotesBtn').addEventListener('click', () => {
  const box = $('#setupReleaseNotes');
  box.hidden = !box.hidden;
  $('#setupReleaseNotesBtn').textContent = box.hidden ? '查看版本说明 ▾' : '收起版本说明 ▴';
});

async function loadSptReleases(force = false) {
  if (setupBusy || setupReleaseLoading) return;
  setupReleaseLoading = true;
  $('#setupReleaseRefresh').disabled = true;
  if (force) $('#setupReleaseInfo').textContent = '正在从官方安装器清单与 GitHub 发布页获取最新版本列表…';
  try {
    const r = await api('/api/spt/releases' + (force ? '?refresh=1' : ''));
    setupReleases = r.releases || [];
    setupSources = r.sources || {};
    setupWarning = r.warning || '';
    if (r.runtimes) setupRuntimes = r.runtimes;
    renderReleaseOptions();
    if (force) {
      const n = k => setupSources[k]?.count ?? 0;
      log(`已加载 ${setupReleases.length} 个官方 SPT 版本（官方安装器清单 ${n('official')} 个、GitHub 发布页 ${n('github')} 个，同一版本只算一次）`, r.offline || setupWarning ? 'warn' : 'ok');
    }
  } catch (e) { $('#setupReleaseInfo').textContent = e.message; }
  finally { setupReleaseLoading = false; setupButtons(); if (!setupReleases.length) syncSetupRequirements(); }
}
$('#setupReleaseRefresh').addEventListener('click', () => loadSptReleases(true));
$('#setupRelease').addEventListener('change', renderSptRelease);
$('#setupReleaseSource').addEventListener('change', renderReleaseOptions);

async function runRuntimeInstall(kind, channel, progressSel = '#setupProgress') {
  if (setupBusy) return;
  setupBusy = true; setupButtons();
  try {
    $(progressSel).textContent = '正在获取 Microsoft 官方运行库直链并准备下载…';
    if (typeof window.watchDownloads === 'function') window.watchDownloads();
    const job = await post('/api/prep/install-runtime', { channel, kind });
    const res = await watchJob(job.jobId, progressSel);
    if (res.runtimes) {
      setupRuntimes = res.runtimes;
      renderSetupRuntimes(setupRuntimes);
    }
    log(`✔ 运行库 ${kind === 'desktop' ? '.NET Desktop' : 'ASP.NET Core'} v${res.version} 安装完成${res.rebootRequired ? '（建议重启生效）' : ''}`, 'ok');
  } catch (e) {
    $(progressSel).textContent += '\n' + e.message;
    log('运行库安装失败: ' + e.message, 'err');
  } finally {
    setupBusy = false; setupButtons();
  }
}

$('#setupRuntimesBox').addEventListener('click', e => {
  const b = e.target.closest('[data-install-runtime]');
  if (!b) return;
  runRuntimeInstall(b.dataset.installRuntime, b.dataset.channel || '10.0', '#setupReqProgress');
});

async function downloadSpt(install) {
  if (setupBusy) return;
  const sourcePath = $('#setupSource').value.trim(), targetPath = $('#setupTarget').value.trim();
  if (install && (!sourcePath || !targetPath)) { $('#setupProgress').textContent = '请先选择下载好的游戏文件和独立空目标目录。'; return; }
  setupBusy = true; setupButtons();
  try {
    await discardSetup();
    $('#setupProgress').textContent = '正在准备 SPT 下载…（进度也会显示在右下角下载面板）';
    if (typeof window.watchDownloads === 'function') window.watchDownloads();
    const job = await post(install ? '/api/spt/auto-install' : '/api/spt/download', { version: $('#setupRelease').value, sourcePath, targetPath });
    const result = await watchJob(job.jobId);
    if (install) {
      $('#setupPreview').textContent = 'SPT 已安装到 ' + result.target + '，已设为主端。前往「概览 / 启动」开始游戏。';
      await loadState(); log('SPT 下载与安装完成', 'ok');
    } else {
      $('#setupSpt').value = result.path;
      $('#setupPreview').textContent = '已下载并校验：' + result.path + '。下方可以直接检查预览并安装。';
      log('SPT 发布包已下载：' + result.path, 'ok');
    }
  } catch (e) { $('#setupProgress').textContent += '\n' + e.message; log(e.message, 'err'); }
  finally { setupBusy = false; setupButtons(); }
}
$('#setupDownload').addEventListener('click', () => downloadSpt(false));
$('#setupAutoInstall').addEventListener('click', () => downloadSpt(true));

// 官方指南要求安装器留在下载目录、不要放进游戏目录，安装位置在安装器里选择；所以固定下载到管理器的工具目录
async function downloadSptInstaller(launch) {
  if (setupBusy) return;
  setupBusy = true; setupButtons();
  $('#setupPreview').textContent = '正在下载官方 SPTInstaller.exe…（进度见右下角下载面板）';
  try {
    if (typeof window.watchDownloads === 'function') window.watchDownloads();
    const job = await post('/api/prep/install-item', { id: 'spt-installer', targetDir: '', launch, install: false });
    const r = await watchJob(job.jobId, '#setupProgress');
    $('#setupPreview').textContent = (launch ? '已下载并启动官方安装器：' : '已下载到：') + r.path + (r.version ? '（' + r.version + '）' : '')
      + (launch ? '\n在安装器里选择新的空文件夹（推荐 C:\\Games\\SPT）完成安装后，点「安装完成后，选择 SPT 目录…」把它设为主端。' : '');
    log((launch ? '已下载并启动官方 SPT 安装器：' : '已下载官方 SPT 安装器：') + r.path, 'ok');
  } catch (e) {
    $('#setupPreview').textContent = '下载官方安装器失败：' + e.message;
    log('下载官方 SPT 安装器失败: ' + e.message, 'err');
  } finally {
    setupBusy = false; setupButtons();
  }
}
$('#setupRunInstaller').addEventListener('click', () => downloadSptInstaller(true));
$('#setupDlInstaller').addEventListener('click', () => downloadSptInstaller(false));

// ---------------- 语言与汉化（直连下载 + 社区文本 + JSON 合并） ----------------
const languageProject = () => $('#languageProject').value;
function clearLanguagePlan() { languagePlan = null; $('#languageApply').disabled = true; $('#languageChanges').textContent = ''; }
$('#languageFiles').addEventListener('change', () => { $('#languagePath').value = $('#languageFiles').value; clearLanguagePlan(); });
$('#languagePath').addEventListener('input', clearLanguagePlan);
$('#languageProject').addEventListener('change', () => { clearLanguagePlan(); $('#languagePath').value = ''; loadLanguage(); });
$('#languageInput').addEventListener('change', async () => {
  clearLanguagePlan(); languageData = null;
  const f = $('#languageInput').files[0]; if (!f) return;
  try {
    if (f.size > 1024 * 1024) throw new Error('单个语言包暂限 1 MB，请拆分大型语言包');
    languageData = JSON.parse((await f.text()).replace(/^\uFEFF/, '')); languageFileName = f.name; $('#languageSource').textContent = f.name;
  } catch (e) { log('语言包读取失败: ' + e.message, 'err'); }
});
async function loadLanguage() {
  loadCommunityLanguage();
  try {
    const p = languageProject();
    const [r, h] = await Promise.all([api('/api/localization/files?project=' + p), api('/api/localization/history?project=' + p)]);
    if (p !== languageProject()) return;
    $('#languageFiles').innerHTML = '<option value="">选择目标语言文件</option>' + r.files.map(f => '<option value="' + esc(f) + '">' + esc(f) + '</option>').join('');
    $('#languageHistory').innerHTML = h.records.length ? h.records.map(x => '<p>' + esc(x.relativePath) + ' · ' + esc(x.source) + ' · ' + esc(x.appliedAt) + ' ' + (x.restoredAt ? '已恢复' : '<button data-restore-language="' + x.id + '">恢复原文</button>') + '</p>').join('') : '此目标暂无汉化记录';
    $('#languageHistory').querySelectorAll('[data-restore-language]').forEach(b => b.addEventListener('click', async () => {
      b.disabled = true;
      try { await post('/api/localization/restore', { project: p, id: b.dataset.restoreLanguage }); await loadLanguage(); log('原文已恢复', 'ok'); }
      catch (e) { log(e.message, 'err'); b.disabled = false; }
    }));
  } catch (e) { $('#languageHistory').textContent = e.message; }
}
$('#languageRefresh').addEventListener('click', loadLanguage);
$('#languagePreview').addEventListener('click', async () => {
  clearLanguagePlan();
  try {
    if (!languageData) throw new Error('请先选择 JSON 语言包');
    const p = languageProject(), relativePath = $('#languagePath').value.trim();
    const r = await post('/api/localization/preview', { project: p, relativePath, translations: languageData, source: languageFileName });
    if (p !== languageProject() || relativePath !== $('#languagePath').value.trim()) return;
    languagePlan = { ...r, project: p }; $('#languageApply').disabled = false;
    $('#languageChanges').innerHTML = '<p>将更新 ' + r.changed + ' 项文本，跳过 ' + r.skipped + ' 项未知键或非文本字段。最多预览 100 项。</p><table><thead><tr><th>键</th><th>原文</th><th>译文</th></tr></thead><tbody>' + r.changes.map(c => '<tr><td>' + esc(c.key) + '</td><td>' + esc(c.before) + '</td><td>' + esc(c.after) + '</td></tr>').join('') + '</tbody></table>';
  } catch (e) { $('#languageChanges').textContent = e.message; }
});
$('#languageApply').addEventListener('click', async () => {
  if (!languagePlan) return;
  $('#languageApply').disabled = true;
  try { await post('/api/localization/apply', { project: languagePlan.project, token: languagePlan.token }); clearLanguagePlan(); await loadLanguage(); log('汉化已应用并保存原文备份', 'ok'); }
  catch (e) { log(e.message, 'err'); $('#languageApply').disabled = false; }
});
// 通过链接安装汉化（官方中文语言库与 SuntionCore 已移到「安装 SPT → 可选组件」）
let langDirectBusy = false;
function setLangDirectBusy(busy) {
  langDirectBusy = busy;
  $('#langUrlInstall').disabled = $('#langUrlDownload').disabled = busy;
}

async function runLanguageUrlDownload(autoInstall) {
  if (langDirectBusy) return;
  const url = $('#langDirectUrl').value.trim();
  if (!url) return log('请先粘贴汉化包或前置模组的下载链接', 'warn');
  setLangDirectBusy(true);
  const project = languageProject();
  $('#langDirectProgress').textContent = '正在解析链接并下载…（进度见右下角下载面板）';
  try {
    if (typeof window.watchDownloads === 'function') window.watchDownloads();
    const job = await post('/api/prep/download-url', { url, mode: 'language', targets: [project], autoInstall });
    const r = await watchJob(job.jobId, '#langDirectProgress');
    if (r.kind === 'text') {
      // 文本包走「导入汉化文本包」流程：切到该标签，预览后由用户确认安装
      $('#communitySource').value = r.path;
      clearCommunityPlan();
      window.uiShell?.selectTab('lang', 'pack');
      log(`✔ 已下载汉化文本包：${r.file}${autoInstall ? '，正在自动预览安装位置…' : ''}`, 'ok');
      if (autoInstall) $('#communityPreview').click();
    } else {
      const doneText = (r.installed || []).length
        ? `已安装到 ${r.installed.map(x => `${x.projectName} (${x.filesWritten} 文件)`).join('、')}`
        : `已保存到压缩包目录：${r.file}`;
      $('#langDirectProgress').textContent = '完成：' + doneText;
      log('✔ ' + doneText, 'ok');
      modsCache = { main: null, headless: null };
      await Promise.all([loadArchives(), renderSummary(), loadLanguage()]);
    }
  } catch (e) {
    $('#langDirectProgress').textContent += '\n' + e.message;
    log('链接下载失败: ' + e.message, 'err');
  } finally { setLangDirectBusy(false); }
}
$('#langUrlInstall').addEventListener('click', () => runLanguageUrlDownload(true));
$('#langUrlDownload').addEventListener('click', () => runLanguageUrlDownload(false));

// ---------------- 社区汉化包导入 ----------------
let communityPlan = null, communityBusy = false, communityRevision = 0;
function clearCommunityPlan() { communityPlan = null; communityRevision++; $('#communityApply').disabled = true; $('#communityChanges').textContent = ''; }
function communityButtons() {
  for (const id of ['communitySource', 'communityPick', 'communityMode', 'communityFolders', 'communityFolder', 'communityPreview', 'languageProject', 'languageRefresh']) $('#' + id).disabled = communityBusy;
  $('[data-browse="communitySource"]').disabled = communityBusy;
  $('#communityApply').disabled = communityBusy || !communityPlan;
  document.querySelectorAll('[data-community-restore]').forEach(b => b.disabled = communityBusy);
}
for (const id of ['communitySource', 'communityFolder']) $('#' + id).addEventListener('input', clearCommunityPlan);
$('#languageProject').addEventListener('change', () => { clearCommunityPlan(); $('#communityFolder').value = ''; });
$('#communityMode').addEventListener('change', () => { clearCommunityPlan(); $('#communityFolderFields').hidden = $('#communityMode').value !== 'folder'; });
$('#communityFolders').addEventListener('change', () => { $('#communityFolder').value = $('#communityFolders').value; clearCommunityPlan(); });
$('#communityPick').addEventListener('click', async () => {
  try {
    const r = await post('/api/pick-archive', { kind: 'language' });
    if (r.path) { $('#communitySource').value = r.path; clearCommunityPlan(); }
  } catch (e) { $('#communityProgress').textContent = e.message; }
});
async function loadCommunityLanguage() {
  const project = languageProject();
  try {
    const [folders, history] = await Promise.all([api('/api/community-language/folders?project=' + project), api('/api/community-language/history?project=' + project)]);
    if (project !== languageProject()) return;
    $('#communityFolders').innerHTML = '<option value="">' + (folders.targets.length ? '请选择已发现的汉化目录' : '尚未发现汉化目录，请先安装前置') + '</option>' + folders.targets.map(t => '<option value="' + esc(t.path) + '">' + esc(t.label + ' · ' + t.path) + '</option>').join('');
    $('#communityHistory').innerHTML = history.records.length ? history.records.map(r => '<p>' + esc(r.source) + ' · ' + r.files + ' 个文件 · ' + esc(r.appliedAt) + ' ' + (r.restoredAt ? '已撤销' : '<button data-community-restore="' + esc(r.id) + '">撤销此汉化包</button>') + '</p>').join('') : '此目标暂无社区汉化安装记录';
    document.querySelectorAll('[data-community-restore]').forEach(b => b.addEventListener('click', async () => {
      if (communityBusy) return;
      communityBusy = true; communityButtons();
      try { await post('/api/community-language/restore', { project, id: b.dataset.communityRestore }); clearCommunityPlan(); await loadCommunityLanguage(); $('#communityProgress').textContent = '已恢复原文件，并移除该包新增的汉化文件。'; }
      catch (e) { $('#communityProgress').textContent = e.message; }
      finally { communityBusy = false; communityButtons(); }
    }));
    communityButtons();
  } catch (e) { if (project === languageProject()) $('#communityHistory').textContent = e.message; }
}
$('#communityPreview').addEventListener('click', async () => {
  if (communityBusy) return;
  clearCommunityPlan(); communityBusy = true; communityButtons();
  const project = languageProject(), revision = communityRevision;
  try {
    $('#communityProgress').textContent = '正在读取汉化文件…';
    const job = await post('/api/community-language/preview', { project, sourcePath: $('#communitySource').value.trim(), mode: $('#communityMode').value, targetFolder: $('#communityFolder').value.trim() });
    const r = await watchJob(job.jobId, '#communityProgress');
    if (revision !== communityRevision || project !== languageProject()) return;
    communityPlan = { ...r, project };
    $('#communityChanges').innerHTML = '<p>' + esc(r.source) + ' · ' + r.files.length + ' 个文件；目标：' + (project === 'main' ? '主端' : 'Fika / Headless 端') + '</p><table><thead><tr><th>安装到（相对游戏根目录）</th><th>操作</th></tr></thead><tbody>' + r.files.map(f => '<tr><td>' + esc(f.relativePath) + '</td><td>' + esc(f.action) + '</td></tr>').join('') + '</tbody></table>' + (r.ignored.length ? '<p>跳过说明或图片：' + r.ignored.map(esc).join('、') + '</p>' : '');
  } catch (e) { $('#communityProgress').textContent = e.message; }
  finally { communityBusy = false; communityButtons(); }
});
$('#communityApply').addEventListener('click', async () => {
  if (communityBusy || !communityPlan) return;
  communityBusy = true; communityButtons();
  try {
    await post('/api/community-language/apply', { project: communityPlan.project, token: communityPlan.token });
    clearCommunityPlan(); $('#communityProgress').textContent = '汉化已安装，原文件已备份；可在记录中撤销。'; await loadCommunityLanguage();
  } catch (e) { clearCommunityPlan(); $('#communityProgress').textContent = e.message; }
  finally { communityBusy = false; communityButtons(); }
});

// ---------------- 安装 SPT ③ 可选组件（Fika 套件 / SPT 官方工具与核心库）：勾选后统一下载安装 ----------------
// 运行库在 ① 前置要求、官方 SPT 安装器在 ② 安装方式中提供，这里不再重复列出。
let prepCatalogData = null, prepBusy = false;
const PREP_HIDDEN = new Set(['spt-installer']);
const HEADLESS_ONLY = new Set(['fika-headless', 'fika-headless-manager']);
const sideName = p => p === 'main' ? '主端' : 'Fika 端';
function prepSelectedTargets(defaultTarget) {
  const list = [];
  if ($('#prepTgtMain')?.checked && state?.mainPath) list.push('main');
  if ($('#prepTgtHeadless')?.checked && state?.headlessPath) list.push('headless');
  if (!list.length) {
    if (defaultTarget === 'headless' && state?.headlessPath) return ['headless'];
    if (state?.mainPath) return ['main'];
    if (state?.headlessPath) return ['headless'];
  }
  return list;
}
/** Headless 插件与管理器只能装到 Fika / Headless 端，其余组件装到勾选的端 */
function prepTargetsFor(item) {
  if (HEADLESS_ONLY.has(item.id)) return state?.headlessPath ? ['headless'] : [];
  return prepSelectedTargets(item.defaultTarget);
}
function renderPickRow(id, title, badges, desc, extra = '') {
  return `<div class="prep-row">
    <label class="prep-pick"><input type="checkbox" data-prep-pick="${esc(id)}"><span class="prep-row-info"><span class="prep-row-title">${title} ${badges}</span><span class="prep-row-desc">${desc}</span></span></label>
    ${extra ? `<div class="prep-row-actions">${extra}</div>` : ''}
  </div>`;
}
function renderCatalogRow(item) {
  const remote = item.remote;
  const verBadge = remote?.version ? `<span class="badge info">${esc(remote.version)}</span>` : '<span class="badge">离线/待刷新</span>';
  const sizeBadge = remote?.size ? `<span class="mono">${fmtSize(remote.size)}</span>` : '';
  const done = item.localStatus && item.localStatus !== '未下载' && item.localStatus !== '未安装';
  const localBadge = `<span class="badge${done ? ' on' : ''}">${esc(item.localStatus || '未安装')}</span>`;
  const where = HEADLESS_ONLY.has(item.id) ? '只装到 Fika / Headless 端。' : item.kind === 'exe' ? '下载后直接运行。' : '';
  return renderPickRow(item.id, esc(item.name), `${verBadge} ${localBadge} ${sizeBadge}`, `${esc(item.description)}。${where}<span class="mono">${esc(item.repo)}</span>`);
}
function renderPrepCatalog() {
  if (!prepCatalogData) return;
  const checked = new Set([...document.querySelectorAll('[data-prep-pick]:checked')].map(x => x.dataset.prepPick));
  const tw = !!$('#prepZhTw')?.checked;
  const items = (prepCatalogData.items || []).filter(x => !PREP_HIDDEN.has(x.id));
  const headlessHint = state?.headlessPath ? '' : '<div class="prep-hint">还没有设置 Fika / Headless 端。Headless 插件和管理器要装在单独的游戏目录里，可在「设置」中选择，或用「创建 Headless 实例」从主端复制一份。<button type="button" class="link-btn" data-goto="settings">去设置</button></div>';
  $('#prepFikaList').innerHTML = headlessHint + (items.filter(x => x.category === 'fika').map(renderCatalogRow).join('') || '<div class="analysis">暂无可用组件</div>');
  $('#prepCoreList').innerHTML = items.filter(x => x.category !== 'fika').map(renderCatalogRow).join('')
    + renderPickRow('official-zh', 'SPT 官方中文语言库', '<span class="badge info">最新</span>',
      '从官方仓库拉取最新简体中文语言文件写入所选端，替换前自动备份，可在「在线模组库 → 语言与汉化 → 记录与恢复」中撤销。<span class="mono">SP-Tushonka/server-csharp</span>',
      `<label class="chk"><input type="checkbox" id="prepZhTw"${tw ? ' checked' : ''}> 含繁体</label>`);
  document.querySelectorAll('[data-prep-pick]').forEach(x => { x.checked = checked.has(x.dataset.prepPick); });
  setPrepBusy(prepBusy);
}
function updatePrepSelection() {
  const n = document.querySelectorAll('[data-prep-pick]:checked').length;
  $('#prepSelCount').innerHTML = n ? `已选 <b>${n}</b> 个组件` : '勾选需要的组件后统一下载安装';
  $('#prepInstallSel').disabled = $('#prepDownloadSel').disabled = prepBusy || !n;
  $('#setupExtrasCard').classList.toggle('has-selection', n > 0);
}
function setPrepBusy(busy) {
  prepBusy = busy;
  $('#btnPrepRefresh').disabled = busy;
  document.querySelectorAll('#setupExtrasCard [data-prep-pick], #prepZhTw, #prepTgtMain, #prepTgtHeadless').forEach(b => b.disabled = busy);
  updatePrepSelection();
}

async function loadPrepCatalog(refresh = false) {
  if (refresh) $('#prepProgress').textContent = '正在从 GitHub 获取最新工具与套件版本…';
  try {
    prepCatalogData = await api('/api/prep/catalog' + (refresh ? '?refresh=1' : ''));
    renderPrepCatalog();
    if (refresh) $('#prepProgress').textContent = '已刷新 GitHub 最新版本信息。';
  } catch (e) {
    $('#prepFikaList').innerHTML = $('#prepCoreList').innerHTML = `<div class="empty">加载失败：${esc(e.message)}</div>`;
  }
}
window.loadPrepCatalog = loadPrepCatalog;
$('#btnPrepRefresh').addEventListener('click', () => loadPrepCatalog(true));
$('#setupExtrasCard').addEventListener('change', e => { if (e.target.matches('[data-prep-pick]')) updatePrepSelection(); });
$('#prepInstallSel').addEventListener('click', () => runPrepSelection(true));
$('#prepDownloadSel').addEventListener('click', () => runPrepSelection(false));

/** 依次处理勾选的组件：install=true 时下载并安装（安装器类下载后运行），false 时只下载 */
async function runPrepSelection(install) {
  if (prepBusy) return;
  const picks = [...document.querySelectorAll('[data-prep-pick]:checked')].map(x => x.dataset.prepPick);
  if (!picks.length) return;
  const items = prepCatalogData?.items || [];
  const summary = [], succeeded = [];
  setPrepBusy(true);
  if (typeof window.watchDownloads === 'function') window.watchDownloads();
  try {
    for (const id of picks) {
      if (id === 'official-zh') {
        if (!install) { summary.push('· SPT 官方中文语言库：直接写入游戏目录，没有「仅下载」，已跳过'); continue; }
        const targets = prepSelectedTargets('main');
        if (!targets.length) { summary.push('✘ SPT 官方中文语言库：请先在「设置」中选择主端或 Fika 端目录'); continue; }
        try {
          for (const project of targets) {
            $('#prepProgress').textContent = `正在为${sideName(project)}更新 SPT 官方中文语言库…`;
            const job = await post('/api/prep/official-zh', { project, includeTw: !!$('#prepZhTw')?.checked });
            const r = await watchJob(job.jobId, '#prepProgress');
            const msg = `[${sideName(project)}] ${r.upToDate ? 'SPT 官方中文语言库已是最新' : `已更新 ${r.files} 个官方中文语言文件`}`;
            summary.push('✔ ' + msg); log('✔ ' + msg, 'ok');
          }
          succeeded.push(id);
        } catch (err) { summary.push('✘ SPT 官方中文语言库：' + err.message); log('更新官方中文语言库失败: ' + err.message, 'err'); }
        continue;
      }
      const item = items.find(x => x.id === id);
      if (!item) continue;
      const isExe = item.kind === 'exe';
      const targets = !isExe && install ? prepTargetsFor(item) : [];
      if (!isExe && install && !targets.length) {
        summary.push(`✘ ${item.name}：${HEADLESS_ONLY.has(id) ? '需要先在「设置」中选择 Fika / Headless 端目录' : '请先在「设置」中选择目录，并勾选安装到的端'}`);
        continue;
      }
      $('#prepProgress').textContent = `正在处理「${item.name}」…（下载进度见右下角面板）`;
      try {
        const job = await post('/api/prep/install-item', {
          id,
          targets,
          targetDir: (id === 'fika-installer' && state?.headlessPath) ? state.headlessPath : '',
          launch: isExe && install,
          install: !isExe && install,
        });
        const r = await watchJob(job.jobId, '#prepProgress');
        const msg = isExe
          ? `${install ? '已下载并启动' : '已下载'} ${r.name} (${r.version})：${r.path}`
          : install
            ? `已安装 ${r.name} (${r.version}) → ${(r.installed || []).map(x => `${x.projectName} (${x.filesWritten} 文件)`).join('、')}`
            : `已下载 ${r.name} (${r.version})：${r.path}`;
        summary.push('✔ ' + msg); log('✔ ' + msg, 'ok');
        succeeded.push(id);
      } catch (err) {
        summary.push(`✘ ${item.name}：${err.message}`);
        log(`处理 ${item.name} 失败: ${err.message}`, 'err');
      }
    }
  } finally {
    $('#prepProgress').textContent = summary.join('\n');
    document.querySelectorAll('[data-prep-pick]').forEach(x => { if (succeeded.includes(x.dataset.prepPick)) x.checked = false; });
    setPrepBusy(false);
    modsCache = { main: null, headless: null };
    await Promise.all([loadArchives(), renderSummary(), loadPrepCatalog(false)]).catch(() => {});
  }
}

// ---------------- 模组安装页：通过链接下载并安装（GitHub / Forge / 网盘 / 直链） ----------------
let urlInstallBusy = false;
function installPageTargets() {
  const list = [];
  if ($('#tgtMain').checked && state?.mainPath) list.push('main');
  if (state?.headlessPath && $('#tgtHeadless').checked) list.push('headless');
  return list;
}
async function runPrepUrlDownload(autoInstall) {
  if (urlInstallBusy) return;
  const url = $('#prepDirectUrl').value.trim();
  if (!url) return log('请先粘贴 GitHub / Forge / 网盘或直链地址', 'warn');
  const targets = autoInstall ? installPageTargets() : [];
  if (autoInstall && !targets.length) return log('请先在下方「安装到」勾选至少一个已设置目录的端', 'warn');
  urlInstallBusy = true;
  $('#prepUrlInstall').disabled = $('#prepUrlDownload').disabled = true;
  $('#prepUrlProgress').textContent = '正在解析链接并下载…（进度见右下角下载面板）';
  try {
    if (typeof window.watchDownloads === 'function') window.watchDownloads();
    const job = await post('/api/prep/download-url', { url, mode: 'mod', targets, autoInstall });
    const r = await watchJob(job.jobId, '#prepUrlProgress');
    const msg = (r.installed && r.installed.length)
      ? `已下载并安装 ${r.modName || r.file} → ${r.installed.map(x => `${x.projectName} (${x.filesWritten} 文件)`).join('、')}`
      : (r.result?.installed?.length
        ? `已从 Forge 下载并安装 v${r.version} → ${r.result.installed.map(x => `${sideName(x.project)} (${x.filesWritten} 文件)`).join('、')}`
        : `已下载到压缩包目录：${r.file || ''}`);
    $('#prepUrlProgress').textContent = msg + (autoInstall ? '。可到「模组管理」按端启用或禁用。' : '');
    log('✔ ' + msg, 'ok');
    modsCache = { main: null, headless: null };
    await Promise.all([loadArchives(), renderSummary()]);
  } catch (e) {
    $('#prepUrlProgress').textContent += '\n' + e.message;
    log('链接下载失败: ' + e.message, 'err');
  } finally {
    urlInstallBusy = false;
    $('#prepUrlInstall').disabled = $('#prepUrlDownload').disabled = false;
  }
}
$('#prepUrlInstall').addEventListener('click', () => runPrepUrlDownload(true));
$('#prepUrlDownload').addEventListener('click', () => runPrepUrlDownload(false));
$('#prepDirectUrl').addEventListener('keydown', e => { if (e.key === 'Enter') runPrepUrlDownload(true); });

// workflows.js 可能晚于首次 loadState 完成加载：补一次「安装 SPT」页的状态
if (state) renderSetupState();
