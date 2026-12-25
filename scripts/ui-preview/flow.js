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
//   T.github   /?gh=1              GitHub 来源：需要确认、换文件、关联、从 GitHub 下载
//   T.clash    /?gh=1&clash=1      新版会覆盖其他模组的文件：自动更新不装，手动更新和 GitHub 下载先问
//   T.ghlimit  /?gh=1&limit=1      GitHub 限制查询时的提示（ghoff=1 是连不上 GitHub）
//   T.upgrade  /?spt5=1            升级 SPT：检查模组、找替代、装回清单（先清掉 localStorage 里的 spt-mm.relSeen 和 spt-mm.upPlan）
//   T.upsame   /?nofika=1          同一系列内的新版、没有 Fika
//   T.upoff    /?spt5=1&offline=1  连不上 Forge 时检查
//   T.saves    /?svbad=1&spt5=1    存档：检查、对照新版、修复、换回、恢复备份、接 AI
//   T.svmove   /?nofika=1&spt5=1   升级后把旧存档带过来、换算后核对（先清掉 localStorage 里 spt-mm. 开头的）
//   T.svedge   /?svbroken=1&svfail=1&svbad=1  文件损坏、修复时核对不上
//   T.svnone   /?svnone=1          没有存档
//   T.svowner  /?svleft=1          分清谁的存档：Fika 端还没有存档，主端有没在用的
//   T.svremote /?remote=1          上次连的是别的电脑上的服务端
//   T.record   /                   战绩：切换存档、对局详情、打完一局后自动出现
//   T.recordless /?rec=err         没读到存档时重试（rec=none / old / new 看其他状态）
//   T.names    /?names=1           给压缩包和模组命名：AI 起名、手动修改、重名、撤销、单个改名、对话里改名
//   T.nametidy /?names=1&tdtwice=1 整理目录结构：批量、撤销、拖进来装不上时整理再安装
//   T.nameoff  /?names=1&noai=1    没接入 AI 时手动改名、整理
//   T.namefail /?names=1&nmweb=1&nmmiss=1&locked=1&fmt=claude  上网搜索失败、漏掉一个、有文件被占用
//   T.namebad  /?names=1&nmbad=1&fmt=openai  模型回答不对、接口没有自带搜索
//   T.srv      /?srv=1&nolink=1    这台电脑只当服务器：各页内容、停止前先问
//   T.srvstart /?srv=off&nolink=1  只当服务器：启动服务端和 Headless，中途失败
//   T.srvlite  /?srv=lite&noadr=1&nolink=1  只当服务器，没有 Headless，也没连上网络
//   T.srvset   /?empty=1&nolink=1  选服务器目录、换回玩游戏
//   T.srvlock  /?running=1&nolink=1  程序在运行时不能换用途
//   T.far      /?far=1&nolink=1    连别的电脑上的服务端：启动、断开、改回这台电脑
//   T.farbad   /?far=192.168.1.99:6969&nolink=1  连不上
//   T.fartest  /?nolink=1          换到别的电脑、测试连接的每一种结果
//   T.farhint  /?remote=1&nolink=1 建议「以后直接连它」
//   T.share    /?nolink=1          选到别的电脑上的共享文件夹
//   T.guest    /?guest=1&nolink=1  自己玩又开服，有朋友连着：地址、停止前先问、退出游戏后
//   T.alone    /?running=1&nolink=1  没有朋友连着：停止不用问；没有 Fika 时不出现地址见 T.solo
//   T.solo     /?nofika=1&nolink=1  不用 Fika：不出现给朋友的地址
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
  // 命名窗口里某一行、它的输入框和内容
  const row = n => $$('.nmr').find(r => r.dataset.key.includes(n) || r.querySelector('.cu')?.textContent.includes(n)), inp = n => row(n)?.querySelector('.fld'), val = n => inp(n)?.value, arcs = async () => { MU.sub = 'arc'; go('mods'); rerender('mods'); await w(() => $$('[data-act=arc-row]').length === 9 && (!aiReady() || $('.head [data-act=nm-arc]'))); };
  const undo = () => $$('.toasts .ta').findLast(b => b.textContent === '撤销');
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
    /* ?spt5 */
    upgrade: suite(async ok => {
      const row = n => $$('.dlg .sgr').find(r => txt($('b', r)) === n), clean = () => { store.set('spt-mm.relSeen', ''); store.set('spt-mm.upPlan', ''); };
      clean(); await w(() => D.state && D.unified.length); go('launch');
      ok('启动页有提示', await w(() => /SPT 5\.0\.0 已发布/.test(txt('.todo'))) && txt('.todo [data-key=rel]'));
      ok('不会自己检查或安装', !calls('spt_upgrade_check').length && !calls('prep_install_item').length && !calls('spt_auto_install').length);
      go('setup'); await w(() => $('[data-act=su-installer]')); await sleep(200);
      ok('安装页的版本栏', /现在用的是 SPT 4\.1\.5.*SPT 5\.0\.0 更新了什么.*模组兼容性/.test(txt('.sgc')));
      $('.sgc [data-act=sg-notes]').click(); ok('展开更新内容', await w(() => $('.sgc .fold.open') && /BepInEx 6/.test(txt('.sgn'))));
      $('.sgc [data-act=ext]').click(); ok('打开发布页', await w(() => calls('open_external').some(x => /releases\/tag\/5\.0\.0$/.test(x.url))) && calls('open_external').at(-1).url);
      $('[data-act=su-installer][data-launch="1"]').click(); ok('没检查过先问', await w(() => /先看看哪些模组/.test(txt(top()))) && !calls('prep_install_item').length);
      inTop('[data-act=dlg-x]').click(); await sleep(250); ok('取消后不安装', !calls('prep_install_item').length && !DLG.length);
      $('[data-act=su-installer][data-launch="1"]').click(); await w(() => inTop('[data-v=check]')); inTop('[data-v=check]').click();
      ok('检查中', await w(() => /正在检查已安装的模组/.test(txt(top()))));
      ok('检查完成', await w(() => $$('.dlg .sgr').length > 5) && $$('.dlg .sgr').map(r => txt($('b', r)) + '=' + txt($('.sgk', r))).join('，'));
      ok('分组按不能用在前', txt($$('.dlg .sgk')[0]) === '不能用');
      ok('Fika 提示', /Fika 还没有适配 SPT 5\.0\.x/.test(txt(top())));
      ok('原因说得清', [txt($('.sub', row('SAIN'))), txt($('.sub', row('MoreBots'))), txt($('.sub', row('Waypoints')))].join('｜'));
      ok('不检查 Fika 组件', !row('Fika.Core') && !row('SPT'));
      const un = () => Number(/还有 (\d+) 个没决定/.exec(txt('.dlg .sgf'))?.[1] || 0), was = un();
      set($('select', row('Waypoints')), 'try'); ok('决定后数量减少', await w(() => un() === was - 1));
      const h0 = row('SAIN').getBoundingClientRect().height;
      $('[data-act=sg-alt]', row('SAIN')).click(); ok('找替代按分类列出', await w(() => $$('.sal .lkr').length === 2) && $('[data-bind="SA.cat"]').value === '1');
      ok('没选时不能确定', $('[data-act=sa-ok]').disabled);
      set($('[data-bind="SA.q"]'), 'zzz'); ok('没有找到', await w(() => /没有找到/.test(txt('.sal'))));
      set($('[data-bind="SA.q"]'), ''); await w(() => $$('.sal .lkr').length === 2); $('.sal input').click(); await w(() => !$('[data-act=sa-ok]').disabled); $('[data-act=sa-ok]').click();
      ok('换成替代', await w(() => /换成 Black Division 2\.1\.0/.test(txt(row('SAIN')))) && $('select', row('SAIN')).value === 'swap');
      ok('行高不变', Math.abs(row('SAIN').getBoundingClientRect().height - h0) < 1);
      set($('select', row('Server Value Modifier')), 'drop'); await sleep(80);
      $('.dlg [data-act=sg-f][data-v=ok]').click(); ok('筛选', await w(() => $$('.dlg .sgr').length === 1 && row('UI Fixes')));
      $('.dlg [data-act=sg-f][data-v=ask]').click(); await w(() => row('Looting Bots'));
      $('[data-act=sg-link]', row('Looting Bots')).click(); ok('可以去关联来源', await w(() => /关联更新来源/.test(txt(top())))); inTop('[data-act=dlg-x]').click(); await w(() => DLG.length === 1);
      $('.dlg [data-act=sg-tab][data-v=notes]').click(); ok('更新内容页签', await w(() => /需要 EFT 1\.0\.1/.test(txt(top())) && /BepInEx 6/.test(txt(top()))));
      $('.dlg [data-act=sg-mute]').click(); await sleep(250); ok('不再提示并关闭', !DLG.length && sptMuted('5.0.0'));
      go('launch'); await sleep(150); ok('启动页不再提示', !/已发布/.test(txt('.todo')));
      go('set'); ok('设置里还能看', await w(() => $('#set-env [data-act=sg-open]')) && txt('#set-env .opt'));
      go('setup'); ok('安装页还能看，带汇总', await w(() => /个能用.*个要换新版.*还有 \d+ 个没决定/.test(txt('.sgc'))) && /更新了什么/.test(txt('.sgc')));
      await __mock.upgraded('5.0.0', 'E:\\Games\\SPT5'); go('launch');
      ok('升级后提醒装回来', await w(() => $('.todo [data-key=plan]')) && txt('.todo [data-key=plan]'));
      ok('新版提示消失', !newSpt());
      $('[data-act=sg-plan]').click(); await w(() => /把模组装回来/.test(txt(top())));
      ok('清单内容', $$('li', top()).map(txt).join('｜')); ok('不要了的不在清单里', !/Server Value Modifier/.test(txt(top()))); ok('旧目录', /旧目录是 E:\\Games\\SPT，/.test(txt(top())));
      __mock.MODS.main.push({ component: 'client', key: 'Tyfon.UIFixes.dll', name: 'UI Fixes', version: '5.0.1', enabled: true, files: 1, size: 1 }); await refreshMods();
      ok('装好的打勾', await w(() => $$('li', top()).some(l => /UI Fixes.*已装好/.test(txt(l)))));
      $$('li', top()).find(l => /SAIN/.test(txt(l))).querySelector('[data-act=sg-plan-go]').click();
      ok('去安装打开替代模组', await w(() => U.page === 'lib' && !DLG.length && String(LB.sel ?? LB.dt?.id) === '32'));
      go('launch'); await w(() => $('[data-act=sg-plan-x]')); $('[data-act=sg-plan-x]').click(); ok('可以收起清单', await w(() => !$('.todo [data-key=plan]')));
      ok('没有错误', !LOGS.some(l => /出错|异常/.test(l.m)) || LOGS.filter(l => /出错|异常/.test(l.m)).map(l => l.m).join('；').replace(/^/, '!! '));
      clean();
    }),
    /* ?nofika */
    upsame: suite(async ok => {
      store.set('spt-mm.relSeen', ''); store.set('spt-mm.upPlan', ''); await w(() => D.state && D.unified.length); go('launch');
      await w(() => $('[data-key=rel] [data-act=sg-open]')); $('[data-key=rel] [data-act=sg-open]').click();
      ok('同系列都能用', await w(() => $$('.dlg .sgr').length) && $$('.dlg .sgk').every(x => txt(x) === '能用') && /都决定好了/.test(txt('.dlg .sgf')));
      ok('没有提到 Fika', !/Fika/.test(txt(top())));
      $('[data-act=sg-go]').click(); ok('去安装页', await w(() => U.page === 'setup' && !DLG.length));
      $('[data-act=su-installer][data-launch="1"]').click(); await sleep(400); ok('检查过就不再问', !DLG.length);
      store.set('spt-mm.upPlan', '');
    }),
    /* ?spt5&offline */
    upoff: suite(async ok => {
      store.set('spt-mm.relSeen', ''); store.set('spt-mm.upPlan', ''); await w(() => D.state && D.unified.length); go('launch');
      await w(() => $('[data-key=rel] [data-act=sg-open]')); $('[data-key=rel] [data-act=sg-open]').click();
      ok('说明没有检查成', await w(() => /没有检查成/.test(txt(top()))) && txt('.sge'));
      $('.dlg [data-act=sg-again]').click(); ok('可以重试', await w(() => /正在检查/.test(txt(top()))) && await w(() => /没有检查成/.test(txt(top()))));
      $('.dlg [data-act=sg-tab][data-v=notes]').click(); ok('更新内容照常看', await w(() => /BepInEx 6/.test(txt(top()))));
      inTop('[data-act=dlg-x]').click(); await sleep(250); ok('没检查成不留清单', !store.get('spt-mm.upPlan', ''));
      go('setup'); await w(() => $('[data-act=su-installer]')); $('[data-act=su-installer][data-launch="1"]').click(); await w(() => inTop('[data-v=go]')); inTop('[data-v=go]').click();
      ok('仍然可以直接安装', await w(() => __calls.some(x => x[0] === 'prep_install_item')));
    }),
    /* ?gh&clash */
    clash: suite(async ok => {
      await ready();
      ok('自动更新不装，写明原因', await w(() => LOGS.some(l => /会改掉「Other Mod」的文件，没有自动更新/.test(l.m)) && !UP.run && !UP.busy));
      ok('自动更新没有弹窗', !DLG.length && !calls('mod_update').some(b => b.onConflict));
      const id = upView().news[0].id, updates = () => calls('mod_update').filter(b => String(b.id) === id), open = () => w(() => DLG.length === 1 && /和其他模组的文件冲突/.test(txt(top())));
      runUpdates([id]); ok('手动更新先问', await open() && txt(top()));
      inTop('[data-act=dlg-x]').click(); ok('取消后不再提交', await w(() => !UP.run && !DLG.length && /已取消/.test(UP.fail[id])) && !updates().some(b => b.onConflict));
      runUpdates([id]); await open(); inTop('[data-v=skip]').click();
      ok('选好后带着选择更新', await w(() => !UP.run && !UP.fail[id]) && updates().at(-1).onConflict === 'skip');
      const n = calls('github_download').length;
      openGet('Skwizzy/SPT-LootingBots'); await w(() => inTop('[data-act=gt-go]:not([disabled])')); inTop('[data-act=gt-go]').click();
      ok('GitHub 下载先问', await open()); inTop('[data-act=dlg-x]').click();
      ok('取消写日志', await w(() => LOGS.some(l => /已取消安装 Skwizzy/.test(l.m))) && calls('github_download').length === n + 1);
      openGet('Skwizzy/SPT-LootingBots'); await w(() => inTop('[data-act=gt-go]:not([disabled])')); inTop('[data-act=gt-go]').click();
      await open(); inTop('[data-v=overwrite]').click();
      ok('覆盖后装好', await w(() => LOGS.some(l => /下载并安装完成/.test(l.m))) && calls('github_download').at(-1).onConflict === 'overwrite');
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
      const web = () => { const b = $('.lkl [data-act=forge-web]'), n = calls('open_external').length, p = LK.pick?.id; b.click(); return w(() => calls('open_external').length > n).then(r => r && LK.pick?.id === p && calls('open_external').at(-1).url); };
      ok('每条结果都能打开网页', $$('.lkl .lkr').length === $$('.lkl [data-act=forge-web]').length);
      ok('打开网页不改变选择', /\/mod\/\d+$/.test(await web()));
      ok('没有警告', !/名称对不上/.test(txt('.dlg')));
      set($('[data-bind="LK.q"]'), 'https://forge.sp-tarkov.com/mod/55/raid-timer-plus');
      ok('粘贴链接', await w(() => !LK.load && LK.rows?.length === 1 && LK.rows[0].id === 55));
      ok('换搜索后取消原来的选择', !LK.pick && $('[data-act=lk-ok]').disabled);
      await w(() => $('.lkl input')?.dataset.id === '55');
      ok('结果里没有地址时按编号查', await web() === 'https://forge.sp-tarkov.com/mod/55' && !LK.pick);
      $('.lkl input').click(); await w(() => LK.vs && LK.pick);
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
      const dir = txt('.pth'), box = n => $$('.arcs tbody tr').find(r => r.dataset.n.startsWith(n)).querySelector('input');
      box('Looting').click(); await sleep(80); box('SAIN').click(); await w(() => /已选 2/.test(txt('.act')));
      $('[data-act=arc-dir]').click(); await w(() => DLG.length && $('.fdl [data-act=fd-pick]'));
      ok('更改目录弹窗', txt('.dlg h2') === '选择模组压缩包目录'); inTop('[data-act=dlg-x]').click(); await w(() => !DLG.length);
      ok('取消后目录和选择不变', txt('.pth') === dir && /已选 2/.test(txt('.act')));
      $('[data-act=arc-dir]').click(); await w(() => $$('.fdl [data-act=fd-pick]').length === 2); $$('.fdl [data-act=fd-pick]')[1].click(); await sleep(60); inTop('[data-act=fd-ok]').click();
      ok('目录已改，选择清空', await w(() => txt('.pth') === 'E:\\' && !$('.act')));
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
      ok('分区', txt('#set-upd')); ok('目录', txt('.toc')); ok('压缩包目录不在设置里', $$('#set-dir .opt').length > 0 && !$('[data-k=archiveDir]'));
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
    /* ?gh */
    github: suite(async ok => {
      await ready(); await w(() => calls('mod_update').length && !UP.run); // 先等启动时的自动更新做完
      ok('没写适配版本的不自动更新', !calls('mod_update').some(b => /bigbrain/.test(b.id)));
      $('[data-act=up-open]').click(); await sleep(250);
      ok('分段里有「需要确认」', /需要确认 2/.test(txt('.dlg .seg')) && txt('.dlg .seg'));
      ok('来源写在说明里', /GitHub/.test(txt($$('.dlg .ul>li').find(l => /Bot Types/.test(l.textContent)))));
      $('.dlg [data-v=ask]').click(); await sleep(120); ok('需要确认', $$('.dlg .ul>li').map(l => txt(l)).join(' | '));
      const li = n => $$('.dlg .ul>li').find(l => l.textContent.includes(n));
      li('BigBrain').querySelector('[data-act=up-sure]').click(); ok('先问一句', await w(() => DLG.length === 2) && txt(top()));
      inTop('.btn.pri').click(); ok('确认后开始更新', await w(() => Object.keys(UP.run?.s || {}).some(k => /bigbrain/.test(k)) && UP.tab === 'new')); await w(() => !UP.run);
      ok('更新参数', JSON.stringify(calls('mod_update').at(-1)));
      $('.dlg [data-v=ask]').click(); await sleep(120); li('Questing').querySelector('[data-act=up-sure]').click();
      ok('换了文件名时去选文件', await w(() => DLG.length === 2 && LK.g.st === 'ok') && !LK.gf && LK.src === 'gh');
      ok('没选文件不能关联', inTop('[data-act=lk-ok]').disabled);
      inTop('[data-change=lk-f]').click(); await sleep(80); ok('更早的版本仍能选', LK.gv === '1.2.0' && $$('#lk-v option', top()).map(o => o.textContent).join(' | '));
      inTop('[data-act=lk-ok]').click(); ok('重新关联后可以更新', await w(() => DLG.length === 1 && upView().news.some(r => /questingbots-full/.test(r.id))));
      ok('没有要确认的了，分段收起', await w(() => !/需要确认/.test(txt('.dlg .seg')))); closeDlg(); await sleep(200);
      await pickMod('BigBrain'); ok('详情', txt('.side .dl')); ok('按钮', txt($$('.side .row').at(-1)) && !!$('.side [data-act=gh-web]'));
      $('.side [data-act=mod-ver]').click(); ok('更换版本', await w(() => GT.g.st === 'ok') && $$('#gt-v option').length === 2 && [...GT.on].join()); closeDlg(); await sleep(200);
      await pickMod('Raid Timer'); ok('提示文件里的地址', await w(() => /模组文件里写着 GitHub 项目/.test(txt('.ub.q'))));
      $('.ub.q [data-act=up-quick]').click(); await w(() => DLG.length === 1 && LK.g.st === 'ok');
      ok('预填地址', LK.g.u === 'Skwizzy/SPT-LootingBots' && /这个地址写在模组文件里/.test(txt('.dlg')));
      ok('默认选中主文件', /skwizzy-lootingbots$/.test(LK.gf) && !LK.gv && /没有识别出能对上的版本号/.test(txt('.dlg')));
      set($('[data-bind="LK.g.u"]'), 'hello'); ok('不是地址', await w(() => /这不是 GitHub 项目的地址/.test(txt('.dlg')))); ok('不能关联', $('[data-act=lk-ok]').disabled);
      set($('[data-bind="LK.g.u"]'), 'github.com/nobody/nothing'); ok('找不到', await w(() => /没有找到这个项目/.test(txt('.dlg'))));
      set($('[data-bind="LK.g.u"]'), 'https://github.com/demo/limited'); ok('限制查询', await w(() => /GitHub 暂时不让查了/.test(txt('.dlg'))) && txt('.ghs'));
      set($('[data-bind="LK.g.u"]'), 'https://github.com/Lacyway/OldRaidTimer/releases'); ok('只有源码', await w(() => /没有可以安装的文件/.test(txt('.dlg'))));
      $('.dlg [data-act=lk-src][data-v=forge]').click(); ok('切到 Forge', await w(() => !LK.load && $('.lkl')));
      set($('[data-bind="LK.q"]'), 'https://github.com/Skwizzy/SPT-LootingBots'); ok('在 Forge 一侧粘贴 GitHub 地址', await w(() => LK.src === 'gh' && LK.g.st === 'ok'));
      set($('#lk-v'), '1.4.1'); await sleep(80); $('[data-act=lk-ok]').click(); ok('关联', await w(() => !DLG.length) && JSON.stringify(calls('link_mod').at(-1)));
      ok('详情里是 GitHub', await w(() => /GitHub/.test(txt('.side .dl')) && /可更新到 1.4.2/.test(txt('.ub'))));
      $('[data-act=mods-sub][data-v=arc]').click(); await w(() => $('#arcUrl') && !autoAnalyzing);
      set($('#arcUrl'), 'https://github.com/TacticalToaster/MoreBotsAPI'); $('[data-act=url-install]').click();
      ok('粘贴项目地址先选文件', await w(() => DLG.length === 1 && GT.g.st === 'ok') && !calls('prep_download_url').length);
      ok('默认只选主文件', [...GT.on].join() === 'MoreBots-1.2.1-SPT4.1.zip' && $$('.ghf input:disabled').length === 1);
      set($('#gt-v'), 'v1.1.4'); ok('没写适配版本的提醒', await w(() => /没有写这个版本适配哪个 SPT/.test(txt('.dlg'))) && [...GT.on].join());
      set($('#gt-v'), 'v1.2.1'); await sleep(80); $('[data-act=gt-go]').click(); ok('装好', await w(() => D.unified.some(it => it.link?.name === 'TacticalToaster/MoreBotsAPI' && it.version === '1.2.1')));
      ok('下载参数', JSON.stringify(calls('github_download').at(-1))); ok('链接框清空', !MU.url);
      openGet('Skwizzy/SPT-LootingBots'); await w(() => GT.g.st === 'ok'); set($('#gt-v'), 'v1.3.5'); ok('跨系列', await w(() => /不是同一系列/.test(txt('.dlg')) && /仍要下载并安装/.test(txt('[data-act=gt-go]'))));
      set($('#gt-v'), 'v1.4.1'); await sleep(80); $('[data-act=gt-go]').click(); ok('包里写的版本不适配时先问', await w(() => /版本和目标不是同一系列/.test(txt(top()))) && txt(top()));
      inTop('.btn.pri').click(); ok('仍要安装', await w(() => calls('github_download').at(-1).force === true && !DLG.length)); await sleep(1800);
      ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?gh&limit */
    ghlimit: suite(async ok => {
      await ready(); await w(() => UP.res && !UP.busy && !UP.run); $('[data-act=up-open]').click(); await sleep(300);
      ok('提示', txt('.dlg .note')); ok('Forge 的不受影响', !/连不上 Forge/.test(txt('.dlg')) && $$('.dlg .ul>li').length > 0);
      ok('写进日志', LOGS.some(l => /GitHub 来源的模组|连不上 GitHub/.test(l.m)));
    }),
    /* ?svbad&spt5 */
    saves: suite(async ok => {
      await w(() => D.state && D.unified.length); go('save');
      store.set('spt-mm.savesShown', ''); SV.show = {}; rerender('save');
      ok('默认只列正在用的', await w(() => $$('.svl .sva').length === 2) && $$('.svl .sva').map(txt).join('｜')); ok('另外两组写着个数', /没在用的存档 ?1.*Headless 存档 ?1/.test(txt('.svl')) && txt('.svl'));
      const grp = k => $(`[data-act=sv-show][data-k=${k}]`); grp('idle').click(); ok('展开没在用的', await w(() => $$('.svl .sva').length === 3) && /Tern/.test(txt($$('.svl .sva').at(-1)))); $$('.svl .sva').at(-1).click(); ok('说明没在用', await w(() => /游戏现在不用这个存档/.test(txt('[data-key=about]'))) && txt('[data-key=about]'));
      $('[data-act=sv-in]').click(); ok('从主端带', await w(() => BR.from === 'main' && $$('.pk', top()).length === 1)); closeDlg(); await sleep(250);
      grp('bot').click(); ok('专用客户端排在最后', await w(() => /Headless.*专用客户端/.test(txt($$('.svl .sva').at(-1))))); $$('.svl .sva').at(-1).click(); ok('说明是 Headless 的', await w(() => /这是 Headless 客户端的存档/.test(txt('[data-key=about]')))); ok('记住选择', store.get('spt-mm.savesShown') === 'idle,bot');
      grp('idle').click(); await sleep(80); grp('bot').click(); ok('收起后回到玩家的存档', await w(() => $$('.svl .sva').length === 2 && !$('[data-key=about]')));
      const pick = n => $$('.svl .sva').find(b => txt($('b', b)) === n).click(); pick('Kestrel');
      ok('查出问题', await w(() => /3 处需要处理/.test(txt('.svv'))) && $$('[data-key=check] .svr li').filter(l => l.offsetHeight).map(txt).join('｜'));
      ok('列表里也有', await w(() => /3 处要处理/.test(txt('.svl')) && $$('.svl .good').length === 1));
      ok('内容', txt('.svc')); ok('模组内容', txt('[data-key=mods] ul'));
      set($('[data-bind="SV.to"]'), 'new'); ok('对照新版', await w(() => /SPT 5\.0\.0 可能/.test(txt('.svv'))) && txt('.svv'));
      ok('换算说明', /自动换算 4 项，另外收好 2 个模组/.test(txt('.svt'))); $('[data-act=sv-more]').click(); ok('展开换算', await w(() => $('[data-key=check] .fold.open') && /经验换算到新版的等级表/.test(txt('[data-key=check] .fold'))));
      set($('[data-bind="SV.to"]'), 'cur'); await w(() => $('[data-act=sv-fix]')); $('[data-act=sv-fix]').click();
      ok('修复窗口', await w(() => /修复 Kestrel/.test(txt(top()))) && $$('.svf', top()).map(txt).join('｜'));
      set($('[data-change=fx-how]'), 'keep'); ok('自己装回的提醒', await w(() => /装好并打开模组之前/.test(txt(top()))) && !inTop('[data-act=fx-go]').disabled);
      set($('[data-change=fx-how]'), 'out'); await sleep(80); inTop('[data-act=fx-go]').click();
      ok('处理中不能关', await w(() => /正在备份、修改并核对/.test(txt(top())))); closeDlg(); ok('还开着', DLG.length === 1);
      ok('修好', await w(() => /修好了/.test(txt(top()))) && txt(top()));
      ok('参数', JSON.stringify(calls('saves:fix').at(-1)) === '{"id":"6a0000000000000000000a01","end":"headless","out":["WTT-ContentBackport"]}');
      ok('页面跟着变', await w(() => /可以正常使用/.test(txt('.svv'))));
      inTop('[data-act=fx-undo]').click(); ok('换回修改前', await w(() => !DLG.length && /3 处需要处理/.test(txt('.svv'))) && JSON.stringify(calls('restore_profile_backup').at(-1)));
      $('[data-act=sv-bak]').click(); ok('手动备份', await w(() => /手动备份/.test(txt('[data-key=baks] li'))));
      $('[data-act=sv-baks]').click(); ok('全部备份', await w(() => $$('[data-act=sv-restore]').length > 3));
      $('[data-act=sv-restore]').click(); ok('恢复前先问', await w(() => /覆盖现在的存档/.test(txt(top()))) && txt(top())); inTop('[data-act=dlg-ok]').click(); ok('只恢复这一个', await w(() => !DLG.length) && await w(() => calls('restore_profile_backup').at(-1).file === '6a0000000000000000000a01.json'));
      ok('提示接入 AI', /接上 AI/.test(txt('.svs'))); $('.svs [data-act=sv-ai]').click(); ok('没接入时去设置', await w(() => U.page === 'set' && SE.toc === 'ai'));
      go('launch'); await sleep(100); openSpt('saves'); ok('升级窗口里的存档', await w(() => $$('.dlg .svf .good').length === 1 && /2 处要处理/.test(txt(top()))) && $$('.dlg .svf').map(txt).join('｜')); ok('不列专用客户端', !/Headless/.test(txt('.dlg ul')));
      ok('说明换算', /自动换算.*经验换算/.test(txt(top()))); $('.dlg [data-act=sv-up]').click(); ok('查看', await w(() => U.page === 'save' && !DLG.length && SV.to === 'new'));
      const it = n => AIT.get(n); ok('AI 列出', JSON.stringify((await it('list_saves').run({})).d[1]).slice(0, 160)); const c = await it('check_save').run({ save: 'kestrel' }); ok('AI 检查', c.s + '：' + c.list.join('｜'));
      let e = ''; try { await it('check_save').run({}); } catch (x) { e = x.message; } ok('有几个存档时要说明', /有 \d 个存档/.test(e) && e);
      const p = await it('fix_save').plan({ save: 'Kestrel', remove_mods: ['WTT-ContentBackport'] }); ok('AI 修复先确认', it('fix_save').level === 'danger' && p.list.map(x => x.join('=')).join('｜'));
      const q = { save: 'Kestrel', why: '任务卡住', ops: [{ op: 'set', path: '/characters/pmc/Quests/3/status', value: 4 }] }, p2 = await it('edit_save').plan(q); ok('AI 修改先列清单', p2.list.map(x => x.join('=')).join('｜')); ok('计划不写入', calls('saves:edit').every(x => x.dry)); await it('edit_save').run(q, p2); ok('确认后写入', !calls('saves:edit').at(-1).dry);
      __mock.setRunning(true); await pollProcs(); e = ''; try { await it('edit_save').plan(q); } catch (x) { e = x.message; } ok('服务端运行时不改', /先停止服务端/.test(e));
      SV.to = 'cur'; rerender('save'); pick('Marlow'); await sleep(100); pick('Kestrel'); await w(() => $('[data-act=sv-fix]')); $('[data-act=sv-fix]').click(); ok('修复窗口也拦着', await w(() => /先停止服务端/.test(txt(top())) && inTop('[data-act=fx-go]').disabled)); inTop('[data-act=sv-stop]').click(); ok('停止后可以修', await w(() => !inTop('[data-act=fx-go]').disabled)); closeDlg();
      ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    /* ?nofika&spt5 */
    svmove: suite(async ok => {
      await w(() => D.state && D.unified.length); noteMainPath(); go('launch'); await sleep(200); ok('没换目录时不提示', !$('.todo [data-key=saves]'));
      ok('没有 Fika 字样', (go('save'), await w(() => $$('.svl .sva').length === 2)) && !/Fika|主端|Headless/.test(txt('.svl')));
      __mock.saves.main = []; await __mock.upgraded('5.0.0', 'E:\\Games\\SPT5'); await loadSaves(); ok('新目录里没有存档', await w(() => /还没有存档/.test(txt('#scr-save'))));
      go('launch'); ok('启动页提醒', await w(() => $('.todo [data-key=saves]')) && txt('.todo [data-key=saves]')); $('.todo [data-act=sv-old]').click();
      ok('打开窗口', await w(() => $$('.pk', top()).length === 2 && /自动换算/.test(txt(top()))) && txt(top()));
      inTop('[data-act=br-go]').click(); ok('带过来', await w(() => /已经带过来/.test(txt(top()))) && JSON.stringify(calls('saves:bring').at(-1)));
      inTop('[data-act=dlg-x]').click(); ok('等换算', await w(() => !DLG.length && /启动一次服务端/.test(txt('[data-key=move]'))));
      await w(() => !UP.run); $('[data-act=sv-start]').click(); await w(() => anyRunning()); await __mock.converted('main'); ok('换算完自动更新', await w(() => /进度没有变少/.test(txt('[data-key=move]')), 12000));
      $('[data-act=sv-cmp]').click(); ok('前后对比', await w(() => /前后对比/.test(txt(top()))) && $$('tbody tr', top()).map(txt).join('｜')); ok('说明原因', /经验按新版.*模组物品/.test(txt($('.note', top())))); closeDlg(); await sleep(250);
      go('launch'); ok('还有一个没带', await w(() => /有 1 个存档/.test(txt('.todo [data-key=saves]')))); $('.todo [data-act=sv-old-x]').click(); ok('可以不再提示', await w(() => !$('.todo [data-key=saves]')));
      await control('all', 'stop'); go('save'); await w(() => $('[data-act=sv-bring]')); $('[data-act=sv-bring]').click(); await w(() => !inTop('[data-act=br-go]').disabled); inTop('[data-act=br-go]').click();
      ok('已有时先问', await w(() => /要覆盖吗/.test(txt(top()))) && txt(top())); inTop('[data-act=dlg-ok]').click(); ok('覆盖', await w(() => calls('saves:bring').at(-1).overwrite === true && /已经带过来/.test(txt(top())))); inTop('[data-act=dlg-x]').click(); await sleep(250);
      await __mock.converted('main', true); await loadSaves(true); ok('变少了会说', await w(() => /有内容变少了/.test(txt('[data-key=move]')))); $('[data-act=sv-moved]').click(); ok('可以收起', await w(() => !$('[data-key=move]')));
      $('[data-act=sv-bring]').click(); await w(() => BR.d); set($('[data-bind="BR.from"]'), 'dir'); await w(() => DLG.length === 2); closeDlg(topDlg(), 'E:\\empty'); ok('选错文件夹', await w(() => /这里没有 SPT 服务端/.test(txt(top()))) && inTop('[data-act=br-go]').disabled); closeDlg();
      ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    /* ?svbroken&svfail&svbad */
    svedge: suite(async ok => {
      await w(() => D.state && D.unified.length); go('save'); await w(() => $$('.svl .sva').length === 2); $$('.svl .sva').find(b => /文件损坏/.test(txt(b))).click();
      ok('损坏的说明', await w(() => /这个存档读不出来/.test(txt('.svv'))) && txt('.svg2')); ok('还能恢复备份', !!$('[data-act=sv-restore]'));
      $$('.svl .sva').find(b => /Kestrel/.test(txt(b))).click(); await w(() => $('[data-act=sv-fix]')); $('[data-act=sv-fix]').click(); await w(() => inTop('[data-act=fx-go]')); inTop('[data-act=fx-go]').click();
      ok('核对不上时说清楚', await w(() => /没有改动存档/.test(txt(top()))) && txt($('.note.bad', top()))); ok('可以再试', !inTop('[data-act=fx-go]').disabled); closeDlg();
    }),
    /* ?svleft */
    svowner: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('launch'); ok('启动页也说清楚', await w(() => /Fika 端还没有存档/.test(txt('.rke'))) && txt('.rke')); $('.rke [data-go=save]').click();
      ok('说清楚哪一端没有', await w(() => /Fika 端还没有存档/.test(txt('#scr-save .view'))) && txt('#scr-save .view')); ok('提醒进度更多', /没在用的存档 ?1 ?进度更多/.test(txt('.svl')) && txt('.svl'));
      $('.view [data-act=sv-in]').click(); ok('从主端带', await w(() => /Tern/.test(txt(top())) && !inTop('[data-act=br-go]').disabled)); inTop('[data-act=br-go]').click(); ok('带到 Fika 端', await w(() => /已经带过来/.test(txt(top()))) && JSON.stringify(calls('saves:bring').at(-1))); inTop('[data-act=dlg-x]').click();
      ok('成了正在用的', await w(() => $$('.svl .sva').length === 1 && !$('[data-key=about]') && /Tern/.test(txt('.svh h2'))));
      ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?remote */
    svremote: suite(async ok => { await w(() => D.state && D.unified.length); go('save'); ok('存档页说明', await w(() => /上次进游戏连的是 ?192\.168\.1\.20:6969/.test(txt('[data-key=far]'))) && txt('[data-key=far]')); go('launch'); ok('启动页说明', await w(() => /不含 192\.168\.1\.20:6969 上的进度/.test(txt('#scr-launch')))); }),
    /* ?svnone */
    svnone: suite(async ok => { await w(() => D.state && D.unified.length); go('save'); ok('空状态', await w(() => /还没有存档/.test(txt('#scr-save'))) && txt('#scr-save')); $('[data-act=sv-bring]').click(); ok('从 Fika 端或主端带', await w(() => BR.d && !BR.load) && txt(top())); closeDlg(); openSpt('saves'); ok('升级窗口', await w(() => /还没有存档/.test(txt(top())))); closeDlg(); }),
    /* 不带参数 */
    record: suite(async ok => {
      await ready(); go('launch'); await w(() => $('.rkc'));
      const id = () => $('.dlg .rdn select')?.value, sum = () => txt('.dlg .eq .sum dd');
      store.set('spt-mm.savesShown', ''); SV.show = {}; rerender('launch'); ok('只列正在用的', await w(() => $$('.who .wh').length === 2) && txt('.who [aria-current=page] b') === 'Kestrel');
      ok('右边三块都在', $$('.stk3 h2').map(x => x.textContent).join() === '游戏目录,建议处理,最近安装');
      ok('八项成绩', $$('.rkc>div').length === 8 && txt('.rkc'));
      ok('十根柱子，默认看最近一局', $$('.bars button').length === 10 && /海关/.test(txt('.rkl')) && /\+₽ 552,318/.test(txt('.rkl')));
      $$('.bars button')[8].dispatchEvent(new PointerEvent('pointerover', { bubbles: true })); ok('指到的那一局', await w(() => /储备站.*阵亡/.test(txt('.rkl')) && /−₽ 253,912/.test(txt('.rkl'))));
      $('.bars').dispatchEvent(new PointerEvent('pointerout', { bubbles: true, relatedTarget: document.body })); ok('移开后回到最近一局', await w(() => /海关/.test(txt('.rkl'))));
      $('.sec [data-act=rec-open]').click(); ok('侧边滑出', await w(() => DLG.length === 1 && $('.scrim.dr .dlg h3')?.textContent === '海关'));
      ok('更近一局不能点', $('[aria-label="更近一局"]').disabled && !$('[aria-label="更早一局"]').disabled);
      ok('带出总额对得上', sum() === '₽ 1,141,550'); ok('先列 5 种物品', $$('.dlg [data-key=i] li').length === 5);
      $('.dlg [data-act=rec-all][data-k=i]').click(); ok('展开', await w(() => $$('.dlg [data-key=i] li').length === 9));
      $('[aria-label="更早一局"]').click(); ok('更早一局', await w(() => txt('.dlg h3') === '储备站') && /被 Жека Гром（狙击 Scav）用 SV-98 击中头部/.test(txt('.dlg .rdt')) && $$('.dlg .mny b')[1].textContent === '−₽ 253,912');
      $('.dlg [data-act=rec-all][data-k=g]').click(); ok('用掉一部分的写损耗', await w(() => /损耗/.test(txt('.dlg [data-key=g]'))));
      const to = r => set($('.dlg .rdn select'), r.id), l = profNow().raids;
      to(l[3]); ok('Scav 局没有带入和损失', await w(() => /初始装备不是你的/.test(txt('.dlg'))) && $$('.dlg .eq>div').length === 2 && id() === l[3].id);
      to(l[4]); ok('估算值写明来源', await w(() => /估算值/.test(txt('.dlg'))) && /20:57/.test(txt('.dlg')) && /有 2 件物品没有价格/.test(txt('.dlg')));
      to(l[7]); ok('没有记录、没有地图、没有击杀', await w(() => /没有这一局的收益/.test(txt('.dlg'))) && /地图未知/.test(txt('.dlg h3')) && /这一局没有击杀/.test(txt('.dlg')));
      REC.play(); ok('打完一局后自动出现，正在看的那局不变', await w(() => $$('.dlg .rdn option').length === 12 && /地图未知/.test(txt('.dlg h3')), 8000));
      document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); ok('Esc 关闭', await w(() => !DLG.length && !$('.scrim')));
      ok('最近一局换成新的', /塔科夫街区/.test(txt('.rkl')) && /144/.test(txt('.rkc')));
      const height = $('.rk').offsetHeight; $$('.who .wh')[1].click(); ok('切换存档', await w(() => txt('.rkn b') === 'Marlow' && $$('.bars button').length === 3) && $('.rk').offsetHeight === height && store.get('spt-mm.profile') === 'headless/p2');
      SV.show = { idle: true }; rerender('launch'); await w(() => $$('.who .wh').length === 3); ok('没在用的标出来', /没在用/.test(txt($$('.who .wh')[2]))); $$('.who .wh')[2].click(); ok('没打过的存档', await w(() => /还没有打过一局/.test(txt('.rke'))) && $('.sec [data-act=rec-open]').disabled);
      store.set('spt-mm.profile', ''); ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?rec=err */
    recordless: suite(async ok => {
      await ready(); go('launch'); ok('没有读到', await w(() => /没有读到存档/.test(txt('.rke'))) && LOGS.some(l => /读取存档失败/.test(l.m)));
      $('[data-act=rec-again]').click(); ok('重试时显示读取中', await w(() => /正在读取存档/.test(txt('.rke')), 1000)); ok('仍然失败', await w(() => /没有读到存档/.test(txt('.rke'))));
      REC.fix(); ok('恢复后自动出现', await w(() => $('.rkc'), 8000));
    }),
    /* ?names=1 */
    names: suite(async ok => {
      await ready(); await arcs();
      $('[data-act=nm-arc]').click(); ok('打开后只列没改过的，全部勾上', await w(() => $$('.nmr').length === 7) && $$('.nmr .ck:checked').length === 7 && txt('.df [role=status]') === '已选 7 个' && $('[data-act=nm-go]').disabled);
      $('[data-act=nm-only][data-v=all]').click(); ok('全部里有已经命名的，没有勾', await w(() => $$('.nmr').length === 9) && !row('配装').querySelector('.ck').checked && $('[data-change=nm-all]').indeterminate);
      $('[data-act=nm-only][data-v=new]').click(); await w(() => $$('.nmr').length === 7);
      $('[data-act=nm-run]').click(); ok('显示进度，运行时能停', await w(() => /正在查资料和起名，0 \/ 7/.test(txt('.df [role=status]')) && $('[data-act=nm-stop]') && $('.nmr .spin')));
      $('[data-act=nm-stop]').click(); ok('停止后回到原样', await w(() => $('[data-act=nm-run]') && !$('.nmr .spin') && val('SAIN') === ''));
      $('[data-act=nm-run]').click(); ok('起好名字', await w(() => val('SAIN') === 'AI 战斗系统-SAIN v4.1.2' && val('BigBrain') === 'AI 决策框架-BigBrain'));
      const sent = calls('ai_chat').at(-1), input = JSON.parse(sent.messages[0].parts[0].text);
      ok('让服务商上网搜，资料和已有名称一起给', sent.web === true && input.items[0].library.name.startsWith('SAIN') && input.items[1].github.length === 1 && input.examples.includes('动态地图-Dynamic Maps v1.0.6') && !JSON.stringify(input.items[4].versions).includes('4.1'));
      ok('依据和提醒', txt(row('SAIN').querySelector('.by')) === '模组库' && row('BigBrain').querySelector('.by.w') && txt(row('xpack').querySelector('.by')) === '推测' && txt('.df [role=status]') === '有 3 个建议看一眼');
      ok('版本号只从资料里选', !/v/.test(val('CombatSounds')));
      set($('.nmt select'), 'c'); ok('换连接方式', await w(() => val('SAIN') === 'AI 战斗系统_SAIN_4.1.2')); set($('.nmt select'), 'ai'); await w(() => val('SAIN') === 'AI 战斗系统-SAIN v4.1.2');
      set(inp('xpack'), 'a?b'); ok('不能用的字符', await w(() => row('xpack').querySelector('.by.b') && $('[data-act=nm-go]').disabled));
      set(inp('xpack'), '动态地图-Dynamic Maps v1.0.6'); ok('扩展名不同不算重名', await w(() => !row('xpack').querySelector('.by.b')));
      set(inp('BigBrain'), '动态地图-Dynamic Maps v1.0.6'); ok('重名', await w(() => txt(row('BigBrain').querySelector('.by')) === '重名' && $('[data-act=nm-go]').disabled));
      set(inp('BigBrain'), 'AI 决策框架-BigBrain'); row('xpack').querySelector('.ck').click(); ok('不勾的不改', await w(() => txt('[data-act=nm-go]') === '改名 6 个' && !$('[data-act=nm-go]').disabled)); await w(() => !nmBusy(), 15000);
      $('[data-act=nm-go]').click(); ok('改好后关闭并提示', await w(() => !DLG.length && /已改名 6 个压缩包/.test(txt('.toasts'))) && __names.list().includes('AI 战斗系统-SAIN v4.1.2.7z') && __names.list().includes('xpack_final.rar'));
      ok('列表跟着更新', await w(() => /AI 战斗系统-SAIN v4\.1\.2\.7z/.test(txt('.arcs'))));
      undo().click(); ok('撤销', await w(() => __names.list().includes('SAIN-4.1.2.7z') && /SAIN-4\.1\.2\.7z/.test(txt('.arcs'))));
      await w(() => $$('[data-act=arc-row]').length === 9); $$('[data-change=arc-pick]')[0].click(); $$('[data-change=arc-pick]')[2].click(); await w(() => $('.act')); $('.act [data-act=nm-arc]').click();
      ok('只处理选中的', await w(() => $$('.nmr').length === 2 && !$('[data-act=nm-only]')) && $$('.nmr .ck:checked').length === 2); $('[data-act=dlg-x]').click(); await w(() => !DLG.length);

      $('.tab[data-v=inst]').click(); await w(() => $('[data-act=nm-mod]')); const total = D.unified.filter(x => x.anyInstalled).length;
      $('[data-act=nm-mod]').click(); ok('已安装的模组', await w(() => $$('.nmr').length === total && !$('[data-change=nm-tidy]') && !$('.nmf .ext')));
      $('[data-act=nm-run]').click(); ok('名称里不写版本号', await w(() => val('SAIN') === 'AI 战斗系统-SAIN')); await w(() => !$('[data-act=nm-go]').disabled); $('[data-act=nm-go]').click();
      ok('列表显示新名称', await w(() => !DLG.length && $$('.tn').some(x => x.textContent === 'AI 战斗系统-SAIN')) && /个模组/.test(txt('.toasts')));
      const it = () => D.unified.find(x => x.rawName === 'SAIN' || x.archive?.name === 'SAIN-4.1.2.7z' && x.anyInstalled); ok('原名还在', it().rawName !== it().name && it().name === 'AI 战斗系统-SAIN');
      set($('[data-bind="MU.q"]'), it().rawName); ok('用原名也能搜到', await w(() => $$('.tn').some(x => x.textContent === 'AI 战斗系统-SAIN'))); $$('.tn').find(x => x.textContent === 'AI 战斗系统-SAIN').click();
      ok('详情里写原名', await w(() => /原名/.test(txt('.side')) && txt('.side h2') === 'AI 战斗系统-SAIN'));
      $('[data-act=nm-one]').click(); ok('单个改名', await w(() => $('.dlg.n [data-act=n1-raw]')) && $('[data-act=n1-ok]').disabled);
      $('[data-act=n1-raw]').click(); await w(() => !$('[data-act=n1-ok]').disabled); $('[data-act=n1-ok]').click(); ok('恢复原名', await w(() => !DLG.length && it().name === it().rawName && !/原名/.test(txt('.side'))));
      $('[data-act=nm-one]').click(); await w(() => $('[data-act=n1-ai]')); $('[data-act=n1-ai]').click(); ok('AI 起一个', await w(() => $('.dlg.n .fld').value === 'AI 战斗系统-SAIN' && /模组库/.test(txt('.dlg.n'))));
      $('.dlg.n .fld').dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); ok('回车保存', await w(() => !DLG.length && it().name === 'AI 战斗系统-SAIN'));
      ok('提示带撤销', await w(() => /已改名为 AI 战斗系统-SAIN/.test(txt('.toasts')))); undo().click(); ok('撤销单个', await w(() => it().name === it().rawName)); set($('[data-bind="MU.q"]'), '');

      const t = AIT.get('rename_archives'), p = await t.plan({ items: [{ archive: 'SAIN-4.1.2.7z', name: 'AI 战斗系统-SAIN v4.1.2' }] }); ok('对话里改压缩包：确认卡列出新旧名称', p.title === '给 1 个压缩包改名' && p.list[0].join() === 'SAIN-4.1.2.7z,AI 战斗系统-SAIN v4.1.2.7z');
      const no = async (n, a) => { try { await AIT.get(n).plan(a); return ''; } catch (e) { return e.message; } };
      ok('重名和非法字符会拒绝', /都叫/.test(await no('rename_archives', { items: [{ archive: 'BigBrain', name: '动态地图-Dynamic Maps v1.0.6' }] })) && /不能当文件名/.test(await no('rename_archives', { items: [{ archive: 'BigBrain', name: 'a:b' }] })));
      ok('执行', (await t.run({}, p)).s === '1 个' && __names.list().includes('AI 战斗系统-SAIN v4.1.2.7z'));
      const t2 = AIT.get('rename_mods'), p2 = await t2.plan({ items: [{ mod: 'Raid Timer', name: '战局倒计时-Raid Timer' }] }); await t2.run({}, p2); ok('对话里改模组', D.unified.some(x => x.name === '战局倒计时-Raid Timer')); await t2.run({}, await t2.plan({ items: [{ mod: '战局倒计时-Raid Timer', name: '' }] })); ok('对话里恢复原名', D.unified.some(x => x.name === 'Raid Timer'));
      const t3 = AIT.get('tidy_archive'); ok('对话里整理：规范的跳过', (await t3.plan({ archive: 'BigBrain' })).skip); const p3 = await t3.plan({ archive: 'CombatSounds' }); ok('对话里整理：先列出要调整的', p3.title === '整理 CombatSounds-main.zip 的目录' && p3.list.filter(Boolean).length === 5); await t3.run({}, p3); ok('整理完成', __names.list().includes('CombatSounds-main.zip'));
      ok('没有错误', !LOGS.some(l => l.c === 'err' && !/分析失败/.test(l.m)));
    }),
    /* ?names=1&tdtwice=1 */
    nametidy: suite(async ok => {
      await ready(); await arcs(); $('[data-act=nm-arc]').click(); await w(() => $('[data-change=nm-tidy]'));
      $('[data-change=nm-tidy]').click(); ok('逐个看目录，看完才能改', await w(() => /正在看目录，还有/.test(txt('.df [role=status]')) && $('[data-act=nm-go]').disabled));
      ok('AI 第一次安排得不对，按原因再来一次', await w(() => /目录要调整 4 处/.test(txt(row('CombatSounds')))) && calls('tidy_plan').length === 2 && JSON.parse(calls('ai_chat').at(-1).messages[0].parts[0].text).problem);
      ok('规范的和要改扩展名的', await w(() => /目录已经规范/.test(txt(row('SAIN'))) && /目录要调整 1 处/.test(txt(row('xpack')))) && txt(row('xpack').querySelector('.ext')) === '.zip');
      row('CombatSounds').querySelector('.more').click(); ok('展开前后对比', await w(() => row('CombatSounds').querySelector('.fold.open') && /SPT\\user\\mods\\CombatSounds/.test(txt(row('CombatSounds').querySelector('.mvs')))));
      await w(() => !$('[data-act=nm-go]').disabled); ok('可以只整理不改名', txt('[data-act=nm-go]') === '整理 2 个');
      $('[data-act=nm-run]').click(); await w(() => /战斗音效/.test(val('CombatSounds'))); ok('一起处理', txt('[data-act=nm-go]') === '改名 7 个，整理 2 个');
      $('[data-act=nm-go]').click(); ok('整理进度，处理中不能关', await w(() => /正在整理目录，1 \/ 2/.test(txt('.df [role=status]')) && !closeDlg())); ok('完成', await w(() => !DLG.length && /已改名 7 个压缩包，已整理 2 个压缩包的目录/.test(txt('.toasts'))));
      ok('存成 zip', __names.list().includes('xpack.zip') && __names.list().includes('战斗音效-Combat Sounds.zip')); undo().click(); ok('一起撤销', await w(() => __names.list().includes('xpack_final.rar') && __names.list().includes('CombatSounds-main.zip') && __names.list().includes('SAIN-4.1.2.7z')));
      ok('关掉窗口后清理临时文件', (await (async () => { const n = calls('cancel_upload').length; $('[data-act=nm-arc]').click(); await w(() => $('[data-change=nm-tidy]')); $('[data-change=nm-tidy]').click(); await w(() => /目录要调整 1 处/.test(txt(row('xpack')))); closeDlg(); return w(() => calls('cancel_upload').length > n); })()));

      await handleFiles(['D:\\下载\\CombatSounds-main.zip']); ok('装不上时可以整理', await w(() => $('[data-act=td-open]'))); $('[data-act=td-open]').click();
      ok('先看内容，再让 AI 安排', await w(() => /正在看压缩包里的内容/.test(txt('.dlg'))) && await w(() => /AI 正在按安装规范/.test(txt('.dlg'))) && await w(() => /要调整 4 处/.test(txt('.dlg'))));
      ok('起好保存的名称', $('.dlg .nmf .fld').value === '战斗音效-Combat Sounds'); set($('.dlg .nmf .fld'), 'a/b'); ok('名称不能用', await w(() => $('[data-act=td-go]').disabled)); set($('.dlg .nmf .fld'), '战斗音效-Combat Sounds'); await w(() => !$('[data-act=td-go]').disabled);
      $('[data-act=td-go]').click(); ok('存好以后接着安装', await w(() => $('[data-act=inst-go]') && /战斗音效-Combat Sounds\.zip/.test(txt('.dlg'))) && !MU.dropErr && __names.list().includes('战斗音效-Combat Sounds.zip')); closeDlg(); await w(() => !DLG.length);
      await handleFiles(['D:\\下载\\empty.zip']); await w(() => $('[data-act=td-open]')); $('[data-act=td-open]').click(); ok('没有模组文件', await w(() => /里面没有模组文件/.test(txt('.dlg')))); closeDlg();
      ok('没有错误', !LOGS.some(l => l.c === 'err' && !/分析失败|识别失败/.test(l.m)));
    }),
    /* ?names=1&noai=1 */
    nameoff: suite(async ok => {
      await ready(); await arcs(); ok('没接 AI 时头部没有入口', !$('.head [data-act=nm-arc]')); $$('[data-change=arc-pick]')[0].click(); await w(() => $('.act')); $('.act [data-act=nm-arc]').click();
      ok('可以手动改', await w(() => $('[data-act=nm-set]') && !$('[data-act=nm-run]') && val('SAIN') === 'SAIN-4.1.2')); set(inp('SAIN'), 'AI 战斗-SAIN v4.1.2'); await w(() => !$('[data-act=nm-go]').disabled); $('[data-act=nm-go]').click(); ok('改好', await w(() => !DLG.length && __names.list().includes('AI 战斗-SAIN v4.1.2.7z')));
      $('.tab[data-v=inst]').click(); await w(() => $('[data-act=nm-one]')); ok('已安装页也没有批量入口', !$('[data-act=nm-mod]')); $('[data-act=nm-one]').click(); ok('单个改名没有 AI 按钮', await w(() => $('.dlg.n .fld')) && !$('[data-act=n1-ai]')); closeDlg(); await w(() => !DLG.length);
      await handleFiles(['D:\\下载\\CombatSounds-main.zip']); await w(() => $('[data-act=td-open]')); $('[data-act=td-open]').click(); ok('规则认不出时说明要接 AI', await w(() => /自动规则认不出/.test(txt('.dlg')))); $('[data-act=nm-set]').click(); ok('去设置', await w(() => !DLG.length && U.page === 'set'));
    }),
    /* ?names=1&nmweb=1&nmmiss=1&locked=1 */
    namefail: suite(async ok => {
      await ready(); await arcs(); $('[data-act=nm-arc]').click(); await w(() => $('[data-act=nm-run]')); set(inp('SAIN'), 'SAIN 新名'); row('MoreBots').querySelector('.ck').click(); $('[data-act=nm-run]').click();
      ok('搜索失败时改用资料，漏掉的说明', await w(() => /1 个没有起好：模型漏掉了 1 个/.test(txt('.dlg .note.bad'))) && calls('ai_chat').map(x => !!x.web).join() === 'true,false' && LOGS.some(l => /改用模组库/.test(l.m)));
      ok('自己填的不动', val('SAIN') === 'SAIN 新名'); $('[data-act=nm-go]').click(); ok('改不了的留下并说明原因', await w(() => /没有改成的：SAIN-4\.1\.2\.7z/.test(txt('.dlg .note.bad'))) && $$('.nmr').length < 7); closeDlg(); ok('关掉后仍能撤销', await w(() => !DLG.length && undo()));
    }),
    /* ?names=1&nmbad=1&fmt=openai */
    namebad: suite(async ok => {
      await ready(); await arcs(); $('[data-act=nm-arc]').click(); ok('接口没有自带搜索', await w(() => /参考模组库和 GitHub 的资料/.test(txt('.nmt'))) && !$('[data-change=nm-web]')); $('[data-act=nm-run]').click();
      ok('回答不对时说明', await w(() => /没有按要求返回/.test(txt('.dlg .note.bad')))); ok('没有带搜索', calls('ai_chat').every(x => !x.web));
    }),
    /* ?srv=1&nolink=1 */
    srv: suite(async ok => {
      await w(() => D.state && D.unified.length && ADR.list); go('launch');
      ok('标题和地址', await w(() => /服务器正在运行/.test(txt('#scr-launch')) && /https:\/\/192\.168\.1\.20:6969/.test(txt('#scr-launch'))));
      const other = s => /Fika 端|主端/.test($(s).innerText); // 只看显示出来的文字
      ok('只有服务端和 Headless', $$('#scr-launch .seq li').map(x => x.dataset.key).join() === 'server,headless'); ok('没有 Fika 端', !other('#scr-launch'));
      $('#scr-launch [data-act=stop-all]').click(); ok('停止前先问', await w(() => /停止服务器？/.test(txt(top())) && /断开连接/.test(txt(top()))));
      inTop('[data-act=dlg-x]').click(); await sleep(300); ok('取消后还在运行', ROLE.on.server && !DLG.length);
      go('fika'); ok('联机页', await w(() => /这台电脑只当服务器/.test(txt('#scr-fika')) && $$('#scr-fika [data-act=copy]').length === 2) && !$('#scr-fika [data-act=far-set]'));
      ok('联机页不提另一端', !other('#scr-fika'));
      go('set'); ok('设置里没有画面和 Fika 端', await w(() => /只当服务器/.test(txt('#scr-set'))) && !$('#set-gfx') && !$('[data-act=set-toc][data-v=gfx]') && !$('#scr-set [data-k=headlessPath]'));
      ok('用途选中', ['aria-checked', 'aria-pressed'].some(a => $('[data-act=role][data-v=srv]').getAttribute(a) === 'true'));
      ok('导航栏只列两项', $$('#run li').map(x => x.dataset.key).join() === 'server,headless');
      go('mods'); MU.sub = 'inst'; rerender('mods'); ok('模组只有一列', await w(() => $('.mods thead')) && /服务器/.test(txt('.mods thead')) && !other('#scr-mods'));
      go('save'); ok('存档算在服务器上', await w(() => SV.list.length) && SV.list.every(x => x.end === 'main') && !other('#scr-save'));
      go('setup'); ok('安装页', await w(() => /设为服务器/.test(txt('#scr-setup'))) && !other('#scr-setup'));
      for (const p of ['lib', 'lang', 'ai']) { go(p); await sleep(400); ok('不提另一端：' + p, !other('#scr-' + p)); }
      go('launch'); await w(() => $('#scr-launch [data-act=stop-all]')); $('#scr-launch [data-act=stop-all]').click(); await w(() => DLG.length); inTop('[data-act=dlg-ok]').click();
      ok('确认后停止', await w(() => !ROLE.on.server && /可以启动/.test(txt('#scr-launch'))) && /启动服务器/.test(txt('#scr-launch [data-act=launch-all]')));
      ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?srv=off&nolink=1 */
    srvstart: suite(async ok => {
      await w(() => D.state && D.unified.length && PS.p); go('launch');
      ok('可以启动', await w(() => /可以启动/.test(txt('#scr-launch')) && !$('#scr-launch [data-act=launch-all]').disabled) && /服务端和 Headless 都在这台电脑上运行/.test(txt('#scr-launch')));
      $('#scr-launch [data-act=launch-all]').click();
      ok('先启动服务端', await w(() => /正在启动服务端/.test(txt('#scr-launch')) && /接着启动 Headless/.test(txt('#scr-launch')), 3000));
      ok('再启动 Headless', await w(() => ROLE.on.headless));
      ok('完成', await w(() => !LN.running && /服务器正在运行/.test(txt('#scr-launch'))) && !ROLE.on.launcher && LOGS.some(l => /服务器已经开好，朋友可以连 https/.test(l.m)));
      $$('[data-act=proc][data-a=stop]').find(b => b.dataset.t === 'headless').click();
      ok('停 Headless 前先问', await w(() => /停止 Headless？/.test(txt(top())))); inTop('[data-act=dlg-ok]').click();
      ok('服务端还在运行', await w(() => !ROLE.on.headless) && ROLE.on.server);
      ok('可以接着启动', await w(() => /继续启动/.test(txt('#scr-launch [data-act=launch-all]')) && !$('#scr-launch [data-act=launch-all]').disabled));
      $('#scr-launch [data-act=launch-all]').click(); ok('只补启动 Headless', await w(() => ROLE.on.headless && !LN.running && /服务器正在运行/.test(txt('#scr-launch'))));
      ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?srv=lite&noadr=1&nolink=1 */
    srvlite: suite(async ok => {
      await w(() => D.state && D.unified.length && ADR.list); go('launch');
      ok('没有 Headless', await w(() => /可以启动/.test(txt('#scr-launch'))) && /只有服务端在这台电脑上运行/.test(txt('#scr-launch')) && !$('#scr-launch [data-act=hl-toggle]'));
      go('fika'); ok('没有地址时的说明', await w(() => /没有找到能用的地址/.test(txt('#scr-fika'))));
      go('launch'); $('#scr-launch [data-act=launch-all]').click();
      ok('只启动服务端', await w(() => !LN.running && ROLE.on.server && /服务器正在运行/.test(txt('#scr-launch'))) && !ROLE.on.headless && /地址在「联机」页/.test(txt('#scr-launch')));
      ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?empty=1&nolink=1 */
    srvset: suite(async ok => {
      const pick = async (at, name) => { await w(() => inTop('.fdl')); for (const p of at) { await w(() => $$('.fdl [data-act=fd-go]', top()).some(b => b.dataset.p === p)); $$('.fdl [data-act=fd-go]', top()).find(b => b.dataset.p === p).click(); await sleep(150); } await w(() => $$('.fdl [data-act=fd-pick]', top()).some(b => txt(b) === name)); $$('.fdl [data-act=fd-pick]', top()).find(b => txt(b) === name).click(); await sleep(80); inTop('[data-act=fd-ok]').click(); };
      const root = async () => { await w(() => inTop('.fdl')); inTop('[data-act=fd-go][data-p=""]')?.click(); await sleep(200); };
      await w(() => D.state); ok('首次使用', await w(() => /还没有 SPT/.test(txt('#scr-launch')) && $('#scr-launch [data-act=srv-pick]')));
      $('#scr-launch [data-act=srv-pick]').click(); await root(); await pick(['D:\\'], 'Games');
      ok('没有服务端时不能设', await w(() => /这里没有找到 SPT 服务端/.test(txt(top()))) && inTop('[data-v=go]').disabled);
      inTop('[data-v=again]').click(); await root(); await pick(['D:\\'], 'SPT-Lite');
      ok('没有 Headless 的说明', await w(() => /没有 Headless/.test(txt(top()))) && !inTop('[data-v=go]').disabled);
      inTop('[data-v=again]').click(); await root(); await pick(['D:\\'], 'SPT-Server');
      ok('列出找到的', await w(() => /Fika 服务端.*2\.4\.2/.test(txt(top())) && /Headless.*1\.5\.1/.test(txt(top()))));
      inTop('[data-v=go]').click();
      ok('设为服务器', await w(() => srvOnly() && !DLG.length && /启动服务器/.test(txt('#scr-launch [data-act=launch-all]'))) && calls('set_role').at(-1).body.role === 'server');
      go('set'); await w(() => $('[data-act=role][data-v=play]')); $('[data-act=role][data-v=play]').click();
      ok('换回前说明', await w(() => /改成 Fika 端/.test(txt(top())))); inTop('[data-act=dlg-ok]').click();
      await root(); await pick(['E:\\', 'E:\\Games'], 'SPT');
      ok('换回玩游戏', await w(() => !srvOnly() && D.state.mainPath === 'E:\\Games\\SPT' && D.state.headlessPath === 'D:\\SPT-Server') && calls('set_role').at(-1).body.role === 'play');
      ok('名称也换回来', await w(() => /主端/.test(txt('#scr-set')) && /Fika 端/.test(txt('#scr-set'))) && !!$('#set-gfx'));
      $('[data-act=role][data-v=srv]').click(); await w(() => inTop('.fdl')); inTop('[data-act=dlg-x]').click(); await sleep(300); ok('取消不改', !srvOnly() && !DLG.length);
      ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?running=1&nolink=1 */
    srvlock: suite(async ok => {
      await w(() => D.state && D.unified.length && anyRunning()); go('set'); await w(() => $('[data-act=role][data-v=srv]')); $('[data-act=role][data-v=srv]').click();
      ok('不能换用途', await w(() => /先停止正在运行的程序/.test(txt('.toasts') || txt('#toasts') || document.body.textContent))); await sleep(300); ok('没有打开选目录', !DLG.length && !srvOnly());
      go('fika'); await w(() => $('[data-act=far-set][data-v=far]')); $('[data-act=far-set][data-v=far]').click(); await sleep(300); ok('也不能换服务端', !farOn());
    }),
    /* ?far=1&nolink=1 */
    far: suite(async ok => {
      await w(() => D.state && D.unified.length && PS.p); go('launch');
      ok('说明', await w(() => /服务端在 192\.168\.1\.20:6969，这台电脑只打开启动器和游戏/.test(txt('#scr-launch')))); ok('没有 Headless 开关', !$('#scr-launch [data-act=hl-toggle]'));
      $('#scr-launch [data-act=launch-all]').click();
      ok('先连接', await w(() => /正在连接服务器/.test(txt('#scr-launch')), 3000)); ok('按钮', /正在连接/.test(txt('#scr-launch [data-act=launch-all]')));
      ok('再打开启动器', await w(() => ROLE.on.launcher && /启动器已打开/.test(txt('#scr-launch'))) && !ROLE.on.server && /已连接/.test(txt('#scr-launch')));
      go('mods'); ok('导航栏', await w(() => /服务端 ?已连接/.test(txt('#run') || document.body.textContent)));
      go('launch'); ROLE.on.launcher = false; ROLE.on.game = true; ok('进入游戏后还是已连接', await w(() => !grp('launcher').running && grp('game').running) && /已连接/.test(txt('#scr-launch')));
      $('#scr-launch [data-act=stop-all]').click(); ok('停止时不用问', await w(() => !ROLE.on.game && !DLG.length)); ok('断开', await w(() => /还没有连接/.test(txt('#scr-launch'))));
      ROLE.on.server = true; ok('提示本机多开的服务端', await w(() => /这台电脑上还开着一个服务端/.test(txt('#scr-launch')))); $('#scr-launch [data-act=proc][data-t=server]').click(); ok('可以停掉', await w(() => !ROLE.on.server && !/还开着一个服务端/.test(txt('#scr-launch'))));
      go('save'); ok('存档页说明', await w(() => /现在连的是 ?192\.168\.1\.20:6969/.test(txt('[data-key=far]'))));
      go('fika'); ok('联机页', await w(() => $('#far-a')?.value === '192.168.1.20:6969')); $('[data-act=far-set][data-v=here]').click();
      ok('改回这台电脑', await w(() => !farOn() && /在这台电脑上启动服务端/.test(txt('#scr-fika')))); go('launch'); ok('步骤恢复', await w(() => /Headless/.test(txt('#scr-launch')) && $('#scr-launch [data-act=hl-toggle]')));
      ok('地址还留着', D.state.remoteAddress === '192.168.1.20:6969'); ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?far=192.168.1.99:6969&nolink=1 */
    farbad: suite(async ok => {
      await w(() => D.state && D.unified.length && PS.p); go('launch'); await w(() => $('#scr-launch [data-act=launch-all]')); $('#scr-launch [data-act=launch-all]').click();
      ok('连不上', await w(() => /连不上服务器/.test(txt('#scr-launch')) && /192\.168\.1\.99:6969 没有回应/.test(txt('#scr-launch')))); ok('没有打开启动器', !ROLE.on.launcher && !LN.running);
      ok('按钮', /重新连接/.test(txt('#scr-launch [data-act=launch-all]')) && !!$('#scr-launch [data-act=log-open]'));
      go('fika'); await w(() => $('[data-act=far-set][data-v=here]')); $('[data-act=far-set][data-v=here]').click(); await w(() => !farOn()); go('launch'); ok('改回这台电脑后不再说连不上', await w(() => /可以启动/.test(txt('#scr-launch')) && !/连不上/.test(txt('#scr-launch'))));
      go('fika'); await w(() => $('[data-act=far-set][data-v=far]')); $('[data-act=far-set][data-v=far]').click(); await w(() => farOn()); go('launch'); await w(() => $('#scr-launch [data-act=launch-all]')); $('#scr-launch [data-act=launch-all]').click(); await w(() => /连不上服务器/.test(txt('#scr-launch')));
      $('#scr-launch .acts [data-go=fika]').click(); await w(() => $('#far-a')); set($('#far-a'), '192.168.1.20'); $('[data-act=far-test]').click();
      ok('改地址后连上', await w(() => /已连上，SPT 4\.1\.5，和这台电脑的版本一致/.test(txt('.farr'))) && D.state.remoteAddress === '192.168.1.20:6969');
      go('launch'); ok('换了地址，原来的提示不再显示', await w(() => /可以启动/.test(txt('#scr-launch')))); $('#scr-launch [data-act=launch-all]').click(); ok('重新启动成功', await w(() => ROLE.on.launcher && /启动器已打开/.test(txt('#scr-launch'))));
    }),
    /* ?nolink=1 */
    fartest: suite(async ok => {
      await w(() => D.state && D.unified.length && PS.p); go('fika'); await w(() => $('[data-act=far-set][data-v=far]')); $('[data-act=far-set][data-v=far]').click();
      ok('展开地址', await w(() => farOn() && $('#far-a').checkVisibility())); go('launch'); ok('没填地址不能启动', await w(() => /先到「联机」页填好服务器的地址/.test(txt('#scr-launch'))) && $('#scr-launch [data-act=launch-all]').disabled);
      go('fika'); await w(() => $('#far-a')); const test = async (v, re, n) => { set($('#far-a'), v); await sleep(60); $('[data-act=far-test]').click(); ok(n, await w(() => FAR.st !== 'busy' && re.test(txt('.farr')))); };
      $('[data-act=far-test]').click(); ok('没填', await w(() => /先填服务器的地址/.test(txt('.farr'))));
      await test('192.168.1', /地址写法不对/, '写法不对'); await test('192.168.1.99', /没有回应/, '没有回应'); await test('192.168.1.22', /不是 SPT 服务端/, '不是 SPT'); await test('192.168.1.21', /服务器是 SPT 4\.1\.6，这台电脑是 4\.1\.5/, '版本不同'); await test('https://192.168.1.20:6969/', /已连上/, '一致');
      ok('地址整理过', D.state.remoteAddress === '192.168.1.20:6969' && $('#far-a').value === '192.168.1.20:6969');
      set($('#far-a'), '192.168.1.99'); $('[data-act=far-test]').click(); await sleep(150); set($('#far-a'), '192.168.1.9'); await sleep(1000); ok('测试途中改地址，旧结果不显示', !/没有回应|已连上/.test(txt('.farr')));
    }),
    /* ?remote=1&nolink=1 */
    farhint: suite(async ok => {
      store.set('spt-mm.farNo', ''); await w(() => D.state && D.unified.length && PS.p && RC.remote); go('launch'); ok('建议', await w(() => $('#scr-launch [data-act=far-use]')));
      $('#scr-launch [data-act=far-use]').click(); ok('直接连它', await w(() => farAddr() === '192.168.1.20:6969' && /服务端在 192\.168\.1\.20:6969/.test(txt('#scr-launch'))) && !$('#scr-launch [data-act=far-use]'));
      await farSet(false); await sleep(600); ok('自己改回来后不再建议', !farOn() && !$('#scr-launch [data-act=far-use]')); store.set('spt-mm.farNo', '');
    }),
    /* ?guest=1&nolink=1 */
    guest: suite(async ok => {
      await w(() => D.state && D.unified.length && guests()); go('launch'); const page = () => txt('#scr-launch'), stop = t => $(`#scr-launch [data-act=proc][data-t=${t}][data-a=stop]`).click();
      ok('游戏中说明退出的影响', await w(() => /有朋友连着。你退出游戏后 Headless 会继续运行，等他们离开再停止/.test(page())));
      go('fika'); ok('有给朋友的地址', await w(() => $$('#scr-fika [data-act=copy]').length === 2) && $('#h-whr').compareDocumentPosition($('#h-adr')) === 4); ok('设置里写明会等', /有朋友连着时，等他们离开再停止/.test(txt('#scr-fika')));
      go('launch'); await w(() => $('#scr-launch [data-act=stop-all]')); $('#scr-launch [data-act=stop-all]').click(); ok('停止全部先问', await w(() => /停止全部？.*有朋友连着。停止以后他们会断开/.test(txt(top())))); inTop('[data-act=dlg-x]').click(); await sleep(300); ok('取消后都在运行', ROLE.on.server && ROLE.on.game);
      stop('game'); await sleep(200); ok('停止游戏不用问', !DLG.length); await w(() => !ROLE.on.game && /启动器已打开/.test(page())); stop('launcher'); await w(() => !ROLE.on.launcher);
      ok('退出后说明', await w(() => /朋友还连着.*朋友都离开以后，Headless 会自动停止/.test(page()))); ok('还能继续启动', /继续启动/.test(txt('#scr-launch [data-act=launch-all]')) && !$('#scr-launch [data-act=launch-all]').disabled);
      stop('headless'); ok('停 Headless 先问', await w(() => /停止 Headless？.*由它主持的对局会中断/.test(txt(top())))); inTop('[data-act=dlg-ok]').click(); ok('停下后换说明', await w(() => !ROLE.on.headless && /服务端继续运行，停止前会先问你/.test(page())));
      ROLE.guests = false; ok('朋友离开后恢复平常的说明', await w(() => /服务端正在运行/.test(page()) && !/朋友还连着/.test(page()))); stop('server'); await sleep(200); ok('没有朋友时不用问', !DLG.length && await w(() => !ROLE.on.server)); ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?running=1&nolink=1 */
    alone: suite(async ok => { await w(() => D.state && D.unified.length && anyRunning()); go('launch'); await w(() => $('#scr-launch [data-a=stop]')); ok('没有提到朋友', !/朋友/.test(txt('#scr-launch .go'))); stopAll(); await sleep(250); ok('停止不用问', !DLG.length); }),
    /* ?nofika=1&nolink=1 */
    solo: suite(async ok => { await w(() => D.state && D.unified.length && PS.p); go('fika'); await w(() => $('#h-whr')); await sleep(400); ok(hosting() ? '主端装有 Fika 服务端，给出地址' : '不出现给朋友的地址', !!$('#h-adr') === hosting()); }),
    /* ?nolink=1 */
    share: suite(async ok => {
      await w(() => D.state && D.unified.length && PS.p); const was = D.state.mainPath; go('set'); await w(() => $('[data-act=set-dir][data-k=mainPath]'));
      const pick = async () => { await w(() => inTop('.fdl')); inTop('[data-act=fd-go][data-p=""]').click(); await w(() => $$('.fdl [data-act=fd-go]', top()).some(b => b.dataset.p === 'Z:\\')); $$('.fdl [data-act=fd-go]', top()).find(b => b.dataset.p === 'Z:\\').click(); await w(() => $$('.fdl [data-act=fd-pick]', top()).some(b => txt(b) === 'SPT')); $$('.fdl [data-act=fd-pick]', top()).find(b => txt(b) === 'SPT').click(); await sleep(80); inTop('[data-act=fd-ok]').click(); };
      $('[data-act=set-dir][data-k=mainPath]').click(); await pick(); ok('说明', await w(() => /这个文件夹在别的电脑上/.test(txt(top())) && /GAME-SERVER/.test(txt(top())) && /互相覆盖/.test(txt(top()))));
      inTop('[data-act=dlg-ok]').click(); ok('重新选择', await w(() => inTop('.fdl'))); await pick(); await w(() => /这个文件夹在别的电脑上/.test(txt(top())));
      inTop('[data-act=dlg-x]').click(); await sleep(300); ok('取消不改', D.state.mainPath === was && !DLG.length);
      $('[data-act=set-dir][data-k=mainPath]').click(); await pick(); await w(() => inTop('[data-act=far-from]')); inTop('[data-act=far-from]').click();
      ok('填写地址', await w(() => !DLG.length && farOn() && $('#far-a')?.value === 'GAME-SERVER')); ok('目录没有变', D.state.mainPath === was);
    }),
  };
  return Object.keys(T).join(' ');
})();
