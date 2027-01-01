// 界面稳定性检查：把每个筛选、下拉框、页签挨个切一遍，凡是没被操作的控件都不应该移动或变宽。
// 在预览页的控制台执行：
//   eval(await (await fetch('/__steady.js')).text()); await STEADY()            全部页面
//   await STEADY('mods')                                                       只查一页（launch / mods / save / lib / lang / fika / set / nav / spt / names）
// 想看长列表带来的滚动条变化，用 /?many=40 打开；没有 Fika 端用 /?nofika=1。
// 返回值里「!!」开头的是位置或宽度变了的控件，没有就是通过。
(() => {
  // 页面在后台时计时器和画面刷新会降到约一秒一次，所以检查期间用 Worker 里的计时器（和 flow.js 相同）
  const nap = window.__clock ||= (() => {
    const worker = new Worker(URL.createObjectURL(new Blob(['onmessage = e => setTimeout(() => postMessage(e.data.id), e.data.ms)']))), jobs = new Map(); let id = 0;
    worker.onmessage = e => { const f = jobs.get(e.data); jobs.delete(e.data); f(); };
    window.requestAnimationFrame = f => { jobs.set(++id, () => f(performance.now())); worker.postMessage({ id, ms: 16 }); return id; };
    window.cancelAnimationFrame = n => { if (jobs.has(n)) jobs.set(n, () => {}); };
    return ms => new Promise(r => { jobs.set(++id, r); worker.postMessage({ id, ms }); });
  })();
  const wait = async (f, ms = 6000) => { const t = Date.now(); while (Date.now() - t < ms) { try { if (f()) return true; } catch { /* 还没出现 */ } await nap(30); } return false; };
  const WATCH = 'h1,h2,.tab,.seg,.seg>button,.sel,.srch,.btn,.icb,.lbl,.chip,th[scope=col],.ni,.toc button';
  const seen = el => { const r = el.getBoundingClientRect(); return r.width && r.height && getComputedStyle(el).visibility !== 'hidden'; };
  const name = el => {
    const t = (el.getAttribute('aria-label') || el.querySelector?.('input,select')?.getAttribute('aria-label') || (el.matches('.sel,.seg') ? '' : el.textContent) || '').replace(/[\d\s]+/g, '').slice(0, 24);
    return el.tagName.toLowerCase() + '.' + (el.classList[0] || '') + '「' + t + '」';
  };
  /** 记下控件的位置；同名的按出现顺序编号 */
  function snap(root, skip) {
    const out = new Map(), n = {};
    for (const el of root.querySelectorAll(WATCH)) {
      if (!seen(el) || el.closest(skip || '#none') || el.closest('tbody')) continue;
      const k0 = name(el), k = k0 + '#' + (n[k0] = (n[k0] || 0) + 1), r = el.getBoundingClientRect();
      out.set(k, [r.x, r.y, r.width].map(v => Math.round(v * 10) / 10));
    }
    return out;
  }
  const diff = (a, b, only, flow) => { const d = []; for (const [k, v] of b) { const o = a.get(k); if (!o || (only && !only.test(k))) continue; const c = v.map((x, i) => Math.round((x - o[i]) * 10) / 10); if (c.some((x, i) => Math.abs(x) > .6 && !(flow && i === 1))) d.push(`${k} 横移 ${c[0]} 纵移 ${c[1]} 变宽 ${c[2]}`); } return d; };
  /** 等画面稳定：没有加载中的内容，并且连续两次量到的位置一样 */
  const settle = () => document.getAnimations().forEach(a => { try { if (a.effect.getComputedTiming().endTime !== Infinity) a.finish(); } catch { /* 已经结束 */ } });
  const calm = async () => { let was = ''; const t = Date.now(); await nap(70); while (Date.now() - t < 2500) { settle(); const now = document.querySelector('.screen:not([hidden]) .view .spin,.li.dimmed') ? '' : JSON.stringify([...snap(scr())]); if (now && now === was) return; was = now; await nap(60); } };
  const pick = (el, v) => { el.value = v; el.dispatchEvent(new Event('change', { bubbles: true })); };
  const scr = () => document.querySelector('.scrim:last-of-type .dlg') || document.querySelector('.screen:not([hidden])');
  async function each(out, title, root, steps, o = {}) {
    let base = null; let bad = 0;
    for (const [label, run] of steps) {
      await run(); await calm();
      const now = snap(root(), o.skip);
      if (!base) { base = [label, now]; continue; }
      for (const d of diff(base[1], now, o.only, o.flow)) { bad++; out.push(`!! ${title}：${base[0]} → ${label}，${d}`); }
    }
    if (!bad) out.push(`${title}：${steps.length} 个选项，没有移动`);
  }
  /** 当前页面上的每个分段按钮组和下拉框都切一遍 */
  async function controls(out, page, o = {}) {
    const root = () => scr();
    const segs = [...root().querySelectorAll('.seg')].filter(seen).length;
    for (let i = 0; i < segs; i++) {
      const box = () => [...root().querySelectorAll('.seg')].filter(seen)[i], first = [...box().children].findIndex(b => b.getAttribute('aria-pressed') === 'true');
      // 有的要等后端存好才切换（例如联机页的「别的电脑」），等到真的选中再量，否则量到的还是切换前的样子
      const at = j => async () => { box()?.children[j]?.click(); if (!await wait(() => box().children[j].getAttribute('aria-pressed') === 'true')) out.push(`!! ${page}：点了「${label(box()?.children[j] || root())}」没有选中`); };
      const label = b => b.textContent.replace(/[\d\s]+/g, '');
      const steps = [...box().children].map((b, j) => [label(b), at(j)]);
      if (steps.some(s => s[0] === '侧边')) continue; // 切导航位置，整个界面本来就要挪
      if (steps.some(s => s[0] === '只当服务器')) continue; // 会先弹出选目录的窗口，流程在 flow.js 的 T.srvset
      // 服务端换到别的电脑上，本机的地址和 Fika 端目录整块收起来，下面的内容本来就上移（smooth.js 里也标了 move），只查横向和宽度
      const far = steps.some(s => s[0] === '别的电脑');
      // 筛选更新后的模组时，剩下的行本来就要往上挪
      await each(out, `${page} · ${steps.map(s => s[0]).join('/')}`, root, steps, steps.some(s => /^(没有新版|不适配)$/.test(s[0])) ? { ...o, skip: '.sgr' } : far ? { ...o, flow: true } : o);
      await at(Math.max(0, first))(); await calm();
    }
    const sels = [...root().querySelectorAll('.sel')].filter(seen).length;
    for (let i = 0; i < sels; i++) {
      const el = () => [...root().querySelectorAll('.sel')].filter(seen)[i], was = el().value;
      const steps = [...el().options].filter(x => !x.disabled).slice(0, 8).map(x => [x.textContent, () => pick(el(), x.value)]);
      await each(out, `${page} · 下拉框「${el().getAttribute('aria-label') || ''}」`, root, steps, o);
      pick(el(), was); await calm();
    }
  }
  window.STEADY = async only => {
    const out = [], on = p => !only || only === p, SIDE = '.side';
    document.querySelector('#app').classList.add('live');
    await wait(() => D.state && D.unified.length);
    if (on('nav')) {
      const nav = document.querySelector('#rail');
      for (const lay of ['side', 'top']) {
        setLook('layout', lay); await nap(400);
        await each(out, `导航（${lay === 'top' ? '顶部' : '侧边'}）`, () => nav, ['launch', 'mods', 'save', 'lib', 'lang', 'fika', 'set'].map(p => [PAGES[p], () => go(p)]));
      }
      setLook('layout', 'side'); await nap(300);
    }
    if (on('launch')) {
      go('launch'); await wait(() => document.querySelector('.who')); await calm();
      const n = document.querySelectorAll('.who .wh').length;
      await each(out, '启动 · 切换存档', scr, Array.from({ length: n }, (_, i) => [`存档 ${i + 1}`, () => document.querySelectorAll('.who .wh')[i].click()]));
      document.querySelector('.who .wh').click(); await calm();
      const m = document.querySelectorAll('.bars button').length;
      await each(out, '启动 · 指向各局', scr, Array.from({ length: m }, (_, i) => [`第 ${i + 1} 根`, () => document.querySelectorAll('.bars button')[i].dispatchEvent(new PointerEvent('pointerover', { bubbles: true }))]));
      document.querySelector('.sec [data-act=rec-open]').click(); await calm(); await controls(out, '对局详情'); closeDlg(); await calm();
    }
    if (on('mods')) {
      go('mods'); await wait(() => document.querySelector('.tab')); await calm();
      const tab = v => () => document.querySelector(`.tab[data-v="${v}"]`).click();
      const subs = [['已安装', tab('inst')], ['分类', tab('tag')], ['压缩包', tab('arc')], ['安装记录', tab('his')], ['方案', tab('plan')]];
      await each(out, '模组 · 页签', () => document.querySelector('#scr-mods .head'), subs);
      // 三个列表页的搜索框左边缘和宽度要一致（分类页左边有标签栏，压缩包上面有添加区，纵向位置本来就不同）
      const box = []; for (const [n, run] of subs) { await run(); await calm(); const r = document.querySelector('#scr-mods .srch')?.getBoundingClientRect(); if (r) box.push([n, Math.round(r.x), Math.round(r.width)]); }
      const w = new Set(box.map(b => b[2])), x = new Set(box.filter(b => b[0] !== '分类').map(b => b[1]));
      out.push(`${w.size > 1 || x.size > 1 ? '!! ' : ''}模组 · 各页搜索框（左、宽）：${box.map(b => b.join(' ')).join('；')}`);
      for (const [n, run] of subs) { await run(); await calm(); await controls(out, '模组 · ' + n, { skip: SIDE }); }
      await tab('inst')(); await calm();
      const q = () => document.querySelector('[data-bind="MU.q"]'), type = v => () => { q().value = v; q().dispatchEvent(new Event('input', { bubbles: true })); };
      await each(out, '模组 · 输入搜索', scr, [['空', type('')], ['a', type('a')], ['没有结果', type('zzzz')]], { skip: SIDE });
      type('')(); await calm();
    }
    for (const [p, n] of [['lib', '模组库'], ['fika', '联机'], ['set', '设置']]) if (on(p)) { go(p); await nap(250); await calm(); await controls(out, n, { skip: SIDE }); }
    if (on('lang')) {
      go('lang'); await wait(() => document.querySelector('.lzt .tn')); await calm();
      const tab = v => () => document.querySelector(`#scr-lang .tab[data-v="${v}"]`).click();
      await each(out, '汉化 · 页签', () => document.querySelector('#scr-lang .head .tabs'), [['模组汉化', tab('mods')], ['添加汉化', tab('add')], ['安装记录', tab('his')]]);
      await tab('add')(); await calm(); await controls(out, '汉化 · 添加汉化', { skip: SIDE });
      await tab('mods')(); await calm(); await controls(out, '汉化 · 模组汉化', { skip: SIDE });
      const q = () => document.querySelector('[data-bind="LZ.q"]'), type = v => () => { q().value = v; q().dispatchEvent(new Event('input', { bubbles: true })); };
      await each(out, '汉化 · 输入搜索', scr, [['空', type('')], ['sain', type('sain')], ['没有结果', type('zzzz')]], { skip: SIDE }); type('')(); await calm();
      lzOpen(lzByGuid('me.sol.sain').id); await wait(() => document.querySelector('.dlg .lzg')); await calm(); await controls(out, '汉化内容', { skip: '.lzl' }); closeDlg(); await calm();
      lzFind(); await calm(); await controls(out, '查找窗口', { skip: '.lzl' }); closeDlg(); await calm();
      lzImp(lzByGuid('me.sol.sain').id); await calm(); await controls(out, '导入窗口', { skip: '.lzl' }); closeDlg(); await calm();
      if (aiReady()) { lzPick(); await calm(); await controls(out, '翻译窗口', { skip: '.lzl' }); closeDlg(); await calm(); }
    }
    // 存档：换存档时内容本来就不同，只看左边的列表和上面的操作
    if (on('save')) {
      go('save'); await wait(() => SV.list.length && svShown().every(s => s.error || svChk(s)), 9000); await calm(); await controls(out, '存档', {});
      if (document.querySelectorAll('[data-change=sy-end]').length > 1) await each(out, '存档 · 看另一端的', () => document.querySelector('#scr-save .syp'), [['另一端', 1], ['正在用的', 0]].map(([n, i]) => [n, () => document.querySelectorAll('[data-change=sy-end]')[i].click()]));
      await each(out, '存档 · 换一个存档', () => document.querySelector('#scr-save .svl'), svShown().map(s => [svName(s), () => ACT['sv-pick']({ dataset: { k: svKey(s) } })]));
    }
    // 更新 SPT 的页面：?spt5=1 时才有没有新版、说不准的模组
    if (on('spt') && newerSpts().length) {
      verOpen(newerSpts().at(-1).v); await wait(() => document.querySelector('#scr-spt .sgr') && VP.chk[VP.on]?.st === 'ok', 9000); await calm();
      await controls(out, '更新 SPT', { skip: '.vact .btn' });
    }
    // 命名窗口：?names=1 时才接入了演示用的 AI
    if (on('names') && aiReady()) for (const [k, n] of [['arc', '给压缩包命名'], ['mod', '给模组命名']]) {
      const act = a => () => document.querySelector(`.dlg [data-act=${a}]`).click();
      go('mods'); nmOpen(k); await calm(); await controls(out, n, { skip: '.nml' });
      await each(out, n + ' · 各个阶段', scr, [['打开', () => {}], ['处理中', act('nm-run')], ['停止', act('nm-stop')], ['起好', async () => { act('nm-run')(); await wait(() => !nmTop().st); }], ['取消全选', () => document.querySelector('.dlg [data-change=nm-all]').click()]], { skip: '.nml' });
      closeDlg(); await nap(300);
    }
    return out.join('\n');
  };
})();
