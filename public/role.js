'use strict';
/*
 * 服务端和游戏不在同一台电脑上：
 * - 这台电脑只当服务器（srvOnly）：只有一个目录，放在「主端」的位置，界面上叫「服务器」；
 * - 服务端在别的电脑上（farOn）：启动时先连那台，再打开启动器，不启动本机的服务端；
 * - 选目录时认出别的电脑上的共享文件夹。
 */
const FAR = { a: null, st: '', v: '', local: '', why: '', conn: '', live: false, req: 0 };
const ADR = { list: null, busy: false };
bindRoot('FAR', FAR);

// ---------------- 选游戏目录：别的电脑上的共享文件夹不能用 ----------------
/** 和 pickFolder 一样，但选到别的电脑上的文件夹时说明原因，让用户重选。压缩包、旧存档的目录不用它，放在共享文件夹里没关系 */
async function pickGameDir(o) {
  for (;;) {
    const p = await pickFolder(o);
    if (!p) return null;
    let share = '';
    try { share = (await api('/api/check-folder?path=' + encodeURIComponent(p))).share || ''; } catch { /* 查不出来时按本机的处理，保存时后端还会再查一次 */ }
    if (!share) return p;
    log(`选的文件夹在别的电脑上：${share}`, 'warn', { quiet: true });
    if (!await shareDlg(p, share)) return null;
  }
}
/** 返回 true 表示重新选择 */
const shareDlg = (p, share) => new Promise(res => openDlg({
  render: () => `${dlgHead('这个文件夹在别的电脑上')}<div class="db"><div><p class="mono wrap">${esc(p)}</p>${share === p ? '' : `<p class="mono wrap dim">${esc(share)}</p>`}</div>
    <p>从这里启动的话，服务端会在你这台电脑上运行，读写的却是那台电脑上的存档。两边同时开着，存档可能互相覆盖。所以不能把它设为游戏目录。</p>
    <ul class="pan"><li class="opt"><div><b>想管理那台电脑上的模组和服务端</b><small>在那台电脑上安装这个管理器，到「设置 → 目录」里选「只当服务器」，就能在那边启停服务端、管理模组。</small></div></li>${srvOnly() ? '' : `<li class="opt"><div><b>只是想连过去玩</b><small>填服务器的地址就行，不用选它的文件夹。</small></div><button type="button" class="btn sm" data-act="far-from" data-h="${esc(share.split('\\')[2] || '')}">填写地址…</button></li>`}</ul></div>
    <footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x">取消</button><button type="button" class="btn pri" data-act="dlg-ok" data-af>重新选择…</button></span></footer>`,
  onClose: r => res(r === true || r === 'true'),
}));
on('far-from', async el => {
  const host = el.dataset.h;
  while (DLG.length) closeDlg(topDlg(), null);
  if (!farOn() && !await farSet(true)) return;
  if (!farAddr() && host) FAR.a = host;
  go('fika');
});

