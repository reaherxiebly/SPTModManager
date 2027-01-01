'use strict';
/*
 * 界面核心：工具函数、局部更新渲染（保留已有元素，过渡动画才能连续）、事件委托、导航、外观、
 * 日志面板、提示条、弹窗（取代系统 confirm / prompt）、文件夹选择、下载任务、快捷键。
 * 各页面模块（launch / mods / library / env）只注册渲染函数和操作，不直接拼整页。
 */
const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
const APP = $('#app');
const esc = s => String(s ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const ic = (n, style) => `<svg aria-hidden="true"${style ? ` style="${style}"` : ''}><use href="#i-${n}"/></svg>`;
const fmtSize = n => { n = Number(n) || 0; return n >= 1073741824 ? (n / 1073741824).toFixed(2) + ' GB' : n >= 1048576 ? (n / 1048576).toFixed(1) + ' MB' : n >= 1024 ? Math.max(1, Math.round(n / 1024)) + ' KB' : n + ' B'; };
const fmtDur = ms => { const s = Math.max(0, Math.round(ms / 1000)); return s >= 3600 ? `${Math.floor(s / 3600)} 时 ${Math.floor(s % 3600 / 60)} 分` : s >= 60 ? `${Math.floor(s / 60)} 分 ${s % 60} 秒` : `${s} 秒`; };
const fmtCount = n => n >= 10000 ? (n / 10000).toFixed(n >= 100000 ? 0 : 1) + ' 万' : Number(n || 0).toLocaleString();
const fmtDate = v => { const d = new Date(v); return isNaN(d) ? '' : `${d.getFullYear()}/${d.getMonth() + 1}/${d.getDate()} ${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`; };
const fmtDay = v => { const d = new Date(v); return isNaN(d) ? '' : `${String(d.getMonth() + 1).padStart(2, '0')}/${String(d.getDate()).padStart(2, '0')}`; };
/** 离现在近的写「今天 11:11」，今年的写「12/18 21:30」 */
const dayClock = v => { const t = fmtDate(v).split(' '); return !t[1] ? '' : new Date(v).toDateString() === new Date().toDateString() ? `今天 ${t[1]}` : `${new Date(v).getFullYear() === new Date().getFullYear() ? fmtDay(v) : t[0]} ${t[1]}`; };
const nowTime = () => new Date().toLocaleTimeString('zh-CN', { hour12: false });
const sleep = ms => new Promise(r => setTimeout(r, ms));
const post = (url, body) => api(url, { method: 'POST', body: JSON.stringify(body || {}) });
const attr = (name, on) => on ? ` ${name}` : '';
const store = {
  get(k, d) { try { const v = localStorage.getItem(k); return v === null ? d : v; } catch { return d; } },
  set(k, v) { try { localStorage.setItem(k, v); } catch { /* 存储不可用时只在本次生效 */ } },
};
const reduceMotion = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

// ---------------- 局部更新：把新 HTML 合并进已有元素，带 data-key 的按键复用 ----------------
const keyOf = n => n.nodeType === 1 ? n.getAttribute('data-key') : null;
const sameKind = (a, b) => a.nodeType === b.nodeType && (a.nodeType !== 1 || a.tagName === b.tagName);
function morph(el, html) {
  const t = document.createElement('template');
  t.innerHTML = html;
  patchChildren(el, t.content);
}
function patchChildren(a, b) {
  const keyed = new Map();
  for (let n = a.firstChild; n; n = n.nextSibling) { const k = keyOf(n); if (k) keyed.set(k, n); }
  let cur = a.firstChild;
  for (let n = b.firstChild; n;) {
    const next = n.nextSibling, k = keyOf(n);
    let m = null;
    if (k) { m = keyed.get(k) || null; if (m) { keyed.delete(k); if (!sameKind(m, n)) m = null; } }
    else if (cur && !keyOf(cur) && sameKind(cur, n)) m = cur;
    if (m) {
      if (m === cur) cur = cur.nextSibling; else a.insertBefore(m, cur);
      patchNode(m, n);
    } else a.insertBefore(n, cur);
    n = next;
  }
  while (cur) { const nx = cur.nextSibling; a.removeChild(cur); cur = nx; }
}
/** 不归模板管的标记：data-m 是选中条已经就位（syncInd），data-vt、data-dir 是正在过渡（blend） */
const OWN = new Set(['data-m', 'data-vt', 'data-dir']);
/** 选中条的位置（syncInd 写的）。模板里没有，更新 style 时要留着，不然每次重画都从 0 长出来 */
const IND = ['--x', '--y', '--w', '--h', '--o'];
function patchNode(a, b) {
  if (a.nodeType !== 1) { if (a.nodeValue !== b.nodeValue) a.nodeValue = b.nodeValue; return; }
  const ind = a.hasAttribute('data-ind') && IND.map(k => [k, a.style.getPropertyValue(k)]);
  for (const at of [...a.attributes]) if (!b.hasAttribute(at.name) && !OWN.has(at.name)) a.removeAttribute(at.name);
  for (const at of b.attributes) if (a.getAttribute(at.name) !== at.value) a.setAttribute(at.name, at.value);
  if (ind) for (const [k, v] of ind) if (v) a.style.setProperty(k, v);
  const tag = a.tagName, focused = document.activeElement === a;
  if (tag === 'INPUT') {
    if (a.type === 'checkbox' || a.type === 'radio') { a.checked = b.hasAttribute('checked'); a.indeterminate = b.hasAttribute('data-mixed'); }
    else if (!focused && a.type !== 'file') { const v = b.getAttribute('value') ?? ''; if (a.value !== v) a.value = v; }
    return;
  }
  if (tag === 'TEXTAREA') { if (!focused) { const v = b.textContent; if (a.value !== v) a.value = v; } return; }
  if (a.hasAttribute('data-keep')) return;
  const on = tag === 'SELECT' && b.querySelector('option[selected]'); // 要先找：新增的选项会被直接挪到 a 里
  patchChildren(a, b);
  if (tag === 'SELECT' && !focused) { const v = on ? on.getAttribute('value') ?? on.textContent : (a.options[0]?.value ?? ''); if (a.value !== v) a.value = v; }
}

// ---------------- 渲染调度：同一帧内合并，只画看得见的页面 ----------------
const R = {};          // 名字 → 渲染函数
const stale = new Set();
let frame = 0; // -1 表示正在等过渡拍下旧样子，拍完会一起画
function rerender(...names) {
  for (const n of names.length ? names : ['*']) stale.add(n);
  if (!frame) frame = requestAnimationFrame(flush);
}
function flush() {
  // 数据读好时页面还在切换：等切换放完再换上，不把它打断
  if (SOFT.next?.wait && SOFT.on.size) {
    const go = () => { frame = requestAnimationFrame(flush); };
    frame = -1; Promise.all([...SOFT.on].map(t => t.finished.catch(() => {}))).then(go);
    return;
  }
  const s = SOFT.next, els = s ? softScopes(s.kind) : [];
  SOFT.next = null;
  if (!els.length) { paint(); return; }
  frame = -1;
  blend(els, SOFT.look[s.kind] || s.kind, s.dir, s.kind === 'fly' ? () => { paint(); if (U.page === 'launch' && !flown()) APP.dataset.vt = 'page'; } : paint);
}
function paint() {
  frame = 0;
  showScreen();
  const all = stale.has('*');
  for (const [name, fn] of Object.entries(R)) {
    if (!all && !stale.has(name)) continue;
    const page = PAGES[name];
    if (page && U.page !== name) continue; // 不可见的页面等切过去再画
    stale.delete(name);
    try { fn(); } catch (e) { console.error(e); log(`界面渲染出错（${name}）：${e.message}`, 'err', { quiet: true }); }
  }
  if (all) for (const n of Object.keys(R)) if (!PAGES[n] || U.page === n) stale.delete(n);
  stale.delete('*');
  if (SOFT.top) { for (const el of $$(`.screen[data-page="${U.page}"] [data-blend=${SOFT.top}]`, APP)) el.closest('.view,.side')?.scrollTo(0, 0); SOFT.top = ''; }
  syncInd();
}
// ---------------- 切换过渡：旧内容淡出的同时新内容淡入，前后都有的内容全程不变 ----------------
// 用法：改完状态，在 rerender 之前调 soft('list')。规则见 docs/DEVELOPMENT.md「动效」
const SOFT = {
  next: null, on: new Set(), late: false, top: '',
  rank: { side: 1, list: 2, dlg: 3, load: 4, tab: 5, page: 6, fly: 7 },
  look: { load: 'list' }, // 种类 → 样式里的 data-vt，没写的就是自己
};
const canBlend = () => APP.classList.contains('live') && !document.hidden && !reduceMotion() && !!APP.startViewTransition;
/** 下一次渲染柔和地换上去。side 详情，list 列表和详情，dlg 弹窗里的页签，load 读取完成，tab 页签，page 页面，fly 进出启动页；dir 大于 0 往后，小于 0 往前；top 写 'side' 或 'list'，换完从顶部看起 */
function soft(kind, dir = 0, top = '') { if (top) SOFT.top = top; if (!SOFT.next || SOFT.rank[kind] >= SOFT.rank[SOFT.next.kind]) SOFT.next = { kind, dir }; }
/** 数据读好了，在 page 页淡入。和 soft 的区别：已经离开那一页就不做，页面还在切换就等它放完，不抢用户的操作 */
function arrive(page, kind = 'load', top = '') { if (U.page !== page) return; if (top) SOFT.top = top; if (!SOFT.next) SOFT.next = { kind, dir: 0, wait: true }; }
/** 进出启动页时，启动步骤和启动按钮缩到导航栏的运行状态，或者从那里放大回来。名字在 app.css 里配对，移动和缩放由浏览器算 */
const flown = () => { // 步骤和按钮要完整露在外面：滚到上面去、或者被日志面板挡住时，拎出来会盖住别的内容
  const v = $('#scr-launch>.view'), a = v && $('.go', v), b = v && $('.seq', v);
  if (!a || !b) return false;
  const r = v.getBoundingClientRect();
  return a.getBoundingClientRect().top >= r.top && b.getBoundingClientRect().bottom <= r.bottom;
};
const canFly = (from, to) => innerWidth > 1000 && (from === 'launch' ? to !== 'setup' && flown() : to === 'launch' && from !== 'setup' && !!D.state && hasMain());
function softScopes(kind) {
  if (!canBlend()) return [];
  if (kind === 'fly') return [APP];
  const box = $(`.screen[data-page="${U.page}"]:not([hidden])`, APP);
  const els = kind === 'dlg' ? $$('.db', topDlg()?.box || document.createElement('i')) : kind === 'side' || kind === 'list' ? box ? $$(kind === 'side' ? '[data-blend=side]' : '[data-blend]', box) : [] : [$('#stage')];
  return els.filter(e => e.offsetWidth);
}
/** 先拍下 els 现在的样子，都拍好了再执行 apply 换上新内容，然后交叉淡化 */
function blend(els, kind, dir, apply) {
  let left = els.length, done;
  const drawn = new Promise(r => { done = r; });
  for (const el of els) {
    el.vt?.skipTransition();
    el.dataset.vt = kind; delete el.dataset.dir;
    const t = el.vt = el.startViewTransition(() => {
      if (dir) el.dataset.dir = Math.sign(dir);
      if (!--left) { try { apply(); } finally { done(); } }
      return drawn;
    });
    SOFT.on.add(t);
    const end = () => { SOFT.on.delete(t); if (el.vt === t) { el.vt = null; delete el.dataset.vt; delete el.dataset.dir; } };
    t.ready.catch(() => {}); t.finished.then(end, end);
  }
}
// 正在过渡的区域点不中。没放完就点的，马上放完，再把这一下交给指针下面真正的按钮
document.addEventListener('pointerdown', () => { SOFT.late = SOFT.on.size > 0; for (const t of SOFT.on) t.skipTransition(); }, true);
document.addEventListener('click', e => {
  if (!SOFT.late || !e.isTrusted || !e.detail) return;
  SOFT.late = false;
  const HOT = 'button,a,input,select,textarea,label,[data-act]', hit = document.elementFromPoint(e.clientX, e.clientY), to = hit?.closest(HOT);
  if (!to || !APP.contains(to) || to === e.target.closest?.(HOT)) return;
  e.preventDefault(); e.stopPropagation();
  if (to.matches('input:not([type=checkbox]):not([type=radio]),textarea,select')) to.focus(); else hit.closest('button,a,input,label') ? to.click() : hit.click();
}, true);

/** 选中指示条：只写 CSS 变量，移动交给样式过渡 */
function syncInd() {
  for (const box of $$('[data-ind]', APP)) {
    const a = box.querySelector(':scope > [aria-current="page"], :scope > [aria-pressed="true"], :scope > [aria-selected="true"]');
    if (!a || !a.offsetWidth) { box.style.setProperty('--o', '0'); box.removeAttribute('data-m'); continue; } // 看不见时撤掉标记，再出现时直接就位
    box.style.setProperty('--x', a.offsetLeft + 'px'); box.style.setProperty('--y', a.offsetTop + 'px');
    box.style.setProperty('--w', a.offsetWidth + 'px'); box.style.setProperty('--h', a.offsetHeight + 'px');
    box.style.setProperty('--o', '1');
    // 第一次出现时直接就位：先让位置生效，再打开过渡，之后换选项才滑动
    if (!box.hasAttribute('data-m')) { void box.offsetWidth; box.setAttribute('data-m', ''); }
  }
}
new ResizeObserver(() => syncInd()).observe(APP);
/** 滚动条占多宽：槽位一直留着（scrollbar-gutter），再从右边距里扣掉，列表长短变化时内容不会左右挪 */
(function measureGutter() {
  const d = document.createElement('div');
  d.style.cssText = 'position:absolute;visibility:hidden;width:60px;height:60px;overflow:auto;scrollbar-gutter:stable';
  APP.appendChild(d); APP.style.setProperty('--sb', d.offsetWidth - d.clientWidth + 'px'); d.remove();
})();
if (document.fonts?.ready) document.fonts.ready.then(syncInd);

// ---------------- 事件委托：data-act 点击、data-bind 输入、data-change 变化 ----------------
const ACT = {};
const on = (name, fn) => { ACT[name] = fn; };
const U = { page: 'launch' }; // 界面状态
/** data-bind 的路径：第一段是登记过的页面状态（如 MU）时写进那个对象，否则写进 U */
const ROOTS = {};
const bindRoot = (name, obj) => { ROOTS[name] = obj; };
function setPath(obj, path, v) { let ks = path.split('.'), o = obj; if (obj === U && ROOTS[ks[0]]) { o = ROOTS[ks[0]]; ks = ks.slice(1); } for (const k of ks.slice(0, -1)) o = o[k] ??= {}; o[ks.at(-1)] = v; }
function getPath(obj, path) { return path.split('.').reduce((o, k) => o?.[k], obj); }
APP.addEventListener('click', e => {
  const el = e.target.closest('[data-act]');
  if (!el || !APP.contains(el) || el.disabled || el.getAttribute('aria-disabled') === 'true') return;
  const fn = ACT[el.dataset.act];
  if (!fn) return;
  if (el.tagName === 'A') e.preventDefault();
  Promise.resolve().then(() => fn(el, e)).catch(err => log(err.message || String(err), 'err'));
});
APP.addEventListener('input', e => {
  const el = e.target.closest('[data-bind]');
  if (!el) return;
  setPath(U, el.dataset.bind, el.type === 'checkbox' ? el.checked : el.value);
  if (el.dataset.input) ACT[el.dataset.input]?.(el, e);
});
APP.addEventListener('change', e => {
  const el = e.target;
  if (el.matches?.('[data-bind]') && (el.type === 'checkbox' || el.type === 'radio' || el.tagName === 'SELECT')) setPath(U, el.dataset.bind, el.type === 'checkbox' ? el.checked : el.value);
  const act = el.closest?.('[data-change]')?.dataset.change;
  if (act && ACT[act]) Promise.resolve().then(() => ACT[act](el, e)).catch(err => log(err.message || String(err), 'err'));
});
APP.addEventListener('keydown', e => {
  if (e.key === 'Enter' && !e.isComposing && e.target.matches?.('[data-enter]')) { e.preventDefault(); ACT[e.target.dataset.enter]?.(e.target, e); }
});
// 动效只在用户开始操作后启用：首帧就是最终样子，不会一打开就满屏飞入
const wake = () => APP.classList.add('live');
APP.addEventListener('pointerdown', wake, { once: true, capture: true });
APP.addEventListener('keydown', wake, { once: true, capture: true });

// ---------------- 导航 ----------------
const PAGES = { launch: '启动', mods: '模组', save: '存档', lib: '模组库', lang: '汉化', fika: '联机', set: '设置', spt: '版本', setup: '安装 SPT' };
const ENTER = {}; // 页面 → 进入时加载数据
function go(page, opts = {}) {
  if (!PAGES[page]) return;
  const same = U.page === page, order = Object.keys(PAGES);
  if (!same) soft(canFly(U.page, page) ? 'fly' : 'page', order.indexOf(page) - order.indexOf(U.page));
  U.page = page;
  if (!canBlend()) showScreen();
  for (const b of $$('#nav [data-go]')) { if (b.dataset.go === (page === 'setup' ? 'spt' : page)) b.setAttribute('aria-current', 'page'); else b.removeAttribute('aria-current'); }
  syncInd(); // 选中条先动，页面随后跟上
  closePop();
  if (!same || opts.force) ENTER[page]?.(opts);
  rerender(page, 'shell');
}
/** 显示当前页面。切换时由 paint 在拍下旧页面之后调用 */
function showScreen() { for (const s of $$('.screen', APP)) s.hidden = s.dataset.page !== U.page; }
on('go', el => go(el.dataset.go, { sub: el.dataset.sub }));
$('#nav').addEventListener('click', e => { const b = e.target.closest('[data-go]'); if (b) b.dataset.go === 'spt' && (U.page === 'spt' || !hasMain()) ? verOpen() : go(b.dataset.go); });

// ---------------- 外观：主题、主题色、对比度、动画、导航位置 ----------------
const Look = {
  theme: /^(system|light|dark)$/.test(store.get('spt-mm.theme', '')) ? store.get('spt-mm.theme') : 'system',
  accent: /^(pine|cobalt|amber|violet|graphite)$/.test(store.get('spt-mm.accent', '')) ? store.get('spt-mm.accent')
    : ({ '#355CA8': 'cobalt', '#8E5D28': 'amber', '#6750A4': 'violet', '#5E6368': 'graphite' }[store.get('spt-mm.seed', '')] || 'pine'),
  contrast: /^(standard|medium|high)$/.test(store.get('spt-mm.contrast', '')) ? store.get('spt-mm.contrast') : 'standard',
  motion: store.get('spt-mm.motion', 'standard') === 'expressive' ? 'expressive' : 'standard',
  layout: store.get('spt-mm.layout', 'side') === 'top' ? 'top' : 'side',
};
const mqDark = matchMedia('(prefers-color-scheme: dark)');
const isDark = () => Look.theme === 'dark' || (Look.theme === 'system' && mqDark.matches);
function applyLook() {
  const c = APP.classList;
  c.toggle('dark', isDark());
  for (const a of ['pine', 'cobalt', 'amber', 'violet', 'graphite']) c.toggle('a-' + a, Look.accent === a);
  c.toggle('hc1', Look.contrast === 'medium'); c.toggle('hc2', Look.contrast === 'high');
  c.toggle('spring', Look.motion === 'expressive');
  c.toggle('top', Look.layout === 'top'); $('#rail').classList.toggle('hz', Look.layout === 'top');
  document.documentElement.style.colorScheme = isDark() ? 'dark' : 'light';
  document.body.style.background = getComputedStyle(APP).getPropertyValue('--bg');
  const tip = Look.layout === 'top' ? '切换到侧边导航（Ctrl + B）' : '切换到顶部导航（Ctrl + B）';
  $('#layoutBtn').title = tip; $('#layoutBtn').setAttribute('aria-label', tip);
  $('#layoutBtn use').setAttribute('href', Look.layout === 'top' ? '#i-panel-top' : '#i-panel-left');
}
/** 换外观：整个界面从旧样子淡到新样子 */
const reLook = () => { applyLook(); stale.add('*'); paint(); };
function restyle() { if (canBlend()) blend([APP], 'look', 0, reLook); else reLook(); }
/**
 * 换导航位置：旧导航从自己那一边滑出去，新导航从另一边滑进来，页面跟着边缘挪动、变宽。
 * 全程是真实界面，不叠两张快照，所以没有重影，途中也能照常点。途中再换，就从现在的位置往回走。
 */
let turned = null; // 正在换的时候是「马上收尾」
function turn() {
  if (!APP.classList.contains('live') || document.hidden || reduceMotion() || innerWidth <= 1000) { turned?.(); reLook(); return; }
  for (const t of SOFT.on) t.skipTransition();
  const rail = $('#rail'), main = $('#main'), tip = $('#toasts'), prev = $('.rail.was', APP), o = APP.getBoundingClientRect();
  const box = e => { const r = e.getBoundingClientRect(); return { x: r.left - o.left, y: r.top - o.top, w: r.width, h: r.height }; };
  // 先记下现在的样子和位置，再收尾上一次、换上新布局
  const was = rail.cloneNode(true), r0 = box(rail), m0 = box(main), t0 = box(tip), p0 = prev && box(prev), deep = rail.scrollTop;
  turned?.();
  for (const e of [was, ...$$('[id]', was)]) e.removeAttribute('id');
  for (const e of $$('[data-ind]', was)) e.removeAttribute('data-ind');
  was.classList.add('was'); was.inert = true; was.setAttribute('aria-hidden', 'true');
  $('#nav').removeAttribute('data-m'); // 选中条在新位置直接就位
  reLook();
  const r1 = box(rail), m1 = box(main), t1 = box(tip), up = Look.layout === 'top', at = (x, y) => `translate(${x}px,${y}px)`;
  Object.assign(was.style, { left: 0, top: 0, width: r0.w + 'px', height: r0.h + 'px', zIndex: up ? 8 : 9 }); rail.style.zIndex = up ? 9 : 8;
  APP.appendChild(was); was.scrollTop = deep;
  const run = (e, a, b) => e.animate([a, b], { duration: 380, easing: 'cubic-bezier(.4,0,.15,1)', fill: 'both' });
  const list = [
    run(was, { transform: at(r0.x, r0.y) }, { transform: up ? at(-r0.w, 0) : at(0, -r0.h) }),
    run(rail, { transform: p0 ? at(p0.x, p0.y) : up ? at(0, -r1.h) : at(-r1.w, 0) }, { transform: at(0, 0) }),
    run(main, { marginLeft: m0.x - m1.x + 'px', marginTop: m0.y - m1.y + 'px' }, { marginLeft: '0px', marginTop: '0px' }),
    run(tip, { transform: at(t0.x - t1.x, 0) }, { transform: at(0, 0) }),
  ];
  const end = turned = () => { if (turned !== end) return; turned = null; for (const a of list) a.cancel(); was.remove(); rail.style.zIndex = ''; syncInd(); placeToasts(); };
  list[0].finished.then(end, () => {});
}
window.addEventListener('resize', () => turned?.()); // 途中改了窗口大小，量好的位置就不对了，直接到位
function syncNativeTheme() {
  try { const r = window.__TAURI__?.window?.getCurrentWindow?.()?.setTheme?.(Look.theme === 'system' ? null : Look.theme); r?.catch?.(() => {}); } catch { /* 浏览器预览 */ }
}
function setLook(k, v) {
  if (Look[k] === v) return;
  Look[k] = v;
  store.set({ theme: 'spt-mm.theme', accent: 'spt-mm.accent', contrast: 'spt-mm.contrast', motion: 'spt-mm.motion', layout: 'spt-mm.layout' }[k], v);
  if (k === 'layout') turn(); else restyle();
  if (k === 'theme') syncNativeTheme();
}
mqDark.addEventListener('change', () => { if (Look.theme === 'system') restyle(); });
$('#layoutBtn').addEventListener('click', () => setLook('layout', Look.layout === 'top' ? 'side' : 'top'));
applyLook();
if (Look.theme !== 'system') syncNativeTheme();

// ---------------- 日志面板 ----------------
const LOG_MAX = 2000;
const LOGS = [];
const LV = { ok: '完成', warn: '警告', err: '错误', info: '' };
const LG = { open: store.get('spt-mm.log', '0') === '1', h: Math.min(900, Math.max(120, parseInt(store.get('spt-mm.logH', '236'), 10) || 236)), f: 'all', q: '', day: '', days: [], today: '', old: null, unW: 0, unE: 0, below: false };
bindRoot('LG', LG);
let logFlushQueue = [], logFlushTimer = null, logFlushing = false;
function flushClientLogs() {
  if (logFlushTimer) { clearTimeout(logFlushTimer); logFlushTimer = null; }
  if (logFlushing || !logFlushQueue.length) return;
  const batch = logFlushQueue.splice(0, 50);
  logFlushing = true;
  // 这里不能调用 log()：写日志失败时会无限递归
  api('/api/logs/append', { method: 'POST', body: JSON.stringify({ entries: batch }) }).catch(() => {}).finally(() => {
    logFlushing = false;
    if (logFlushQueue.length) logFlushTimer = setTimeout(flushClientLogs, 250);
  });
}
const logBody = $('#logBody');
const logLineHtml = l => `<div class="ll ${l.c}"><span>${l.t}</span><span class="lv">${LV[l.c] || ''}</span><span>${esc(l.m)}</span></div>`;
/** 现在看的是这次启动以来的，还是以前某一天的 */
const logSrc = () => LG.day ? LG.old?.lines || [] : LOGS;
const logHit = l => { const q = LG.q.trim().toLowerCase(); return !q || l.m.toLowerCase().includes(q); };
const logPass = l => (LG.f === 'all' || l.c === LG.f) && logHit(l);
const atBottom = () => logBody.scrollHeight - logBody.scrollTop - logBody.clientHeight < 24;
/** 写一条日志：显示在面板、底栏最后一行，并微批写入本地 logs/ 目录。错误同时弹出提示 */
function log(msg, cls = 'info', o = {}) {
  const text = String(msg ?? '');
  const l = { t: nowTime(), c: LV[cls] !== undefined ? cls : 'info', m: text };
  LOGS.push(l);
  if (LOGS.length > LOG_MAX) LOGS.splice(0, LOGS.length - LOG_MAX);
  if (!LG.day && logPass(l)) {
    const stick = atBottom();
    logBody.querySelector(':scope > .empty')?.remove();
    logBody.insertAdjacentHTML('beforeend', logLineHtml(l));
    while (logBody.childElementCount > LOG_MAX) logBody.firstElementChild.remove();
    if (stick || !LG.open) logBody.scrollTop = logBody.scrollHeight;
    else { LG.below = true; $('#logJump').hidden = false; }
  }
  if (!LG.open && (l.c === 'warn' || l.c === 'err')) { if (l.c === 'err') LG.unE++; else LG.unW++; }
  renderLogMeta();
  if (logFlushQueue.length < 500) {
    logFlushQueue.push({ level: l.c, message: text });
    if (l.c === 'err' || l.c === 'warn' || logFlushQueue.length >= 20) flushClientLogs();
    else if (!logFlushTimer) logFlushTimer = setTimeout(flushClientLogs, 250);
  }
  if (l.c === 'err' && !o.quiet) toast(text, { k: 'err', act: '查看日志', run: () => setLogOpen(true), ms: 8000 });
}
/** 上报问题时附带的界面日志 */
const uiLogText = () => LOGS.map(l => `[${l.t}] [${l.c.toUpperCase()}] ${l.m}`).join('\n');
function renderLogMeta() {
  const src = logSrc(), n = { all: 0, warn: 0, err: 0 };
  for (const l of src) if (logHit(l)) { n.all++; if (l.c === 'warn' || l.c === 'err') n[l.c]++; }
  $('#logN').textContent = n.all; $('#logNW').textContent = n.warn; $('#logNE').textContent = n.err;
  const last = LOGS.at(-1), lb = $('#logLast');
  lb.hidden = !last;
  if (last) { lb.textContent = `[${last.t}] ${last.m}`; lb.className = 'last ' + (last.c === 'err' || last.c === 'warn' ? last.c : ''); }
  const un = LG.unW + LG.unE, b = $('#logBadge');
  b.hidden = !un; b.textContent = un > 99 ? '99+' : String(un); b.className = 'cnt' + (LG.unE ? ' err' : '');
  const some = src.some(logPass);
  $('#logCopy').disabled = !some; $('#logClear').disabled = !!LG.day || !LOGS.length;
  if (!some) logBody.innerHTML = `<div class="empty" style="padding:26px 20px">${LG.day && !LG.old ? '<span class="spin"></span>' : LG.old?.err ? `没能读出这一天的日志：${esc(LG.old.err)}` : !src.length ? '还没有日志' : LG.q.trim() && !n.all ? `没有找到「${esc(LG.q.trim())}」` : '这个级别下没有记录'}</div>`;
}
const logDayText = d => d === LG.today ? '今天早些时候' : `${Number(d.slice(5, 7))} 月 ${Number(d.slice(8))} 日`;
function drawLogTools() { morph($('#logFind'), srch('LG.q', '搜索日志', '搜索日志', LG.q) + (LG.days.length ? sel('LG.day', [['', '这次启动以来'], ...LG.days.map(d => [d, logDayText(d)])], LG.day, '看什么时候的日志') : '')); }
function redrawLog() {
  const cut = LG.day && LG.old?.cut && !LG.q.trim() && LG.f === 'all' ? '<div class="ll info"><span></span><span class="lv"></span><span>这一天的日志很长，这里只有最后一段，完整的在日志文件里</span></div>' : '';
  logBody.innerHTML = cut + logSrc().filter(logPass).map(logLineHtml).join('');
  logBody.scrollTop = logBody.scrollHeight;
  LG.below = false; $('#logJump').hidden = true;
  renderLogMeta();
}
function setLogOpen(open) {
  LG.open = open;
  const el = $('#log');
  if (!open && el.contains(document.activeElement)) $('#logToggle').focus();
  el.classList.toggle('open', open);
  el.inert = !open;
  el.style.setProperty('--lh', LG.h + 'px');
  $('#logToggle').setAttribute('aria-expanded', String(open));
  store.set('spt-mm.log', open ? '1' : '0');
  if (open) { loadLogDays(); LG.unW = LG.unE = 0; requestAnimationFrame(() => { logBody.scrollTop = logBody.scrollHeight; }); }
  renderLogMeta(); placeToasts(); placePop();
}
const softLog = () => { if (LG.open && canBlend()) blend([logBody], 'list', 0, redrawLog); else redrawLog(); };
function setLogFilter(f) {
  LG.f = f;
  for (const b of $$('#logFilter [data-lf]')) b.setAttribute('aria-pressed', String(b.dataset.lf === f));
  softLog();
  syncInd();
}
async function loadLogDays() {
  drawLogTools();
  try { const r = await api('/api/logs/days'); LG.days = r.days || []; LG.today = r.today || ''; } catch { /* 读不到就只看这次的 */ }
  drawLogTools();
}
/** 换成某一天的，空的是这次启动以来的 */
async function setLogDay(day) {
  LG.day = day; LG.old = null; drawLogTools();
  if (!day) { softLog(); return; }
  let old; try { const r = await api('/api/logs/day?day=' + day); old = { lines: r.lines.map(l => ({ t: l.t, c: l.k, m: l.m })), cut: r.cut }; } catch (e) { old = { lines: [], err: e.message }; }
  if (LG.day !== day) return;
  LG.old = old; softLog();
}
ACT['LG.day'] = el => setLogDay(el.value);
ACT['LG.q'] = () => { drawLogTools(); redrawLog(); };
$('#logToggle').addEventListener('click', () => setLogOpen(!LG.open));
$('#logLast').addEventListener('click', () => setLogOpen(true));
$('#logHide').addEventListener('click', () => setLogOpen(false));
$('#logFilter').addEventListener('click', e => { const b = e.target.closest('[data-lf]'); if (b) setLogFilter(b.dataset.lf); });
$('#logJump').addEventListener('click', () => { logBody.scrollTo({ top: logBody.scrollHeight, behavior: reduceMotion() ? 'auto' : 'smooth' }); });
logBody.addEventListener('scroll', () => { if (atBottom() && LG.below) { LG.below = false; $('#logJump').hidden = true; } });
$('#logClear').addEventListener('click', () => { LOGS.length = 0; redrawLog(); });
$('#logCopy').addEventListener('click', async e => {
  const b = e.currentTarget, text = logSrc().filter(logPass).map(l => `[${l.t}] ${LV[l.c] ? LV[l.c] + ' ' : ''}${l.m}`).join('\n');
  if (!text) return;
  const say = html => { b.innerHTML = hold(html, ['已复制', '复制失败'], true); };
  try { await navigator.clipboard.writeText(text); say(ic('chk') + '已复制'); } catch { say('复制失败'); }
  setTimeout(() => say('复制'), 1400);
});
(function grip() {
  const g = $('#logGrip'), el = $('#log');
  const max = () => Math.floor(window.innerHeight * 0.65);
  const set = h => { LG.h = Math.min(max(), Math.max(120, Math.round(h))); el.style.setProperty('--lh', LG.h + 'px'); placeToasts(); placePop(); };
  g.addEventListener('pointerdown', e => {
    if (!LG.open || e.button !== 0) return;
    const y0 = e.clientY, h0 = LG.h;
    g.setPointerCapture(e.pointerId); el.classList.add('drag');
    const move = ev => set(h0 + y0 - ev.clientY);
    g.addEventListener('pointermove', move);
    g.addEventListener('lostpointercapture', () => { el.classList.remove('drag'); g.removeEventListener('pointermove', move); store.set('spt-mm.logH', String(LG.h)); }, { once: true });
    e.preventDefault();
  });
  g.addEventListener('keydown', e => {
    const h = { ArrowUp: LG.h + 24, ArrowDown: LG.h - 24, Home: 120, End: max() }[e.key];
    if (h === undefined) return;
    e.preventDefault(); set(h); store.set('spt-mm.logH', String(LG.h));
  });
})();
window.addEventListener('error', e => log(`界面异常：${e.message || '未知错误'}${e.filename ? ` @ ${e.filename.split('/').pop()}:${e.lineno}` : ''}`, 'err'));
window.addEventListener('unhandledrejection', e => { const r = e.reason; log(`未处理的异步异常：${r instanceof Error ? r.message : String(r ?? '未知原因')}`, 'err'); });
document.addEventListener('visibilitychange', () => { if (document.hidden) flushClientLogs(); });
window.addEventListener('beforeunload', flushClientLogs);

// ---------------- 提示条：操作结果，必要时带「撤销」「查看日志」 ----------------
const toastBox = $('#toasts');
let lastToast = { m: '', at: 0 };
function placeToasts() {
  const foot = $('#foot').offsetHeight || 34;
  let bottom = foot + (LG.open ? LG.h : 0) + 14;
  // 压缩包的批量操作栏贴着底边时，提示放到它上面，不挡住按钮
  const bar = $('.screen:not([hidden]) .act', APP)?.getBoundingClientRect(), app = APP.getBoundingClientRect();
  if (bar?.height && bar.top < app.bottom - bottom && bar.bottom > app.bottom - bottom - toastBox.offsetHeight) bottom = Math.min(app.height - 120, Math.round(app.bottom - bar.top + 10));
  toastBox.style.bottom = bottom + 'px';
}
function toast(msg, o = {}) {
  const k = o.k || 'ok', now = Date.now();
  if (msg === lastToast.m && now - lastToast.at < 2000) return;
  lastToast = { m: msg, at: now };
  const t = document.createElement('div');
  t.className = 'toast fx-in' + (k === 'err' ? ' err' : '');
  t.setAttribute('role', k === 'err' ? 'alert' : 'status');
  t.innerHTML = (k === 'err' || k === 'warn' ? ic('warn') : ic('chk')) + `<p>${esc(msg)}</p>` + (o.act ? `<button type="button" class="ta">${esc(o.act)}</button>` : '') + `<button type="button" class="x" aria-label="关闭提示">${ic('x')}</button>`;
  const gone = () => { if (t.classList.contains('fx-out')) return; t.classList.add('fx-out'); setTimeout(() => t.remove(), reduceMotion() ? 0 : 140); };
  t.querySelector('.x').onclick = gone;
  if (o.act) t.querySelector('.ta').onclick = () => { gone(); o.run?.(); };
  let timer = setTimeout(gone, o.ms || (k === 'err' ? 8000 : 4600));
  t.addEventListener('pointerenter', () => clearTimeout(timer));
  t.addEventListener('pointerleave', () => { timer = setTimeout(gone, 2600); });
  toastBox.appendChild(t);
  while (toastBox.childElementCount > 3) toastBox.firstElementChild.remove();
  placeToasts();
  return gone;
}
window.addEventListener('resize', () => { placeToasts(); placePop(); });

// ---------------- 弹窗：可叠放；Esc、点遮罩关闭；焦点困在弹窗里，关闭后回到原处 ----------------
const DLG = [];
function syncInert() {
  const top = DLG.at(-1);
  for (const id of ['rail', 'main', 'dlPop', 'toasts']) { const el = $('#' + id); if (el) el.inert = !!top; }
  DLG.forEach(d => { d.el.inert = d !== top; });
}
/** d = { render() 返回弹窗内部 HTML, cls: 'w'|'n', side 从右侧滑出, busy(), onClose(result), dismiss } */
function openDlg(d) {
  d.trigger = document.activeElement;
  const scrim = document.createElement('div');
  scrim.className = 'scrim' + (d.side ? ' dr' : '') + (APP.classList.contains('live') ? ' fx-in' : '');
  scrim.innerHTML = `<div class="dlg ${d.cls || ''}" role="dialog" aria-modal="true"></div>`;
  d.el = scrim; d.box = scrim.firstChild;
  scrim.addEventListener('pointerdown', e => { if (e.target === scrim && d.dismiss !== false) closeDlg(d, undefined); });
  $('#dlgRoot').appendChild(scrim);
  DLG.push(d);
  drawDlg(d);
  syncInert();
  requestAnimationFrame(() => (d.box.querySelector('[data-af]') || d.box.querySelector('input:not([disabled]),select,textarea,button:not([disabled])'))?.focus({ preventScroll: true }));
  return d;
}
function drawDlg(d) {
  if (!d?.box?.isConnected) return;
  const inside = d.box.contains(document.activeElement);
  morph(d.box, d.render());
  // 刚点的按钮做完就消失或变灰时，焦点留在弹窗里，键盘才能接着用
  const now = document.activeElement;
  if (inside && d === topDlg() && (!d.box.contains(now) || now.disabled)) { d.box.tabIndex = -1; d.box.focus({ preventScroll: true }); }
  const h = d.box.querySelector('h2'); if (h) { h.id ||= 'dlg-h-' + DLG.indexOf(d); d.box.setAttribute('aria-labelledby', h.id); }
  d.box.className = 'dlg ' + (d.cls || '');
  syncIndIn(d.box);
}
function syncIndIn(root) { if (root) syncInd(); }
function closeDlg(d = DLG.at(-1), result) {
  if (!d || !DLG.includes(d)) return false;
  if (d.busy?.()) return false;
  DLG.splice(DLG.indexOf(d), 1);
  const s = d.el;
  s.classList.remove('fx-in'); s.classList.add('fx-out');
  setTimeout(() => s.remove(), reduceMotion() || !APP.classList.contains('live') ? 0 : 130);
  syncInert();
  const back = d.trigger;
  if (back?.isConnected && !back.disabled && !back.closest('[inert]')) back.focus({ preventScroll: true }); else (DLG.at(-1)?.box || APP).focus({ preventScroll: true });
  d.onClose?.(result);
  return true;
}
const topDlg = () => DLG.at(-1);
const redrawDlgs = () => DLG.forEach(drawDlg);
on('dlg-x', () => closeDlg(topDlg(), undefined));
on('dlg-ok', el => closeDlg(topDlg(), el.dataset.v ?? true));
document.addEventListener('keydown', e => {
  const d = topDlg();
  if (!d || e.key !== 'Tab') return;
  const f = $$('button:not([disabled]),input:not([disabled]):not([type=hidden]),select:not([disabled]),textarea:not([disabled]),a[href],[tabindex="0"]', d.box).filter(x => x.offsetParent);
  if (!f.length) return;
  if (e.shiftKey && document.activeElement === f[0]) { e.preventDefault(); f.at(-1).focus(); }
  else if (!e.shiftKey && document.activeElement === f.at(-1)) { e.preventDefault(); f[0].focus(); }
});
const dlgHead = (title, sub) => `<header class="dh"><div><h2>${esc(title)}</h2>${sub ? `<p>${esc(sub)}</p>` : ''}</div><button type="button" class="icb bare" data-act="dlg-x" aria-label="关闭" title="关闭（Esc）">${ic('x')}</button></header>`;
/** 确认框：返回 Promise<boolean>。list 为要逐条列出的内容，每项是文字，或者 { t 名称, d 说明 } */
function ask({ title, text = '', list = [], ok = '确定', cancel = '取消', danger = false, note = '' }) {
  return new Promise(res => openDlg({
    cls: 'n',
    render: () => `${dlgHead(title)}<div class="db">${text ? `<p style="white-space:pre-line">${esc(text)}</p>` : ''}${list.length ? `<ul class="pan mini">${list.map(x => x.t === undefined ? `<li><span class="wrap">${esc(x)}</span></li>` : `<li><span class="wrap">${esc(x.t)}</span><span class="dim">${esc(x.d)}</span></li>`).join('')}</ul>` : ''}${note ? `<p class="dim" style="font-size:12.5px;white-space:pre-line">${esc(note)}</p>` : ''}</div>
      <footer class="df"><span class="end"><button type="button" class="btn" data-act="dlg-x">${esc(cancel)}</button><button type="button" class="btn ${danger ? 'dan' : 'pri'}" data-act="dlg-ok" data-af>${esc(ok)}</button></span></footer>`,
    onClose: r => res(r === true || r === 'true'),
  }));
}
/** 多选一：buttons = [{ v, t, pri }]，取消返回 null */
function choose({ title, text = '', html = '', buttons, cls = 'n' }) {
  return new Promise(res => openDlg({
    cls,
    render: () => `${dlgHead(title)}<div class="db">${text ? `<p style="white-space:pre-line">${esc(text)}</p>` : ''}${html}</div>
      <footer class="df"><button type="button" class="btn gho" data-act="dlg-x">取消</button><span class="end">${buttons.map(b => `<button type="button" class="btn ${b.pri ? 'pri' : ''}" data-act="dlg-ok" data-v="${esc(b.v)}"${b.pri ? ' data-af' : ''}>${esc(b.t)}</button>`).join('')}</span></footer>`,
    onClose: r => res(r === undefined || r === true ? null : r),
  }));
}

// ---------------- 文件夹选择 ----------------
function pickFolder({ title = '选择文件夹', start = '', hint = '' } = {}) {
  return new Promise(res => {
    const parentOf = p => {
      const clean = String(p || '').replace(/[\\/]+$/, '');
      if (!clean || /^[A-Za-z]:$/.test(clean)) return '';
      const i = Math.max(clean.lastIndexOf('\\'), clean.lastIndexOf('/'));
      if (i < 0) return '';
      const up = clean.slice(0, i);
      return /^[A-Za-z]:$/.test(up) ? up + '\\' : up;
    };
    const F = { cur: '', pick: '', list: null, err: '', parent: '', note: '', req: 0 };
    const load = async (p, { fallback = false, note = '' } = {}) => {
      // 读得快就直接换上新目录；超过 0.2 秒才换成加载提示，列表不会每进一层都空一下
      const req = ++F.req, slow = setTimeout(() => { if (req === F.req) { F.list = null; F.err = ''; F.pick = ''; drawDlg(d); } }, 200);
      try {
        const r = await api('/api/browse?path=' + encodeURIComponent(p || '') + (fallback ? '&fallback=1' : ''));
        if (req !== F.req) return;
        F.err = ''; F.cur = r.current || ''; F.parent = r.parent || ''; F.list = r.entries || [];
        F.note = note || (fallback && r.fallback && p ? (F.cur ? '原目录不存在，已定位到附近目录。' : '原目录不存在，请从下方重新选择。') : '');
      } catch (e) {
        if (req !== F.req) return;
        if (fallback && p) {
          clearTimeout(slow);
          return load('', { fallback: false, note: '原目录不存在，请从下方重新选择。' });
        }
        F.cur = p || ''; F.parent = parentOf(p); F.err = e.message; F.list = []; F.note = '';
        log('读取目录失败：' + e.message, 'err', { quiet: true });
      } finally { clearTimeout(slow); }
      F.pick = ''; drawDlg(d);
      d.box.querySelector('.fdl')?.scrollTo(0, 0);
    };
    const chosen = () => F.err ? '' : (F.pick || F.cur);
    const d = openDlg({
      cls: '',
      render: () => {
        const crumbs = F.cur ? F.cur.split(/[\\/]/).filter(Boolean) : [];
        const crumbHtml = `<button type="button" class="cb" data-act="fd-go" data-p="">此电脑</button>` + crumbs.map((c, i) => `<span class="dim">\\</span><button type="button" class="cb" data-act="fd-go" data-p="${esc(crumbs.slice(0, i + 1).join('\\') + (i === 0 ? '\\' : ''))}">${esc(c)}</button>`).join('');
        const rows = F.list === null ? `<li><div class="empty" style="padding:30px"><span class="spin"></span>正在读取目录…</div></li>`
          : F.err ? `<li><div class="empty" role="alert" style="padding:30px"><b>无法读取这个目录</b><span>${esc(F.err)}</span><button type="button" class="btn sm" data-act="fd-go" data-p="">回到此电脑</button></div></li>`
          : F.list.length ? F.list.map(e => `<li data-key="${esc(e.path)}"><button type="button" data-act="fd-pick" data-p="${esc(e.path)}" aria-pressed="${F.pick === e.path}">${ic('folder')}<span class="grow wrap">${esc(e.name)}</span></button><button type="button" class="icb bare" data-act="fd-go" data-p="${esc(e.path)}" aria-label="进入 ${esc(e.name)}" title="进入">${ic('chev', 'transform:rotate(-90deg)')}</button></li>`).join('')
          : `<li><div class="empty" style="padding:30px">这个文件夹是空的</div></li>`;
        return `${dlgHead(title, hint)}<div class="db"><div class="cr">${crumbHtml}</div><ul class="pan fdl">${rows}</ul><p class="dim" style="font-size:12.5px">${esc(F.note)}单击选中，双击或点右侧箭头进入。</p></div>
          <footer class="df"><button type="button" class="btn gho" data-act="fd-go" data-p="${esc(F.parent)}"${attr('disabled', !F.cur)}>${ic('chev', 'transform:rotate(90deg)')}上一级</button><span class="end"><button type="button" class="btn" data-act="dlg-x">取消</button><button type="button" class="btn pri" data-act="fd-ok"${attr('disabled', !chosen())}>选择${chosen() ? '「' + esc(chosen().split(/[\\/]/).filter(Boolean).pop() || chosen()) + '」' : '此文件夹'}</button></span></footer>`;
      },
      onClose: r => { F.req++; res(typeof r === 'string' ? r : null); },
    });
    d.F = F; d.load = load;
    d.box.addEventListener('dblclick', e => { const b = e.target.closest('[data-act="fd-pick"]'); if (b) load(b.dataset.p); });
    d.box.addEventListener('keydown', e => { const b = e.target.closest('[data-act="fd-pick"]'); if (b && e.key === 'Enter') { e.preventDefault(); load(b.dataset.p); } });
    load(start, { fallback: true });
  });
}
on('fd-go', el => topDlg()?.load?.(el.dataset.p));
on('fd-pick', el => { const d = topDlg(); if (!d?.F) return; d.F.pick = el.dataset.p; drawDlg(d); });
on('fd-ok', () => { const d = topDlg(); if (d?.F) closeDlg(d, d.F.pick || d.F.cur); });

// ---------------- 下载任务（后端维护进度；有任务时轮询） ----------------
const DL = { tasks: [], open: false, timer: null, grace: 0, seenDone: new Set(), retry: new Map() };
const dlKeyForForge = (id, version) => `forge-${id}-${version}`;
function watchDownloads() {
  // 发起操作后后端可能先查版本信息才开始下载：前 20 秒即使没有任务也继续轮询
  DL.grace = Date.now() + 20000;
  if (DL.timer) return;
  const tick = async () => {
    let running = false;
    try {
      const r = await api('/api/downloads');
      DL.tasks = r.tasks || [];
      running = DL.tasks.some(t => t.status === 'running');
      for (const t of DL.tasks) {
        if (t.status === 'running') DL.seenDone.delete(t.key);
        if (t.status === 'done' && !DL.seenDone.has(t.key)) {
          DL.seenDone.add(t.key);
          setTimeout(() => { api('/api/downloads/dismiss', { method: 'POST', body: JSON.stringify({ key: t.key }) }).catch(() => {}); DL.tasks = DL.tasks.filter(x => x.key !== t.key || x.status !== 'done'); drawDownloads(); }, 8000);
        }
      }
      drawDownloads();
    } catch { /* 下次再试 */ }
    DL.timer = running || Date.now() < DL.grace ? setTimeout(tick, running ? 600 : 1000) : null;
  };
  DL.timer = setTimeout(tick, 150);
}
function placePop() {
  const p = $('#dlPop');
  p.style.bottom = (($('#foot').offsetHeight || 34) + (LG.open ? LG.h : 0) + 8) + 'px';
}
function closePop() { if (DL.open) { DL.open = false; drawDownloads(); } }
function drawDownloads() {
  const ts = DL.tasks, run = ts.filter(t => t.status === 'running'), err = ts.filter(t => t.status === 'error');
  const btn = $('#dlBtn');
  btn.hidden = !ts.length;
  if (!ts.length && DL.open) DL.open = false;
  const tot = run.reduce((s, t) => s + (t.total || 0), 0), got = run.reduce((s, t) => s + (t.total ? t.received : 0), 0);
  const pct = tot ? Math.floor(got / tot * 100) : 0;
  morph(btn, (err.length ? `<span class="bad" style="display:grid">${ic('warn')}</span>` : '') + (run.length ? `正在下载 ${run.length} 项` : err.length ? `${err.length} 项下载失败` : '下载任务') + (run.length && tot ? `<span class="bar" style="width:90px"><i style="width:${pct}%"></i></span><span class="num" style="min-width:4ch;text-align:right">${pct}%</span>` : ''));
  btn.setAttribute('aria-expanded', String(DL.open));
  const pop = $('#dlPop');
  const wasOpen = !pop.hidden;
  pop.hidden = !DL.open;
  if (!DL.open) return;
  if (!wasOpen && APP.classList.contains('live')) { pop.classList.remove('fx-in'); void pop.offsetWidth; pop.classList.add('fx-in'); }
  placePop();
  const item = t => {
    const pctT = t.total ? Math.min(100, t.received / t.total * 100) : (t.status === 'done' ? 100 : 0);
    const left = t.status === 'running'
      ? (t.total ? `${fmtSize(t.received)} / ${fmtSize(t.total)}（${pctT.toFixed(pctT >= 10 ? 0 : 1)}%）` : t.received ? fmtSize(t.received) : '正在连接…')
      : t.status === 'done' ? (t.file ? '已保存到压缩包目录' : '已完成') : t.status === 'cancelled' ? '已取消，已下载的部分会保留' : (t.error || '下载失败');
    const right = t.status === 'running' ? [t.speed ? fmtSize(t.speed) + '/s' : '', t.attempt > 1 ? `第 ${t.attempt}/${t.maxAttempts} 次尝试` : '', t.host].filter(Boolean).join(' · ') : (t.elapsedMs ? '用时 ' + fmtDur(t.elapsedMs) : '');
    const k = esc(t.key);
    return `<li data-key="${k}" style="display:grid;gap:6px;padding:12px 10px 12px 16px;border-bottom:1px solid var(--line)">
      <div style="display:flex;align-items:center;gap:8px;min-height:28px">${t.status === 'done' ? `<span class="ok" style="display:grid">${ic('chk')}</span>` : t.status === 'error' ? `<span class="bad" style="display:grid">${ic('warn')}</span>` : ''}<b class="grow wrap">${esc(t.label)}</b>
      ${t.status === 'running' ? `<button type="button" class="btn gho sm" data-act="dl-cancel" data-k="${k}">取消</button>` : ''}
      ${t.status === 'error' && t.pageUrl ? `<button type="button" class="btn gho sm" data-act="dl-web" data-k="${k}" title="在浏览器下载，完成后拖进窗口安装">浏览器下载</button>` : ''}
      ${t.status === 'error' || t.status === 'cancelled' ? `<button type="button" class="btn sm" data-act="dl-retry" data-k="${k}">重试</button>` : ''}
      ${t.status !== 'running' ? `<button type="button" class="icb bare" data-act="dl-x" data-k="${k}" aria-label="从列表移除" title="从列表移除">${ic('x')}</button>` : ''}</div>
      ${t.status === 'running' ? `<span class="bar${t.total ? '' : ' ind'}" style="margin-right:8px"><i style="width:${t.total ? pctT.toFixed(1) : 34}%"></i></span>` : ''}
      <div class="dim" style="display:flex;flex-wrap:wrap;gap:2px 12px;padding-right:8px;font-size:12px"><span class="${t.status === 'error' ? 'bad' : ''}">${esc(left)}</span><span class="push">${esc(right)}</span></div></li>`;
  };
  morph(pop, `<header style="display:flex;align-items:center;gap:8px;padding:10px 8px 10px 16px;border-bottom:1px solid var(--line)"><b>下载任务</b><span class="push"></span>${ts.some(t => t.status !== 'running') ? '<button type="button" class="btn gho sm" data-act="dl-clear">清除已结束</button>' : ''}<button type="button" class="icb bare" data-act="dl-hide" aria-label="收起下载任务" title="收起">${ic('chev')}</button></header><ul style="max-height:340px;overflow:auto">${ts.map(item).join('')}</ul>`);
}
$('#dlBtn').addEventListener('click', () => { DL.open = !DL.open; drawDownloads(); });
on('dl-hide', () => { DL.open = false; drawDownloads(); $('#dlBtn').focus(); });
on('dl-clear', async () => {
  const ended = DL.tasks.filter(t => t.status !== 'running');
  await Promise.all(ended.map(t => post('/api/downloads/dismiss', { key: t.key }).catch(() => {})));
  DL.tasks = DL.tasks.filter(t => t.status === 'running'); drawDownloads();
});
on('dl-x', async el => { await post('/api/downloads/dismiss', { key: el.dataset.k }).catch(() => {}); DL.tasks = DL.tasks.filter(t => t.key !== el.dataset.k); drawDownloads(); });
on('dl-cancel', async el => {
  el.disabled = true;
  await post('/api/downloads/cancel', { key: el.dataset.k }).catch(e => log(e.message, 'err'));
  log('已请求取消下载，已下载的部分会保留，重试时接着下载', 'warn');
  watchDownloads();
});
on('dl-web', el => { const t = DL.tasks.find(x => x.key === el.dataset.k); if (t?.pageUrl) post('/api/open-external', { url: t.pageUrl }).catch(e => log('打开浏览器失败：' + e.message, 'err')); });
on('dl-retry', async el => {
  const key = el.dataset.k;
  await post('/api/downloads/dismiss', { key }).catch(() => {});
  DL.tasks = DL.tasks.filter(t => t.key !== key); drawDownloads();
  const again = DL.retry.get(key);
  if (again) { again(); return; }
  const m = /^forge-(\d+)-(.+)$/.exec(key);
  if (!m) { log('请回到原来的页面重新开始这个下载', 'warn'); return; }
  if (!await ensureArchiveDir()) return;
  log(`重新下载 Forge 模组 #${m[1]} v${m[2]}（从已下载的部分继续）…`);
  watchDownloads();
  try { const r = await post('/api/forge/download', { id: m[1], version: m[2] }); log('下载完成：' + r.file + '，在「模组 → 压缩包」里安装', 'ok'); toast('下载完成：' + r.file); await loadArchives(); }
  catch (e) { log('下载失败：' + e.message, 'err'); }
});
document.addEventListener('pointerdown', e => { if (DL.open && !$('#dlPop').contains(e.target) && !$('#dlBtn').contains(e.target)) closePop(); }, true);

// ---------------- 拖放安装（桌面端由 api.js 接管窗口拖放事件；浏览器预览走 HTML5 拖放） ----------------
(function dragDrop() {
  const dz = $('#dropzone');
  let depth = 0;
  const has = e => [...(e.dataTransfer?.types || [])].includes('Files');
  document.addEventListener('dragenter', e => { if (!has(e)) return; e.preventDefault(); depth++; dz.classList.add('drag'); });
  document.addEventListener('dragover', e => { if (has(e)) e.preventDefault(); });
  document.addEventListener('dragleave', () => { if (depth > 0 && --depth === 0) dz.classList.remove('drag'); });
  document.addEventListener('drop', e => { e.preventDefault(); depth = 0; dz.classList.remove('drag'); });
  dz.addEventListener('click', () => dz.classList.remove('drag'));
})();

// ---------------- 快捷键 ----------------
document.addEventListener('keydown', e => {
  if (e.defaultPrevented || e.isComposing) return;
  if (e.key === 'Escape') {
    if (document.querySelector('select:open')) return;
    if (DLG.length) { const d = topDlg(); if (d.dismiss !== false) closeDlg(d, undefined); e.preventDefault(); return; }
    if (DL.open) { closePop(); $('#dlBtn').focus(); e.preventDefault(); return; }
  }
  if (DLG.length) return;
  if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey) {
    const k = e.key.toLowerCase();
    if (e.key === '`' || e.code === 'Backquote') { setLogOpen(!LG.open); e.preventDefault(); }
    else if (k === 'b') { setLook('layout', Look.layout === 'top' ? 'side' : 'top'); e.preventDefault(); }
    else if (k === 'f') { const i = $(`.screen[data-page="${U.page}"] .srch .fld`); if (i) { e.preventDefault(); i.focus(); i.select(); } }
  }
});
// 聚焦的按钮被禁用或被替换后焦点会掉到 body，收回到界面根部，快捷键才不会失灵
document.addEventListener('focusout', () => setTimeout(() => { if (document.activeElement === document.body && !DLG.length) APP.focus({ preventScroll: true }); }, 0));

