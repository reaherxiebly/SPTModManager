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
//   T.loc      /?ai=1&tags=1       模组汉化：筛选、AI 翻译、查看和修改、安装、停用、卸载、撤销
//   T.locbad   /?ai=1&aibad=1      模型漏译、丢占位符时只重试没译好的
//   T.locfail  /?ai=1&aifail=1&many=4  翻译到一半断网：译好的留着，窗口里说明原因
//   T.locstop  /?ai=1&aiwait=900   翻译到一半停止、在后台继续
//   T.locnew   /?ai=1&locfresh=1   第一次用：没装 F12 中文插件，装译文时一起装
//   T.locoff   /?locfront=off&nofika=1  插件被关闭、没有接 AI、没有 Fika 端
//   T.locfind  /?ai=1&aiweb=1&locmore=1   查找现成的中文：详情里查一个、窗口里一起查、去更新、去关联、去导入
//   T.locback  /?ai=1&aiweb=1&lookwait=400  后台查找、停止
//   T.loclim   /?ai=1&aiweb=1&looklimit=1  GitHub 次数用完，重试没查成的
//   T.lockey   /?nofika=1          没有接 AI：只按关键词查；没有 Fika 端
//   T.locown   /?ai=1&locmore=1    自带中文、部分中文：只译剩下的
//   T.locimp   /?ai=1&locmore=1    按模组导入：译文、独立插件、替换本体、选错模组、认不出来；开关、卸载、撤销
//   T.locrun   /?running=1         程序正在运行时，带程序文件的汉化不能动
//   T.locnone  /?locnone=1         没有带设置界面的模组；添加汉化和安装记录两页
//   T.locai    /?ai=1&locfresh=1   AI 助手里的六个汉化工具：查看、查找、翻译、修改、安装、停用、卸载
//   T.recordless /?rec=err         没读到存档时重试（rec=none / old / new 看其他状态）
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
  const locReady = async () => { await w(() => D.state && D.unified.length); go('lang'); await w(() => $('.lzt .tn')); await sleep(250); };
  const locRow = n => $$('.lzt tbody tr').find(r => $('.tn', r).textContent === n), locCell = n => txt(locRow(n)?.children[3]);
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
    /* ?ai&tags */
    loc: suite(async ok => {
      await locReady();
      ok('列出带设置界面的模组', $$('.lzt .tn').length === 7 && /另有 2 个模组没有 F12 设置界面/.test(txt('.lzf')));
      ok('各种状态', locCell('SAIN') === '2 条新内容' && locCell('Looting Bots') === '还没有安装' && locCell('MoreBots') === '自带中文' && locCell('Raid Timer') === '还没有设置文件' && locCell('UI Fixes') === '已汉化' && locCell('Waypoints') === '没有中文');
      ok('一个模组的几个插件合在一起', /7 \/ 9/.test(txt(locRow('Looting Bots'))));
      const q = $('[data-bind="LZ.q"]'); set(q, 'sain'); ok('搜索', await w(() => $$('.lzt .tn').length === 1)); set($('[data-bind="LZ.q"]'), '');
      await w(() => $$('.lzt .tn').length === 7); $('[data-act=lz-f][data-v=wait]').click(); ok('筛选待安装', await w(() => $$('.lzt .tn').map(x => x.textContent).join() === 'Looting Bots')); $('[data-act=lz-f][data-v=all]').click();
      set($('[data-bind="LZ.tag"]'), 't1'); ok('按标签筛选', await w(() => $$('.lzt .tn').map(x => x.textContent).join() === 'UI Fixes')); set($('[data-bind="LZ.tag"]'), ''); await w(() => $$('.lzt .tn').length === 7);
      // 翻译
      $('[data-act=lz-pick].pri').click(); await w(() => $('.dlg .lzr'));
      ok('默认勾上没有译文的、有新内容的和没译完的', $$('.dlg .lzr').filter(r => $('.ck', r).checked).map(r => txt($('b', r))).join() === 'Looting Bots,SAIN,Waypoints' && /3 个模组，9 条，约 3 次请求/.test(txt('.dlg .df')) && txt('.dlg .df'));
      inTop('[data-act=lz-only][data-v=all]').click(); await w(() => $$('.dlg .lzr').length === 5); ok('社区汉化的不用重译', $('.dlg .lzr[data-key] .ck:disabled') && /都是社区汉化/.test(txt(top())));
      inTop('[data-act=lz-only][data-v=need]').click(); await sleep(200); inTop('[data-act=lz-go]').click();
      ok('正在翻译', await w(() => /正在翻译/.test(txt('.dlg h2')) && $('.dlg .bar')) && await w(() => /正在翻译 \d \/ 3/.test(txt('#scr-lang .head'))));
      ok('译好了', await w(() => /译好了，还没有安装/.test(txt('.dlg h2'))) && $$('.dlg .good').length === 3);
      const asked = calls('ai_chat').map(x => JSON.parse(x.messages[0].parts[0].text));
      ok('只发名称、说明和选项', asked.length === 3 && asked.every(x => Object.values(x.items).every(i => Object.keys(i).every(k => ['kind', 'in', 'name', 'of', 'about'].includes(k)))));
      ok('没装任何东西', !calls('mod_loc_install').length);
      // 查看和修改
      inTop('[data-act=lz-view]').click(); ok('从窗口里查看内容', await w(() => DLG.length === 2 && $('.lzg', top())) && /返回/.test(txt($('.df', top()))));
      closeDlg(); await sleep(250); inTop('[data-act=lz-t-ins]').click();
      ok('安装', await w(() => calls('mod_loc_install').length === 1) && await w(() => /已安装 3 个模组的汉化/.test(txt('#toasts')) && locCell('Waypoints') === '已汉化' && locCell('SAIN') === 'F12 已汉化'));
      ok('一个模组的几个插件都装', calls('mod_loc_install')[0].items.length === 4);
      locRow('Waypoints').click(); await w(() => txt('#scr-lang .side h2') === 'Waypoints'); $('#scr-lang .side .lzc~[data-act=lz-view]').click(); await w(() => LZ.V?.rows && $('.lzg', top()));
      set(inTop('[data-bind="LZ.V.q"]'), 'gizmo'); ok('搜索内容', await w(() => $$('.lzi:not(.hd)', top()).length === 1)); set(inTop('[data-bind="LZ.V.q"]'), ''); await w(() => $$('.lzi:not(.hd)', top()).length === 3);
      const pen = $$('[data-act=lz-ed]', top()).find(b => /Draw Radius/.test(b.ariaLabel)); pen.click(); ok('输入框拿到焦点', await w(() => document.activeElement.closest('.lze')));
      document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })); ok('Esc 只取消这一条', await w(() => !$('.lze', top()) && DLG.length === 1) && await w(() => document.activeElement.dataset.act === 'lz-ed'));
      $$('[data-act=lz-ed]', top()).find(b => /Draw Radius/.test(b.ariaLabel)).click(); await w(() => $('.lze input', top())); set($('.lze input', top()), '绘制的半径'); $('.lze input', top()).dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
      ok('保存自己的译文', await w(() => /绘制的半径 自己改的/.test(txt($('.lzl', top())))) && await w(() => /更新到主端/.test(txt($('.df', top())))) && calls('mod_loc_save').at(-1).by === 'me' && calls('mod_loc_save').at(-1).items[0].dz === '单位为米');
      inTop('[data-act=lz-vf][data-v=me]').click(); ok('只看自己改的', await w(() => $$('.lzi:not(.hd)', top()).length === 1)); inTop('[data-act=lz-vf][data-v=no]').click(); ok('没有漏译的', await w(() => /全部译好了/.test(txt($('.lzl', top())))));
      closeDlg(); ok('状态变成要更新', await w(() => locCell('Waypoints') === '改过，还没更新')); $('#scr-lang .side [data-act=lz-ins]').click(); ok('更新', await w(() => locCell('Waypoints') === '已汉化'));
      // 开关、卸载、撤销
      $('#scr-lang .side .sw').click(); ok('停用', await w(() => locCell('Waypoints') === '已停用') && calls('mod_loc_toggle').at(-1).on === false); await w(() => !LZ.busy); $('.sw', locRow('Waypoints')).click(); ok('启用', await w(() => locCell('Waypoints') === '已汉化')); await w(() => !LZ.busy);
      $('#scr-lang .side [data-act=lz-del]').click(); await w(() => DLG.length); ok('卸载前说明后果', /AI 译文留在管理器里/.test(txt(top()))); inTop('[data-act=dlg-ok]').click();
      ok('卸载后还留着译文', await w(() => locCell('Waypoints') === '还没有安装')); await w(() => !LZ.busy);
      $('[data-act=lz-tab][data-v=his]').click(); ok('安装记录', await w(() => /Waypoints 卸载模组汉化/.test(txt('#scr-lang tbody')) && /SAIN 等 3 个模组|Looting Bots 等 3 个模组/.test(txt('#scr-lang tbody'))) && txt('#scr-lang tbody tr'));
      $('[data-act=lt-undo]').click(); await w(() => DLG.length); ok('撤销卸载的说明', /放回去/.test(txt(top()))); inTop('[data-act=dlg-ok]').click(); ok('撤销后恢复', await w(() => /已撤销/.test(txt('#scr-lang tbody tr')))); $('[data-act=lz-tab][data-v=mods]').click(); ok('译文放回来了', await w(() => locCell('Waypoints') === '已汉化'));
      // 批量
      for (const n of ['SAIN', 'UI Fixes']) $('.ck', locRow(n)).click(); ok('批量栏', await w(() => /已选 2 个/.test(txt('#scr-lang .act')))); $('[data-act=lz-flip]').click(); ok('一起停用', await w(() => locCell('SAIN') === '已停用' && locCell('UI Fixes') === '已停用')); await w(() => !LZ.busy); ok('全停用后变成启用', txt('[data-act=lz-flip]') === '启用');
      // 和模组页的衔接
      $('#scr-lang .side [data-act=lz-mod]').click(); ok('在模组页查看', await w(() => U.page === 'mods' && /汉化/.test(txt('#scr-mods .side .dl')))); const it = D.unified.find(x => x.name === 'SAIN'); MU.sel = it.id; rerender('mods'); ok('模组页显示汉化状态', await w(() => /已停用 查看/.test(txt('#scr-mods .side .dl')))); $('#scr-mods [data-act=lz-show]').click(); ok('跳回来', await w(() => U.page === 'lang' && txt('#scr-lang .side h2') === 'SAIN'));
      $('[data-act=lt-to][data-v=headless]').click(); ok('Fika 端的提示', await w(() => /Headless，没有界面/.test(txt('.lzf')) && $$('.lzt .tn').length === 1)); $('[data-act=lz-help]').click(); ok('怎么用', await w(() => $$('.dlg .lzo li').length === 5));
    }),
    /* ?ai&aibad */
    locbad: suite(async ok => {
      await locReady(); locRow('Waypoints').click(); await sleep(150); $('#scr-lang .side [data-act=lz-pick]').click(); await w(() => $('.dlg .lzr')); ok('只勾这一个', $$('.dlg .lzr .ck:checked').length === 1); inTop('[data-act=lz-go]').click();
      ok('译好', await w(() => /译好了/.test(txt('.dlg h2')))); const a = calls('ai_chat').map(x => Object.values(JSON.parse(x.messages[0].parts[0].text).items));
      ok('第二次只问没译好的', a.length === 2 && a[1].length < a[0].length && a[1].some(x => /\{0\}/.test(x.about || '')) && a.map(x => x.length).join('、')); ok('没有漏的', $$('.dlg .good').length === 1);
    }),
    /* ?ai&aifail&many=4 */
    locfail: suite(async ok => {
      await locReady(); $('[data-act=lz-pick].pri').click(); await w(() => $('.dlg .lzr')); inTop('[data-act=lz-go]').click();
      ok('说明原因', await w(() => /没有全部完成.*连不上模型服务/.test(txt(top())), 15000) && txt($('.note', top()))); ok('译好的能装', /安装 \d+ 个到主端/.test(txt($('.df', top()))) && !inTop('[data-act=lz-t-ins]').disabled); ok('没卡住', !LZ.run);
      closeDlg(); await sleep(200); $('[data-act=lz-pick].pri').click(); ok('可以接着译', await w(() => /用 AI 翻译模组设置/.test(txt('.dlg h2'))));
    }),
    /* ?ai&aiwait=900 */
    locstop: suite(async ok => {
      await locReady(); $('[data-act=lz-pick].pri').click(); await w(() => $('.dlg .lzr')); inTop('[data-act=lz-go]').click(); await w(() => LZ.run); inTop('[data-af]').click(); ok('关掉窗口接着译', await w(() => !DLG.length && LZ.run) && /正在翻译 1 \/ 3/.test(txt('#scr-lang .head')));
      await w(() => LZ.run.n === 1); $('[data-act=lz-pick].pri').click(); await w(() => $('.dlg [data-act=lz-stop]') && LZ.run.ctls.size); inTop('[data-act=lz-stop]').click(); ok('停止', await w(() => !LZ.run) && await w(() => /译好了，还没有安装/.test(txt('.dlg h2')))); ok('告诉后端取消', calls('ai_cancel').length >= 1); ok('译好的保留', calls('mod_loc_save').length >= 1 && $$('.dlg .good').length >= 1);
    }),
    /* ?ai&locfresh */
    locnew: suite(async ok => {
      await locReady(); ok('没装插件', /没装它，游戏里看不到译文/.test(txt('.lzp')) && txt('[data-act=lz-plug]') === '安装'); await lzRun([lzMods().find(m => m.name === 'SAIN').id]); await w(() => locCell('SAIN') === '还没有安装');
      ok('译好的提示', /译好 1 个模组，还没有安装/.test(txt('#toasts'))); $('[data-act=lz-ins]', locRow('SAIN')).click(); await w(() => DLG.length); ok('先装插件', /先安装 F12 中文插件/.test(txt(top())) && /MIT 许可/.test(txt(top()))); inTop('[data-act=dlg-ok]').click();
      ok('插件和译文一起装好', await w(() => locCell('SAIN') === 'F12 已汉化' && lzFront('main').ok, 15000)); const g = calls('github_download')[0]; ok('选对文件', g.files.join() === 'ConfigurationManager.zh-cn-2.14.2-Mono-SPT4x-zh-CN.zip' && g.targets.join() === 'main');
    }),
    /* ?locfront=off&nofika */
    locoff: suite(async ok => {
      await locReady(); ok('没有端的选择', !$('[data-act=lt-to]')); ok('没有 AI 按钮', !$('[data-act=lz-pick]') && /没有接入，只能自己填写/.test(txt('.lzp'))); ok('插件关闭时开关不能点', $('.sw', locRow('SAIN')).disabled && /插件没有生效/.test(txt('#scr-lang .side') + (locRow('SAIN').click(), await sleep(200), txt('#scr-lang .side'))));
      $('[data-act=lz-plug]').click(); ok('开启插件', await w(() => lzFront('main').ok) && calls('toggle_mod').filter(x => x.enable).map(x => x.key).sort().join() === 'ConfigurationManager.zh-cn.dll,zh-cn'); await w(() => !LZ.busy);
      $('[data-act=lz-view]', locRow('Waypoints')).click(); await w(() => $('.lzg', top())); ok('没有译文', /还没有译文，可以自己填写/.test(txt(top())) && inTop('[data-act=lz-v-ins]').disabled); $$('[data-act=lz-ed]', top())[1].click(); await w(() => $('.lze input', top())); set($('.lze input', top()), '显示路径点'); inTop('[data-act=lz-save]').click(); ok('自己填写', await w(() => /显示路径点 自己改的/.test(txt(top())))); ok('可以安装了', await w(() => !inTop('[data-act=lz-v-ins]').disabled)); inTop('[data-act=lz-v-ins]').click(); ok('装上', await w(() => calls('mod_loc_install').length === 1 && locCell('Waypoints') === '已汉化'));
    }),
    /* ?ai&aiweb&locmore */
    locfind: suite(async ok => {
      const side = () => txt('#scr-lang .side .lzw'), row = n => txt($$('.dlg .lzr').find(r => txt($('b', r)) === n));
      await locReady(); locRow('SAIN').click(); await w(() => txt('#scr-lang .side h2') === 'SAIN');
      ok('写死的窗口先说清楚', /按 F6 打开的窗口还是英文文字写在程序里，AI 译不了/.test(side()) && /还没查过/.test(side()));
      $('#scr-lang .side [data-act=lz-look]').click(); ok('四步', await w(() => $$('.side .lzs li').length === 4 && $('.side .lzs .spin'))); ok('查的时候不能再点，能停', $('.side [data-act=lz-look]').disabled && $('.side [data-act=lz-halt]'));
      ok('就地给结果', await w(() => /有社区汉化SAIN 汉化补丁 v3，独立插件/.test(side()) && /今天 \d+:\d+ 查过/.test(side()))); ok('就在眼前就不弹提示', !/SAIN：/.test(txt('#toasts')));
      const f = calls('mod_loc_find')[0]; ok('带上模型', f.provider === 'demo' && f.model === 'mini' && f.guid === 'me.sol.sain' && f.runId);
      $('#scr-lang .side [data-act=lz-ev]').click(); ok('有依据', await w(() => /本机文件设置文件是英文.*Forge 页面.*GitHub 仓库.*论坛和网页有一份社区汉化/.test(txt('.side .fold.open')))); ok('能打开网页', $('.side [data-act=ext]')?.dataset.url === 'https://example.com/sain-zh');
      $('.head [data-act=lz-find]').click(); await w(() => $('.dlg .lzr')); const names = () => $$('.dlg .lzr').map(r => txt($('b', r))).join();
      ok('只列还缺中文的', names().split(',').sort().join() === 'Demo HUD,Raid Timer,SAIN,Waypoints'); ok('查过的不再勾', /已选 3 个，只发送模组名、作者和公开资料/.test(txt('.dlg .df'))); ok('会上网', /使用 演示模型 mini，会上网搜索/.test(txt('.dlg .db')));
      inTop('[data-act=lz-sonly][data-v=all]').click(); ok('也能全部再查', await w(() => $$('.dlg .lzr').length === 9)); for (const n of ['SAIN', 'Demo Tasks']) $('.ck', $$('.dlg .lzr').find(r => txt($('b', r)) === n)).click();
      inTop('[data-act=lz-sgo]').click(); ok('进行中', await w(() => txt('.dlg h2') === '正在查找' && /正在看/.test(txt('.dlg .lzl')) && /正在查找 \d \/ 5/.test(txt('.head [data-act=lz-find]')))); ok('查完', await w(() => txt('.dlg h2') === '查完了', 15000));
      ok('五种结果', /1 个自带中文，1 个新版才有，1 个有社区汉化，1 个没查到，1 个没查成/.test(txt('.dlg .df')) && txt('.dlg .df')); ok('不写成不支持', !/不支持/.test(txt('.dlg'))); ok('新版才有', /1\.3\.0 起自带中文/.test(row('Waypoints')));
      $('.dlg [data-act=lz-up]').click(); ok('去更新', await w(() => DLG.length === 2 && /更新/.test(txt($('h2', top()))))); closeDlg(); await sleep(250);
      $('.dlg [data-act=lz-link]').click(); ok('去关联', await w(() => DLG.length === 2 && /关联/.test(txt($('h2', top()))))); closeDlg(); await sleep(250);
      $('.dlg [data-act=lz-imp]').click(); ok('直接导入', await w(() => txt($('h2', top())) === '给 SAIN 导入汉化') && /返回/.test(txt($('.df', top())))); ok('正在看结果时不再推荐去查', !inTop('[data-act=lz-mfind]')); closeDlg(); ok('回到结果', txt($('h2', top())) === '查完了');
      await sleep(250); inTop('[data-act=lz-str]').click(); ok('接着翻译没查到的', await w(() => txt($('h2', top())) === '用 AI 翻译模组设置' && $$('.lzr .ck:checked', top()).length === 1)); ok('查过就说查过了', /选中的都查过/.test(txt($('.note', top()))) || !$('.note', top()));
      closeDlg(); await sleep(250); ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?ai&aiweb&lookwait=400 */
    locback: suite(async ok => {
      await locReady(); $('.head [data-act=lz-find]').click(); await w(() => $('.dlg .lzr')); inTop('[data-act=lz-sgo]').click(); await w(() => LZ.look); inTop('[data-af]').click(); ok('关了窗口还在查', await w(() => !DLG.length && /正在查找 1 \/ 3/.test(txt('.head [data-act=lz-find]')))); go('mods');
      ok('查完有提示', await w(() => /查完 3 个模组，2 个有现成的中文/.test(txt('#toasts')), 20000)); $$('#toasts .toast').find(t => /查完 3 个/.test(t.textContent)).querySelector('.ta').click(); ok('接着看', await w(() => txt('.dlg h2') === '查完了' && $$('.dlg .lzr').length === 3)); closeDlg(); await sleep(250);
      go('lang'); await sleep(200); $('.head [data-act=lz-find]').click(); await w(() => $('.dlg .lzr')); ok('都查过了就不勾', /没有选择/.test(txt('.dlg .df')) && inTop('[data-act=lz-sgo]').disabled); inTop('[data-change=lz-stka]').click(); await w(() => !inTop('[data-act=lz-sgo]').disabled); inTop('[data-act=lz-sgo]').click(); await w(() => LZ.look?.n === 1); inTop('[data-act=lz-halt]').click();
      ok('留住查到的', await w(() => !LZ.look && txt('.dlg h2') === '查完了' && $$('.dlg .lzr').length === 1)); ok('告诉后端停止', calls('mod_loc_find_stop').length === 1); const n = calls('mod_loc_find').length; await sleep(900); ok('不再继续', calls('mod_loc_find').length === n); closeDlg(); await sleep(250);
      locRow('SAIN').click(); await sleep(200); $('.side [data-act=lz-look]').click(); await w(() => LZ.look); $('.side [data-act=lz-halt]').click(); ok('详情里也能停', await w(() => !LZ.look && !$('.side [data-act=lz-look]').disabled) && /有社区汉化/.test(txt('.side .lzw')));
    }),
    /* ?ai&aiweb&looklimit */
    loclim: suite(async ok => {
      await locReady(); $('.head [data-act=lz-find]').click(); await w(() => $('.dlg .lzr')); inTop('[data-act=lz-sgo]').click(); await w(() => txt('.dlg h2') === '查完了', 15000);
      ok('说清楚原因', /有几个没查成GitHub 每小时能查的次数用完了，约 40 分钟后恢复。已经查到的会保留/.test(txt('.dlg .note')) && txt('.dlg .note')); ok('没关联的不算能重试', txt('[data-act=lz-sagain]') === '重试 1 个');
      inTop('[data-act=lz-sagain]').click(); ok('只重试没查成的', await w(() => !LZ.look && calls('mod_loc_find').length === 4 && txt('.dlg h2') === '查完了' && $$('.dlg .lzr').length === 1 && !$('.dlg .note.bad'), 15000));
    }),
    /* ?nofika */
    lockey: suite(async ok => {
      await locReady(); $('.head [data-act=lz-find]').click(); await w(() => $('.dlg .lzr')); ok('没有 AI 也能查', /没有接入 AI，只按关键词查 Forge 和 GitHub/.test(txt('.dlg .note'))); inTop('[data-act=lz-sgo]').click();
      ok('查完', await w(() => txt('.dlg h2') === '查完了', 15000)); ok('没查论坛要说明', /没查到Forge 和 GitHub 上没有，论坛没有查/.test(txt($$('.dlg .lzr').find(r => txt($('b', r)) === 'SAIN')))); ok('没有 AI 就没有翻译按钮', !$('.dlg [data-act=lz-str]')); ok('不带模型', calls('mod_loc_find').every(x => x.provider === '' && x.model === '')); closeDlg(); await sleep(250);
      locRow('SAIN').click(); await sleep(200); $('.side [data-act=lz-look]').click(); ok('说明跳过了哪一步', await w(() => /论坛和网页没有联网搜索，跳过/.test(txt('.side .lzs')))); await w(() => !LZ.look);
      window.__pick = 'E:\\Downloads\\SAIN.ZhCN-v3.zip'; $('.side [data-act=lz-imp]').click(); await w(() => DLG.length); inTop('[data-act=lz-mpick]').click(); ok('没有 Fika 就不提房主', await w(() => /独立的汉化插件/.test(txt(top()))) && !/房主/.test(txt(top())));
    }),
    /* ?ai&locmore */
    locown: suite(async ok => {
      const side = () => txt('#scr-lang .side'), pick = async n => { locRow(n).click(); await w(() => txt('#scr-lang .side h2') === n); };
      await locReady(); ok('列表里的说法', locCell('Demo HUD') === '部分中文' && /3 \/ 6/.test(txt(locRow('Demo HUD'))) && locCell('Demo Tasks') === '自带中文' && /—/.test(txt(locRow('Demo Tasks').children[2])));
      $('[data-act=lz-f][data-v=no]').click(); ok('部分中文算没汉化', await w(() => $$('.lzt .tn').some(x => x.textContent === 'Demo HUD') && !$$('.lzt .tn').some(x => x.textContent === 'Demo Tasks'))); $('[data-act=lz-f][data-v=all]').click(); await w(() => locRow('Demo Tasks'));
      await pick('Demo Tasks'); ok('说明依据', /自带中文模组目录里有中文语言文件.*ch\.json/.test(side()) && /不用再找/.test(side())); $('.side .lzc~[data-act=lz-view]').click(); ok('不让人误以为没中文', await w(() => /中文在模组自己的语言文件里/.test(txt('.dlg .dh')) && $('.dlg .lzg')) && !$('.dlg [data-act=lz-ed]')); closeDlg(); await sleep(250);
      $('.head [data-act=lz-pick]').click(); await w(() => $('.dlg .lzr')); ok('不主动拿自带中文的去译', !/Demo Tasks/.test(txt('.dlg .lzl')) && /一部分是中文，只译剩下的/.test(txt('.dlg .lzl'))); ok('提醒先查', /有 \d 个还没查过有没有现成的中文/.test(txt('.dlg .note'))); const n = $$('.dlg .lzr .ck:checked').length;
      inTop('[data-act=lz-t-find]').click(); ok('先查一下', await w(() => DLG.length === 2 && txt($('h2', top())) === '查找现成的中文' && $$('.lzr .ck:checked', top()).length === n)); ok('不能上网要说明', /只查 Forge 和 GitHub/.test(txt(top()))); closeDlg(); closeDlg(); await sleep(250);
      $('.side [data-act=lz-pick]').click(); await w(() => $('.dlg .lzr')); ok('还是可以译', /1 个模组，3 条/.test(txt('.dlg .df')) && txt('.dlg .df')); inTop('[data-act=lz-go]').click(); await w(() => /译好了/.test(txt('.dlg h2')), 15000); inTop('[data-act=lz-t-ins]').click(); ok('装好变成已汉化', await w(() => locCell('Demo Tasks') === '已汉化')); await w(() => !LZ.busy);
      await pick('Demo HUD'); ok('部分中文的详情', /一部分是中文3 条已经是中文，还有 3 条是英文/.test(side())); $('.side .lzc~[data-act=lz-view]').click(); await w(() => $('.dlg .lzg')); ok('标出自带的', $$('.dlg .zh').filter(e => e.textContent === '自带').length === 3 && /已有中文 3 \/ 6 条/.test(txt('.dlg .df'))); ok('只能改没有的', $$('.dlg [data-act=lz-ed]').length === 3); inTop('[data-act=lz-fix]').click();
      ok('只译剩下的', await w(() => /1 个模组，3 条/.test(txt('.dlg .df')))); inTop('[data-act=lz-go]').click(); ok('六条都有了', await w(() => /译好了/.test(txt('.dlg h2')) && /6 \/ 6/.test(txt('.dlg .lzr')), 15000));
    }),
    /* ?ai&locmore */
    locimp: suite(async ok => {
      const side = () => txt('#scr-lang .side'), pick = async n => { locRow(n).click(); await w(() => txt('#scr-lang .side h2') === n); }, imp = async (n, f, v = '') => { await pick(n); await w(() => !LZ.busy); $('.side [data-act=lz-imp]').click(); await w(() => LZ.M); window.__pick = 'E:\\Downloads\\' + f; $(`[data-act=lz-mpick]${v ? `[data-v=${v}]` : ':not([data-v])'}`, top()).click(); return w(() => LZ.M?.r && !LZ.M.ld); }, put = () => inTop('[data-act=lz-mput]');
      await locReady(); await pick('SAIN'); $('.side [data-act=lz-imp]').click(); await w(() => LZ.M); ok('先说能导入什么', /F12 译文.*独立的汉化插件.*汉化版模组/.test(txt(top())) && inTop('[data-act=lz-mgo]').disabled && !put()); closeDlg(); await sleep(250);
      ok('认出插件', await imp('SAIN', 'SAIN.ZhCN-v3.zip') && /独立的汉化插件，给 SAIN 用.*SAIN 汉化补丁 3\.0\.0.*4\.1\.0 起，已安装的是 4\.1\.2/.test(txt(top()))); ok('联机提醒', /房主如果限定了模组名单/.test(txt(top()))); ok('会改哪些文件', /新增 SAIN\.ZhCN\.dll.*新增 zh-cn\.tsv/.test(txt(top())));
      put().click(); ok('装好', await w(() => /已安装 SAIN 汉化补丁 3\.0\.0，重启游戏后生效/.test(txt('#toasts')) && !DLG.length)); ok('详情里能管理', await w(() => /SAIN 汉化补丁 3\.0\.0按 F6 打开的窗口已经是中文/.test(side()))); ok('不再提示还是英文', !/窗口还是英文/.test(side())); await w(() => !LZ.busy);
      const s = () => $('.side [data-act=lz-plug-sw]'); s().click(); ok('停用', await w(() => /已停用，显示英文/.test(side()) && !LZ.busy && !s().disabled) && calls('mod_loc_patch_toggle')[0].on === false && /窗口还是英文/.test(side())); s().click(); ok('启用', await w(() => /已经是中文/.test(side()) && !LZ.busy && !$('.side [data-act=lz-plug-x]').disabled));
      $('.side [data-act=lz-plug-x]').click(); await w(() => DLG.length); ok('先确认', /卸载 SAIN 汉化补丁.*F12 译文不受影响/.test(txt(top()))); inTop('[data-act=dlg-ok]').click(); ok('卸载', await w(() => /已卸载 SAIN 汉化补丁/.test(txt('#toasts')) && /窗口还是英文/.test(side()))); await w(() => !LZ.busy); $$('#toasts .ta').at(-1).click(); ok('撤销卸载', await w(() => /已经是中文/.test(side())));
      $('[data-act=lz-tab][data-v=his]').click(); ok('记进安装记录', await w(() => /SAIN 汉化补丁 3\.0\.0 独立的汉化插件/.test(txt('#scr-lang tbody')) && /卸载汉化插件/.test(txt('#scr-lang tbody')))); $$('[data-act=lt-undo]').at(-1).click(); ok('撤销前说明', await w(() => /删除这个汉化插件的文件/.test(txt(top())))); inTop('[data-act=dlg-ok]').click(); ok('撤销安装', await w(() => /重启游戏后生效/.test(txt('#toasts')) && $$('#scr-lang tbody tr').at(-1).textContent.includes('已撤销'))); $('[data-act=lz-tab][data-v=mods]').click(); await w(() => locRow('SAIN'));
      ok('认出译文', await imp('SAIN', 'me.sol.sain_Manual.jsonc', 'language') && /对上 \d+ \/ \d+ 条，另外 2 条文件里没有/.test(txt(top())) && txt($('.lzt3 p', top()))); ok('先看内容', $$('.lzi', top()).length > 10 && /AI 译文会保留/.test(txt(top())) && /游戏开着也能装/.test(txt($('.df', top())))); put().click(); ok('用上社区的', await w(() => /已安装 SAIN 的 F12 译文，游戏里按 F12 查看/.test(txt('#toasts')) && /正在使用社区汉化/.test(side()))); await w(() => !LZ.busy); $$('#toasts .ta').at(-1).click(); ok('撤销', await w(() => !/正在使用社区汉化/.test(side())));
      ok('替换本体', await imp('SAIN', 'SAIN-4.1.0-汉化版.7z') && /会替换模组本体.*版本对不上汉化版是 4\.1\.0，已安装的是 4\.1\.2/.test(txt(top())) && put().disabled); inTop('[data-change=lz-mok]').click(); ok('勾了才能点', await w(() => !put().disabled)); put().click(); ok('说明会失效', await w(() => /SAIN 更新后会失效/.test(side()) && !$('.side [data-act=lz-plug-sw]'))); await w(() => !LZ.busy);
      $('.side [data-act=lz-plug-x]').click(); await w(() => DLG.length); inTop('[data-act=dlg-ok]').click(); ok('换回原版', await w(() => /已换回原版 SAIN/.test(txt('#toasts')) && !/更新后会失效/.test(side()))); await w(() => !LZ.busy); $$('#toasts .ta').at(-1).click(); ok('撤销就是再换上', await w(() => /更新后会失效/.test(side()) && calls('community_redo').length === 1));
      ok('版本一致就不提版本', await imp('SAIN', 'SAIN-4.1.2-汉化版.7z') && !/版本/.test(txt($('.lzc2', top()))) && !$('.note.bad', top())); closeDlg(); await sleep(250);
      ok('选错模组', await imp('SAIN', 'waypoints-zh.jsonc') && /这是给 Waypoints 的汉化，不是 SAIN 的/.test(txt(top()))); inTop('[data-act=lz-mto]').click(); ok('换到对的模组', await w(() => LZ.M.r.kind === 'text' && !LZ.M.ld && txt($('h2', top())) === '给 Waypoints 导入汉化') && calls('mod_loc_read').at(-1).token); closeDlg(); await sleep(250);
      ok('同一个模组的另一个插件不算选错', await imp('Looting Bots', 'looting-debug.jsonc', 'language') && LZ.M.r.kind === 'text' && LZ.M.r.guid === 'com.lootingbots.debug'); closeDlg(); await sleep(250);
      ok('认不出', await imp('SAIN', 'readme.zip') && /没有认出汉化内容.*说明\.txt/.test(txt(top())) && !put()); set(inTop('[data-bind="LZ.M.url"]'), 'https://example.com/123.html'); await w(() => !LZ.M.r); inTop('[data-act=lz-mgo]').click(); ok('网页要先下载', await w(() => /这是网页，不是能直接下载的文件example\.com/.test(txt(top())) && inTop('[data-act=ext]')));
      set(inTop('[data-bind="LZ.M.url"]'), 'E:\\坏的.zip'); await w(() => !LZ.M.r); inTop('[data-act=lz-mgo]').click(); ok('读不出来说明原因', await w(() => /没有读出来压缩包损坏/.test(txt(top())))); closeDlg(); await sleep(250);
      $('[data-act=lz-tab][data-v=add]').click(); await w(() => $('[data-bind="LT.url"]')); set($('[data-bind="LT.url"]'), 'E:\\Downloads\\SAIN.ZhCN-v3.zip'); await w(() => !$('[data-act=lt-go]').disabled); $('[data-act=lt-go]').click(); ok('添加汉化页也认得', await w(() => /识别为 SAIN 的汉化里面有程序文件/.test(txt('#scr-lang')))); $('[data-act=lt-dll]').click(); ok('走同一个窗口', await w(() => /独立的汉化插件，给 SAIN 用/.test(txt(top())))); put().click(); ok('装好后清空', await w(() => !DLG.length && !LT.url && !/识别为/.test(txt('#scr-lang'))));
      ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    /* ?running */
    locrun: suite(async ok => {
      await locReady(); locRow('SAIN').click(); await sleep(200); const open = async f => { $('.side [data-act=lz-imp]').click(); await w(() => LZ.M); window.__pick = 'E:\\' + f; inTop('[data-act=lz-mpick]').click(); await w(() => LZ.M?.r && !LZ.M.ld); };
      await open('SAIN.ZhCN-v3.zip'); ok('要先停止', inTop('[data-act=lz-mput]').disabled && /程序正在运行，先停止再装/.test(txt($('.df', top())))); closeDlg(); await sleep(250); await open('sain.jsonc'); ok('译文可以装', !inTop('[data-act=lz-mput]').disabled); inTop('[data-act=lz-mput]').click(); ok('装好', await w(() => /已安装 SAIN 的 F12 译文/.test(txt('#toasts'))));
    }),
    /* ?ai&locfresh */
    locai: suite(async ok => {
      await locReady(); const it = n => AIT.get(n), j = x => x.list.map(l => [].concat(l).join('=')).join('｜'), fail = async f => { try { await f(); return ''; } catch (e) { return e.message; } };
      const a = await it('list_mod_translations').run({}); ok('汉化情况', /没装它/.test(a.d.f12_plugin) && a.d.mods.some(m => m.mod === 'SAIN') && a.s + '；' + a.d.f12_plugin);
      ok('没译文时不能安装', /还没有译文/.test(await fail(() => it('manage_mod_translations').plan({ action: 'install', mods: ['SAIN'] }))));
      const fd = await it('find_mod_chinese').run({ mods: ['Waypoints'] }); ok('查有没有中文', it('find_mod_chinese').level === 'read' && fd.s === '1.3.0 起自带中文' && fd.list.length === 4 && fd.d.searched_web === false && fd.list.join('｜')); const f2 = await it('find_mod_chinese').run({ mods: ['SAIN', 'Waypoints'] }); ok('一次查几个', /2 个模组，1 个有现成的中文/.test(f2.s) && /F6/.test(f2.d.mods[0].still_english) && !DLG.length && !txt('#toasts'));
      ok('没有设置界面的说清楚', await fail(() => it('read_mod_translation').run({ mod: D.unified.find(x => !lzMods('main').some(m => m.it === x)).name })));
      const p = await it('translate_mod_settings').plan({ mods: ['SAIN'] }); ok('翻译前列出内容和模型', /SAIN.*条，约 \d+ 次请求.*mini/.test(j(p)) && j(p));
      const r = await it('translate_mod_settings').run({ mods: ['SAIN'] }, p); ok('翻译完说还没有安装', /还没有安装/.test(r.s) && r.d.next && r.s); ok('没动游戏目录', !calls('mod_loc_install').length);
      const c = await it('read_mod_translation').run({ mod: 'SAIN', query: 'flashlight' }); ok('按文字查找', c.d.rows.length === 1 && c.d.rows[0].zh && c.list.join());
      ok('条目写错时提示', /先用 read_mod_translation/.test(await fail(() => it('edit_mod_translation').plan({ mod: 'SAIN', items: [{ key: 'x|y', zh: '1' }] }))));
      const q = { mod: 'SAIN', items: [{ key: c.d.rows[0].key, zh: '手电致盲' }] }, p2 = await it('edit_mod_translation').plan(q); ok('修改前列出', j(p2)); await it('edit_mod_translation').run(q, p2);
      const s = calls('mod_loc_save').at(-1); ok('记成自己改的，说明不变', s.by === 'me' && s.items.length === 1 && s.items[0].z === '手电致盲' && s.items[0].dz === (c.d.rows[0].about_zh || '')); ok('读回来是新的', (await it('read_mod_translation').run({ mod: 'SAIN', query: '手电致盲' })).d.rows[0]?.source);
      const i = { action: 'install', mods: ['SAIN'] }, p3 = await it('manage_mod_translations').plan(i); ok('安装要确认，说明一起装插件', it('manage_mod_translations').level === 'change' && /F12 中文插件.*github/.test(j(p3)) && j(p3)); const r3 = await it('manage_mod_translations').run(i, p3); ok('装好了', lzState(lzMods('main').find(m => m.name === 'SAIN')).at && r3.list.join());
      for (const [action, on] of [['disable', false], ['enable', true]]) { const b = { action, mods: ['SAIN'] }; await it('manage_mod_translations').run(b, await it('manage_mod_translations').plan(b)); ok(action, calls('mod_loc_toggle').at(-1).on === on); }
      const u = { action: 'uninstall', mods: ['SAIN'] }; await it('manage_mod_translations').run(u, await it('manage_mod_translations').plan(u)); ok('卸载', !lzState(lzMods('main').find(m => m.name === 'SAIN')).at); ok('没有弹窗', !DLG.length);
      ok('再卸载就说没装', /没有装汉化/.test(await fail(() => it('manage_mod_translations').plan(u)))); ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    locnone: suite(async ok => {
      await w(() => D.state && D.unified.length); go('lang'); ok('空状态', await w(() => /还没有带设置界面的模组/.test(txt('.lzt~.empty'))) && /没有带设置界面的模组/.test(txt('.lzp')));
      $('[data-act=lz-tab][data-v=add]').click(); ok('添加汉化', await w(() => /SPT 官方中文语言库/.test(txt('#scr-lang')) && $('[data-bind="LT.url"]') && $('[data-act=lib-lang]') && $('#ltJsonFile'))); $('[data-act=lt-refs]').click(); ok('去哪里找', await w(() => $$('#scr-lang [data-act=ext]').length === 6)); $('[data-act=lz-tab][data-v=his]').click(); ok('没有记录', await w(() => /还没有安装过汉化/.test(txt('#scr-lang'))));
    }),
  };
  return Object.keys(T).join(' ');
})();