// ---------------- 这台电脑的用途 ----------------
/** 有程序在运行、模组正在改动时不能换 */
function roleLocked() {
  if (anyRunning() || LN.running) { toast('先停止正在运行的程序，再更改', { k: 'warn', act: '去停止', run: () => go('launch') }); return true; }
  if (UP.run || MODQ.ops.length) { toast('模组正在改动，等它完成再更改', { k: 'warn' }); return true; }
  return false;
}
async function setRole(role, path) {
  const was = D.state?.mainPath || '';
  try { await post('/api/role', { role, path }); }
  catch (e) { log('没有更改这台电脑的用途：' + e.message, 'err'); return false; }
  if (role === 'server' && was && !srvOnly()) store.set('spt-mm.playDir', was);
  // 两边的内容完全不同，读完之前不沿用原来的显示
  Object.assign(FAR, { conn: '', live: false, st: '' }); ADR.list = null; LN.fail = ''; LN.farBad = false; LN.addr = '';
  D.lastMods = null; RC.list = []; RC.st = 'load'; FK.health = null; LT.to = 'main'; LZ.data = {}; LZ.ck.clear();
  // 读目录要一会儿，这期间的定时刷新会用掉一次过渡。读完再要一次，等前一次放完，不把它打断
  soft('page'); await loadState(); arrive(U.page, 'page');
  loadRecords(); loadPrepCatalog(); loadBackups(); if (!farOn()) loadAddresses();
  if (SV.st) loadSaves(true, U.page !== 'save'); // 换了目录，存档要重新认
  return true;
}
/** 选服务器目录，看过里面有什么再设 */
async function srvPick(start) {
  if (roleLocked()) return;
  for (let at = start || ''; ;) {
    const p = await pickGameDir({ title: '选择服务器目录', start: at, hint: '装有 SPT 服务端的那个文件夹' });
    if (!p) return;
    let r;
    try { r = await api('/api/role/inspect?path=' + encodeURIComponent(p)); }
    catch (e) { log('读取目录失败：' + e.message, 'err'); return; }
    const v = await srvDlg(r);
    if (v === 'again') { at = p; continue; }
    if (v !== 'go') return;
    const again = srvOnly();
    if (await setRole('server', r.path)) { log('这台电脑已设为只当服务器：' + r.path, 'ok'); toast(again ? '已更改服务器目录' : '已设为服务器'); go('launch'); }
    return;
  }
}
const srvDlg = r => new Promise(res => openDlg({
  render: () => {
    const legacy = /3\.x/.test(r.problem), row = (icon, name, v, sub = '') => `<li><span class="${icon === 'chk' ? 'ok' : 'dim'}" style="display:grid">${ic(icon)}</span><div><b>${name}</b>${sub ? `<small>${sub}</small>` : ''}</div><span class="num dim">${esc(v || '')}</span></li>`;
    const body = r.problem ? `<div class="note bad" role="alert">${ic('warn')}<div><b>${legacy ? '不支持 SPT 3.x' : '这里没有找到 SPT 服务端'}</b><p>${legacy ? esc(r.problem) : '要选装有 SPT 的那一层文件夹，里面能看到 SPT_Runtime（4.0 是 SPT）。'}</p></div></div>`
      : `<ul class="pan need">${row('chk', 'SPT 服务端', r.sptVersion)}${r.fika != null ? row('chk', 'Fika 服务端', r.fika) : row('info', '没有 Fika 服务端', '', '朋友要连进来，得先装上它。设好以后到「联机」页安装')}${r.headless != null ? row('chk', 'Headless', r.headless, '对局由这台电脑主持，玩家的电脑会轻松一些') : row('info', '没有 Headless', '', '对局由其中一个玩家的电脑主持。以后想装，可以到「联机」页')}</ul>
      <p class="dim">设好以后，启动页只管服务端${r.headless != null ? '和 Headless' : ''}，不会出现启动器和游戏。随时可以在设置里换回来。</p>`;
    return `<header class="dh"><div><h2>这台电脑只当服务器</h2><p class="mono wrap">${esc(r.path)}</p></div><button type="button" class="icb bare" data-act="dlg-x" aria-label="关闭" title="关闭（Esc）">${ic('x')}</button></header><div class="db">${body}</div>
      <footer class="df"><button type="button" class="btn gho" data-act="dlg-ok" data-v="again">换一个目录…</button><span class="end"><button type="button" class="btn" data-act="dlg-x">取消</button><button type="button" class="btn pri" data-act="dlg-ok" data-v="go"${r.problem ? ' disabled' : ' data-af'}>设为服务器</button></span></footer>`;
  },
  onClose: r => res(typeof r === 'string' ? r : null),
}));
/** 换回玩游戏：再选一个主端，服务器目录改作 Fika 端 */
async function srvOff() {
  if (roleLocked()) return;
  if (!await ask({ title: '也在这台电脑上玩游戏？', text: '接下来选一个装有 SPT 的游戏目录当主端。现在的服务器目录会改成 Fika 端，里面的模组和存档都不动。', ok: '选择主端目录…' })) return;
  const p = await pickGameDir({ title: '选择主端目录', start: store.get('spt-mm.playDir', ''), hint: '运行启动器和游戏的目录' });
  if (!p) return;
  const srv = D.state.mainPath;
  if (!await setRole('play', p)) return;
  log(hasFika() ? `主端目录已设为 ${p}，${srv} 改作 Fika 端` : `已换回玩游戏，仍然使用 ${p}`, 'ok');
  toast('已换回玩游戏的界面');
}
on('srv-pick', () => srvPick(hasFika() ? D.state.headlessPath : D.state?.mainPath || ''));
on('srv-off', srvOff);
on('role', el => { if ((el.dataset.v === 'srv') === srvOnly()) return; el.dataset.v === 'srv' ? ACT['srv-pick']() : srvOff(); });

