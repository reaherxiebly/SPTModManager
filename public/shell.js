/*
 * 界面外壳（Material Design 3 Expressive）：
 * - 驱动 <m3e-theme> 动态配色（种子色、主题风格、深浅模式、对比度、Expressive 弹簧动效）
 * - 主题只在设置页「外观」卡片里设置；侧栏底部的外观按钮显示当前主题，点击跳到该卡片
 * - 导航布局（M3 展开式导航轨 ⇄ 顶部应用栏，View Transitions 过渡）
 * - 页面头部标题、底部日志抽屉与状态栏、Snackbar 错误提示、弹窗键盘操作、拖放提示
 */
(function () {
  'use strict';
  const root = document.documentElement;
  const q = s => document.querySelector(s);
  const qa = s => [...document.querySelectorAll(s)];
  const KEY = {
    theme: 'spt-mm.theme',
    seed: 'spt-mm.seed',
    variant: 'spt-mm.variant',
    motion: 'spt-mm.motion',
    contrast: 'spt-mm.contrast',
    layout: 'spt-mm.layout',
    log: 'spt-mm.log',
    logH: 'spt-mm.logH',
    card: 'spt-mm.card.',
    tab: 'spt-mm.tab.',
  };
  const store = {
    get(k, d) { try { const v = localStorage.getItem(k); return v === null ? d : v; } catch { return d; } },
    set(k, v) { try { localStorage.setItem(k, v); } catch { /* 存储不可用时仅本次生效 */ } },
  };
  const motionOk = () => !matchMedia('(prefers-reduced-motion: reduce)').matches && typeof document.startViewTransition === 'function';
  const shown = el => !!el && el.getClientRects().length > 0 && (el.checkVisibility ? el.checkVisibility({ checkVisibilityCSS: true }) : true);

  // 保留原生按钮的键盘语义，由 M3E 根据实际按下位置绘制选中指示器。
  qa('#nav [data-page], .seg button').forEach((button, i) => {
    button.id ||= 'choice-' + i;
    const indicator = document.createElement('m3e-selection-indicator');
    indicator.setAttribute('for', button.id);
    indicator.toggleAttribute('selected', button.classList.contains('active'));
    button.prepend(indicator);
  });
  function markSelected(button, selected) {
    button.classList.toggle('active', selected);
    button.querySelector('m3e-selection-indicator')?.toggleAttribute('selected', selected);
  }
  function setRadio(button, selected) {
    markSelected(button, selected);
    button.setAttribute('aria-checked', String(selected));
    button.tabIndex = selected ? 0 : -1;
  }

  // ---------------- 弹出层（通用定位 / 关闭，Esc 与点击外部关闭） ----------------
  let pop = null;
  function placePop(el, anchor, align) {
    const r = anchor.getBoundingClientRect();
    el.style.left = '0px'; el.style.top = '0px';
    const w = el.offsetWidth, h = el.offsetHeight, gap = 8, pad = 10;
    let left = align === 'right' ? r.right - w : r.left;
    left = Math.min(Math.max(pad, left), window.innerWidth - w - pad);
    let top = r.bottom + gap;
    if (top + h > window.innerHeight - pad) top = Math.max(pad, r.top - h - gap);
    el.style.left = Math.round(left) + 'px';
    el.style.top = Math.round(top) + 'px';
  }
  function openPop(el, anchor, opts = {}) {
    closePop();
    opts.open?.();
    anchor.setAttribute('aria-expanded', 'true');
    placePop(el, anchor, opts.align);
    pop = { el, anchor, onClose: opts.close };
    if (opts.focusFirst) el.querySelector('button:not([disabled]), m3e-button:not([disabled])')?.focus();
  }
  function closePop(restoreFocus) {
    if (!pop) return;
    const p = pop; pop = null;
    p.anchor.setAttribute('aria-expanded', 'false');
    p.onClose?.();
    p.el.style.left = p.el.style.top = '';
    if (restoreFocus) p.anchor.focus();
  }
  document.addEventListener('pointerdown', e => {
    if (pop && !pop.el.contains(e.target) && !pop.anchor.contains(e.target)) closePop();
  }, true);
  window.addEventListener('resize', () => closePop());
  window.addEventListener('blur', () => closePop());

  // ---------------- Material Design 3 Expressive 动态主题 ----------------
  const mqDark = matchMedia('(prefers-color-scheme: dark)');
  const THEME_LABEL = { system: '跟随系统', light: '浅色', dark: '深色' };
  const SEED_PRESETS = {
    '#3B6858': { name: '战术松绿', variant: 'tonal-spot' },
    '#355CA8': { name: '钴蓝工坊', variant: 'tonal-spot' },
    '#8E5D28': { name: '沙丘琥珀', variant: 'tonal-spot' },
    '#6750A4': { name: '紫韵表达', variant: 'tonal-spot' },
    '#5E6368': { name: '极简石墨', variant: 'monochrome' },
  };
  const m3eTheme = q('#m3eTheme');
  let themePref = /^(system|light|dark)$/.test(store.get(KEY.theme, 'system')) ? store.get(KEY.theme, 'system') : 'system';
  let seedColor = SEED_PRESETS[store.get(KEY.seed, '#3B6858')] ? store.get(KEY.seed, '#3B6858') : '#3B6858';
  let themeVariant = SEED_PRESETS[seedColor].variant;
  let motionPref = /^(expressive|standard)$/.test(store.get(KEY.motion, 'expressive')) ? store.get(KEY.motion, 'expressive') : 'expressive';
  let contrastPref = /^(standard|medium|high)$/.test(store.get(KEY.contrast, 'standard')) ? store.get(KEY.contrast, 'standard') : 'standard';

  const themeBtn = q('#themeBtn');
  const resolvedTheme = () => themePref === 'system' ? (mqDark.matches ? 'dark' : 'light') : themePref;

  function syncM3eTheme() {
    if (!m3eTheme) return;
    const scheme = themePref === 'system' ? 'auto' : themePref;
    if (m3eTheme.getAttribute('scheme') !== scheme) m3eTheme.setAttribute('scheme', scheme);
    if (m3eTheme.getAttribute('color') !== seedColor) m3eTheme.setAttribute('color', seedColor);
    if (m3eTheme.getAttribute('variant') !== themeVariant) m3eTheme.setAttribute('variant', themeVariant);
    if (m3eTheme.getAttribute('motion') !== motionPref) m3eTheme.setAttribute('motion', motionPref);
    if (m3eTheme.getAttribute('contrast') !== contrastPref) m3eTheme.setAttribute('contrast', contrastPref);
  }

  function renderThemeUi() {
    root.dataset.themePref = themePref;
    root.dataset.contrast = contrastPref;
    const seedInfo = SEED_PRESETS[seedColor] || SEED_PRESETS['#3B6858'];
    q('#themeLabel').textContent = `${THEME_LABEL[themePref]} · ${seedInfo.name}`;
    themeBtn.title = `外观：${THEME_LABEL[themePref]}（${seedInfo.name}）· 点击打开「设置 → 外观」`;
    themeBtn.setAttribute('aria-label', themeBtn.title);
    qa('button[data-theme-pref]').forEach(b => setRadio(b, b.dataset.themePref === themePref));
    qa('button[data-seed-color]').forEach(b => setRadio(b, b.dataset.seedColor === seedColor));
    qa('button[data-motion-pref]').forEach(b => setRadio(b, b.dataset.motionPref === motionPref));
    qa('button[data-contrast-pref]').forEach(b => setRadio(b, b.dataset.contrastPref === contrastPref));
  }

  function applyTheme(animate) {
    const next = resolvedTheme();
    const commit = () => {
      root.dataset.theme = next;
      syncM3eTheme();
      renderThemeUi();
    };
    if (!animate || !motionOk()) { commit(); return; }
    root.classList.add('vt-theme');
    try {
      const vt = document.startViewTransition(commit);
      vt.ready?.catch(() => {});
      vt.finished.catch(() => {}).finally(() => root.classList.remove('vt-theme'));
    } catch { commit(); root.classList.remove('vt-theme'); }
  }

  function syncNativeTheme() {
    try {
      const win = window.__TAURI__?.window?.getCurrentWindow?.();
      const r = win?.setTheme?.(themePref === 'system' ? null : themePref);
      if (r && typeof r.catch === 'function') r.catch(() => { });
    } catch { /* 非桌面环境 */ }
  }

  function setThemePref(p) {
    if (!THEME_LABEL[p]) return;
    themePref = p; store.set(KEY.theme, p);
    syncNativeTheme();
    applyTheme(true);
  }

  function setSeedColor(hex) {
    const preset = SEED_PRESETS[hex];
    if (!preset) return;
    seedColor = hex;
    themeVariant = preset.variant;
    store.set(KEY.seed, seedColor);
    store.set(KEY.variant, themeVariant);
    applyTheme(true);
  }

  function setMotionPref(m) {
    if (m !== 'expressive' && m !== 'standard') return;
    motionPref = m;
    store.set(KEY.motion, m);
    syncM3eTheme();
    renderThemeUi();
  }

  function setContrastPref(c) {
    if (c !== 'standard' && c !== 'medium' && c !== 'high') return;
    contrastPref = c;
    store.set(KEY.contrast, c);
    applyTheme(true);
  }

  mqDark.addEventListener('change', () => { if (themePref === 'system') applyTheme(true); else renderThemeUi(); });
  // 侧栏底部的外观按钮只是快捷入口：跳到「设置 → 外观」（主题选项只保留这一处，避免两套控件）
  themeBtn.addEventListener('click', () => {
    q('#nav [data-page="settings"]')?.click();
    q('#appearanceCard')?.scrollIntoView({ block: 'start' });
  });

  // 设置页「外观」卡片
  document.addEventListener('click', e => {
    if (!e.target.closest('#appearanceCard')) return;
    const tb = e.target.closest('button[data-theme-pref]');
    if (tb) { setThemePref(tb.dataset.themePref); return; }
    const sb = e.target.closest('button[data-seed-color]');
    if (sb) { setSeedColor(sb.dataset.seedColor); return; }
    const mb = e.target.closest('button[data-motion-pref]');
    if (mb) { setMotionPref(mb.dataset.motionPref); return; }
    const cb = e.target.closest('button[data-contrast-pref]');
    if (cb) { setContrastPref(cb.dataset.contrastPref); return; }
    const lb = e.target.closest('button[data-layout-pref]');
    if (lb) { setLayout(lb.dataset.layoutPref, true); return; }
  });

  applyTheme(false);
  if (themePref !== 'system') syncNativeTheme();

  // ---------------- 导航布局：侧边栏 ⇄ 顶部 ----------------
  const nav = q('#nav'), toggle = q('#layoutToggle');
  let layout = root.dataset.layout === 'top' ? 'top' : 'side';
  function renderLayoutUi() {
    const top = layout === 'top';
    toggle.setAttribute('aria-pressed', String(top));
    toggle.title = top ? '切换到侧边导航（Ctrl+B）' : '切换到顶部导航（Ctrl+B）';
    qa('button[data-layout-pref]').forEach(b => setRadio(b, b.dataset.layoutPref === layout));
  }
  const LABEL_NAMES = qa('#nav [data-page]').map(b => 'vt-nl-' + b.dataset.page);
  (function injectVtStyle() {
    const s = document.createElement('style');
    s.textContent = LABEL_NAMES.map(n => `html.vt-layout::view-transition-group(${n}){z-index:6}`).join('') +
      'html.vt-layout::view-transition-group(vt-active){z-index:5}';
    document.head.appendChild(s);
  })();
  function activePill() {
    const btn = q('#nav [data-page].active');
    return btn && shown(btn) ? btn : null;
  }
  function tagVT(on) {
    qa('[data-vt-tag]').forEach(el => { el.style.viewTransitionName = ''; el.removeAttribute('data-vt-tag'); });
    if (!on) return;
    const pairs = qa('#nav [data-page] .nl').map(el => [el, 'vt-nl-' + el.parentElement.dataset.page]);
    pairs.push([q('.ph-title'), 'vt-ph-title'], [q('#runtimeBox'), 'vt-ph-rt'],
      [q('#content'), 'vt-content'], [q('#logDock'), 'vt-dock'], [q('#statusbar'), 'vt-status'], [activePill(), 'vt-active']);
    for (const [el, name] of pairs) {
      if (!el || !shown(el) || el.getBoundingClientRect().height <= 1) continue;
      el.style.viewTransitionName = name;
      el.setAttribute('data-vt-tag', '');
    }
  }
  let vtToken = 0;
  function setLayout(next, animate = true) {
    if (next !== 'top' && next !== 'side') return;
    if (next === layout) return;
    closePop();
    const commit = () => {
      layout = next;
      root.dataset.layout = next;
      store.set(KEY.layout, next);
      renderLayoutUi();
      if (document.activeElement.matches('[data-layout-pref]')) {
        document.activeElement.closest('.setting-row').scrollIntoView({ block: 'nearest' });
      }
    };
    const done = () => { window.fitArchiveListHeight?.(); };
    if (!animate || !motionOk()) { commit(); done(); return; }
    const token = ++vtToken;
    root.classList.add('vt-layout');
    tagVT(true);
    let t;
    try { t = document.startViewTransition(() => { commit(); tagVT(true); }); }
    catch { commit(); tagVT(false); root.classList.remove('vt-layout'); done(); return; }
    t.ready?.catch(() => {});
    t.finished.catch(() => {}).finally(() => {
      if (token !== vtToken) return;
      tagVT(false);
      root.classList.remove('vt-layout');
      done();
    });
  }
  toggle.addEventListener('click', () => setLayout(layout === 'top' ? 'side' : 'top'));
  renderLayoutUi();

  function showPage(name) {
    const page = document.getElementById('page-' + name);
    if (!page) return;
    qa('#nav [data-page]').forEach(b => {
      const on = b.dataset.page === name;
      markSelected(b, on);
      if (on) b.setAttribute('aria-current', 'page');
      else b.removeAttribute('aria-current');
    });
    qa('#content > .page').forEach(p => p.classList.toggle('active', p === page));
    q('#content').scrollTop = 0;
  }
  showPage(q('#nav .active').dataset.page);

  nav.addEventListener('wheel', e => {
    if (layout !== 'top' || nav.scrollWidth <= nav.clientWidth || Math.abs(e.deltaX) > Math.abs(e.deltaY)) return;
    nav.scrollLeft += e.deltaY;
    e.preventDefault();
  }, { passive: false });

  // ---------------- 页面头部标题同步 ----------------
  const heading = q('#pageHeading'), headingSub = q('#pageSub');
  function syncHeading() {
    const t = q('#content > .page.active .pageTitle');
    let title = '', sub = '';
    if (t) for (const n of t.childNodes) {
      if (n.nodeType === Node.TEXT_NODE) title += n.textContent;
      else if (n.nodeType === Node.ELEMENT_NODE) sub += (sub ? ' ' : '') + n.textContent;
    }
    heading.textContent = title.trim() || 'SPT 模组管理器';
    headingSub.textContent = sub.trim();
  }
  const headingObserver = new MutationObserver(syncHeading);
  qa('#content > .page').forEach(el => headingObserver.observe(el, { attributes: true, attributeFilter: ['class'] }));
  qa('.pageTitle').forEach(el => headingObserver.observe(el, { childList: true, characterData: true, subtree: true }));
  syncHeading();

  const appVer = q('#appVer');
  new MutationObserver(() => { q('#sbVer').textContent = appVer.textContent; }).observe(appVer, { childList: true, characterData: true, subtree: true });

  // ---------------- 日志面板 / 状态栏 / M3 Snackbar 错误提示 ----------------
  const logEl = q('#log'), logToggle = q('#logToggle'), logBadge = q('#logBadge'), logLast = q('#logLast'), logCount = q('#logCount');
  let unreadWarn = 0, unreadErr = 0;
  const logOpen = () => root.classList.contains('log-open');
  function renderBadge() {
    const n = unreadWarn + unreadErr;
    logBadge.hidden = !n;
    logBadge.textContent = n > 99 ? '99+' : String(n);
    logBadge.classList.toggle('err', unreadErr > 0);
    logToggle.title = (n ? `${n} 条未读的警告 / 错误 · ` : '') + '显示 / 隐藏日志（Ctrl+`）';
  }
  function setLogOpen(open) {
    if (!open && q('#logDock').contains(document.activeElement)) logToggle.focus();
    q('#logDock').inert = !open;
    root.classList.toggle('log-open', open);
    store.set(KEY.log, open ? '1' : '0');
    logToggle.setAttribute('aria-expanded', String(open));
    if (open) {
      unreadWarn = unreadErr = 0; renderBadge();
      requestAnimationFrame(() => { logEl.scrollTop = logEl.scrollHeight; });
    }
  }
  logToggle.addEventListener('click', () => setLogOpen(!logOpen()));
  logLast.addEventListener('click', () => setLogOpen(true));
  q('#logClose').addEventListener('click', () => setLogOpen(false));
  q('#logClear').addEventListener('click', () => { logEl.replaceChildren(); logCount.textContent = logLast.textContent = ''; });
  q('#logCopy').addEventListener('click', async e => {
    const b = e.currentTarget, text = logEl.innerText.trim();
    if (!text) return;
    try { await navigator.clipboard.writeText(text); b.textContent = '已复制'; }
    catch { b.textContent = '复制失败'; }
    setTimeout(() => { b.textContent = '复制'; }, 1400);
  });
  q('#logDock').inert = !logOpen();
  logToggle.setAttribute('aria-expanded', String(logOpen()));

  const resizer = q('#logResizer');
  const logMax = () => Math.floor(window.innerHeight * .65);
  const logHeight = () => Math.round(q('#logDock').getBoundingClientRect().height);
  function resizeLog(height) {
    const h = Math.min(logMax(), Math.max(120, Math.round(height)));
    root.style.setProperty('--log-h', h + 'px');
    return h;
  }
  resizer.setAttribute('aria-valuemin', '120');
  new ResizeObserver(() => {
    resizer.setAttribute('aria-valuemax', String(logMax()));
    resizer.setAttribute('aria-valuenow', String(Math.max(120, logHeight())));
  }).observe(q('#logDock'));
  resizer.addEventListener('keydown', e => {
    const heights = { ArrowUp: logHeight() + 24, ArrowDown: logHeight() - 24, Home: 120, End: logMax() };
    if (!Object.hasOwn(heights, e.key)) return;
    e.preventDefault();
    store.set(KEY.logH, String(resizeLog(heights[e.key])));
  });
  resizer.addEventListener('pointerdown', e => {
    if (!logOpen() || e.button !== 0) return;
    const startY = e.clientY, startH = logHeight();
    resizer.setPointerCapture(e.pointerId);
    root.classList.add('log-resizing');
    const move = ev => resizeLog(startH + startY - ev.clientY);
    resizer.addEventListener('pointermove', move);
    resizer.addEventListener('lostpointercapture', () => {
      root.classList.remove('log-resizing');
      resizer.removeEventListener('pointermove', move);
      store.set(KEY.logH, String(logHeight()));
    }, { once: true });
    e.preventDefault();
  });

  const toasts = q('#toasts');
  let lastToast = { msg: '', at: 0 };
  function dismissToast(t) {
    if (!t.isConnected || t.classList.contains('leaving')) return;
    t.classList.add('leaving');
    t.addEventListener('animationend', () => t.remove(), { once: true });
    setTimeout(() => t.remove(), 400);
  }
  function toast(msg, kind = 'err', ms = 6500) {
    const now = Date.now();
    if (msg === lastToast.msg && now - lastToast.at < 2000) return;
    lastToast = { msg, at: now };
    const t = document.createElement('div');
    t.className = 'toast ' + kind;
    t.setAttribute('role', kind === 'err' ? 'alert' : 'status');
    t.title = modalStack.length ? '点击关闭提示' : '点击查看日志';
    const m = document.createElement('div'); m.className = 't-msg'; m.textContent = msg;
    const x = document.createElement('button'); x.type = 'button'; x.className = 't-x'; x.setAttribute('aria-label', '关闭');
    if (modalStack.length) x.tabIndex = -1;
    x.innerHTML = '<svg class="ic"><use href="#i-x"/></svg>';
    t.append(m, x);
    t.addEventListener('click', e => { if (!modalStack.length && !x.contains(e.target)) setLogOpen(true); dismissToast(t); });
    toasts.appendChild(t);
    while (toasts.children.length > 4) toasts.firstElementChild.remove();
    let timer = setTimeout(() => dismissToast(t), ms);
    t.addEventListener('mouseenter', () => clearTimeout(timer));
    t.addEventListener('mouseleave', () => { timer = setTimeout(() => dismissToast(t), 2500); });
  }

  function onLog(time, msg, cls) {
    logLast.textContent = `[${time}] ${msg}`;
    logLast.className = 'sb-last ' + (cls || 'info');
    logCount.textContent = logEl.childElementCount ? logEl.childElementCount + ' 条' : '';
    if (!logOpen() && (cls === 'warn' || cls === 'err')) {
      if (cls === 'err') unreadErr++; else unreadWarn++;
      renderBadge();
    }
    if (cls === 'err') toast(msg, 'err');
  }

  // ---------------- 可折叠卡片 ----------------
  qa('.card[data-collapsible]').forEach(card => {
    const key = KEY.card + card.dataset.collapsible;
    const def = card.dataset.collapsedDefault === '1' ? '1' : '0';
    card.classList.toggle('collapsed', store.get(key, def) === '1');
    card.querySelector('.card-toggle').addEventListener('click', () => store.set(key, card.classList.toggle('collapsed') ? '1' : '0'));
  });
  const syncCardAria = card => card.querySelector('.card-toggle')?.setAttribute('aria-expanded', String(!card.classList.contains('collapsed')));
  const cardObserver = new MutationObserver(recs => recs.forEach(r => syncCardAria(r.target)));
  qa('.card.collapsible').forEach(card => { syncCardAria(card); cardObserver.observe(card, { attributes: true, attributeFilter: ['class'] }); });

  // ---------------- 列表搜索 ----------------
  qa('.search-bar').forEach(bar => {
    const input = bar.querySelector('input');
    const clear = document.createElement('m3e-icon-button');
    clear.setAttribute('size', 'extra-small');
    clear.setAttribute('aria-label', '清空搜索');
    clear.title = '清空搜索（Esc）';
    clear.innerHTML = '<svg class="ic" aria-hidden="true"><use href="#i-x"/></svg>';
    input.setAttribute('aria-keyshortcuts', 'Control+f');
    input.title = input.getAttribute('aria-label') + '（Ctrl+F）';
    bar.append(clear);
    bar.addEventListener('click', e => { if (!clear.contains(e.target)) input.focus(); });
    clear.addEventListener('click', () => {
      input.focus();
      input.value = '';
      input.dispatchEvent(new Event('input', { bubbles: true }));
      input.dispatchEvent(new Event('searchclear'));
    });
    input.addEventListener('keydown', e => {
      if (e.key !== 'Escape' || e.isComposing || !input.value) return;
      e.preventDefault();
      clear.click();
    });
  });

  // ---------------- 页内标签与单选组 ----------------
  function adjacentItem(e, items, vertical = false) {
    if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
    const index = items.indexOf(document.activeElement);
    if (index < 0) return;
    if (e.key === 'Home') return items[0];
    if (e.key === 'End') return items.at(-1);
    if (e.key === 'ArrowRight' || (vertical && e.key === 'ArrowDown')) return items[(index + 1) % items.length];
    if (e.key === 'ArrowLeft' || (vertical && e.key === 'ArrowUp')) return items[(index + items.length - 1) % items.length];
  }
  qa('[role="radiogroup"]').forEach(group => {
    const buttons = [...group.querySelectorAll('button[role="radio"]')];
    if (!buttons.length) return;
    buttons.forEach(b => b.tabIndex = b.getAttribute('aria-checked') === 'true' ? 0 : -1);
    group.addEventListener('keydown', e => {
      const next = adjacentItem(e, buttons.filter(b => !b.disabled && shown(b)), true);
      if (!next) return;
      e.preventDefault();
      next.focus();
      next.click();
    });
  });
  function selectTab(group, name, focus) {
    const bar = q(`[data-tabs="${group}"]`);
    if (!bar) return;
    const tabs = [...bar.querySelectorAll('[data-tab]')];
    if (!tabs.some(b => b.dataset.tab === name)) return;
    tabs.forEach(b => {
      const on = b.dataset.tab === name;
      markSelected(b, on);
      b.setAttribute('aria-selected', String(on));
      b.tabIndex = on ? 0 : -1;
      if (on && focus) b.focus();
    });
    qa(`[data-tab-panel^="${group}:"]`).forEach(p => { p.hidden = p.dataset.tabPanel !== group + ':' + name; });
    store.set(KEY.tab + group, name);
    bar.dispatchEvent(new CustomEvent('tabchange', { detail: { group, name } }));
  }
  qa('[data-tabs]').forEach(bar => {
    const group = bar.dataset.tabs;
    const tabs = [...bar.querySelectorAll('[data-tab]')];
    tabs.forEach(tab => {
      tab.id ||= group + '-' + tab.dataset.tab;
      const panels = qa(`[data-tab-panel="${group}:${tab.dataset.tab}"]`);
      panels.forEach((panel, i) => {
        panel.id ||= tab.id + '-panel-' + i;
        panel.setAttribute('role', 'tabpanel');
        panel.setAttribute('aria-labelledby', tab.id);
      });
      if (panels.length) tab.setAttribute('aria-controls', panels.map(p => p.id).join(' '));
    });
    bar.addEventListener('click', e => { const b = e.target.closest('[data-tab]'); if (b) selectTab(group, b.dataset.tab); });
    bar.addEventListener('keydown', e => {
      const next = adjacentItem(e, tabs.filter(b => !b.disabled && shown(b)));
      if (!next) return;
      selectTab(group, next.dataset.tab, true);
      e.preventDefault();
    });
    const saved = store.get(KEY.tab + group, '');
    const initial = tabs.find(b => b.dataset.tab === saved)?.dataset.tab || bar.querySelector('[data-tab].active')?.dataset.tab || tabs[0]?.dataset.tab;
    if (initial) selectTab(group, initial);
  });

  // ---------------- 弹窗辅助（Esc、点击遮罩、焦点归位） ----------------
  const masks = qa('.modal-mask');
  const modalStack = [];
  function closeModal(mask) {
    const cancel = mask.querySelector('[data-modal-cancel]');
    if (cancel) cancel.click(); else mask.classList.remove('show');
  }
  masks.forEach(mask => {
    mask.addEventListener('click', e => { if (e.target === mask) closeModal(mask); });
    new MutationObserver(() => {
      const index = modalStack.findIndex(item => item.mask === mask);
      const opening = mask.classList.contains('show');
      if (opening === (index >= 0)) return;
      let restore;
      if (opening) {
        modalStack.push({ mask, trigger: document.activeElement });
        mask.querySelector('.modal').scrollTop = 0;
      } else {
        restore = modalStack.splice(index, 1)[0].trigger;
        if (modalStack[index]) modalStack[index].trigger = restore;
      }
      const top = modalStack.at(-1)?.mask;
      q('#app').inert = q('#dlPanel').inert = !!top;
      toasts.querySelectorAll('.toast').forEach(t => {
        t.title = top ? '点击关闭提示' : '点击查看日志';
        t.querySelector('button').tabIndex = top ? -1 : 0;
      });
      masks.forEach(m => m.inert = m !== top);
      modalStack.forEach(({ mask }, i) => mask.style.zIndex = 100 + i);
      if (opening) {
        (mask.querySelector('input:not([readonly]):not([disabled])') || mask.querySelector('[data-modal-cancel]'))?.focus({ preventScroll: true });
      } else if (index === modalStack.length) {
        const fallback = top?.querySelector('[data-modal-cancel]') || activePill();
        (restore?.isConnected && shown(restore) && restore !== document.body ? restore : fallback)?.focus({ preventScroll: true });
      }
    }).observe(mask, { attributes: true, attributeFilter: ['class'] });
  });

  // 原生 selectedcontent 自动跟随选项，给长文件名留出可截断的文本容器。
  if ('HTMLSelectedContentElement' in window && CSS.supports('appearance: base-select')) {
    function syncSelectLabel(select) {
      if (!select || select.firstElementChild?.matches('button')) return;
      const label = document.createElement('button');
      label.type = 'button';
      label.append(document.createElement('selectedcontent'));
      select.prepend(label);
    }
    // 列表刷新会整体替换 options，Forge 弹窗还会重建 select 本身。
    const optionsObserver = new MutationObserver(records => {
      for (const { target } of records) syncSelectLabel(target);
    });
    qa('select:not(.sr-select, [multiple], [size])').forEach(select => {
      syncSelectLabel(select);
      optionsObserver.observe(select, { childList: true });
    });
    new MutationObserver(() => syncSelectLabel(q('#forgeLocalArchive')))
      .observe(q('#fVersions'), { childList: true });
  }

  // ---------------- 快捷键 ----------------
  document.addEventListener('keydown', e => {
    if (e.defaultPrevented || e.isComposing) return;
    // 先由原生下拉菜单处理 Escape，保留其所在的对话框。
    if (e.key === 'Escape' && CSS.supports('selector(select:open)') && document.querySelector('select:open')) return;
    if (modalStack.length) {
      if (e.key === 'Escape') { closeModal(modalStack.at(-1).mask); e.preventDefault(); }
      return;
    }
    if (e.key === 'Escape') {
      if (pop) { closePop(true); e.preventDefault(); return; }
    }
    if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey) {
      if (e.key.toLowerCase() === 'f') {
        const input = q('.page.active .search-bar input');
        if (shown(input)) { e.preventDefault(); input.focus(); input.select(); }
      }
      else if (e.key.toLowerCase() === 'b') { setLayout(layout === 'top' ? 'side' : 'top'); e.preventDefault(); }
      else if (e.key === '`' || e.code === 'Backquote') { setLogOpen(!logOpen()); e.preventDefault(); }
    }
  });

  // ---------------- 全窗口拖放遮罩 ----------------
  let dragDepth = 0;
  const setDragging = on => root.classList.toggle('dragging', !!on);
  const hasFiles = e => [...(e.dataTransfer?.types || [])].includes('Files');
  document.addEventListener('dragenter', e => { if (!hasFiles(e)) return; dragDepth++; setDragging(true); });
  document.addEventListener('dragleave', () => { if (dragDepth > 0 && --dragDepth === 0) setDragging(false); });
  document.addEventListener('drop', () => { dragDepth = 0; setDragging(false); });

  window.uiShell = { onLog, toast, setLogOpen, setLayout, setThemePref, setSeedColor, setMotionPref, setContrastPref, setDragging, selectTab, syncHeading, showPage, setRadio };
})();