// ---------------- 通用小部件 ----------------
/** 搜索框：带清空按钮，Esc 清空 */
const srch = (bind, ph, label, val) => `<label class="srch">${ic('search')}<input class="fld" type="text" data-bind="${bind}" data-input="${bind}" placeholder="${esc(ph)}" aria-label="${esc(label)}" value="${esc(val || '')}"${val ? '' : ''}>${val ? `<button type="button" class="icb bare" data-act="clear" data-k="${bind}" aria-label="清空搜索" title="清空（Esc）">${ic('x')}</button>` : ''}</label>`;
on('clear', el => { setPath(U, el.dataset.k, ''); ACT[el.dataset.k]?.(); rerender(U.page); el.closest('.srch')?.querySelector('input')?.focus(); });
APP.addEventListener('keydown', e => {
  if (e.key === 'Escape' && e.target.matches?.('.srch .fld') && e.target.value) { e.preventDefault(); e.stopPropagation(); e.target.value = ''; e.target.dispatchEvent(new Event('input', { bubbles: true })); }
}, true);
// 尺寸稳定：下面几个小部件都按「可能出现的最长文字」留好宽度，切换选项时不推动旁边的控件（规则见 docs/DEVELOPMENT.md）
/** 选中后会加粗的文字：占住加粗后的宽度 */
const lb = t => `<span class="lb" data-t="${esc(t)}">${esc(t)}</span>`;
/** 文字会变的按钮内容：alts 是其他可能出现的文字，spin 表示其中有带加载圈的。加载圈要和文字一起显示时写 class="spin on" */
const hold = (inner, alts, spin) => `<span class="hold${spin ? ' sp' : ''}" data-w="${esc(alts.join('\n'))}"><span>${inner}</span></span>`;
/** 数量按总数的位数留宽度 */
const digits = n => `--nd:${String(Math.max(0, n || 0)).length}`;
/** 分段按钮组：items = [值, 文字, 数量?, 图标 HTML?]，max 是数量可能达到的最大值 */
const seg = (items, cur, act, extra = '', max = Math.max(0, ...items.map(i => i[2] || 0))) => `<div class="seg${extra}" data-ind role="group" style="${digits(max)}">${items.map(([v, t, n, icon]) => `<button type="button" data-act="${act}" data-v="${esc(v)}" aria-pressed="${String(v) === String(cur)}">${icon || ''}${lb(t)}${n == null ? '' : ` <span class="num">${n}</span>`}</button>`).join('')}</div>`;
/** 下拉框（选项 [值, 文字]，值相等的会选中）。宽度按最长的选项；选项联网后才有、或者名字可能很长时，用 w 写死宽度 */
const sel = (bind, opts, cur, label, extra = '', w = 0) => {
  const box = `<select class="sel${extra}" data-bind="${bind}" data-change="${bind}" aria-label="${esc(label)}">${opts.map(o => Array.isArray(o) ? `<option value="${esc(o[0])}"${attr('selected', String(o[0]) === String(cur))}${o[2] ? ' disabled' : ''}>${esc(o[1])}</option>` : o).join('')}</select>`;
  if (/full|grow/.test(extra)) return box;
  const words = w ? '' : opts.flatMap(o => Array.isArray(o) ? [esc(o[1])] : [...o.matchAll(/<option[^>]*>([^<]*)/g)].map(m => m[1])).join('\n');
  return `<span class="selw"${w ? ` style="width:${w}px"` : ''}>${words ? `<span class="wg" aria-hidden="true">${words}</span>` : ''}${box}</span>`;
};
/** 开关 */
const sw = (on, act, label, data = '', o = {}) => `<button type="button" role="switch" class="sw${o.wait ? ' wait' : ''}" aria-checked="${on}" aria-label="${esc(label)}"${o.title ? ` title="${esc(o.title)}"` : ''} data-act="${act}"${data}${attr('disabled', o.dis)}></button>`;
const tick = (checked, act, data = '', label = '', o = {}) => `<input type="checkbox" class="ck"${attr('checked', checked)}${o.mixed ? ' data-mixed' : ''} data-change="${act}"${data}${label ? ` aria-label="${esc(label)}"` : ''}${attr('disabled', o.dis)}>`;
/** 折叠区：.fold 的高度过渡 */
const fold = (open, inner) => `<div class="fold${open ? ' open' : ''}"><div>${inner}</div></div>`;