// ---------------- 给朋友的地址 ----------------
async function loadAddresses() {
  if (ADR.busy) return;
  ADR.busy = true;
  try { ADR.list = (await api('/api/server-addresses')).addresses || []; store.set('spt-mm.adrRows', ADR.list.length || 1); }
  catch (e) { ADR.list ||= []; log('读取本机地址失败：' + e.message, 'warn'); }
  finally { ADR.busy = false; }
  rerender('launch', 'fika');
}
on('copy', async el => { try { await navigator.clipboard.writeText(el.dataset.t); toast('地址已复制'); } catch { toast('没有复制成功，请手动选中复制', { k: 'warn' }); } });
const addressPanel = () => `<section aria-labelledby="h-adr" style="margin-bottom:26px"><div class="sec"><h2 id="h-adr">给朋友的地址</h2><span class="dim">在启动器里填这个地址，就能连进来</span></div><div class="pan">${!ADR.list ? Array.from({ length: Math.min(+store.get('spt-mm.adrRows', 1) || 1, 6) }, () => '<div class="opt"><div><b class="dim">正在读取…</b><small>&nbsp;</small></div></div>').join('') : ADR.list.length ? ADR.list.map(x => `<div class="opt" data-key="${esc(x.url)}"><div><b>${esc(x.name)}</b><small>${esc(x.who)}</small></div><span class="mono">${esc(x.url)}</span><button type="button" class="icb" data-act="copy" data-t="${esc(x.url)}" aria-label="复制${esc(x.name)}地址" title="复制${esc(x.name)}地址">${ic('copy')}</button></div>`).join('')
  : '<div class="opt"><div><b>没有找到能用的地址</b><small>先把这台电脑连上网络，再回到这一页</small></div></div>'}</div></section>`;

