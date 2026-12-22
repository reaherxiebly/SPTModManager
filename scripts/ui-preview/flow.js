// 界面流程检查：在预览页的控制台执行
//   eval(await (await fetch('/__flow.js')).text()); await T.update()
// 返回每一项的结果，「!!」开头的是没通过。每个流程要用对应的地址重新打开页面后再跑：
//   T.update   /?dep=1&fail=1      批量更新、缺前置、更新失败
//   T.link     /                   关联、撤销、自动更新、版本不明
//   T.archive  /                   压缩包关联、安装确认
//   T.settings /                   设置里的「模组更新」
//   T.running  /?running=1         程序正在运行
//   T.offline  /?offline=1         连不上 Forge
//   T.stop     /?auto=1            更新到一半停止
//   T.blind    /?blind=1           查不到前置时不自动更新，手动更新照常
//   T.bare     /?nofika=1&nolink=1 没有 Fika 端、什么都没关联
(() => {
  // 页面在后台时，浏览器会把计时器和画面刷新降到约一秒一次；Worker 里的计时器不受影响，所以检查期间都用它
  const clock = window.__clock ||= (() => {
    const worker = new Worker(URL.createObjectURL(new Blob(['onmessage = e => setTimeout(() => postMessage(e.data.id), e.data.ms)']))), wait = new Map(); let id = 0;
    worker.onmessage = e => { const f = wait.get(e.data); wait.delete(e.data); f(); };
    window.requestAnimationFrame = f => { wait.set(++id, () => f(performance.now())); worker.postMessage({ id, ms: 16 }); return id; };
    window.cancelAnimationFrame = n => { if (wait.has(n)) wait.set(n, () => {}); };
    return ms => new Promise(r => { wait.set(++id, r); worker.postMessage({ id, ms }); });
  })();
  const sleep = clock;
  const w = async (f, ms = 9000) => { const t = Date.now(); while (Date.now() - t < ms) { try { if (f()) return true; } catch { /* 还没出现 */ } await sleep(40); } return false; };
  const txt = s => (typeof s === 'string' ? $(s) : s)?.textContent.replace(/\s+/g, ' ').trim() || '';
  const set = (el, v) => { el.value = v; el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true })); };
  const calls = c => __calls.filter(x => x[0] === c).map(x => x[1]);
  const top = () => topDlg()?.box, inTop = s => $(s, top());
  const suite = fn => async () => { const out = []; const ok = (n, v) => out.push((v ? '' : '!! ') + n + (v && v !== true ? '：' + v : '')); try { await fn(ok); } catch (e) { out.push('!! 中断：' + e.stack.split('\n').slice(0, 3).join(' | ')); } return out.join('\n'); };
  const ready = async () => { await w(() => D.state && D.unified.length); go('mods'); await w(() => $('[data-act=mods-sub]')); await sleep(200); };
  const pickMod = async name => { const b = $$('.mods .tn').find(x => x.textContent === name); b.click(); await w(() => txt('.side h2') === name); };
  window.T = {
    /* ?dep&fail */
    update: suite(async ok => {
      await ready();
      ok('自动更新失败写日志', await w(() => LOGS.some(l => l.c === 'err' && /更新 SAIN 失败/.test(l.m))));
      await w(() => !UP.run);
      if (!UP.dlg) $('[data-act=up-open]').click(); await sleep(300);
      ok('失败原因和重试', /已重试 5 次重试/.test(txt('.dlg [data-key="7"] .us')));
      $('[data-change=up-pick][data-id="7"]').click(); await sleep(100);
      ok('按钮数量', await w(() => txt('[data-act=up-go]') === '更新选中的 1 个'));
      $('[data-act=up-go]').click();
      ok('正在检查前置', await w(() => /正在检查前置/.test(txt('[data-act=up-go]')), 3000));
      ok('前置询问', await w(() => DLG.length === 2) && txt(top()));
      inTop('[data-v=with]').click(); await w(() => UP.run);
      ok('安装前置中', await w(() => /正在安装前置/.test(txt('.dlg [data-key="101"] .us'))));
      ok('底栏', /正在更新 1 \/ 1/.test(txt('.dlg .df')) && /收起/.test(txt('.dlg .df')));
      ok('下载中有进度条', await w(() => /正在下载/.test(txt('.dlg [data-key="101"] .us')) && $('.dlg [data-key="101"] .bar i')));
      ok('页头按钮', /正在更新 1 \/ 1/.test(txt('.head [data-act=up-open]')));
      ok('勾选框禁用', $('[data-change=up-pick]').disabled);
      ok('安装中', await w(() => /正在安装$/.test(txt('.dlg [data-key="101"] .us'))));
      ok('已更新', await w(() => /已更新/.test(txt('.dlg [data-key="101"] .us'))));
      ok('做完收走', await w(() => !UP.run && !$('.dlg [data-key="101"] .us')));
      ok('前置只装缺的端', JSON.stringify(calls('forge_install').map(b => [b.id, b.targets])));
      ok('更新参数', JSON.stringify(calls('mod_update')));
      ok('焦点在弹窗内', !!document.activeElement.closest('.dlg'));
      document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); await sleep(250);
      ok('Esc 关闭', !DLG.length);
      ok('表格新版本', txt($$('.mods tr').find(r => /MoreBots/.test(r.textContent))));
      ok('没有错误', !LOGS.some(l => /出错|异常/.test(l.m)));
    }),
    /* 默认 */
    link: suite(async ok => {
      await ready(); await w(() => !UP.run && !UP.busy && UP.res);
      await pickMod('Waypoints');
      ok('未关联提示', txt('.ub.q'));
      ok('找到名称相近的', await w(() => /名称相近的「Waypoints/.test(txt('.ub.q'))));
      $('.ub.q [data-act=up-quick]').click();
      ok('名称只是相近时打开弹窗', await w(() => DLG.length === 1 && LK.vs && !LK.load)); await sleep(200);
      ok('标题', txt('.dlg h2') + ' / ' + txt('.dlg .dh p'));
      ok('版本已自动选好', LK.ver === '1.2.0' && /和识别到的版本 1.2.0 一致/.test(txt('.dlg .db')));
      ok('预选单选框', $('.lkl input:checked')?.dataset.id === '8');
      ok('没有警告', !/名称对不上/.test(txt('.dlg')));
      set($('[data-bind="LK.q"]'), 'https://forge.sp-tarkov.com/mod/55/raid-timer-plus');
      ok('粘贴链接', await w(() => !LK.load && LK.rows?.length === 1 && LK.rows[0].id === 55));
      ok('换搜索后取消原来的选择', !LK.pick && $('[data-act=lk-ok]').disabled);
      await w(() => $('.lkl input')?.dataset.id === '55'); $('.lkl input').click(); await w(() => LK.vs && LK.pick);
      ok('名称对不上时警告', /名称对不上/.test(txt('.dlg')));
      ok('版本要自己选', /没有识别出能对上的版本号/.test(txt('.dlg')) && $('[data-act=lk-ok]').disabled);
      set($('[data-bind="LK.q"]'), 'waypoints'); await w(() => !LK.load && $('.lkl input')?.dataset.id === '8');
      $('.lkl input').click(); await w(() => LK.vs);
      $('[data-change=lk-auto]').click(); await sleep(60);
      $('[data-act=lk-ok]').click();
      ok('关联后关闭弹窗', await w(() => !DLG.length));
      ok('参数', JSON.stringify(calls('link_mod').at(-1)));
      ok('立即开始自动更新', await w(() => UP.run?.s['8'], 3000));
      ok('详情显示进度', await w(() => /正在|等待/.test(txt('.ub'))) && txt('.ub'));
      ok('更新完成', await w(() => !UP.run && /已是最新版/.test(txt('.side .dl'))));
      ok('信息表', txt('.side .dl'));
      $('.side [data-act=up-unlink]').click();
      ok('取消关联', await w(() => $('.ub.q')) && calls('unlink_mod').length === 1);
      $$('.toast .ta').at(-1).click();
      ok('撤销', await w(() => !$('.ub.q') && /取消关联/.test(txt('.side .dl'))) && $('.side [data-act=up-auto]').getAttribute('aria-checked') === 'true');
      $('.side [data-act=up-auto]').click(); await sleep(150);
      ok('关掉自动更新', await w(() => $('.side [data-act=up-auto]').getAttribute('aria-checked') === 'false') && calls('set_mod_auto_update').at(-1).on === false);
      await pickMod('LootingBots');
      ok('同名', await w(() => /同名的「Looting Bots」/.test(txt('.ub.q'))));
      $('.ub.q [data-act=up-quick]').click(); await w(() => DLG.length === 1 && LK.vs);
      ok('版本认不出来时不会直接关联', LK.ver === '');
      set($('#lk-v'), '?'); await sleep(80); ok('可以选不确定', !$('[data-act=lk-ok]').disabled);
      $('[data-act=lk-ok]').click(); await w(() => !DLG.length);
      ok('当作旧版本可更新', await w(() => /可更新到 1.5.0/.test(txt('.ub'))) && txt($$('.mods tr').find(r => /LootingBots/.test(r.textContent))));
      ok('提示带更新按钮', $$('.toast').at(-1)?.textContent);
      $('.ub [data-act=up-more]').click(); await sleep(1200); ok('更新内容', txt('.ub .tips'));
      $('.seg [data-v=up]').click(); await sleep(120); ok('可更新筛选', await w(() => $$('.mods tbody tr').length === 3));
      ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* 压缩包与安装确认 */
    archive: suite(async ok => {
      await ready(); await w(() => !UP.run && !UP.busy && UP.res);
      $('[data-act=mods-sub][data-v=arc]').click(); await w(() => $$('.arcs tbody tr').length === 3 && !autoAnalyzing);
      const box = n => $$('.arcs tbody tr').find(r => r.dataset.n.startsWith(n)).querySelector('input');
      box('Looting').click(); await sleep(80); box('SAIN').click(); await w(() => /已选 2/.test(txt('.act')));
      ok('多选时不可用', $('[data-act=arc-link]').disabled && $('[data-act=arc-link]').title);
      box('SAIN').click(); ok('单选可用', await w(() => !$('[data-act=arc-link]').disabled));
      toast('提示条测试'); await sleep(250);
      const a = $('.act').getBoundingClientRect(), b = $('.toast').getBoundingClientRect(); ok('提示条不挡操作栏', b.bottom <= a.top || b.top >= a.bottom);
      $('[data-act=arc-link]').click(); await w(() => DLG.length && !LK.load && $('.lkl input'));
      ok('标题', txt('.dlg h2') + ' / ' + LK.q + ' / ' + LK.o.vers.join(','));
      ok('压缩包没有自动更新选项', !$('[data-change=lk-auto]'));
      $('.lkl input').click(); await w(() => LK.vs); ok('从文件名认出版本', LK.ver === '1.4.2');
      ok('压缩包没有「不确定」', !$('#lk-v option[value="?"]'));
      $('[data-act=lk-ok]').click(); ok('关联完成', await w(() => !DLG.length));
      ok('列表显示来源', await w(() => /Forge Looting Bots/.test(txt($$('.arcs tbody tr').find(r => r.dataset.n.startsWith('Looting'))))));
      ok('参数', JSON.stringify(calls('forge_link_archive')));
      handleFiles(['D:/x/SAIN-4.2.0.zip']); await w(() => DLG.length && topDlg().I);
      ok('沿用已有关联', await w(() => /SAIN 4.0/.test(txt('.dlg .dl'))) && txt('.dlg .dl'));
      inTop('[data-act=inst-link]').click(); await w(() => DLG.length === 2 && LK.vs);
      ok('更改时预选', LK.pick?.id === 7 && LK.ver === '4.2.0');
      $('[data-change=lk-auto]', top()).click(); await sleep(60); $('[data-act=lk-ok]', top()).click(); await w(() => DLG.length === 1); await sleep(100);
      ok('安装弹窗显示新选择', txt('.dlg .dl'));
      inTop('[data-act=inst-go]').click(); ok('安装完成', await w(() => !DLG.length));
      ok('安装参数', JSON.stringify(calls('install_upload').at(-1)));
      handleFiles(['D:/x/Foo-1.0.0.zip']); await w(() => DLG.length && topDlg().I); await sleep(300);
      ok('没有关联时', txt('.dlg .dl')); inTop('[data-act=dlg-x]').click(); await sleep(200);
      ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    settings: suite(async ok => {
      await ready(); await w(() => !UP.run && !UP.busy); go('set'); await sleep(300);
      ok('分区', txt('#set-upd')); ok('目录', txt('.toc'));
      $('[data-act=upd-start]').click(); ok('关掉启动检查', await w(() => D.state.checkModUpdates === false && $('[data-act=upd-start]').getAttribute('aria-checked') === 'false'));
      $('#set-upd [data-act=up-open]').click(); await sleep(200); ok('管理打开已是最新', UP.tab === 'ok' && txt('.dlg .ul'));
      ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?running */
    running: suite(async ok => {
      await ready(); await w(() => UP.res && !UP.busy); await sleep(300);
      ok('不自动更新', !calls('mod_update').length && LOGS.some(l => /程序正在运行，等下次检查再自动更新/.test(l.m)));
      $('[data-act=up-open]').click(); await sleep(200);
      ok('提示程序在运行', /程序正在运行，暂时不能更新模组/.test(txt('.dlg'))); ok('按钮禁用', $('[data-act=up-go]').disabled && $$('.dlg [data-act=up-one]').every(b => b.disabled));
      $('.dlg [data-act=stop-all]').click(); ok('停止后可以更新', await w(() => !$('[data-act=up-go]').disabled && !/程序正在运行/.test(txt('.dlg'))));
      ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?offline */
    offline: suite(async ok => {
      await ready(); await w(() => UP.res && !UP.busy && !UP.run); $('[data-act=up-open]').click(); await sleep(200);
      ok('断网提示', txt('.dlg .note.bad'));
      $('[data-act=up-tab][data-v=none]').click(); await sleep(1200); $$('.dlg [data-act=up-link],.dlg [data-act=up-quick]')[0].click(); await w(() => DLG.length === 2 && !LK.load); await sleep(400);
      ok('关联弹窗断网', /连不上 Forge/.test(txt(top())) || /没有找到/.test(txt(top())));
      closeDlg(); await sleep(200); ok('只关一层', DLG.length === 1);
    }),
    /* ?auto：一次更新多个，停止剩余 */
    stop: suite(async ok => {
      await ready(); ok('多个排队', await w(() => UP.run?.ids.length >= 2)); $('[data-act=up-open]').click(); await sleep(200);
      ok('列表', $$('.dlg .ul>li').map(l => txt($('.us', l))).join(' | '));
      launchAll(); await sleep(100); ok('更新时不启动程序', !LN.running && !calls('launch').length);
      $('[data-act=up-stop]').click(); await sleep(100); ok('只剩进行中的', UP.run.ids.length === 1 && await w(() => !$('[data-act=up-stop]'), 2500));
      ok('做完结束', await w(() => !UP.run)); ok('只更新了一个', calls('mod_update').length === 1); ok('剩余仍可更新', $$('.dlg .ul>li').length);
    }),
    /* ?blind：查不到前置 */
    blind: suite(async ok => {
      await ready(); ok('不自动更新', await w(() => LOGS.some(l => /没能查到需要哪些前置，没有自动更新/.test(l.m))) && !UP.run && !calls('mod_update').length);
      $('[data-act=up-open]').click(); await sleep(200); $('.dlg [data-act=up-one]').click();
      ok('手动更新照常', await w(() => calls('mod_update').length === 1) && LOGS.some(l => /继续更新/.test(l.m))); await w(() => !UP.run);
      ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?nofika&nolink */
    bare: suite(async ok => {
      await ready(); await sleep(400); ok('没有关联就不联网检查', !calls('mod_updates').length); ok('没有 Fika 字样', !/Fika/.test(txt('#scr-mods')));
      $('[data-act=up-open]').click(); await sleep(300); ok('空状态', txt('.dlg .empty')); ok('页脚', txt('.dlg .df'));
      $('.dlg .empty [data-act=up-tab]').click(); await w(() => !UP.asking.size && $$('.dlg .ul>li').length); await sleep(1200); ok('没有关联列表', $$('.dlg .ul>li').map(l => txt(l)).join(' | '));
      ok('不写端名', !/主端|两端/.test(txt('.dlg'))); ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
  };
  return Object.keys(T).join(' ');
})();
