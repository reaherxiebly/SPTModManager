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
//   T.svremote /?remote=1          上次连的是别的电脑上的服务端（加 svtwin=fork 看从本机启动前仍会问）
//   T.svauto   /?svtwin=old        一份存档两处用：玩完自动同步、开关、正在玩、删掉的不放回来
//   T.svsync   /?svtwin=old&svoff=user  自动同步关着：编号、切换查看、手动同步、换回、删除、回收站
//   T.svlate   /?svtwin=new        正在用的那一端落后：启动前自动同步、不再使用 Fika 端之前先同步
//   T.svfork   /?svtwin=fork       两边都单独玩过：提醒、启动前先选、另一份进回收站、各玩各的
//   T.svapart  /?svtwin=fork       选「各玩各的」：不再自动同步，也不再提醒
//   T.svfoff   /?svlack=1&svoff=user  不再使用 Fika 端时勾上的存档有要先决定的事
//   T.svneeds  /?svlack=1&svsame=1&svdup=1 主端缺模组、有同名存档
//   T.svpast   /?nofika=1&svpast=new  以前的 Fika 端里有更新的进度（old 更旧的、only 主端没有的）
//   T.svbad    /?svtwin=bad&svfail=1  一端读不出来、同步时核对不上
//   T.svguess  /?svtwin=new&svguess=1  哪边更新是推断的：启动前先选、直接启动的不再问
//   T.svback   /?svtwin=old&svlack=1&svslow=400&svoff=user  关掉窗口再开、装好模组再回来、从回收站恢复到另一端
//   T.svkept   /?nofika=1&svpast=only&svkept=1  管理器留的副本：AI 同步、删除（加 svolder=1 是别处还有更新的进度）
//   T.svsplit  /?svsplit=1         换过主端目录，原来那边还有单独玩过的进度：不自动同步，让用户选
//   T.svshared /?svshared=1        两端共用一个存档文件夹
//   T.svone    /?svlack=1          没能放到另一端：正在用的那端有最新的，不拦启动，只提醒
//   T.svfar    /?svfar=1&svmine=1  自己的另一个存档只在主端，要先处理同名的：启动前说清楚
//   T.svkeep   /?svtwin=old&svoff=back  恢复过一端以后：打开自动同步要先选一份，选以前的那份也留着
//   T.svnever  /?svlack=1          要先处理的事可以不处理：以后不同步它，再打开又会问
//   T.svempty  /?svleft=1        正在用的那端没有存档：选过不同步的不再催；另一端的旧服务端开着时先停下
//   T.svstale  /?svtwin=old&svoff=user  存档刚变过：打开窗口就是最新的，开着时变了会说明；两次读取撞在一起也读得到
//   T.svlive   /?svtwin=same       Fika 端的服务端还在运行：先停下，再清掉或换掉目录
//   T.svcancel /?svtwin=old        取消启动以后马上再启动，照常启动一次
//   T.svleave  /?nofika=1&svpast=new&svguess=1&svlack=1&svkept=1  不要以前 Fika 端的那份：不检查它缺什么，副本进回收站
//   T.svalso   /?svtwin=same       恢复一端的备份，另一端也跟着换；跟不上时说清楚
//   T.record   /                   战绩：切换存档、对局详情、打完一局后自动出现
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
  /** 能点「启动游戏」了：演示数据里打开程序会先自动更新一个模组，更新完才能启动 */
  const canLaunch = () => w(() => LOGS.some(l => /SAIN 已从/.test(l.m)) && !UP.run && !$('[data-act=launch-all]').disabled, 12000);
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
      $('[data-act=sv-in]').click(); ok('没在用的可以同步', await w(() => /把存档同步到 Fika 端/.test(txt(top())) && /会在 Fika 端新建一份/.test(txt(top())) && !inTop('[data-act=sy-go]').disabled)); closeDlg(); await sleep(250);
      grp('bot').click(); ok('Headless 的排在最后', await w(() => /Headless.*只读/.test(txt($$('.svl .sva').at(-1))))); $$('.svl .sva').at(-1).click(); ok('说明是 Headless 的', await w(() => /这是 Headless 的存档，只能查看/.test(txt('[data-key=about]')))); ok('Headless 只能查看', !['sv-del', 'sv-bak', 'sv-fix', 'sv-restore', 'sv-ai', 'sy-open'].some(a => $(`#scr-save [data-act=${a}]`)) && !!$('#scr-save [data-act=sv-dir]')); ok('记住选择', store.get('spt-mm.savesShown') === 'idle,bot');
      grp('idle').click(); await sleep(80); grp('bot').click(); ok('收起后回到玩家的存档', await w(() => $$('.svl .sva').length === 2 && !$('[data-key=about]')));
      const pick = n => $$('.svl .sva').find(b => txt($('b', b)) === n).click(); pick('Kestrel');
      ok('查出问题', await w(() => /3 处需要处理/.test(txt('.svv'))) && $$('[data-key=check] .svr li').filter(l => l.offsetHeight).map(txt).join('｜'));
      ok('列表里也有', await w(() => /3 处要处理/.test(txt('.svl')) && $$('.svl .good').length === 1));
      ok('主端还没有', /主端还没有这个存档/.test(txt('[data-key=ends]')) && txt('[data-key=ends]')); ok('内容', txt('.svc')); ok('模组内容', txt('[data-key=mods] ul'));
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
      $('.view [data-act=sv-in]').click(); ok('从主端同步', await w(() => /Tern/.test(txt(top())) && !inTop('[data-act=sy-go]').disabled) && txt(top())); inTop('[data-act=sy-go]').click(); ok('同步到 Fika 端', await w(() => /Tern 已经同步到 Fika 端/.test(txt(top()))) && JSON.stringify(calls('saves:sync').at(-1))); inTop('[data-act=dlg-x]').click();
      ok('成了正在用的', await w(() => $$('.svl .sva').length === 1 && !$('[data-key=about]') && /Tern/.test(txt('.svh h2'))));
      ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?remote */
    svremote: suite(async ok => { await w(() => D.state && D.unified.length); go('save'); ok('存档页说明', await w(() => /上次进游戏连的是 ?192\.168\.1\.20:6969/.test(txt('[data-key=far]'))) && txt('[data-key=far]')); go('launch'); ok('启动页说明', await w(() => /不含 192\.168\.1\.20:6969 上的进度/.test(txt('#scr-launch'))));
      if (!/svtwin/.test(location.search)) return;
      ok('启动页不提本机的', !$('.todo [data-key=sync]')); const g = syGate(); ok('从本机启动前仍会问', await w(() => /先选一份存档再启动/.test(txt(top()))) && txt(top())); inTop('[data-act=dlg-x]').click(); ok('取消就不启动', await g === false);
    }),
    /* ?svtwin=old */
    svauto: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('save'); const ends = () => txt('[data-key=ends]'), K = '6a0000000000000000000a01', sw = () => $('[data-act=sy-auto]');
      ok('马上会同步', await w(() => /马上自动同步到主端/.test(ends()) && !$('[data-act=sy-open]')) && ends()); ok('开关开着', sw().getAttribute('aria-checked') === 'true'); go('launch'); await w(() => $('.rke')); ok('启动页不打扰', !$('.todo [data-key=sync]')); go('save');
      await __mock.tick(); await pollProcs(); ok('同步好有提示', await w(() => $$('.toast').some(x => /Kestrel 已同步到主端/.test(txt(x))))); ok('页面自己更新', await w(() => /两端一样，从哪边启动都能接着玩。每次玩完会自动同步。今天 .*同步/.test(ends())) && ends()); ok('记进日志', LOGS.some(l => /已自动把存档 Kestrel 同步到主端（进度编号 7）/.test(l.m)));
      __mock.setRunning(true); await pollProcs(); __mock.play('headless', K); await loadSaves(true); ok('正在玩', await w(() => /正在运行。服务端停下以后，会自动同步到主端/.test(ends())) && ends()); ok('运行时不动存档', (await __mock.tick()).busy === true && !/主端也是/.test(ends()));
      __mock.setRunning(false); await pollProcs(); await __mock.tick(); await pollProcs(); ok('停下以后同步', await w(() => /编号 8.*编号 8.*两端一样/.test(ends())) && ends());
      sw().click(); ok('能关掉', await w(() => /两端现在一样，但自动同步关着/.test(ends())) && JSON.stringify(calls('saves:follow').at(-1))); __mock.play('headless', K); await __mock.tick(); await loadSaves(true); ok('关着就不同步', await w(() => /自动同步关着，主端还是旧的进度.*同步到主端/.test(ends())) && ends()); ok('也不提醒', !syLag().length);
      sw().click(); ok('打开后马上同步', await w(() => /编号 9.*编号 9.*两端一样/.test(ends()))); ok('开关没有弹回去', sw().getAttribute('aria-checked') === 'true');
      $$('[data-change=sy-end]')[1].click(); await w(() => SV.alt); await sleep(200); $('[data-act=sv-del]').click(); await w(() => DLG.length); inTop('[data-act=sx-go]').click(); ok('删掉的不会放回来', await w(() => !DLG.length && /主端的那一份是你删掉的，不会再自动放回去/.test(ends())) && ends()); await __mock.tick(); await loadSaves(true); ok('真的没有放回来', !__mock.saves.main.some(x => x.id === K));
      ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    /* ?svtwin=old&svoff=user */
    svsync: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('save');
      ok('两端的并成一行', await w(() => $$('.svl .sva').length === 2) && /没在用的存档 ?1/.test(txt('.svl')) && txt('.svl')); const ends = () => txt('[data-key=ends]');
      ok('两端的进度', await w(() => /Fika 端正在用.*最新.*编号 7.*主端.*编号 5.*自动同步关着，主端还是旧的进度/.test(ends())) && ends());
      $$('[data-change=sy-end]')[1].click(); ok('切到主端的', await w(() => /24 级/.test(txt('.svh')) && /主端/.test(txt('.svh')))); ok('列表还是那一行', $$('.svl .sva').length === 2 && txt('.svl [aria-current=page] b') === 'Kestrel'); ok('检查的是主端的', await w(() => calls('saves:check').some(x => x.end === 'main' && x.id.endsWith('a01'))));
      $$('[data-change=sy-end]')[0].click(); await w(() => /27 级/.test(txt('.svh'))); await w(() => SV.pre['6a0000000000000000000a01']);
      const it = n => AIT.get(n), fails = async f => { try { await f(); return ''; } catch (e) { return e.message; } };
      const info = (await it('list_saves').run({})).d.find(x => x.name === 'Kestrel'); ok('AI 知道哪边更新', info.link === 'ahead' && info.newest === 'fika' && info.progress_no === 7 && JSON.stringify(info).slice(0, 200));
      ok('AI 不动 Headless', /Headless/.test(await fails(() => it('fix_save').plan({ save: '6a0000000000000000000a02' }))) && /Headless/.test(await fails(() => it('delete_save').plan({ save: 'Headless' }))) && /Headless/.test(await fails(() => it('sync_save').plan({ save: 'Headless' }))));
      const plan1 = await it('sync_save').plan({ save: 'Kestrel' }); ok('AI 同步先确认', it('sync_save').level === 'danger' && plan1.from === 'headless' && plan1.list.map(x => x.join('=')).join('｜')); ok('AI 不往回同步', /进度更少/.test(await fails(() => it('sync_save').plan({ save: 'Kestrel', to: 'fika' }))));
      ok('AI 删除要说明哪一端', /要说明删哪一端/.test(await fails(() => it('delete_save').plan({ save: 'Kestrel' })))); const plan2 = await it('delete_save').plan({ save: 'Kestrel', end: 'fika' }); ok('AI 删除先确认', it('delete_save').level === 'danger' && plan2.list.map(x => x.join('=')).join('｜'));
      $('[data-act=sy-open]').click(); await sleep(60); ok('打开就有结果', !inTop('[data-act=sy-go]').disabled && /编号 7，比主端的编号 5 新/.test(txt(top())) && $$('tbody tr', top()).map(txt).join('｜'));
      inTop('[data-act=sy-go]').click(); ok('处理中不能关', await w(() => /正在备份、同步并核对/.test(txt(top())))); closeDlg(); ok('还开着', DLG.length === 1);
      ok('同步好了', await w(() => /Kestrel 已经同步到主端.*进度编号 7/.test(txt(top()))) && JSON.stringify(calls('saves:sync').at(-1))); ok('关着就不说会自动同步', !/以后每次玩完/.test(txt(top())));
      ok('页面跟着变', await w(() => /两端现在一样/.test(ends()) && !$('[data-act=sy-open]')));
      inTop('[data-act=sy-undo]').click(); ok('换回同步前', await w(() => !DLG.length && /编号 5/.test(ends())) && calls('saves:unsync').at(-1).id);
      $('[data-act=sy-open]').click(); await w(() => !inTop('[data-act=sy-go]').disabled); __mock.play('headless', '6a0000000000000000000a01'); inTop('[data-act=sy-go]').click(); ok('刚变过就让用户重看', await w(() => /存档刚刚有变化/.test(txt(top())) && /编号 8/.test(txt(top())) && !inTop('[data-act=sy-go]').disabled)); inTop('[data-act=sy-go]').click(); await w(() => /已经同步/.test(txt(top()))); inTop('[data-act=dlg-x]').click(); await sleep(250);
      __mock.play('headless', '6a0000000000000000000a01'); await loadSaves(true); await w(() => /还是旧的进度/.test(ends()));
      $('[data-act=sv-del]').click(); ok('删除窗口', await w(() => /删除存档 Kestrel/.test(txt(top()))) && $$('.syd', top()).length === 2 && txt(top())); ok('只勾着正在看的', $$('input', top()).map(x => x.checked).join() === 'true,false'); ok('删最新的会提醒', /只剩编号 8 的旧进度/.test(txt(top())));
      $$('input', top())[1].click(); ok('两端都删就不提醒', await w(() => !/只剩编号/.test(txt(top())))); $$('input', top())[1].click(); await sleep(80); inTop('[data-act=sx-go]').click(); ok('删掉以后主端的还在', await w(() => !DLG.length && /回收站 ?1/.test(txt('.svl'))) && JSON.stringify(calls('saves:remove').at(-1)));
      $$('.toast .ta').at(-1).click(); ok('撤销删除', await w(() => /编号 9/.test(ends()) && !/回收站/.test(txt('.svl'))));
      $('[data-act=sv-del]').click(); await w(() => DLG.length); $$('input', top())[1].click(); await sleep(60); inTop('[data-act=sx-go]').click(); ok('两端都进回收站', await w(() => !DLG.length && /回收站 ?2/.test(txt('.svl'))));
      $('[data-act=sv-show][data-k=bin]').click(); await w(() => $$('.svl .sva').length >= 3); $$('.svl .sva').at(-2).click(); ok('回收站里的一份', await w(() => $('[data-act=bin-back]')) && txt('.svh')); ok('不能修改', !['sv-del', 'sv-bak', 'sv-fix', 'sv-ai'].some(a => $(`#scr-save [data-act=${a}]`)) && $$('#scr-save .svc>div').length === 10);
      $('[data-act=bin-back]').click(); ok('恢复', await w(() => /回收站 ?1/.test(txt('.svl')) && /Kestrel/.test(txt('.svh h2')) && $('[data-act=sv-del]'))); $$('.svl .sva').at(-1).click(); await w(() => $('[data-act=bin-drop]')); $('[data-act=bin-drop]').click(); ok('彻底删除先问', await w(() => /不能恢复/.test(txt(top())))); inTop('[data-act=dlg-ok]').click(); ok('彻底删除', await w(() => !DLG.length && !/回收站/.test(txt('.svl'))));
      ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    /* ?svtwin=new */
    svlate: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('launch'); await loadSaves(true, true); const K = '6a0000000000000000000a01';
      ok('会自动同步的不提醒', !$('.todo [data-key=sync]')); go('save'); await w(() => $('[data-key=ends]')); ok('列表不说不是最新', !/不是最新/.test(txt('.svl')) && txt('[data-key=ends]'));
      go('launch'); await canLaunch(); $('[data-act=launch-all]').click(); ok('先同步再启动', await w(() => calls('launch').length > 0) && !DLG.length); const c0 = __calls.map(x => x[0]); ok('顺序对', c0.indexOf('saves:auto') < c0.indexOf('launch') && __mock.saves.headless.find(x => x.id === K).no === 7); ok('写进日志', LOGS.some(l => /已自动把存档 Kestrel 同步到 Fika 端/.test(l.m)));
      await w(() => !LN.running, 12000); await control('all', 'stop'); await sleep(1200); __mock.play('headless', K); go('fika'); await w(() => $('[data-act=fk-off]')); $('[data-act=fk-off]').click();
      ok('打开前先同步好', await w(() => /Kestrel主端也是编号 8，清掉以后接着玩/.test(txt(top()))) && txt(top())); ok('别人的可以勾上', $$('input', top()).map(x => x.checked).join() === 'false' && /Marlow主端还没有，Fika 端是编号 2。勾上就先带过去/.test(txt(top()))); ok('不勾就不同步', txt(inTop('[data-act=fo-go]')).includes('不再使用') && !/^同步并/.test(inTop('[data-act=fo-go]').innerText.trim()));
      $$('input', top())[0].click(); await sleep(80); inTop('[data-act=fo-go]').click(); ok('同步以后才清除', await w(() => !DLG.length && !hasFika())); const c = __calls.map(x => x[0]); ok('先同步再保存设置', c.lastIndexOf('saves:sync') < c.lastIndexOf('save_app_config') && c.filter(x => x === 'saves:sync').length === 1);
      go('save'); ok('主端接着玩', await w(() => /Kestrel/.test(txt('.svh h2')) && !$('[data-key=ends] .wn') && $$('.svl .sva').length >= 2) && txt('.svl')); ok('不再有 Fika 端', !/正在用的 Fika/.test(txt('#scr-save')));
      ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    /* ?svtwin=fork */
    svfork: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('launch'); await loadSaves(true, true); await __mock.tick(); await pollProcs(); ok('弹出提醒', await w(() => $$('.toast').some(x => /Kestrel 在两端都单独玩过，要选一份接着玩/.test(txt(x))))); ok('启动页提醒', await w(() => /Kestrel 在两端都单独玩过.*选一份/.test(txt('.todo [data-key=sync]'))) && txt('.todo [data-key=sync]'));
      $$('.toast .ta').at(-1).click(); ok('从提醒直接打开', await w(() => U.page === 'save' && /选一份接着玩/.test(txt(top())))); closeDlg(); await sleep(250); ok('要选一份', await w(() => /要选一份/.test(txt('.svl')) && /两边都单独玩过，进度没法合并。选一份接着玩，以后继续自动同步/.test(txt('.syf.wn'))));
      go('launch'); await canLaunch(); $('[data-act=launch-all]').click(); ok('启动前先问', await w(() => /先选一份存档再启动/.test(txt(top()))) && txt(top())); inTop('[data-act=dlg-x]').click(); await w(() => !LN.running); await sleep(250); ok('取消就不启动', !calls('launch').length);
      $('[data-act=launch-all]').click(); await w(() => DLG.length); inTop('[data-v=go]').click(); ok('接着打开选一份', await w(() => $$('[data-change=sy-pick]', top()).length === 3)); ok('不替用户选', !$$('[data-change=sy-pick]', top()).some(x => x.checked) && inTop('[data-act=sy-go]').disabled && txt(top())); ok('标出进度更多的', /进度更多/.test(txt($$('.pk', top())[0])));
      $$('[data-change=sy-pick]', top())[1].click(); ok('选了才能继续', await w(() => !inTop('[data-act=sy-go]').disabled)); inTop('[data-act=sy-go]').click(); ok('保留主端的', await w(() => /已经同步到 Fika 端.*以后每次玩完会自动同步.*回收站/.test(txt(top()))) && JSON.stringify(calls('saves:sync').at(-1))); ok('还没有启动', !calls('launch').length); inTop('[data-v=next]').click(); ok('继续启动', await w(() => calls('launch').length > 0) && !DLG.length); await w(() => !LN.running, 12000); await control('all', 'stop'); await sleep(1200);
      go('save'); ok('另一份在回收站', await w(() => /回收站 ?1/.test(txt('.svl')) && /两端一样/.test(txt('[data-key=ends]')))); $('[data-act=sv-show][data-k=bin]').click(); await sleep(150); $$('.svl .sva').at(-1).click(); await w(() => $('[data-act=bin-back]')); ok('写着怎么来的', /被另一份进度替换/.test(txt('.svh')) && txt('.svh'));
      $('[data-act=bin-back]').click(); ok('恢复前先问', await w(() => /换掉 Fika 端现在的/.test(txt(top()))) && txt(top())); inTop('[data-act=dlg-ok]').click(); ok('换成这份', await w(() => !DLG.length && calls('saves:restore').at(-1).overwrite === true)); ok('恢复以后自动同步先停', await w(() => /你恢复或修改过一端的存档，自动同步先停了/.test(txt('[data-key=ends]'))) && txt('[data-key=ends]'));
      ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    /* ?svtwin=fork */
    svapart: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('save'); await w(() => $('[data-act=sy-open]')); $('[data-act=sy-open]').click(); await w(() => DLG.length); $$('[data-change=sy-pick]', top())[2].click(); ok('各玩各的不用检查', await w(() => !inTop('[data-act=sy-go]').disabled && /各玩各的/.test(txt(inTop('[data-act=sy-go]'))) && /两端的存档都不改动/.test(txt(top()))) && txt(top()));
      const n = calls('saves:compare').length; inTop('[data-act=sy-go]').click(); ok('关掉自动同步', await w(() => !DLG.length && /自动同步关着，两端各玩各的/.test(txt('[data-key=ends]'))) && txt('[data-key=ends]')); ok('没有动存档', !calls('saves:sync').length && calls('saves:compare').length === n && calls('saves:follow').at(-1).on === false); ok('列表不再催', !/要选一份/.test(txt('.svl')));
      $('[data-act=sy-open]').click(); ok('关着的不说会继续同步', await w(() => /另一份放进回收站，自动同步仍然关着/.test(txt(top()))) && !/以后继续自动同步/.test(txt(top()))); $$('[data-change=sy-pick]', top())[0].click(); await w(() => !inTop('[data-act=sy-go]').disabled); closeDlg(); await sleep(250);
      go('launch'); await canLaunch(); ok('启动页不再提醒', !$('.todo [data-key=sync]')); await sleep(300); $('[data-act=launch-all]').click(); ok('启动前也不问', await w(() => calls('launch').length > 0) && !DLG.length); await w(() => !LN.running, 12000); await control('all', 'stop'); await sleep(1200);
      go('save'); await w(() => $('[data-act=sy-auto]')); $('[data-act=sy-auto]').click(); ok('重新打开又要选', await w(() => /要选一份/.test(txt('.svl')) && $('.syf.wn')));
      ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    /* ?svlack&svoff=user */
    svfoff: suite(async ok => {
      await w(() => D.state && D.unified.length); await loadSaves(true, true); go('fika'); await w(() => $('[data-act=fk-off]')); $('[data-act=fk-off]').click(); ok('能勾上先带过去', await w(() => /Kestrel主端还没有，Fika 端是编号 7。勾上就先带过去/.test(txt(top()))) && txt(top())); ok('Headless 的不列', !/Headless/.test(txt(top()).replace(/.*Fika 端的存档/, '')));
      $$('input', top())[0].click(); ok('按钮跟着变', await w(() => /同步并不再使用/.test(inTop('[data-act=fo-go]').innerText))); inTop('[data-act=fo-go]').click(); ok('有要决定的就停下', await w(() => /没有同步，Fika 端还留着.*Kestrel 有要先决定的事/.test(txt(top()))) && hasFika()); inTop('[data-act=fo-fix]').click(); await w(() => inTop('[data-change=sy-how]')); set(inTop('[data-change=sy-how]'), 'out'); await w(() => !inTop('[data-act=sy-go]').disabled); inTop('[data-act=sy-go]').click(); ok('处理好', await w(() => /已经同步到主端/.test(txt(top())))); closeDlg(); await sleep(250);
      $('[data-act=fk-off]').click(); ok('再来就是已经同步的', await w(() => /Kestrel主端也是编号 7，清掉以后接着玩/.test(txt(top()))) && $$('input', top()).length === 1); inTop('[data-act=fo-go]').click(); ok('清掉', await w(() => !DLG.length && !hasFika())); ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?svlack&svsame&svdup */
    svneeds: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('save'); ok('同名的写上尾号', await w(() => /尾号 0a01/.test(txt('.svl')) && /尾号 90f4/.test(txt('.svl')))); ok('提醒登录名相同', await w(() => /还有一个登录名相同的存档/.test(txt('[data-key=dup]'))) && txt('[data-key=dup]'));
      await __mock.tick(); await pollProcs(); await loadSaves(true); ok('自动同步停下来', await w(() => /主端没有装 .*Content ?Backport，存档里有它的内容。决定怎么处理，以后都会照着自动同步/.test(txt('.syf.wn'))) && txt('.syf')); ok('列表也写着', /没能同步/.test(txt('.svl'))); ok('没有写过去', !__mock.saves.main.some(x => x.id.endsWith('0a01')));
      $('[data-act=sy-open]').click(); ok('缺模组和同名都要先决定', await w(() => /主端没有安装的模组留下的内容/.test(txt(top())) && /主端已经有一个同名存档/.test(txt(top()))) && inTop('[data-act=sy-go]').disabled && txt(top()));
      set(inTop('[data-change=sy-how]'), 'keep'); ok('去装模组就先不同步', await w(() => /装好模组以后再来同步/.test(txt(top()))) && inTop('[data-act=sy-go]').disabled); set(inTop('[data-change=sy-how]'), 'out'); await sleep(80); ok('还差一个', inTop('[data-act=sy-go]').disabled); set(inTop('[data-change=sy-same]'), 'ren'); ok('都选好才能同步', await w(() => !inTop('[data-act=sy-go]').disabled));
      inTop('[data-act=sy-go]').click(); ok('同步', await w(() => /已经同步到主端.*以后每次玩完会自动同步.*移出了 14 件.*主端原来同名的那份（9 局）还在，它的登录名改成了 .*-2/.test(txt(top()))) && JSON.stringify(calls('saves:sync').at(-1))); closeDlg(); await sleep(250); __mock.play('headless', '6a0000000000000000000a01'); await __mock.tick(); await loadSaves(true); ok('以后照着做', await w(() => /编号 8.*编号 8.*两端一样/.test(txt('[data-key=ends]')))); ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?nofika&svpast=new */
    svpast: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('save');
      if (/svpast=old/.test(location.search)) { await w(() => $('.svh')); await sleep(300); ok('更旧的不用提', !$('[data-key=ends]') && !/以前/.test(txt('#scr-save')) && $$('.svl .sva').length === 1); return; }
      if (/svpast=only/.test(location.search)) {
        ok('主端没有时说明会自动同步', await w(() => /没在用的存档 ?2/.test(txt('.svl'))) && txt('#scr-save .view')); await __mock.tick(); await loadSaves(true); ok('自己的过来了', await w(() => $$('.svl .sva').length === 1 && /Kestrel/.test(txt('.svh h2')))); ok('别人的没有动', __mock.saves.main.length === 1);
        $('[data-act=sv-show][data-k=idle]').click(); await sleep(150); $$('.svl .sva').at(-1).click(); ok('别人的说清楚', await w(() => /可能是朋友的。想接着玩，先同步过去/.test(txt('[data-key=about]'))) && txt('[data-key=about]')); $('[data-key=about] [data-act=sv-in]').click(); await w(() => !inTop('[data-act=sy-go]').disabled); inTop('[data-act=sy-go]').click(); ok('同步到主端', await w(() => /已经同步到主端/.test(txt(top())))); ok('以前的 Fika 端不说会接着自动同步', !/以后每次玩完/.test(txt(top()))); return;
      }
      ok('认得以前的 Fika 端', await w(() => /主端和以前的 Fika 端.*Fika 端已经不用了，最新的进度在那边。马上自动同步到主端/.test(txt('[data-key=ends]'))) && txt('[data-key=ends]')); ok('没有开关', !$('[data-act=sy-auto]'));
      $$('[data-change=sy-end]')[1].click(); ok('以前的只能查看', await w(() => /27 级/.test(txt('.svh'))) && !['sv-del', 'sv-bak', 'sv-fix', 'sv-restore', 'sv-ai'].some(a => $(`#scr-save [data-act=${a}]`))); $$('[data-change=sy-end]')[0].click(); await w(() => /24 级/.test(txt('.svh')));
      await __mock.tick(); await pollProcs(); ok('自动同步到主端', await w(() => /27 级/.test(txt('.svh')) && !$('[data-key=ends]'))); ok('接着玩', $('[data-act=sv-del]')); ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?svtwin=new&svguess */
    svguess: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('launch'); await loadSaves(true, true); await canLaunch();
      ok('启动页提醒', await w(() => /Kestrel 没能自动同步.*看不出哪边是接着哪边玩的/.test(txt('.todo [data-key=sync]'))) && txt('.todo [data-key=sync]')); $('[data-act=launch-all]').click(); ok('马上有反应', await w(() => LN.running && !DLG.length && /正在启动/.test(txt('[data-act=launch-all]')), 400)); ok('不替用户决定', await w(() => /先选一份存档再启动.*进度更多（143 局.*看不出哪边是接着哪边玩的/.test(txt(top()))) && txt(top()));
      inTop('[data-v=go]').click(); ok('打开窗口核对', await w(() => /选一份接着玩/.test(txt(top())) && /按对局数和经验推断的/.test(txt(top()))) && !calls('saves:sync').length && !calls('launch').length); closeDlg(); ok('关掉就停下', await w(() => !LN.running) && !calls('launch').length); await sleep(250);
      $('[data-act=launch-all]').click(); await w(() => DLG.length); inTop('[data-v=skip]').click(); ok('直接启动', await w(() => calls('launch').length > 0)); await w(() => !LN.running, 12000); await control('all', 'stop'); await sleep(1200); const n = calls('launch').length; $('[data-act=launch-all]').click(); ok('选过直接启动的不再问', await w(() => calls('launch').length > n) && !DLG.length); await w(() => !LN.running, 12000);
      ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?svtwin=old&svlack&svslow=400&svoff=user */
    svback: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('save'); await w(() => $('[data-act=sy-open]')); $('[data-act=sy-open]').click(); await sleep(60); ok('还在比较', inTop('[data-act=sy-go]').disabled); closeDlg(); await sleep(250);
      await w(() => SV.pre['6a0000000000000000000a01'], 9000); $('[data-act=sy-open]').click(); await sleep(80); ok('关掉再开不会一直转圈', !SY.wait && /主端没有安装的模组留下的内容/.test(txt(top())));
      set(inTop('[data-change=sy-how]'), 'keep'); closeDlg(); await sleep(250); __mock.modOn('6a0000000000000000000a01'); $('[data-act=sy-open]').click(); ok('装好模组回来就能同步', await w(() => !/没有安装的模组/.test(txt(top())) && !inTop('[data-act=sy-go]').disabled)); closeDlg(); await sleep(250);
      __mock.lateCompare(250); $('[data-act=sy-open]').click(); await w(() => !inTop('[data-act=sy-go]').disabled); inTop('[data-act=sy-go]').click(); await sleep(400); ok('同步时晚回来的比较不影响窗口', SY.st === 'run' && !SY.err); ok('照常同步完', await w(() => SY.st === 'done' && !SY.err && inTop('[data-act=sy-undo]'))); inTop('[data-act=sy-undo]').click(); await w(() => !DLG.length); await sleep(250);
      __mock.modOff('6a0000000000000000000a01'); await loadSaves(true, true); $('[data-act=sv-del]').click(); await w(() => DLG.length); inTop('[data-act=sx-go]').click(); await w(() => !DLG.length && SV.bin.length === 1);
      go('fika'); await w(() => $('[data-act=fk-off]')); $('[data-act=fk-off]').click(); await w(() => DLG.length); $$('input', top()).filter(x => x.checked).forEach(x => x.click()); await sleep(60); inTop('[data-act=fo-go]').click(); await w(() => !DLG.length && !hasFika());
      go('save'); await w(() => SV.st === 'ok' && $$('.svl .sva').length && $('[data-act=sv-show][data-k=bin]')); $('[data-act=sv-show][data-k=bin]').click(); await sleep(150); $$('.svl .sva').at(-1).click(); await w(() => $('[data-act=bin-back]')); ok('恢复到主端', /恢复到主端/.test(txt('[data-act=bin-back]'))); $('[data-act=bin-back]').click();
      await w(() => DLG.length); if (/换掉主端现在的/.test(txt(top()))) { inTop('[data-act=dlg-ok]').click(); await w(() => /没有安装/.test(txt(top()))); } ok('缺模组先说清楚', /主端没有安装存档里用到的模组.*会读不出整个存档/.test(txt(top())) && txt(top())); inTop('[data-act=dlg-ok]').click(); ok('移出以后恢复，完整的还留着', await w(() => !DLG.length && SV.bin.some(x => x.why === 'del')) && calls('saves:restore').at(-1).out?.length === 1);
      ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    /* ?nofika&svpast=only&svkept（加 &svolder 是别处还有更新的进度） */
    svkept: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', 'idle'); SV.show = { idle: true }; go('save'); await w(() => $('.svh'));
      if (/svolder/.test(location.search)) { ok('说明不是最新的', /原来的主端目录里还有更新的进度/.test(txt('[data-key=about]')) && !$('[data-key=about] .btn') && txt('[data-key=about]')); go('launch'); ok('不推荐同步旧的', !syLag().length && !$('.todo [data-key=sync]')); return; }
      $('[data-act=sv-del]').click(); await w(() => DLG.length); const row = () => $$('.syd', top()).length; SX.on.past = false; rerender('savedlg'); await sleep(80); ok('取消勾选以后那一行还在', row() === 1 && inTop('[data-act=sx-go]').disabled); closeDlg(); await sleep(250);
      const s = await AIT.get('sync_save').plan({ save: 'Kestrel' }); ok('AI 能从以前的 Fika 端同步', s.from === 'past' && s.to === 'main' && s.list.map(x => x.join('=')).join('｜')); ok('自己的会自动同步，也不提醒别人的', !syLag().length && svLink(SV.list.find(x => x.summary.nickname === 'Kestrel')).auto === 'go');
      ok('副本可以删，不能改', $('[data-act=sv-del]') && !$('[data-act=sv-bak]')); $('[data-act=sv-del]').click(); ok('写明是副本', await w(() => /管理器留的副本/.test(txt(top()))) && txt(top())); inTop('[data-act=sx-go]').click(); ok('删掉', await w(() => !DLG.length && SV.bin.length === 1) && JSON.stringify(calls('saves:remove').at(-1)));
      $$('.toast .ta').at(-1).click(); ok('能撤销', await w(() => !SV.bin.length)); ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    /* ?svsplit（加 &nofika&svpast=only&svkept 是只剩以前的 Fika 端） */
    svsplit: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', 'idle'); SV.show = { idle: true }; go('save'); await w(() => $('.svh')); await __mock.tick(); await loadSaves(true, true);
      ok('不自动放过去', !calls('saves:sync').length && SV.list.filter(x => x.summary?.nickname === 'Kestrel').length === 1);
      const where = hasFika() ? '[data-key=ends]' : '[data-key=about]'; ok('说清楚两份在哪', await w(() => /以前的主端目录里还有它单独玩过的进度|原来的主端目录里还有它单独玩过的进度/.test(txt(where)) && /从旧版带过来/.test(txt(where))) && txt(where)); ok('不催', !syLag().length);
      const a = await AIT.get('sync_save').plan({ save: 'Kestrel' }).catch(e => e.message); ok('AI 先问用哪一份', /先问用户用哪一份/.test(a) && a);
      $(`${where} .btn`).click(); await w(() => DLG.length && !inTop('[data-act=sy-go]').disabled); inTop('[data-act=sy-go]').click(); ok('选这一份就同步过去', await w(() => /已经同步到主端|以后接着/.test(txt(top()))) && txt(top())); closeDlg(); ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    /* ?svlack */
    svone: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('launch'); await loadSaves(true, true); await canLaunch(); $('[data-act=launch-all]').click(); ok('不拦启动', await w(() => calls('launch').length > 0) && !DLG.length);
      ok('只提醒一下', await w(() => $$('.toast').some(x => /Kestrel 没有自动同步，要先处理一下/.test(txt(x)))) && $$('.toast').map(txt).join('｜')); ok('启动页说的是哪一端', await w(() => /Kestrel 没能自动同步.*主端没有装 .*存档里有它的内容/.test(txt('.todo [data-key=sync]'))) && !/还没有存档/.test(txt('.todo')) && txt('.todo [data-key=sync]'));
      const r = await AIT.get('check_game').run({}); ok('AI 检查时说清楚', r.list.some(x => /^Kestrel 没能自动同步。主端没有装/.test(x)) && !r.list.some(x => /没能自动同步，但还开着/.test(x)) && r.list.join('｜'));
      await w(() => !LN.running, 12000); await control('all', 'stop'); await sleep(1200); ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    /* ?svfar&svmine */
    svfar: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('launch'); await loadSaves(true, true); await __mock.tick(); await loadSaves(true, true); ok('启动页提醒', await w(() => /Marlow 没能自动同步.*Fika 端有一个同名存档/.test(txt('.todo [data-key=sync]'))) && txt('.todo [data-key=sync]')); await canLaunch();
      $('[data-act=launch-all]').click(); ok('启动前说清楚', await w(() => /Fika 端还没有这个存档，Marlow 的进度在主端（编号 2）.*直接启动的话，这次用不了它/.test(txt(top()))) && txt(top())); inTop('[data-v=go]').click(); await w(() => inTop('[data-change=sy-same]')); set(inTop('[data-change=sy-same]'), 'ren'); await w(() => !inTop('[data-act=sy-go]').disabled); inTop('[data-act=sy-go]').click(); ok('处理好', await w(() => /Marlow 已经同步到 Fika 端/.test(txt(top()))) && txt(top()));
      inTop('[data-v=next]').click(); ok('接着启动', await w(() => calls('launch').length > 0) && !DLG.length); await w(() => !LN.running, 12000); await control('all', 'stop'); await sleep(1200); ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    /* ?nofika&svpast=new&svguess&svlack&svkept */
    svleave: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('save'); await w(() => $('[data-act=sy-open]')); $('[data-act=sy-open]').click(); await w(() => DLG.length); const pick = end => $(`[data-change=sy-pick][data-v=${end}]`, top()).click();
      pick('past'); ok('要以前那份时检查缺什么', await w(() => /主端没有安装的模组留下的内容/.test(txt(top()))) && inTop('[data-act=sy-go]').disabled); pick('main'); ok('不要它就不用检查', await w(() => !inTop('[data-act=sy-go]').disabled && !/没有安装的模组/.test(txt(top())) && /不再提醒以前的 Fika 端那份，它会放进回收站/.test(txt(top()))) && txt(top()));
      inTop('[data-act=sy-go]').click(); ok('以后接着主端的玩', await w(() => !DLG.length && !$('[data-key=ends]') && $$('.toast').some(x => /以后接着主端的 Kestrel 玩/.test(txt(x))))); ok('副本在回收站', await w(() => /回收站 ?1/.test(txt('.svl')))); ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    /* ?svtwin=old&svoff=back */
    svkeep: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('save'); const ends = () => txt('[data-key=ends]'); await w(() => $('[data-act=sy-auto]'));
      ok('说清楚为什么停', /你恢复或修改过一端的存档，自动同步先停了.*选一份/.test(ends()) && ends()); $('[data-act=sy-auto]').click(); ok('打开前先选', await w(() => /你恢复或修改过一端的存档，两端不一样了/.test(txt(top())) && $$('[data-change=sy-pick]', top()).length === 3) && txt(top())); ok('还没有打开', !calls('saves:follow').length && $('[data-act=sy-auto]').getAttribute('aria-checked') === 'false');
      $$('[data-change=sy-pick]', top())[0].click(); await w(() => !inTop('[data-act=sy-go]').disabled); inTop('[data-act=sy-go]').click(); ok('选好就接着自动同步', await w(() => /已经同步到主端.*以后每次玩完会自动同步.*回收站/.test(txt(top())))); closeDlg(); ok('开关打开了', await w(() => /两端一样/.test(ends()) && $('[data-act=sy-auto]').getAttribute('aria-checked') === 'true')); ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?svleft&svlack */
    svempty: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('launch'); const s = await loadSaves(true, true) || SV.list.find(x => x.role === 'idle'); await saves('follow', { id: s.id, on: true }); await saves('follow', { id: s.id, on: false }); await loadSaves(true, true); ok('选过不同步的不再催', await w(() => !syLag().length && !$('.todo [data-key=sync]'))); ok('没有错误', !LOGS.some(l => l.c === 'err'));
      __mock.setOld(true); await pollProcs(); go('save'); await w(() => $('.svl .nav') || true); SV.show = { idle: true }; SV.cur = svKey(s); rerender('save'); await w(() => $('[data-act=sv-del]')); $('[data-act=sv-del]').click(); ok('另一端的旧服务端开着也拦着', await w(() => /先停止服务端/.test(txt(top())) && inTop('[data-act=sx-go]').disabled)); inTop('[data-act=sv-stop]').click(); ok('停下以后马上能删', await w(() => !/先停止服务端/.test(txt(top())) && !inTop('[data-act=sx-go]').disabled, 2000)); closeDlg();
    }),
    /* ?svlack */
    svnever: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('save'); await __mock.tick(); await loadSaves(true); const ends = () => txt('[data-key=ends]'); await w(() => $('[data-act=sy-open]')); ok('主端还没有时也有开关', $('[data-act=sy-auto]').getAttribute('aria-checked') === 'true' && /还没有这个存档/.test(ends()));
      $('[data-act=sy-open]').click(); await w(() => inTop('[data-act=sy-never]')); inTop('[data-act=sy-never]').click(); ok('以后不同步它', await w(() => !DLG.length && /自动同步关着，主端还没有这个存档/.test(ends())) && calls('saves:follow').at(-1).on === false && ends()); ok('不再提醒', !syLag().length && !/没能同步/.test(txt('.svl')));
      $('[data-act=sy-open]').click(); await w(() => DLG.length); ok('关着就没有这个按钮', !inTop('[data-act=sy-never]')); closeDlg(); await sleep(250); $('[data-act=sy-auto]').click(); ok('再打开又会问', await w(() => /主端没有装/.test(ends()) && syLag().length === 1)); ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?svtwin=old&svoff=user */
    svstale: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('save'); await w(() => $('[data-act=sy-open]')); const K = '6a0000000000000000000a01'; await w(() => SV.pre[K]);
      __mock.play('headless', K); $('[data-act=sy-open]').click(); ok('打开就是最新的', await w(() => /编号 8，比主端的编号 5 新/.test(txt(top())) && !inTop('[data-act=sy-go]').disabled) && !SY.err && txt(top())); closeDlg(); await sleep(250);
      __mock.play('headless', K); const a = loadSaves(true, true); loadSaves(true, true); await a; ok('撞在一起也读得到最新的', SV.st === 'ok' && SV.list.find(x => x.id === K && x.end === 'headless').no === 9); ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?svtwin=same */
    svlive: suite(async ok => {
      await w(() => D.state && D.unified.length); __mock.setRunning(true); await pollProcs(); go('fika'); await w(() => $('[data-act=fk-off]')); $('[data-act=fk-off]').click(); $('[data-act=fk-off]').click(); ok('只打开一个窗口', await w(() => DLG.length) && await sleep(300) === undefined && DLG.length === 1);
      ok('先停下 Fika 端的程序', /先停止 Fika 端的程序.*认不出它们，也停不掉了/.test(txt(top())) && inTop('[data-act=fo-go]').disabled && txt(top())); inTop('[data-act=sv-stop]').click(); ok('停下以后就能清', await w(() => !inTop('[data-act=fo-go]').disabled && !/先停止/.test(txt(top())))); closeDlg(); await sleep(250);
      __mock.setRunning(true); await pollProcs(); const n = calls('save_app_config').length; let r = saveConfig({ headlessPath: 'E:\\Other' }, ''); ok('换目录前也先问', await w(() => /先停止 Fika 端的程序/.test(txt(top()))) && txt(top())); closeDlg(); ok('取消就不换', await r === false && calls('save_app_config').length === n); await sleep(250);
      r = saveConfig({ headlessPath: 'E:\\Other' }, ''); await w(() => DLG.length); inTop('[data-act=dlg-ok]').click(); ok('停下以后再换', await r === true && !fkLive());
      go('set'); await w(() => $('#set-dir [data-act=fk-off]')); $('#set-dir [data-act=fk-off]').click(); ok('设置页的「清除」也能用', await w(() => /不再使用 Fika 端/.test(txt(top())))); inTop('[data-act=fo-go]').click(); ok('清掉了', await w(() => !DLG.length && !hasFika())); ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    /* ?svtwin=old */
    svcancel: suite(async ok => {
      await w(() => D.state && D.unified.length); go('launch'); await loadSaves(true, true); await canLaunch(); window.__lag = 300; $('[data-act=launch-all]').click(); await w(() => LN.running); await sleep(120); $('[data-act=launch-cancel]').click(); await w(() => !LN.running && $('[data-act=launch-all]') && !$('[data-act=launch-all]').disabled); $('[data-act=launch-all]').click(); await sleep(60); window.__lag = 0;
      ok('状态归后来这一次', await sleep(500) === undefined && LN.running && !!$('[data-act=launch-cancel]')); ok('接着启动', await w(() => calls('launch').length > 0, 8000)); await w(() => !LN.running, 12000); ok('服务端只启动一次', calls('launch').filter(x => x.target === 'server').length === 1 && JSON.stringify(calls('launch'))); await control('all', 'stop'); ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    /* ?svtwin=same */
    svalso: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('save'); const K = '6a0000000000000000000a01'; await w(() => /两端一样/.test(txt('[data-key=ends]'))); const both = () => { for (const e of ['main', 'headless']) __mock.play(e, K); }; both(); await loadSaves(true);
      $('[data-act=sv-restore]').click(); ok('恢复前说明另一端也会换', await w(() => /主端的也会换成一样的，换下来的放进回收站/.test(txt(top()))) && txt(top())); inTop('[data-act=dlg-ok]').click(); ok('两端一起换', await w(() => $$('.toast').some(x => /已恢复 Kestrel，主端也换成了一样的/.test(txt(x)))) && await w(() => /编号 7.*编号 7.*两端一样/.test(txt('[data-key=ends]'))) && txt('[data-key=ends]'));
      both(); both(); await loadSaves(true); __mock.behind = true; $('[data-act=sv-restore]').click(); await w(() => DLG.length); inTop('[data-act=dlg-ok]').click(); ok('跟不上时说清楚', await w(() => $$('.toast').some(x => /已恢复 Kestrel，但主端没能跟着换/.test(txt(x))))); ok('自动同步先停', await w(() => /你恢复或修改过一端的存档，自动同步先停了/.test(txt('[data-key=ends]'))) && txt('[data-key=ends]'));
      $('[data-act=sy-open]').click(); await w(() => DLG.length); $$('[data-change=sy-pick]', top())[0].click(); await w(() => !inTop('[data-act=sy-go]').disabled); inTop('[data-act=sy-go]').click(); await w(() => /已经同步/.test(txt(top()))); closeDlg(); await sleep(250); both(); both(); await loadSaves(true); await w(() => /两端一样/.test(txt('[data-key=ends]')));
      __mock.behind = 'same'; $('[data-act=sv-restore]').click(); await w(() => DLG.length); inTop('[data-act=dlg-ok]').click(); ok('进度没变时不说有问题', await w(() => $$('.toast').some(x => /已恢复 Kestrel，主端没有跟着改，两端的进度还是一样的/.test(txt(x))))); await w(() => !SV.act); __mock.behind = false;
      __mock.setRunning(true); await pollProcs(); let no = ''; try { await AIT.get('restore_profile_backup').plan({ end: 'fika', id: 'x' }); } catch (e) { no = e.message; } ok('服务端开着时 AI 也不恢复', /先停止服务端/.test(no) && no);
      go('set'); await sleep(200); const n = calls('restore_profile_backup').length; $('[data-act=bak-list][data-p=headless], [data-act=bak-open][data-p=headless]')?.click(); if (await w(() => inTop('[data-act=bak-restore]'), 3000)) { inTop('[data-act=bak-restore]').click(); ok('设置里也先提醒', await w(() => $$('.toast').some(x => /先停止服务端，再恢复档案/.test(txt(x)))) && calls('restore_profile_backup').length === n); closeDlg(); } else ok('设置里也先提醒', false);
      __mock.setRunning(false); await pollProcs(); ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    /* ?svshared */
    svshared: suite(async ok => {
      await w(() => D.state && D.unified.length); go('save'); await w(() => $('[data-act=sv-del]')); $('[data-act=sv-del]').click(); ok('写明两端一起删', await w(() => /主端和 Fika 端共用/.test(txt(top()))) && txt(top())); closeDlg(); await sleep(250); ok('没有同步', !$('[data-key=ends]'));
    }),
    /* ?svtwin=bad&svfail */
    svbad: suite(async ok => {
      await w(() => D.state && D.unified.length); store.set('spt-mm.savesShown', ''); SV.show = {}; go('save'); ok('说明读不出来', await w(() => /主端这一份读不出来，可以用 Fika 端的替换它/.test(txt('.syf'))) && txt('[data-key=ends]')); $('[data-act=sy-open]').click(); await w(() => !inTop('[data-act=sy-go]').disabled); ok('读不出来的写横线', /—/.test(txt('.syt'))); inTop('[data-act=sy-go]').click();
      ok('没成时说清楚', await w(() => /没有同步.*已换回原来的存档/.test(txt(top()))) && !inTop('[data-act=sy-go]').disabled); closeDlg(); await sleep(250); $$('[data-change=sy-end]')[1].click(); ok('坏的也能看能删', await w(() => /这个存档读不出来/.test(txt('.svg2')) && $('[data-act=sv-del]')));
    }),
    /* ?svnone */
    svnone: suite(async ok => { await w(() => D.state && D.unified.length); go('save'); ok('空状态', await w(() => /还没有存档/.test(txt('#scr-save'))) && txt('#scr-save')); $('[data-act=sv-bring]').click(); ok('选旧版的文件夹', await w(() => BR.d && !BR.load && /还没有选文件夹/.test(txt(top()))) && txt(top())); closeDlg(); openSpt('saves'); ok('升级窗口', await w(() => /还没有存档/.test(txt(top())))); closeDlg(); }),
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
      const height = $('.rk').offsetHeight; $$('.who .wh')[1].click(); ok('切换存档', await w(() => txt('.rkn b') === 'Marlow' && $$('.bars button').length === 3) && $('.rk').offsetHeight === height && store.get('spt-mm.profile') === 'headless/6b02d3f18a4e7c9912ab30de');
      SV.show = { idle: true }; rerender('launch'); await w(() => $$('.who .wh').length === 3); ok('没在用的标出来', /没在用/.test(txt($$('.who .wh')[2]))); $$('.who .wh')[2].click(); ok('没打过的存档', await w(() => /还没有打过一局/.test(txt('.rke'))) && $('.sec [data-act=rec-open]').disabled);
      store.set('spt-mm.profile', ''); ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?rec=err */
    recordless: suite(async ok => {
      await ready(); go('launch'); ok('没有读到', await w(() => /没有读到存档/.test(txt('.rke'))) && LOGS.some(l => /读取存档失败/.test(l.m)));
      $('[data-act=rec-again]').click(); ok('重试时显示读取中', await w(() => /正在读取存档/.test(txt('.rke')), 1000)); ok('仍然失败', await w(() => /没有读到存档/.test(txt('.rke'))));
      REC.fix(); ok('恢复后自动出现', await w(() => $('.rkc'), 8000));
    }),
  };
  return Object.keys(T).join(' ');
})();