// ---------------- 服务端在别的电脑上 ----------------
/** 只改远端设置：目录没变，不用重新读模组。上次没连上的提示说的是原来的设置，一并清掉 */
async function saveFar(patch) {
  try { await post('/api/config', patch); D.state = await api('/api/state'); if (LN.farBad) { LN.fail = ''; LN.farBad = false; } if (patch.remoteServer != null) soft('page'); return true; }
  catch (e) { FAR.st = 'bad'; FAR.why = e.message; log('保存失败：' + e.message, 'err', { quiet: true }); return false; }
  finally { rerender(); }
}
async function farSet(on) {
  if (on === farOn() || roleLocked()) return false;
  // 记下用户自己选了「这台电脑」，启动页就不再提议连它
  store.set('spt-mm.farNo', on ? '' : farAddr());
  Object.assign(FAR, { conn: '', live: false, st: '', a: null });
  if (!on) RC.remote = '';
  const patch = { remoteServer: on };
  if (on && !D.state.remoteAddress && RC.remote) patch.remoteAddress = RC.remote;
  if (!await saveFar(patch)) return false;
  log(on ? '启动时改为连接别的电脑上的服务端' : '启动时改回使用这台电脑的服务端', 'ok');
  loadRecords(); if (!on && !ADR.list) loadAddresses();
  if (SV.st) loadSaves(true, U.page !== 'save'); // 自动同步停下或接着做，存档要重新认
  return true;
}
on('far-set', el => farSet(el.dataset.v === 'far'));
on('far-in', () => { FAR.req++; if (FAR.st) { FAR.st = ''; rerender('fika'); } });
/** 离开输入框就保存，不用非得点「测试连接」 */
on('far-save', async () => {
  const a = (FAR.a ?? '').trim();
  if (FAR.a == null || a === (D.state.remoteAddress || '')) return;
  if (await saveFar({ remoteAddress: a })) { if (FAR.a != null && FAR.a.trim() === a) FAR.a = null; FAR.conn = ''; rerender('fika', 'launch'); }
});
on('far-test', async () => {
  const a = (FAR.a ?? D.state.remoteAddress ?? '').trim();
  if (FAR.st === 'busy') return;
  if (!a) { FAR.st = 'empty'; rerender('fika'); $('#far-a')?.focus(); return; }
  const req = ++FAR.req; FAR.st = 'busy'; rerender('fika');
  let r;
  try { r = await post('/api/far/test', { address: a }); }
  catch (e) { if (req === FAR.req) { FAR.st = 'bad'; FAR.why = e.message; rerender('fika'); } return; }
  if (req !== FAR.req) return;
  if (r.address !== D.state.remoteAddress && !await saveFar({ remoteAddress: r.address })) return;
  Object.assign(FAR, { a: null, st: r.state === 'ok' && r.same === false ? 'diff' : r.state, v: r.version, local: r.local, same: r.same });
  log(farSay(r), r.state === 'ok' && r.same !== false ? 'ok' : 'warn'); rerender('fika');
  // 按回车测试时光标还在输入框里，重画不会改它的内容，这里换成整理好的地址
  const el = $('#far-a'); if (el) el.value = r.address;
});
const farSay = r => r.state === 'ok' ? (r.same === false ? `${r.address} 是 SPT ${r.version}，和主端的 ${r.local} 不同` : `已连上 ${r.address}，SPT ${r.version}`) : r.state === 'other' ? `${r.address} 有回应，但不是 SPT 服务端` : `连不上 ${r.address}：没有回应`;
/** 启动前连一下。返回空字符串表示连上了，否则是给用户看的原因 */
async function farConnect() {
  const a = farAddr();
  log(`正在连接 ${a} …`);
  let r;
  try { r = await post('/api/far/test', { address: a }); } catch (e) { r = { state: 'down', address: a, error: e.message }; }
  FAR.conn = r.state === 'ok' ? 'ok' : '';
  log(farSay(r), r.state === 'ok' ? 'ok' : 'err', { quiet: true });
  if (r.state === 'ok' && r.same === false) toast(`服务器是 SPT ${r.version}，这台电脑是 ${r.local}，版本一样才能进游戏`, { k: 'warn' });
  return r.state === 'ok' ? '' : r.state === 'other' ? `${a} 有回应，但不是 SPT 服务端。检查端口有没有填错。` : `${a} 没有回应。确认那台电脑开着、服务端已经启动，并且防火墙放行了这个端口。`;
}
/** 每次轮询后：启动器和游戏都关了就算断开；管理器重开时游戏已经在跑，补查一次 */
function watchFar() {
  if (!farOn() || LN.running) return;
  const live = grp('launcher').running || grp('game').running;
  if (!live && FAR.live) FAR.conn = '';
  if (live && !FAR.conn && farAddr()) {
    FAR.conn = 'wait';
    post('/api/far/test', { address: farAddr() }).then(r => { FAR.conn = r.state === 'ok' ? 'ok' : 'bad'; }, () => { FAR.conn = 'bad'; }).finally(() => rerender('launch', 'shell'));
  }
  FAR.live = live;
}
on('far-use', async () => { const a = RC.remote; if (!a || roleLocked()) return; if (await farSet(true)) { if (farAddr() !== a) await saveFar({ remoteAddress: a }); toast('以后启动会直接连 ' + a); } });
/** 联机页：服务端在哪台电脑 */
function farPanel() {
  const on = farOn(), st = FAR.st, n = v => `<span class="num">${esc(v)}</span>`, p = (c, icon, t) => `<p class="${c} row" style="gap:8px">${ic(icon)}<span>${t}</span></p>`;
  const say = st === 'empty' ? '<p class="bad">先填服务器的地址</p>'
    : st === 'bad' ? `<p class="bad">${esc(FAR.why)}</p>`
    : st === 'ok' ? p('ok', 'chk', `已连上，SPT ${n(FAR.v)}${FAR.same ? '，和这台电脑的版本一致' : ''}`)
    : st === 'diff' ? p('warn', 'warn', `服务器是 SPT ${n(FAR.v)}，这台电脑是 ${n(FAR.local)}。两边版本要一样才能进游戏`)
    : st === 'down' ? p('bad', 'warn', '没有回应。确认那台电脑开着、服务端已经启动、防火墙放行了这个端口')
    : st === 'other' ? p('bad', 'warn', '有回应，但不是 SPT 服务端。检查端口有没有填错')
    : `<p class="dim">${st === 'busy' ? '正在连接…' : '启动游戏前会自动检查能不能连上'}</p>`;
  const from = hasFika() && D.state.serverTarget?.which === 'headless' ? ' Fika 端' : '主端';
  return `<section aria-labelledby="h-whr" style="margin-bottom:26px"><div class="sec"><h2 id="h-whr">服务端在哪台电脑</h2></div><div class="pan"><div class="opt"><div><b>${on ? '连接别的电脑上的服务端' : '在这台电脑上启动服务端'}</b><small>${on ? '启动游戏时只打开启动器，不在这台电脑上启动服务端。' : `启动游戏时先在这台电脑上启动服务端，从${from}运行。`}</small></div>${seg([['here', '这台电脑'], ['far', '别的电脑']], on ? 'far' : 'here', 'far-set')}</div>
  ${fold(on, `<div class="opt farf"><label class="fl" for="far-a"><span>服务器地址<small class="end">只填 IP 也行，端口默认 6969</small></span><input type="text" class="fld mono ${['empty', 'bad', 'down', 'other'].includes(st) ? 'no' : ''}" id="far-a" placeholder="192.168.1.20:6969" spellcheck="false" autocomplete="off" data-bind="FAR.a" data-input="far-in" data-change="far-save" data-enter="far-test" value="${esc(FAR.a ?? D.state.remoteAddress ?? '')}"></label><button type="button" class="btn" data-act="far-test"${attr('disabled', st === 'busy')}>${st === 'busy' ? '<span class="spin"></span>' : ''}测试连接</button></div>
  <div class="opt farr" role="status">${say}</div>`)}</div></section>`;
}
