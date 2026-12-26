'use strict';
/*
 * 启动页的「模组网页」：有的服务端模组（ABPS、SAIN 等）带自己的设置网页，这里列出是哪个模组、网址是什么，点一下在浏览器里打开。
 * 服务端没就绪时也列出来，只是不能点：启动前后位置不变。连别的电脑时，连上之前列的是上次看到的。
 */
const MP = { at: '', list: [], base: '', ready: false, stale: true, busy: false, why: '' };
/** 现在用的是哪个服务端：本机的看目录，别的电脑上的看地址 */
const pagesAt = () => farOn() ? farAddr() : (PS.p?.serverTarget || D.state?.serverTarget)?.path || '';
const pagesUp = () => farOn() ? FAR.conn === 'ok' : grp('server').running && !grp('server').pausedCount;
/** 模组在界面上叫什么：和「模组」页一样，用户改过名的用改过的 */
function pageName(p) {
  const end = PS.p?.serverTarget?.which || D.state?.serverTarget?.which || 'main';
  const it = p.key && D.unified.find(x => x.slots[`${end}-server`].installed.some(m => m.key === p.key));
  return it?.name || p.name || p.key;
}
/** 每次轮询后看一下：换了服务端、刚就绪、刚停止时重新读 */
function watchPages() {
  const at = pagesAt(), up = pagesUp();
  if (at !== MP.at) {
    let old = {}; try { old = JSON.parse(store.get('spt-mm.pages', '{}')); } catch { /* 存的内容坏了，当作没有 */ }
    const same = !!at && old.at === at;
    Object.assign(MP, { at, list: same ? old.list : [], base: same ? old.base : '', ready: false, stale: true });
  }
  if (!up && MP.ready) Object.assign(MP, { ready: false, stale: true });
  if (U.page !== 'launch' || !at || MP.busy || (farOn() && !up)) return;
  if (MP.stale || (up && !MP.ready)) loadPages();
}
async function loadPages() {
  const at = MP.at, up = pagesUp(); MP.busy = true; MP.stale = false;
  try {
    const r = await post('/api/mod-pages', { up });
    if (at !== pagesAt()) return;
    MP.why = '';
    // 别的电脑没有回应时，留着上次看到的
    if (r.ready || !farOn()) { MP.list = r.pages; MP.base = r.base; store.set('spt-mm.pages', JSON.stringify({ at, list: r.pages, base: r.base })); }
    MP.ready = r.ready && pagesUp();
  } catch (e) {
    if (MP.why !== e.message) log('读取模组网页失败：' + e.message, 'warn', { quiet: true });
    MP.why = e.message;
  } finally { MP.busy = false; rerender('launch'); }
}
on('page-open', async el => {
  const { url, n } = el.dataset;
  try { await post('/api/open-external', { url }); log(`已在浏览器打开 ${n} 的网页：${url}`, 'ok'); toast(`已在浏览器打开 ${n}`); }
  catch (e) { log(`打开 ${n} 的网页失败：${e.message}`, 'err'); }
});
/** 没有模组带网页时整块不显示 */
function pagesPanel() {
  if (!MP.list.length || MP.at !== pagesAt()) return '';
  const on = MP.ready && pagesUp(), wait = grp('server').running || (LN.running && LN.step === 'server') || LN.single === 'server';
  const say = on ? '在浏览器里打开' : farOn() ? '连上服务器后可以打开' : wait ? '服务端就绪后可以打开' : '启动服务端后可以打开';
  const rows = MP.list.map(p => ({ ...p, n: pageName(p), url: MP.base + p.path })).sort((a, b) => a.n.localeCompare(b.n));
  return `<section aria-labelledby="h-mp" data-key="mp"><div class="sec"><h2 id="h-mp">模组网页</h2><span class="dim" role="status">${say}</span></div>
  <ul class="pan mpg">${rows.map(p => `<li data-key="${esc(p.path)}"${p.about ? ` title="${esc(p.about)}"` : ''}><span class="${on ? 'ok' : 'dim'}" style="display:grid">${ic('globe')}</span><div><b>${esc(p.n)}</b><small class="mono">${esc(p.url)}</small></div><button type="button" class="btn sm" data-act="page-open" data-url="${esc(p.url)}" data-n="${esc(p.n)}" aria-label="在浏览器打开 ${esc(p.n)} 的网页"${attr('disabled', !on)}>打开${ic('ext')}</button></li>`).join('')}</ul>
  <p class="dim mpn">浏览器提醒连接不安全时，选「高级」再继续访问。证书是服务端自己生成的，所以会这样提醒。</p></section>`;
}
