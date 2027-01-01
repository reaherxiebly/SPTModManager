// 界面流程检查：在预览页的控制台执行
//   eval(await (await fetch('/__flow.js')).text()); await T.update()
// 返回每一项的结果，「!!」开头的是没通过。每个流程要用对应的地址重新打开页面后再跑：
//   T.update   /?dep=1&fail=1      批量更新、缺前置、更新失败
//   T.link     /                   关联、撤销、自动更新、版本不明
//   T.archive  /                   压缩包关联、安装确认
//   T.arcempty /?noarc=1           压缩包目录未设置：空状态与下载前引导选择
//   T.arcbad   /?badarc=1          压缩包目录失效：自动回退与不可读目录容错
//   T.settings /                   设置里的「模组更新」
//   T.running  /?running=1         程序正在运行
//   T.offline  /?offline=1         连不上 Forge
//   T.check    /?deplost=1&nolink=1  兼容性检查的表格放得下；装模组时有前置没装上
//   T.stop     /?auto=1            更新到一半停止
//   T.blind    /?blind=1           查不到前置时不自动更新，手动更新照常
//   T.bare     /?nofika=1&nolink=1 没有 Fika 端、什么都没关联
//   T.github   /?gh=1              GitHub 来源：需要确认、换文件、关联、从 GitHub 下载
//   T.clash    /?gh=1&clash=1      新版会覆盖其他模组的文件：自动更新不装，手动更新和 GitHub 下载先问
//   T.ghlimit  /?gh=1&limit=1      GitHub 限制查询时的提示（ghoff=1 是连不上 GitHub）
//   T.ver      /?spt5=1&oldpc=1&nolink=1  「版本」总览：提示、更新内容、不再提示、换一套、备份、安装页选到已有的文件夹
//   T.vfix     /?spt5=1&mix=1&vstep=400&nolink=1  补丁：直接更新两端、关掉不适配的模组、退回
//   T.vstop    /?nofika=1&vstep=700&nolink=1  补丁：取消、程序开着时、用下载好的包
//   T.vnet     /?upfail=net&nolink=1  下载失败
//   T.vlock    /?upfail=lock&nolink=1  换文件时失败，已经换回
//   T.vbad     /?upbad=1&nort=1&spt5=1&nolink=1  更新前没检查成、缺运行库
//   T.vbig     /?nofika=1&spt5=1  大版本：找替代、等安装器、带存档、换算、装模组、等到新版、换回原来那套
//   T.vman     /?spt5=1&nolink=1&modfail=101  大版本：用现成的游戏文件装、有模组装不上、两端一起换回
//   T.voff     /?spt5=1&offline=1&nolink=1  连不上 Forge 时也能更新
//   T.vnone    /?norel=1          读不到官方版本
//   T.vempty   /?empty=1          还没有 SPT
//   T.vsrv     /?srv=1&spt5=1     只当服务器
//   T.saves    /?svbad=1&spt5=1    存档：检查、对照新版、修复、换回、恢复备份、接 AI
//   T.svmove   /?nofika=1&spt5=1   升级后把旧存档带过来、换算后核对（先清掉 localStorage 里 spt-mm. 开头的）
//   T.svedge   /?svbroken=1&svfail=1&svbad=1  文件损坏、修复时核对不上
//   T.svnone   /?svnone=1          没有存档
//   T.svowner  /?svleft=1          分清谁的存档：Fika 端还没有存档，主端有没在用的
//   T.svremote /?remote=1          上次连的是别的电脑上的服务端（加 svtwin=fork 看从本机启动前仍会问）
//   T.svauto   /?svtwin=old        一份存档两处用：玩完自动同步、开关、正在玩、删掉的不放回来
//   T.svrest   /?svtwin=old&far=1&nolink=1  连着别的电脑上的服务端：不自动同步，启动前不问，改回这台电脑以后接着做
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
//   T.core     /?core=1&tags=1     核心组件强制不可改「核心」标签、防删除、被模组顶替提示与恢复原版
//   T.locimp   /?ai=1&locmore=1    按模组导入：译文、独立插件、替换本体、选错模组、认不出来；开关、卸载、撤销
//   T.locrun   /?running=1         程序正在运行时，带程序文件的汉化不能动
//   T.locnone  /?locnone=1         没有带设置界面的模组；添加汉化和安装记录两页
//   T.locai    /?ai=1&locfresh=1   AI 助手里的六个汉化工具：查看、查找、翻译、修改、安装、停用、卸载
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
//   T.pages    /?pagewait=1&nolink=1  模组网页：启动前后、就绪后能打开、停止后不能
//   T.pagesfar /?far=1&nolink=1    模组网页：连别的电脑时用那边的地址，断开后留着上次的
//   T.pagesno  /?pages=none&nolink=1  没有带网页的模组
//   T.guest    /?guest=1&nolink=1  自己玩又开服，有朋友连着：地址、停止前先问、退出游戏后
//   T.alone    /?running=1&nolink=1  没有朋友连着：停止不用问；没有 Fika 时不出现地址见 T.solo
//   T.solo     /?nofika=1&nolink=1  不用 Fika：不出现给朋友的地址
//   T.early    /?scan=900         刚打开就切到「模组」页，启动时的检查照常进行
//   T.many     /?plans=1&many=12  已安装列表的多选：全选、只处理一端、批量关闭和撤销、更新、卸载
//   T.manybad  /?swfail=SAIN      批量关闭时有一个没改成
//   T.plans    /?plans=1          方案：换过去、撤销、存成方案、改名、删除、全部关闭再恢复
//   T.plannone /?nofika=1         还没有方案、没有 Fika 端
//   T.planerr  /?planerr=1        方案文件损坏，重试
//   T.planrun  /?plans=1&running=1  程序正在运行时不能换方案、不能批量处理
//   T.deps     /?deplost=net      没装上的前置：详情里一直提示，重试失败、再重试成功
//   T.token    /?ghfail=limit     查询次数用完，填写访问令牌、写错、清除、撤销
//   T.tokenbad /?tok=bad          令牌失效
//   T.comps    /?ghfail=net       联机组件：两端的版本、只装需要的那一端、查不到最新版本
//   T.logs     /                  日志面板：搜索、看以前的日志、上报记录
//   T.epver    /?fikaver=4.1.4    「版本」页写明两端目录，版本不一样时提示
//   T.aimods   /?ai=1&plans=1&spt5=1&vstep=60&dep=1  AI 助手里的更新、关联、方案、战绩、SPT 更新和退回
//   T.ailang   /?ai=1&nofika=1&zhok=1  AI 助手里的语言库、汉化包、组件、以前的日志
//   T.airun    /?ai=1&plans=1&running=1  程序正在运行时，AI 不能更新、换方案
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
  /** 演示数据里已经确认来源的模组，列表里显示的是 Forge 上的名称 */
  const FULL = { SAIN: "SAIN 4.0 - Solarint's AI Modifications", MoreBots: 'MoreBots API' }, N = n => FULL[n] || n;
  const w = async (f, ms = 9000) => { const t = Date.now(); while (Date.now() - t < ms) { try { if (f()) return true; } catch { /* 还没出现 */ } await sleep(40); } return false; };
  /** 数据齐了，画面也重画完了。数据先到、画面晚一帧，电脑忙时会差得更久 */
  const shown = (f, ms) => w(() => f() && !frame, ms);
  const txt = s => (typeof s === 'string' ? $(s) : s)?.textContent.replace(/\s+/g, ' ').trim() || '';
  const set = (el, v) => { el.value = v; el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true })); };
  const calls = c => __calls.filter(x => x[0] === c).map(x => x[1]);
  // 命名窗口里某一行、它的输入框和内容
  const row = n => $$('.nmr').find(r => r.dataset.key.includes(n) || r.querySelector('.cu')?.textContent.includes(n)), inp = n => row(n)?.querySelector('.fld'), val = n => inp(n)?.value, arcs = async () => { MU.sub = 'arc'; go('mods'); rerender('mods'); await w(() => $$('[data-act=arc-row]').length === 9 && (!aiReady() || $('.head [data-act=nm-arc]'))); };
  const undo = () => $$('.toasts .ta').findLast(b => b.textContent === '撤销');
  /** 提示条在做完以后才出来 */
  const takeBack = async () => { await w(undo); undo().click(); };
  const top = () => topDlg()?.box, inTop = s => $(s, top());
  /** 能点「启动游戏」了：演示数据里打开程序会先自动更新一个模组，更新完才能启动 */
  const canLaunch = () => w(() => LOGS.some(l => /SAIN 已从/.test(l.m)) && !UP.run && !$('[data-act=launch-all]').disabled, 12000);
  const suite = fn => async () => { const out = []; const ok = (n, v) => out.push((v ? '' : '!! ') + n + (v && v !== true ? '：' + v : '')); try { await fn(ok); } catch (e) { out.push('!! 中断：' + e.stack.split('\n').slice(0, 3).join(' | ')); } return out.join('\n'); };
  const ready = async () => { await w(() => D.state && D.unified.length); go('mods'); await w(() => $('[data-act=mods-sub]')); await sleep(200); };
  const pickMod = async name => { const b = $$('.mods .tn').find(x => x.textContent === name); b.click(); await w(() => txt('.side h2') === name); };
  const locReady = async () => { await w(() => D.state && D.unified.length); go('lang'); await w(() => $('.lzt .tn')); await sleep(250); };
  const locRow = n => $$('.lzt tbody tr').find(r => $('.tn', r).textContent === N(n)), locCell = n => txt(locRow(n)?.children[3]);
  window.T = {
    /* ?dep&fail */
    update: suite(async ok => {
      await ready();
      ok('自动更新失败写日志', await w(() => LOGS.some(l => l.c === 'err' && /更新 SAIN .*失败/.test(l.m))));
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
    /* ?spt5&oldpc&nolink */
    ver: suite(async ok => {
      await w(() => D.state && D.unified.length && newerSpts().length > 1); await control('all', 'stop'); go('launch');
      const cur = () => txt($('#nav [aria-current]'));
      ok('启动页先提示补丁', await w(() => /SPT 可以更新到 4\.1\.7.*另外还有大版本 5\.0\.0/.test(txt('.todo [data-key=rel]'))) && txt('.todo [data-key=rel]')); ok('导航上写着新版本', txt('#navVerN') === '可更新' && /4\.1\.7/.test($('#navVerN').title) && $('#navVerN').title);
      ok('不会自己检查或安装', !['spt_upgrade_check', 'spt_update_check', 'spt_update_apply', 'prep_install_item', 'spt_auto_install'].some(c => calls(c).length));
      $('#nav [data-go=spt]').click(); ok('打开版本页', await w(() => U.page === 'spt' && VP.ov && SU.found && $$('.vst').length === 3) && $$('.vst').map(txt).join('｜')); ok('导航高亮的是版本', /版本/.test(cur()));
      ok('补丁在前，大版本在后', /4\.1\.7 补丁.*5\.0\.0 大版本/.test($$('.vnr').map(txt).join('｜')) && $$('.vnr').map(txt).join('｜'));
      $('[data-act=ver-note][data-v="5.0.0"]').click(); ok('更新内容', await w(() => /需要 EFT 1\.0\.1/.test(txt(top())) && /BepInEx 6/.test(txt(top())))); inTop('[data-act=ext]').click(); ok('打开发布页', await w(() => calls('open_external').some(x => /releases\/tag\/5\.0\.0$/.test(x.url))));
      inTop('[data-act=ver-mute]').click(); await w(() => !DLG.length); $('[data-act=ver-note][data-v="4.1.7"]').click(); await w(() => DLG.length); inTop('[data-act=ver-mute]').click(); await w(() => !DLG.length);
      go('launch'); ok('两个都不再提示', await w(() => !$('.todo [data-key=rel]')) && !txt('#navVerN')); go('set'); ok('设置里还能看', await w(() => /可以更新到 4\.1\.7 或 5\.0\.0/.test(txt('#set-env'))) && txt('#set-env .opt')); $('#set-env [data-act=ver-open]').click(); ok('设置里能打开', await w(() => U.page === 'spt'));
      $('.vv [data-act=go][data-go=setup]').click(); ok('另外装一套', await w(() => U.page === 'setup') && /版本/.test(cur()) && !/启动/.test(cur()) && '高亮：' + cur()); ok('安装页没有旧的版本栏', !$('.sgc'));
      ACT['su-way']({ dataset: { v: 'man' } }); await w(() => $('[data-k=dst]')); set($('input[data-k=dst]'), 'E:\\Games\\SPT'); ok('选到已有 SPT 的文件夹', await w(() => /这个文件夹里已经装了 SPT 4\.1\.5/.test(txt('#scr-setup .note'))) && txt('#scr-setup .note')); ok('这时不能安装', $('[data-act=su-auto][data-install="1"]').disabled && /换一个空文件夹/.test(txt('#scr-setup')));
      $('[data-act=su-has]').click(); ok('去更新', await w(() => U.page === 'spt' && !VP.see)); go('setup'); await w(() => $('input[data-k=dst]')); set($('input[data-k=dst]'), 'E:\\Games\\SPT-New'); ok('换成空文件夹就不提示', await w(() => !$('#scr-setup .note'))); $('#scr-setup [data-act=ver-open]').click(); ok('返回版本页', await w(() => U.page === 'spt'));
      $('[data-act=ver-back]').click(); ok('退回窗口', await w(() => /退回 SPT 4\.1\.3/.test(txt(top()))) && txt(top())); closeDlg(); await sleep(250);
      $('[data-act=ver-drop]').click(); ok('删除备份先问', await w(() => /删除这份备份/.test(txt(top())))); inTop('[data-act=dlg-ok]').click(); ok('删掉备份', await w(() => !$('[data-act=ver-drop]')) && calls('spt_update_drop').at(-1).id === 'b0');
      $('.vst [data-act=ver-switch][data-v="4.0.14"]').click(); ok('换一套先问', await w(() => /换成 SPT 4\.0\.14/.test(txt(top()))) && txt(top())); inTop('[data-act=dlg-ok]').click();
      ok('两端一起换', await w(() => D.state.mainPath === 'D:\\SPT-Backup' && !hasFika() && /4\.0\.14.*现在用的/.test(txt('.vst')))); ok('原来那套还在', await w(() => /E:\\Games\\SPT ?Fika 端/.test($$('.vst').map(txt).join('｜'))) && $$('.vst').map(txt).join('｜'));
      await w(() => !VP.busy && !$('.vst [data-act=ver-switch][data-v="4.1.5"]').disabled); $('.vst [data-act=ver-switch][data-v="4.1.5"]').click(); await w(() => DLG.length); inTop('[data-act=dlg-ok]').click(); ok('换回来，Fika 端也回来', await w(() => D.state.mainPath === 'E:\\Games\\SPT' && hasFika() && D.unified.length > 5));
      ok('没有错误', !LOGS.some(l => l.c === 'err') || '!! ' + LOGS.filter(l => l.c === 'err').map(l => l.m).join('；'));
    }),
    /* ?spt5&mix&vstep=400&nolink */
    vfix: suite(async ok => {
      const row = n => $$('.sgr').find(r => txt($('b', r)) === n);
      await w(() => D.state && D.unified.length && newerSpts().length > 1); await control('all', 'stop'); go('launch'); await w(() => $('.todo [data-key=rel]')); $('.todo [data-key=rel] [data-act=ver-open]').click();
      ok('直接到更新页', await w(() => /更新到 SPT 4\.1\.7/.test(txt('#scr-spt h1')))); ok('两端都列出', await w(() => /主端 ?E:\\Games\\SPT ?4\.1\.5 → 4\.1\.7.*Fika 端/.test(txt('.need')) && /游戏不用换/.test(txt('.need'))) && txt('.need'));
      ok('说明改过的设置', /你改过 1 个 SPT 设置文件.*bot\.json/.test(txt('.need'))); await w(() => $$('.sgr').length > 5); ok('不用全新安装', !/70 GB|空文件夹/.test(txt('#scr-spt')));
      ok('不适配的排最前', txt(row('Raid Timer')) === txt($$('.sgr')[0]) && /只适配 SPT 4\.0\.x/.test(txt(row('Raid Timer')))); ok('照常用的不用选', !$('select', row('MoreBots'))); ok('默认都先留着', $('select', row('Raid Timer')).value === 'keep' && $('select', row('Looting Bots')).value === 'keep' && !$('[data-act=ver-mods]'));
      set($('select', row('Raid Timer')), 'off'); ok('选了关掉', await w(() => /关掉 1 个/.test(txt('.vact')) && $('[data-act=ver-mods]').disabled) && txt('.vact'));
      $('[data-act=ver-f][data-v=ask]').click(); ok('筛选', await w(() => $$('.sgr').length === 1)); $('[data-act=ver-f][data-v=all]').click();
      ok('存档都能用', await w(() => $$('.svf .good').length === 2) && $$('.svf').map(txt).join('｜'));
      $('[data-act=ver-go]').click(); ok('写着步骤', await w(() => VP.job?.i >= 1) && txt('.vrun')); go('launch'); await sleep(80); launchAll(); ok('更新时不启动', await w(() => /做完再启动/.test(txt('#toasts'))) && !LN.running && !calls('launch').length); $('#nav [data-go=spt]').click();
      ok('换文件时不能取消', await w(() => VP.job?.i >= 3 && !$('[data-act=ver-stop]')));
      ok('更新好了', await w(() => /已经是 SPT 4\.1\.7/.test(txt('.st')) && !VP.job) && txt('.st .pan')); ok('两端都换了', targetVer('main') === '4.1.7' && targetVer('headless') === '4.1.7'); ok('做完的步骤打了勾', $$('.st.fin').length === 2 && $('.st.now .n').textContent === '3');
      ok('导航改成提示大版本', txt('#navVerN') === '可更新' && /5\.0\.0/.test($('#navVerN').title)); ok('选好的还在', $('select', row('Raid Timer')).value === 'off'); await w(() => !$('[data-act=ver-mods]').disabled); $('[data-act=ver-mods]').click(); ok('关掉了', await w(() => /已关掉/.test(txt(row('Raid Timer')))) && !D.unified.find(i => i.name === 'Raid Timer').slots['main-client'].installed[0].enabled);
      ok('都做完了', await w(() => /都做完了/.test(txt('.vend')))); go('launch'); ok('启动页不催', await w(() => $('.todo [data-key=rel]')) && !$('.todo [data-key=plan]')); verOpen('4.1.7'); ok('还能回来看', await w(() => VP.see && VP.on === '4.1.7'));
      $('.st [data-act=ver-back]').click(); await w(() => DLG.length); ok('退回先问存档', /用现在的存档.*也换回更新前的存档.*模组保持现在的版本/.test(txt(top()))); inTop('[data-v=old]').click(); inTop('[data-act=sk-go]').click(); ok('退回去了', await w(() => targetVer('main') === '4.1.5' && !DLG.length && !VP.see) && calls('spt_update_undo').at(-1).saves === 'old'); ok('清掉这次更新', !RUN.read() && newerSpts()[0].v === '4.1.7');
      ok('没有错误', !LOGS.some(l => l.c === 'err') || '!! ' + LOGS.filter(l => l.c === 'err').map(l => l.m).join('；'));
    }),
    /* ?nofika&vstep=700 */
    vstop: suite(async ok => {
      await w(() => D.state && D.unified.length && newerSpts().length); ok('只有补丁', newerSpts().length === 1); await control('all', 'stop'); verOpen('4.1.7'); await w(() => $('[data-act=ver-go]') && !$('[data-act=ver-go]').disabled);
      ok('没有 Fika 字样', !/Fika/.test(txt('.need'))); $('[data-act=ver-go]').click(); await w(() => VP.job?.i >= 1); $('[data-act=ver-stop]').click(); ok('取消', await w(() => !VP.job) && /没有改动任何文件/.test(txt('#toasts'))); ok('不算出错', !VP.err && targetVer('main') === '4.1.5' && !$('.note.bad'));
      __mock.setRunning(true); await pollProcs(); ok('程序开着时不能更新', await w(() => /SPT 还在运行/.test(txt('.need')) && $('[data-act=ver-go]').disabled)); $('.need [data-act=stop-all]').click(); ok('停下以后可以', await w(() => !$('[data-act=ver-go]').disabled));
      window.__pick = 'E:\\Downloads\\SPT-4.1.7.7z'; $('[data-act=ver-file]').click(); ok('用下载好的包', await w(() => calls('spt_update_apply').at(-1)?.file === 'E:\\Downloads\\SPT-4.1.7.7z')); await w(() => !VP.job && targetVer('main') === '4.1.7', 9000); go('spt'); verOpen(); ok('已经是最新', await w(() => /已经是最新版本/.test(txt('.vv')))); ok('备份在总览里', await w(() => /SPT 4\.1\.5.*前自动留的/.test(txt('.vv [data-key=backs]'))) && txt('.vv [data-key=backs]'));
    }),
    /* ?upfail=net&nolink */
    vnet: suite(async ok => {
      await w(() => D.state && D.unified.length && newerSpts().length); await control('all', 'stop'); verOpen('4.1.7'); await w(() => $('[data-act=ver-go]') && !$('[data-act=ver-go]').disabled); $('[data-act=ver-go]').click();
      ok('说明没有下载成功', await w(() => /没有下载成功，还没有改动任何文件.*连接超时/.test(txt('.note.bad'))) && txt('.note.bad')); ok('可以重试', !$('[data-act=ver-go]').disabled && targetVer('main') === '4.1.5');
    }),
    /* ?upfail=lock&nolink */
    vlock: suite(async ok => {
      await w(() => D.state && D.unified.length && newerSpts().length); await control('all', 'stop'); verOpen('4.1.7'); await w(() => $('[data-act=ver-go]') && !$('[data-act=ver-go]').disabled); $('[data-act=ver-go]').click();
      ok('说明已经换回', await w(() => /没有更新成.*已经换回 4\.1\.5/.test(txt('.note.bad'))) && txt('.note.bad')); ok('没有留下清单', !RUN.read()); $('.note.bad [data-act=log-open]').click(); ok('能看日志', await w(() => LG.open)); setLogOpen(false);
    }),
    /* ?upbad&nort&spt5&nolink */
    vbad: suite(async ok => {
      await w(() => D.state && D.unified.length && newerSpts().length > 1); await control('all', 'stop'); verOpen('4.1.7'); ok('没检查成', await w(() => /没有检查成.*连接超时/.test(txt('.note.bad'))) && $('[data-act=ver-go]').disabled); const n = calls('spt_update_check').length; $('[data-act=ver-chk]').click(); ok('可以重试', await w(() => calls('spt_update_check').length === n + 1));
      ok('缺运行库', await w(() => /缺少 ASP\.NET Core 10/.test(txt('.need'))) && !!$('.need [data-act=su-runtime]'));
    }),
    /* ?nofika&spt5&svnolast */
    vbig: suite(async ok => {
      const row = n => $$('.sgr').find(r => txt($('b', r)) === N(n));
      await w(() => D.state && D.unified.length && newerSpts().length > 1 && UP.res && !UP.busy && !UP.run); await control('all', 'stop'); verOpen('5.0.0');
      ok('说明要另外装', await w(() => /不能盖在 4\.1\.5 上/.test(txt('.vlead')) && /装到 E:\\Games\\SPT-5\.0\.0/.test(txt('.need'))) && txt('.need')); ok('分组按没有新版在前', await w(() => $$('.sgr').length > 5) && txt($('.sgk')) === '没有新版');
      ok('原因说得清', [txt($('.sub', row('SAIN'))), txt($('.sub', row('MoreBots'))), txt($('.sub', row('Waypoints')))].join('｜')); ok('不检查 Fika 组件和 SPT 自己', !row('Fika.Core') && !row('SPT'));
      ok('存档先查好', await w(() => $$('.svf .good').length === 2) && $$('.svf').map(txt).join('｜')); ok('说明会换算', /自动换算.*经验换算/.test(txt('#scr-spt')));
      ok('没确认游戏更新不能开始', $('[data-act=ver-go]').disabled && /先确认正版游戏/.test(txt('.vgo')));
      const h0 = row('SAIN').getBoundingClientRect().height; $('[data-act=sg-alt]', row('SAIN')).click(); ok('找替代按分类列出', await w(() => $$('.sal .lkr').length === 2) && $('[data-bind="SA.cat"]').value === '1'); ok('没选时不能确定', $('[data-act=sa-ok]').disabled);
      set($('[data-bind="SA.q"]'), 'zzz'); ok('没有找到', await w(() => /没有找到/.test(txt('.sal')))); set($('[data-bind="SA.q"]'), ''); await w(() => $$('.sal .lkr').length === 2); $('.sal input').click(); await w(() => !$('[data-act=sa-ok]').disabled); $('[data-act=sa-ok]').click();
      ok('换成替代', await w(() => /换成 Black Division 2\.1\.0/.test(txt(row('SAIN')))) && $('select', row('SAIN')).value === 'swap'); ok('行高不变', Math.abs(row('SAIN').getBoundingClientRect().height - h0) < 1); set($('select', row('SAIN')), 'wait');
      set($('select', row('Server Value Modifier')), 'drop'); await sleep(80); $('[data-act=sg-link]', row('Looting Bots')).click(); ok('可以去关联来源', await w(() => /关联更新来源/.test(txt(top())))); closeDlg(); await sleep(250);
      $('.lbl [data-change=ver-eft]').click(); await w(() => !$('[data-act=ver-go]').disabled); $('[data-act=ver-go]').click(); ok('等安装器', await w(() => VP.job?.i === 1 && /在安装器里选这个文件夹：E:\\Games\\SPT-5\.0\.0/.test(txt('.st')))); ok('关掉再开也接着等', /5\.0\.0/.test(store.get('spt-mm.sptWait')) && (VP.job = null, resumeWait(), VP.job?.i === 1));
      go('launch'); ok('等的时候可以玩', !verBusy()); verOpen('5.0.0'); await sleep(300); __mock.ver.found(); await w(() => !VP.job.look); VP.job.seen = ''; await vFind(); ok('看到一次还不换', VP.job?.i === 1 && targetVer('main') === '4.1.5'); await vFind();
      ok('换过去了', await w(() => !VP.job && targetVer('main') === '5.0.0' && VP.old.st === 'ok' && SV.st === 'ok') && txt('.st .pan')); ok('先做存档', await w(() => $('.st.now .n').textContent === '2' && $$('[data-act=ver-bring][data-id]').length === 2)); go('launch'); ok('启动页提醒接着做', await w(() => /更新到 SPT 5\.0\.0 还没做完.*2 个存档还没带过来，2 个模组还没装/.test(txt('.todo [data-key=plan]'))) && txt('.todo [data-key=plan]')); ok('不重复提醒存档', !$('.todo [data-key=saves]') && !newSpt()); $('.todo [data-key=plan] [data-act=ver-open]').click();
      await w(() => $('[data-act=ver-bring]:not([data-id])') && !$('[data-act=ver-bring]:not([data-id])').disabled); $('[data-act=ver-bring]:not([data-id])').click(); ok('全部带过来', await w(() => !oldLeft().length && needConv()) && $$('.svf').map(txt).join('｜')); ok('还差换算', await w(() => /还差一步：启动一次服务端/.test(txt('.st.now')))); $('[data-act=ver-conv]').click(); ok('启动服务端', await w(() => calls('launch').some(x => x.target === 'server'))); await w(() => anyRunning()); await __mock.converted('main'); ok('换算完说一声', await w(() => $$('.svf .good').filter(x => /进度没有变少/.test(txt(x))).length === 2, 9000));
      ok('程序开着时不装模组', $('[data-act=ver-mods]').disabled); await control('all', 'stop'); await w(() => !$('[data-act=ver-mods]').disabled); ok('不要了的不算', /装上 2 个/.test(txt('[data-act=ver-mods]')) && $('select', row('Server Value Modifier')).value === 'drop'); $('[data-act=ver-mods]').click(); ok('装好了', await w(() => /已装好/.test(txt(row('MoreBots'))) && /已装好/.test(txt(row('UI Fixes'))) && !VP.modRun, 12000) && calls('forge_install').map(x => x.id + '@' + x.version).join('，'));
      ok('装的是适配的版本', calls('forge_install').some(x => x.id === 101 && x.version === '2.0.0')); ok('都做完了，还在等一个', await w(() => /都做完了.*还在等作者/.test(txt('.vend')))); ok('说明留在旧目录', /没有新版的 1 个不会装进 5\.0\.0/.test(txt('.vft') + $$('.vft').map(txt).join())); go('launch'); await sleep(150); ok('启动页不再催', !$('.todo [data-key=plan]'));
      __mock.ver.late(); setRun({ checkedAt: 0 }); VP.lateAt = 0; go('mods'); go('launch'); ok('等到了新版就提醒', await w(() => /1 个等着的模组有新版了.*SAIN .*5\.0\.0/.test(txt('.todo [data-key=late]'))) && txt('.todo [data-key=late]')); $('.todo [data-key=late] [data-act=ver-open]').click(); ok('排在最前', await w(() => txt($$('.sgr b')[0]) === N('SAIN') && /刚有新版/.test(txt($$('.sgr')[0])))); $('[data-act=ver-mods]').click(); ok('装上', await w(() => /已装好/.test(txt(row('SAIN'))) && !VP.modRun)); go('launch'); ok('提醒收起', await w(() => !$('.todo [data-key=late]')));
      verOpen('5.0.0'); await w(() => $('.st [data-act=ver-switch]') && !$('.st [data-act=ver-switch]').disabled); $('.st [data-act=ver-switch]').click(); await w(() => DLG.length); inTop('[data-act=dlg-ok]').click(); ok('换回原来那套', await w(() => targetVer('main') === '4.1.5' && D.unified.length > 5 && !VP.see)); ok('两套都列着', await w(() => $$('.vst').length === 2 && /5\.0\.0/.test(txt($$('.vst')[1]))) && $$('.vst').map(txt).join('｜'));
      ok('没有错误', !LOGS.some(l => l.c === 'err') || '!! ' + LOGS.filter(l => l.c === 'err').map(l => l.m).join('；'));
    }),
    /* ?spt5&nolink&modfail=101 */
    vman: suite(async ok => {
      const row = n => $$('.sgr').find(r => txt($('b', r)) === n);
      await w(() => D.state && D.unified.length && newerSpts().length > 1); await control('all', 'stop'); verOpen('5.0.0'); await w(() => $$('.sgr').length > 5 && VP.chk['5.0.0']?.st === 'ok');
      ok('Fika 提示', await w(() => /Fika 还不支持 5\.0\.x/.test(txt('.need')))); $('[data-change=ver-way][data-v=man]').click(); ok('要先选来源', await w(() => /先选好游戏来源/.test(txt('.vgo')) && $('[data-act=ver-go]').disabled)); set($('[data-bind="VP.src"]'), 'E:\\EFT.7z'); await w(() => !$('[data-act=ver-go]').disabled); $('[data-act=ver-go]').click();
      ok('装好并换过去', await w(() => targetVer('main') === '5.0.0' && !VP.job && !hasFika(), 9000) && JSON.stringify(calls('spt_auto_install').at(-1))); ok('记得原来的 Fika 端', curRun()?.fromFika === 'E:\\Games\\SPT-Headless'); await w(() => $('[data-act=ver-mods]') && !$('[data-act=ver-mods]').disabled);
      $('[data-act=ver-mods]').click(); ok('装不上的说明原因', await w(() => /下载失败：连接超时/.test(txt(row('MoreBots'))) && !VP.modRun, 9000) && txt(row('MoreBots'))); ok('别的照常装好', /已装好/.test(txt(row('UI Fixes')))); ok('可以重试或自己选', !!$('[data-act=ver-mods][data-id]', row('MoreBots')) && !!$('[data-act=ver-look]', row('MoreBots'))); $('[data-act=ver-look]', row('MoreBots')).click(); ok('去模组库', await w(() => U.page === 'lib' && String(LB.sel ?? LB.dt?.id) === '101'));
      go('launch'); await w(() => $('.todo [data-key=plan]')); $('.todo [data-act=ver-hush]').click(); ok('可以不再提示', await w(() => !$('.todo [data-key=plan]'))); go('spt'); verOpen(); ok('版本页里还能接着做', await w(() => /还没做完/.test(txt('.vv [data-key=part]')))); $('.vv [data-key=part] .btn').click(); await w(() => VP.see); $('.st [data-act=ver-switch]').click(); await w(() => DLG.length); ok('两端一起换回', /主端和 Fika 端一起换过去/.test(txt(top()))); inTop('[data-act=dlg-ok]').click(); ok('换回来了', await w(() => hasFika() && targetVer('main') === '4.1.5'));
    }),
    /* ?spt5&offline */
    voff: suite(async ok => {
      await w(() => D.state && D.unified.length && newerSpts().length > 1); await control('all', 'stop'); verOpen('5.0.0'); ok('说明没有查到', await w(() => /连不上，没有查到/.test(txt('.sge'))) && txt('.sge')); $('[data-act=sg-again]').click(); ok('可以重试', await w(() => /正在看哪些模组/.test(txt('.sge'))) && await w(() => /连不上，没有查到/.test(txt('.sge')))); $('[data-act=ver-note]').click(); ok('更新内容照常看', await w(() => /BepInEx 6/.test(txt(top())))); closeDlg(); await sleep(250); ok('没检查成不留清单', !readPlan());
      verOpen('4.1.7'); await w(() => !$('[data-act=ver-go]').disabled); $('[data-act=ver-go]').click(); ok('仍然可以更新', await w(() => targetVer('main') === '4.1.7' && !VP.job)); ok('模组照样列出来', await w(() => $$('.sgr').length > 5));
    }),
    /* ?norel */
    vnone: suite(async ok => { await w(() => D.state && D.unified.length); go('spt'); ok('读不到版本', await w(() => /没有读到官方版本：连接超时/.test(txt('.vv')))); $('[data-act=ver-check]').click(); ok('可以再试', await w(() => /没有连上/.test(txt('#toasts')))); }),
    /* ?empty */
    vempty: suite(async ok => { await w(() => D.state); $('#nav [data-go=spt]').click(); ok('没有 SPT 时去安装', await w(() => U.page === 'setup') && !$('#scr-setup [data-act=ver-open]')); ok('导航高亮版本', /版本/.test(txt($('#nav [aria-current]')))); }),
    /* ?srv&spt5 */
    vsrv: suite(async ok => { await w(() => D.state && newerSpts().length > 1); go('spt'); ok('只当服务器', await w(() => VP.ov && /更改目录/.test(txt('.vv'))) && !$('[data-act=ver-switch]') && !/主端|Fika 端/.test(txt('.vv')) && txt('.vv')); verOpen('5.0.0'); ok('大版本去安装页', await w(() => $('.st [data-act=go][data-go=setup]'))); }),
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
      ok('当作旧版本可更新', await w(() => /可更新到 1.5.0/.test(txt('.ub'))) && txt($$('.mods tr').find(r => /Looting ?Bots/.test(r.textContent))));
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
      await ready(); await w(() => UP.res && !UP.busy && !UP.run); $('[data-act=up-open]').click();
      ok('断网提示', await w(() => txt('.dlg .note.bad')) && txt('.dlg .note.bad'));
      const lk = () => $('.dlg [data-act=up-link],.dlg [data-act=up-quick]');
      $('[data-act=up-tab][data-v=none]').click(); await w(lk); await sleep(1200); lk().click(); await w(() => DLG.length === 2);
      ok('关联弹窗断网', await w(() => /连不上 Forge|没有找到/.test(txt(top()))));
      closeDlg(); await sleep(200); ok('只关一层', DLG.length === 1);
    }),
    /* ?deplost&nolink */
    check: suite(async ok => {
      await ready(); await w(() => $('[data-act=mods-check]')); $('[data-act=mods-check]').click(); ok('列出结果', await w(() => $$('.dlg tbody tr').length === 4));
      const t = $('.dlg .tw'); ok('不用横向滚动就能看完', t.scrollWidth <= t.clientWidth);
      ok('日志写的是没有能用的版本', LOGS.some(l => /其中 1 个没有适配当前 SPT 系列的版本/.test(l.m))); closeDlg(); await sleep(250);
      go('lib'); await w(() => U.page === 'lib'); await forgeInstall({ id: 101, mod: { name: 'MoreBots API' } }, '1.3.0', false, 'with', ['main']);
      ok('装好了，也写明哪个前置没装上', await w(() => /已安装 MoreBots API v1\.3\.0 到主端，但有 1 个前置没有装上：Gone Lib/.test(txt('#toasts'))) && txt('#toasts')); ok('装上的前置不算', !/BigBrain/.test(txt('#toasts'))); ok('原因写进日志', LOGS.some(l => /前置 Gone Lib：没有适配/.test(l.m)));
      ok('没有错误', !LOGS.some(l => l.c === 'err'));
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
      await ready(); ok('不自动更新', await w(() => LOGS.some(l => /没能查到需要哪些前置，没有自动更新/.test(l.m)), 15000) && !UP.run && !calls('mod_update').length);
      $('[data-act=up-open]').click(); await w(() => $('.dlg [data-act=up-one]')); $('.dlg [data-act=up-one]').click();
      ok('手动更新照常', await w(() => calls('mod_update').length === 1 && LOGS.some(l => /继续更新/.test(l.m)))); await w(() => !UP.run);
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
      await ready(); await w(() => UP.res && !UP.busy && !UP.run); $('[data-act=up-open]').click();
      ok('提示', await w(() => /GitHub/.test(txt('.dlg .note'))) && txt('.dlg .note')); ok('Forge 的不受影响', !/连不上 Forge/.test(txt('.dlg')) && $$('.dlg .ul>li').length > 0);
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
      ok('写出是哪些，明细先收着', /2 件物品找不到所在的箱子、1 叠物品的数量不对/.test(txt('.svt')) && !$('[data-key=check] .fold.open')); $('[data-act=sv-rows]').click(); ok('展开明细', await w(() => $$('[data-key=check] .fold.open li').length === 2)); $('[data-act=sv-rows]').click(); await w(() => !$('[data-key=check] .fold.open')); $('[data-act=sv-more]').click(); ok('展开换算', await w(() => $('[data-key=check] .fold.open') && /经验换算到新版的等级表/.test(txt('[data-key=check] .fold.open'))));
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
      await w(() => newerSpts().length > 1); verOpen('5.0.0'); ok('更新页里的存档', await w(() => $$('#scr-spt .svf .good').length === 1 && /2 处要处理/.test(txt('#scr-spt'))) && $$('#scr-spt .svf').map(txt).join('｜')); ok('不列专用客户端', !/Headless/.test($$('#scr-spt .svf').map(txt).join()));
      ok('说明换算', /自动换算.*经验换算/.test(txt('#scr-spt'))); $('#scr-spt [data-act=sv-up]').click(); ok('查看', await w(() => U.page === 'save' && !DLG.length && SV.to === 'new'));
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
    /* ?svtwin=old&far */
    svrest: suite(async ok => {
      await w(() => D.state && D.unified.length); go('save'); const ends = () => txt('[data-key=ends]');
      ok('写明先不自动同步', await w(() => /现在连的是别的电脑上的服务端，本机的存档先不自动同步/.test(ends())) && ends()); ok('仍能手动同步', !!$('[data-act=sy-open]') && $('[data-act=sy-auto]').getAttribute('aria-checked') === 'true');
      await __mock.tick(); await loadSaves(true); ok('后台不动', /先不自动同步/.test(ends()) && !calls('saves:sync').length); ok('启动前不问', await syGate() === true && !DLG.length); go('launch'); await sleep(200); ok('启动页不提', !$('.todo [data-key=sync]'));
      await farSet(false); go('save'); ok('改回这台电脑', await w(() => /马上自动同步到主端/.test(ends())) && ends()); await __mock.tick(); await loadSaves(true); ok('接着同步', await w(() => /两端一样/.test(ends())) && ends());
      ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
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
    svnone: suite(async ok => { await w(() => D.state && D.unified.length); go('save'); ok('空状态', await w(() => /还没有存档/.test(txt('#scr-save'))) && txt('#scr-save')); $('[data-act=sv-bring]').click(); ok('选旧版的文件夹', await w(() => BR.d && !BR.load && /还没有选文件夹/.test(txt(top()))) && txt(top())); closeDlg(); ok('没进过启动页也知道有新版', await w(() => newerSpts().length)); verOpen('4.1.7'); ok('更新页', await w(() => /还没有存档/.test(txt('#scr-spt')))); }),
    /* 不带参数 */
    record: suite(async ok => {
      await ready(); go('launch'); await w(() => $('.rkc'));
      const id = () => $('.dlg .rdn select')?.value, sum = () => txt('.dlg .eq .sum dd');
      store.set('spt-mm.savesShown', ''); SV.show = {}; rerender('launch'); ok('只列正在用的', await w(() => $$('.who .wh').length === 2) && txt('.who [aria-current=page] b') === 'Kestrel');
      ok('右边几块都在', await w(() => $$('.stk3 h2').map(x => x.textContent).join() === '模组网页,游戏目录,建议处理,最近安装'));
      ok('八项成绩', await w(() => $$('.rkc>div').length === 8) && txt('.rkc'));
      ok('十根柱子，默认看最近一局', await w(() => $$('.bars button').length === 10 && /海关/.test(txt('.rkl')) && /\+₽ 552,318/.test(txt('.rkl'))));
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
    /* ?scan=900 */
    early: suite(async ok => { ok('列表还没读完', await w(() => D.state && !D.mods.main)); go('mods'); ok('检查过了', await w(() => LOGS.some(l => /检查模组更新完成/.test(l.m)), 15000)); ok('自动更新也做了', await w(() => LOGS.some(l => /SAIN .*已从/.test(l.m)), 15000)); }),
    /* ?plans&many=12 */
    many: suite(async ok => {
      await ready(); await w(() => !UP.run && LOGS.some(l => /SAIN .*已从/.test(l.m)), 15000); const box = n => $('.ck', $$('.mods tbody tr').find(r => new RegExp(n).test(r.textContent))), off = () => calls('toggle_mods').at(-1).body?.items || calls('toggle_mods').at(-1).items;
      ok('没选时没有批量栏', !$('#scr-mods .act')); ok('Fika 和核心组件不能选', box('Fika.Core').disabled && /不能批量处理/.test(box('Fika.Core').closest('td').title));
      box('Raid Timer').click(); box('MoreBots').click(); ok('选了两个', await w(() => /已选 2 个/.test(txt('#scr-mods .act')) && !$('[data-act=ms-set][data-v="0"]').disabled) && txt('#scr-mods .act')); ok('写着能更新几个', /更新 1 个/.test(txt('[data-act=ms-up]')) && txt('[data-act=ms-up]') || '!! ' + txt('[data-act=ms-up]') + JSON.stringify([pickedMods().map(i => [i.name, i.links]), upView().news.map(r => r.id), UP.run?.s]));
      $('[data-act=ms-end][data-e=headless],[data-change=ms-end][data-e=headless]').click(); await sleep(80); $('[data-act=ms-set][data-v="0"]').click(); ok('正在处理时开关在转', await w(() => $$('#scr-mods .sw.wait').length >= 1)); ok('一次交给后端', await w(() => !MODQ.ops.length) && calls('toggle_mods').length === 1 && off().every(i => i.project === 'main' && i.enable === false) && off().map(i => i.key).join());
      ok('写进日志', LOGS.some(l => /已关闭 2 个模组：/.test(l.m))); await takeBack(); ok('撤销', await w(() => !MODQ.ops.length && calls('toggle_mods').length === 2 && D.unified.find(i => i.rawName === 'Raid Timer').slots['main-client'].installed[0].enabled));
      ok('选择还留着', /已选 2 个/.test(txt('#scr-mods .act'))); set($('#scr-mods .mf input'), 'Raid'); ok('搜索以后说明没列出来的', await w(() => /其中 1 个没有列出来/.test(txt('#scr-mods .act')))); set($('#scr-mods .mf input'), ''); await w(() => $$('.mods tbody tr').length > 10);
      $('[data-act=ms-rm]').click(); ok('一起卸载先列出来', await w(() => /卸载 2 个模组/.test(txt(top()))) && txt($('.db', top()))); closeDlg(); await sleep(250);
      $('[data-act=ms-none]').click(); ok('取消选择', await w(() => !$('#scr-mods .act'))); $('.mods thead .ck').click(); ok('全选', await w(() => MU.msel.size === D.unified.filter(canBatch).length) && MU.msel.size); $('.mods thead .ck').click(); await w(() => !MU.msel.size);
      box('MoreBots').click(); await w(() => $('[data-act=ms-up]')); $('[data-act=ms-up]').click(); ok('更新选中的', await w(() => calls('mod_update').some(b => b.id === 101), 12000)); await w(() => !UP.run); ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?swfail=SAIN */
    manybad: suite(async ok => {
      await ready(); await w(() => !UP.run && LOGS.some(l => /SAIN .*已从/.test(l.m)), 15000); for (const n of ['SAIN', 'Raid Timer']) $('.ck', $$('.mods tbody tr').find(r => r.textContent.includes(n))).click(); await w(() => $('[data-act=ms-set][data-v="0"]')); $('[data-act=ms-set][data-v="0"]').click();
      ok('说明没改成几项', await w(() => /已关闭 2 个模组，有 2 项没有改成/.test(txt('#toasts'))) && txt('#toasts')); ok('原因在日志里', LOGS.some(l => l.c === 'err' && /文件正在被另一个程序使用/.test(l.m))); ok('其他的照常关掉', !D.unified.find(i => i.rawName === 'Raid Timer').slots['main-client'].installed[0].enabled);
    }),
    /* ?plans */
    plans: suite(async ok => {
      await ready(); await w(() => !UP.run && LOGS.some(l => /SAIN .*已从/.test(l.m)), 15000); $('[data-act=mods-sub][data-v=plan]').click(); ok('列出方案', await w(() => $$('.plr').length === 3) && $$('.plr').map(txt).join('｜')); ok('现在用的', /联机.*现在用的/.test(txt($$('.plr')[0])));
      const go1 = n => $('[data-act=pl-go]', $$('.plr').find(r => txt($('b', r)) === n)), saves = () => calls('mod_plans').filter(x => (x.body || x).set).map(x => (x.body || x).set);
      go1('单机').click(); ok('先列出会改哪些', await w(() => /换成「单机」/.test(txt(top()))) && txt(top())); inTop('[data-act=dlg-ok]').click(); ok('换好了', await w(() => !MODQ.ops.length && PL.set.cur === 'solo' && /和方案「单机」一样/.test(txt('#scr-mods .ln')))); ok('只开关，不安装', !calls('forge_install').length && !calls('uninstall_mod').length);
      await takeBack(); ok('撤销回原来的方案', await w(() => !MODQ.ops.length && PL.set.cur === 'co' && /现在用的/.test(txt($$('.plr')[0]))));
      $('[data-act=mods-sub][data-v=inst]').click(); await w(() => $('.mods')); $('.mods tbody tr:not(.off) .sw:not(:disabled)').click(); await w(() => MODQ.ops.length); await w(() => !MODQ.ops.length); $('[data-act=mods-sub][data-v=plan]').click(); ok('手动改过会提示', await w(() => /改动过 1 个/.test(txt($$('.plr')[0])))); $('[data-act=pl-keep]').click(); ok('存进这个方案', await w(() => /现在用的/.test(txt($$('.plr')[0]))));
      $('.sec [data-act=pl-edit]').click(); await w(() => DLG.length); inTop('[data-act=pl-word][data-v="排错"]').click(); await sleep(60); inTop('[data-act=pl-ok]').click(); ok('存成新方案', await w(() => !DLG.length && $$('.plr').length === 4 && /排错.*现在用的/.test(txt($$('.plr')[0]))));
      $('[data-act=pl-edit][data-id]').click(); await w(() => DLG.length); const f = $('.fld', top()); set(f, '联机'); ok('重名时说清楚', await w(() => /保存会换掉它/.test(txt(top())) && /换掉它/.test(txt(inTop('[data-act=pl-ok]'))))); set(f, '试试看'); await sleep(60); inTop('[data-act=pl-ok]').click(); ok('改名', await w(() => !DLG.length && txt($('b', $$('.plr')[0])) === '试试看'));
      $('[data-act=pl-del]').click(); ok('删除后能撤销', await w(() => $$('.plr').length === 3)); await takeBack(); await w(() => $$('.plr').length === 4);
      const on = () => D.unified.filter(canBatch).filter(isOn).length, n0 = on(); $('[data-act=pl-off]').click(); ok('全部关闭先问', await w(() => /关闭全部模组/.test(txt(top()))) && txt($('p', top()))); inTop('[data-act=dlg-ok]').click(); ok('都关了', await w(() => !MODQ.ops.length && !on() && /模组都关着/.test(txt('#scr-mods .ln')))); ok('Fika 不受影响', D.unified.find(i => i.rawName === 'Fika.Core').slots['main-client'].installed[0].enabled);
      await w(() => $('[data-act=pl-back]') && !$('[data-act=pl-back]').disabled); $('[data-act=pl-back]').click(); ok('恢复关闭前的状态', await w(() => !MODQ.ops.length && on() === n0 && !$('[data-act=pl-back]'))); ok('存着的是端、组件和键', Object.keys(saves().at(-1).plans[0].map)[0]); ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?nofika */
    plannone: suite(async ok => {
      await ready(); $('[data-act=mods-sub][data-v=plan]').click(); ok('还没有方案', await w(() => /还没有方案/.test(txt('#scr-mods .view')))); $('.empty [data-act=pl-edit]').click(); await w(() => DLG.length); set($('.fld', top()), '单机'); await sleep(60); inTop('[data-act=pl-ok]').click(); ok('存下第一个', await w(() => $$('.plr').length === 1)); ok('不提 Fika 端', !/Fika 端|两端/.test(txt('#scr-mods .view')));
    }),
    /* ?planerr */
    planerr: suite(async ok => {
      await ready(); $('[data-act=mods-sub][data-v=plan]').click(); ok('说明没读到', await w(() => /没能读取模组方案.*文件损坏/.test(txt('#scr-mods .view')))); window.__planok = 1; $('[data-act=pl-load]').click(); ok('重试后读到', await w(() => /还没有方案/.test(txt('#scr-mods .view'))));
    }),
    /* ?plans&running */
    planrun: suite(async ok => {
      await ready(); await w(() => anyRunning()); $('.mods tbody .ck:not(:disabled)').click(); ok('批量按钮不能点', await w(() => $('#scr-mods .act')) && ['ms-rm', 'ms-set', 'ms-up'].every(a => $(`[data-act=${a}]`).disabled)); $('[data-act=mods-sub][data-v=plan]').click(); ok('方案页说明原因', await w(() => /程序正在运行，暂时不能换方案/.test(txt('#scr-mods .view')))); ok('不能换', $$('[data-act=pl-go]').every(b => b.disabled) && $('[data-act=pl-off]').disabled); $('.view [data-act=stop-all]').click(); ok('停下以后就能换', await w(() => !anyRunning() && !$('[data-act=pl-off]').disabled));
    }),
    /* ?deplost=net */
    deps: suite(async ok => {
      await ready(); await w(() => !UP.run && LOGS.some(l => /SAIN .*已从/.test(l.m)), 15000); await forgeInstall({ id: 101, mod: { name: 'MoreBots API' } }, '1.3.0', false, 'with', ['main']); ok('提示条能直接重试', await w(() => /有 1 个前置没有装上：BigBrain重试/.test(txt('#toasts')))); await pickMod(N('MoreBots'));
      const box = () => txt('#scr-mods .side .ub.q'); ok('详情里写着原因', /前置 BigBrain 没有装上下载失败：连接被重置/.test(box()) && box()); $('#scr-mods .side [data-act=dep-again]').click(); ok('正在安装', await w(() => /正在安装/.test(box()))); ok('再失败只提示一次', await w(() => !LOST.busy && /还是没有装上/.test(txt('#toasts'))) && $$('#toasts .toast').filter(t => /BigBrain/.test(t.textContent) && !/MoreBots/.test(t.textContent)).length === 1);
      window.__depok = 1; $('#scr-mods .side [data-act=dep-again]').click(); ok('装好后收起', await w(() => !LOST.busy && !box() && /前置 BigBrain 已装好/.test(txt('#toasts')))); ok('只装到要用的那一端', calls('forge_install').at(-1).targets.join() === 'main' && calls('forge_install').at(-1).depFor.id === '101');
    }),
    /* ?ghfail=limit */
    token: suite(async ok => {
      await w(() => D.state && D.unified.length); go('fika'); ok('说清楚什么时候恢复', await w(() => /GitHub 的查询次数用完了，\d+:\d+ 恢复/.test(txt('#scr-fika'))) && txt('#scr-fika .note')); $('#scr-fika [data-act=tk-open]').click(); await w(() => $('#tk-v')); ok('输入时不显示', $('#tk-v').type === 'password'); ok('空的不能保存', inTop('[data-act=tk-go]').disabled);
      set($('#tk-v'), '短的'); await sleep(60); inTop('[data-act=tk-go]').click(); ok('不对时说原因', await w(() => /不认这个令牌/.test(txt(top()))) && $('#tk-v').value === '短的'); set($('#tk-v'), 'github_pat_11ABCDEFG0123456789_abcdWxYz'); await sleep(60); inTop('[data-act=tk-go]').click(); ok('保存后重新查', await w(() => !DLG.length && !/查询次数用完/.test(txt('#scr-fika')))); ok('日志里没有令牌', !LOGS.some(l => /github_pat/.test(l.m)));
      go('set'); ok('只显示末四位', await w(() => /已保存 …WxYz/.test(txt('#set-net'))) && !/github_pat/.test(document.body.textContent)); $('[data-act=tk-x]').click(); ok('清除', await w(() => /可选。不填也能用/.test(txt('#set-net')))); await takeBack(); ok('撤销清除', await w(() => /已保存 …WxYz/.test(txt('#set-net'))));
    }),
    /* ?tok=bad */
    tokenbad: suite(async ok => { await w(() => D.state && D.unified.length); go('set'); ok('说明令牌失效', await w(() => /GitHub 不认这个令牌了.*已失效 …x7Qa/.test(txt('#set-net')))); ok('可以更换和清除', !!$('#set-net [data-act=tk-open]') && !!$('#set-net [data-act=tk-x]')); }),
    /* ?ghfail=net */
    comps: suite(async ok => {
      await w(() => D.state && D.unified.length); go('fika'); await w(() => PREP.data && $$('#scr-fika .t.pick tbody tr').length); const row = n => $$('#scr-fika .t.pick tbody tr').find(r => r.dataset.id === n); ok('没查到就说明，并写着是什么时候查的', /没有查到组件的最新版本.*连接超时.*下面显示的是/.test(txt('#scr-fika .note')) && txt('#scr-fika .note'));
      ok('两端各写各的版本', /2\.4\.2可更新2\.4\.1更新2\.4\.1 → 2\.4\.2/.test(txt(row('fika-server'))) && /已装2\.4\.8更新2\.4\.7 → 2\.4\.8/.test(txt(row('fika-plugin')))); ok('有新版的先勾上', [...PREP.pick].sort().join() === 'fika-plugin,fika-server'); ok('只装 Fika 端的说清楚', /只装到 Fika 端.*不需要/.test(txt(row('fika-headless'))));
      $('[data-act=prep-run][data-install="1"]').click(); await w(() => !PREP.busy && calls('prep_install_item').length === 2); ok('自动选择只装需要的那一端', calls('prep_install_item').map(x => { const b = x.body || x; return b.id + '>' + b.targets.join('+'); }).join() === 'fika-server>headless,fika-plugin>headless');
      await w(() => !PREP.busy && !$('#scr-fika .t.pick .ck').disabled); if (!PREP.pick.has('fika-plugin')) row('fika-plugin').click(); await w(() => $('#scr-fika select[data-bind="PREP.to"]')); set($('#scr-fika select[data-bind="PREP.to"]'), 'main'); ok('改成只装主端', await w(() => /重装|安装|更新/.test(txt(row('fika-plugin').children[3])) && /已装|可更新/.test(txt(row('fika-plugin').children[4]))) && txt(row('fika-plugin')));
    }),
    /* ? */
    logs: suite(async ok => {
      await w(() => D.state && D.unified.length); go('set'); await w(() => RCP.items.length); $('[data-act=log-see]').click(); ok('打开最近的一份', await w(() => LG.open && LG.old && $$('#logBody .ll').length === 3) && txt('#logBody')); ok('旧日志不能清空', $('#logClear').disabled); set($('#logFind select'), LG.days[1]); ok('换一天', await w(() => /BepInEx 日志里有 1 个错误/.test(txt('#logBody')))); ok('错误数跟着变', /错误 ?1/.test(txt('#log header')));
      set($('#logFind input'), 'sain'); ok('搜索', await w(() => $$('#logBody .ll').length === 1 && /错误 ?1/.test(txt('#log header')))); set($('#logFind input'), '没有这句'); ok('搜不到时说明', await w(() => /没有/.test(txt('#logBody')) && !$$('#logBody .ll').length) && txt('#logBody')); set($('#logFind input'), ''); set($('#logFind select'), LG.days[2]); ok('太长时说明只有最后一段', await w(() => /这一天的日志很长/.test(txt('#logBody'))));
      set($('#logFind select'), ''); ok('回到这次的', await w(() => !LG.day && /就绪/.test(txt('#logBody')))); setLogOpen(false); $('[data-act=rc-open]').click(); ok('上报过的问题', await w(() => $$('.rcl li').length === 2) && txt($('.rcl li'))); closeDlg();
    }),
    /* ?fikaver=4.1.4 */
    epver: suite(async ok => { await w(() => D.state && D.unified.length); go('spt'); ok('写明两端的目录', await w(() => /主端E:\\Games\\SPTFika 端E:\\Games\\SPT-Headless/.test(txt('.vst')))); ok('版本不一样时提示', /SPT 4\.1\.4，和主端不一样/.test(txt('.vst'))); }),
    /* ?ai&plans&spt5&vstep=60&dep */
    aimods: suite(async ok => {
      await ready(); await w(() => LOGS.some(l => /SAIN .*已从/.test(l.m)) && !UP.run, 15000); const it = n => AIT.get(n), j = p => [p.title, ...(p.list || []).filter(Boolean).map(l => l.join('='))].join('｜'), no = async (n, a) => { try { await it(n).plan(a); return ''; } catch (e) { return e.message; } }, run = async (n, a) => { const p = it(n).plan ? await it(n).plan(a) : null; return p?.skip ? { skip: p.skip } : { p, r: await it(n).run(a, p, { stop: false }) }; };
      const c = await it('check_mod_updates').run({}); ok('检查更新', c.d.mods.some(m => m.new_version === '1.3.0' && m.status === '可以更新') && c.d.not_linked.length && c.s); ok('只查看，不会自己更新', it('check_mod_updates').level === 'read');
      const a = await run('update_mods', { mods: ['MoreBots'] }); ok('更新前列出版本和前置', /1\.2\.0 → 1\.3\.0.*一起装的前置=BigBrain 1\.4\.0/.test(j(a.p)) && j(a.p)); ok('更新好了', a.r.d.updated.length === 1 && calls('forge_install').some(b => b.id === 20) && !DLG.length); const b = await run('update_mods', {}); ok('不兼容 Fika 的说明白', /UI Fixes 有新版 5\.1\.0，但标注不兼容 Fika/.test(b.skip?.d.note) && b.skip.d.note || '!! ' + JSON.stringify(b.skip || [j(b.p), b.r]));
      ok('没关联的先关联', /没有关联来源，先用 link_mod/.test(await no('update_mods', { mods: ['Raid Timer'] }))); ok('版本对不上先问', /先问用户现在装的是哪个/.test(await no('link_mod', { mod: 'LootingBots', id: 7 }))); const l = await run('link_mod', { mod: 'Waypoints', id: 8 }); ok('关联来源', /Forge 的 Waypoints - Expanded Navmesh.*现在的版本=1\.2\.0|现在的版本/.test(j(l.p)) && l.r.d.ok && D.unified.find(i => i.rawName === 'Waypoints').link.id === 8 && j(l.p)); await run('set_mod_auto_update', { mods: ['Waypoints'], on: true }); ok('打开自动更新', D.unified.find(i => i.rawName === 'Waypoints').link.auto === true);
      const s = await run('switch_mod_plan', { name: '单机' }); ok('换方案先列出来', /关闭=.*SAIN/.test(j(s.p)) && PL.set.cur === 'solo' && j(s.p)); await run('switch_mod_plan', { action: 'all_off' }); ok('全部关闭', !D.unified.filter(canBatch).some(isOn)); await run('switch_mod_plan', { action: 'restore' }); ok('恢复', D.unified.filter(canBatch).some(isOn) && !planOff()); await run('save_mod_plan', { name: '新的' }); ok('存成方案', (await it('list_mod_plans').run({})).d.plans.some(p => p.name === '新的' && !p.different)); ok('没有这个方案', /现有的有：/.test(await no('switch_mod_plan', { name: '没有' })));
      const r = await it('get_raid_records').run({ raids: 3 }); ok('战绩', r.d.recent.length === 3 && r.d.level === 27 && r.list.slice(0, 2).join('；')); const v = await it('check_spt_updates').run({}); ok('SPT 新版本', v.d.newer.map(x => x.version + x.kind).join() === '4.1.7patch,5.0.0major' && v.s); ok('大版本不让直接更新', /要另外装一套.*请用户到「版本」页/.test(await no('update_spt', { version: '5.0.0' })));
      const u = await run('update_spt', {}); ok('更新 SPT 每次都问', it('update_spt').level === 'danger' && /现在=SPT 4\.1\.5.*主端和 Fika 端.*备份/.test(j(u.p)) && j(u.p)); ok('已更新', detected('main').sptVersion === '4.1.7' && u.r.d.version === '4.1.7'); const k = await run('rollback_spt', {}); ok('退回', detected('main').sptVersion === '4.1.5' && /保留现在的进度/.test(j(k.p)) && calls('spt_update_undo').at(-1).saves === 'keep'); ok('没有弹窗', !DLG.length); ok('没有错误', !LOGS.some(x => x.c === 'err') || '!! ' + LOGS.filter(x => x.c === 'err').map(x => x.m).join('；'));
    }),
    /* ?ai&nofika&zhok */
    ailang: suite(async ok => {
      await ready(); const it = n => AIT.get(n), no = async (n, a) => { try { await it(n).plan(a); return ''; } catch (e) { return e.message; } };
      const p = await it('update_official_chinese').plan({}); ok('只有主端时只装主端', p.ends.join() === 'main'); const r = await it('update_official_chinese').run({}, p); ok('语言库已经是最新', /已经是最新/.test(r.s) && r.s); ok('汉化包每次都问', it('install_language_pack').level === 'danger' && /只支持 http/.test(await no('install_language_pack', { url: 'file:///c:/x' })));
      const a = { url: 'https://example.com/zh' }, q = await it('install_language_pack').plan(a), x = await it('install_language_pack').run(a, q); ok('装好汉化包', x.d.files.length === 2 && x.s); const c = await it('list_components').run({}); ok('组件写着装了哪个版本', c.d.some(i => i.id === 'fika-plugin' && i.main === '2.4.8') && !c.d.some(i => i.fika));
      const g = await it('read_log').run({}); ok('能列出以前的日志', g.d.some(l => /^app:\d{4}-/.test(l.id))); const o = await it('read_log').run({ log: g.d.filter(l => /^app:/.test(l.id))[1].id, find: 'sain' }); ok('读以前的日志', /错误 BepInEx/.test(o.d) && o.d); ok('提示词里有新的例子', (go('ai'), await w(() => /把能更新的模组都更新一下.*我最近打得怎么样/.test(txt('#scr-ai .sug')))));
    }),
    /* ?ai&plans&running */
    airun: suite(async ok => {
      await ready(); await w(() => anyRunning()); const no = async (n, a) => { try { await AIT.get(n).plan(a); return ''; } catch (e) { return e.message; } }; for (const [n, a] of [['update_mods', {}], ['update_spt', {}], ['rollback_spt', {}], ['switch_mod_plan', { name: '单机' }], ['install_language_pack', { url: 'https://example.com/zh.zip' }]]) { const m = await no(n, a); ok(n, /停止/.test(m) && m); } ok('查看类的照常', (await AIT.get('list_mod_plans').run({})).d.plans.length === 3);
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
      ok('默认勾上没有译文的、有新内容的和没译完的', $$('.dlg .lzr').filter(r => $('.ck', r).checked).map(r => txt($('b', r))).join() === `Looting Bots,${N('SAIN')},Waypoints` && /3 个模组，9 条，约 3 次请求/.test(txt('.dlg .df')) && txt('.dlg .df'));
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
      $('#scr-lang .side [data-act=lz-mod]').click(); ok('在模组页查看', await w(() => U.page === 'mods' && /汉化/.test(txt('#scr-mods .side .dl')))); const it = D.unified.find(x => x.rawName === 'SAIN'); MU.sel = it.id; rerender('mods'); ok('模组页显示汉化状态', await w(() => /已停用 查看/.test(txt('#scr-mods .side .dl')))); $('#scr-mods [data-act=lz-show]').click(); ok('跳回来', await w(() => U.page === 'lang' && txt('#scr-lang .side h2') === N('SAIN')));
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
      await locReady(); ok('没装插件', /没装它，游戏里看不到译文/.test(txt('.lzp')) && txt('[data-act=lz-plug]') === '安装'); await lzRun([lzMods().find(m => m.name === N('SAIN')).id]); await w(() => locCell('SAIN') === '还没有安装');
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
      const side = () => txt('#scr-lang .side .lzw'), row = n => txt($$('.dlg .lzr').find(r => txt($('b', r)) === N(n)));
      await locReady(); locRow('SAIN').click(); await w(() => txt('#scr-lang .side h2') === N('SAIN'));
      ok('写死的窗口先说清楚', /按 F6 打开的窗口还是英文文字写在程序里，AI 译不了/.test(side()) && /还没查过/.test(side()));
      $('#scr-lang .side [data-act=lz-look]').click(); ok('四步', await w(() => $$('.side .lzs li').length === 4 && $('.side .lzs .spin'))); ok('查的时候不能再点，能停', $('.side [data-act=lz-look]').disabled && $('.side [data-act=lz-halt]'));
      ok('就地给结果', await w(() => /有社区汉化SAIN 汉化补丁 v3，独立插件/.test(side()) && /今天 \d+:\d+ 查过/.test(side()))); ok('就在眼前就不弹提示', !/SAIN：/.test(txt('#toasts')));
      const f = calls('mod_loc_find')[0]; ok('带上模型', f.provider === 'demo' && f.model === 'mini' && f.guid === 'me.sol.sain' && f.runId);
      $('#scr-lang .side [data-act=lz-ev]').click(); ok('有依据', await w(() => /本机文件设置文件是英文.*Forge 页面.*GitHub 仓库.*论坛和网页有一份社区汉化/.test(txt('.side .fold.open')))); ok('能打开网页', $('.side [data-act=ext]')?.dataset.url === 'https://example.com/sain-zh');
      $('.head [data-act=lz-find]').click(); await w(() => $('.dlg .lzr')); const names = () => $$('.dlg .lzr').map(r => txt($('b', r))).join();
      ok('只列还缺中文的', names().split(',').sort().join() === `Demo HUD,Raid Timer,${N('SAIN')},Waypoints`); ok('查过的不再勾', /已选 3 个，只发送模组名、作者和公开资料/.test(txt('.dlg .df'))); ok('会上网', /使用 演示模型 mini，会上网搜索/.test(txt('.dlg .db')));
      inTop('[data-act=lz-sonly][data-v=all]').click(); ok('也能全部再查', await w(() => $$('.dlg .lzr').length === 9)); for (const n of ['SAIN', 'Demo Tasks']) $('.ck', $$('.dlg .lzr').find(r => txt($('b', r)) === N(n))).click();
      inTop('[data-act=lz-sgo]').click(); ok('进行中', await w(() => txt('.dlg h2') === '正在查找' && /正在看/.test(txt('.dlg .lzl')) && /正在查找 \d \/ 5/.test(txt('.head [data-act=lz-find]')))); ok('查完', await w(() => txt('.dlg h2') === '查完了', 15000));
      ok('五种结果', /1 个自带中文，1 个新版才有，1 个有社区汉化，1 个没查到，1 个没查成/.test(txt('.dlg .df')) && txt('.dlg .df')); ok('不写成不支持', !/不支持/.test(txt('.dlg'))); ok('新版才有', /1\.3\.0 起自带中文/.test(row('Waypoints')));
      $('.dlg [data-act=lz-up]').click(); ok('去更新', await w(() => DLG.length === 2 && /更新/.test(txt($('h2', top()))))); closeDlg(); await sleep(250);
      $('.dlg [data-act=lz-link]').click(); ok('去关联', await w(() => DLG.length === 2 && /关联/.test(txt($('h2', top()))))); closeDlg(); await sleep(250);
      $('.dlg [data-act=lz-imp]').click(); ok('直接导入', await w(() => txt($('h2', top())) === `给 ${N('SAIN')} 导入汉化`) && /返回/.test(txt($('.df', top())))); ok('正在看结果时不再推荐去查', !inTop('[data-act=lz-mfind]')); closeDlg(); ok('回到结果', txt($('h2', top())) === '查完了');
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
      ok('查完', await w(() => txt('.dlg h2') === '查完了', 15000)); ok('没查论坛要说明', /没查到Forge 和 GitHub 上没有，论坛没有查/.test(txt($$('.dlg .lzr').find(r => txt($('b', r)) === N('SAIN'))))); ok('没有 AI 就没有翻译按钮', !$('.dlg [data-act=lz-str]')); ok('不带模型', calls('mod_loc_find').every(x => x.provider === '' && x.model === '')); closeDlg(); await sleep(250);
      locRow('SAIN').click(); await sleep(200); $('.side [data-act=lz-look]').click(); ok('说明跳过了哪一步', await w(() => /论坛和网页没有联网搜索，跳过/.test(txt('.side .lzs')))); await w(() => !LZ.look);
      window.__pick = 'E:\\Downloads\\SAIN.ZhCN-v3.zip'; $('.side [data-act=lz-imp]').click(); await w(() => DLG.length); inTop('[data-act=lz-mpick]').click(); ok('没有 Fika 就不提房主', await w(() => /独立的汉化插件/.test(txt(top()))) && !/房主/.test(txt(top())));
    }),
    /* ?ai&locmore */
    locown: suite(async ok => {
      const side = () => txt('#scr-lang .side'), pick = async n => { locRow(n).click(); await w(() => txt('#scr-lang .side h2') === N(n)); };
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
      const side = () => txt('#scr-lang .side'), pick = async n => { locRow(n).click(); await w(() => txt('#scr-lang .side h2') === N(n)); }, imp = async (n, f, v = '') => { await pick(n); await w(() => !LZ.busy); $('.side [data-act=lz-imp]').click(); await w(() => LZ.M); window.__pick = 'E:\\Downloads\\' + f; $(`[data-act=lz-mpick]${v ? `[data-v=${v}]` : ':not([data-v])'}`, top()).click(); return shown(() => LZ.M?.r && !LZ.M.ld); }, put = () => inTop('[data-act=lz-mput]');
      await locReady(); await pick('SAIN'); $('.side [data-act=lz-imp]').click(); await w(() => LZ.M); ok('先说能导入什么', /F12 译文.*独立的汉化插件.*汉化版模组/.test(txt(top())) && inTop('[data-act=lz-mgo]').disabled && !put()); closeDlg(); await sleep(250);
      ok('认出插件', await imp('SAIN', 'SAIN.ZhCN-v3.zip') && /独立的汉化插件，给 SAIN .*用.*SAIN 汉化补丁 3\.0\.0.*4\.1\.0 起，已安装的是 4\.1\.2/.test(txt(top()))); ok('联机提醒', /房主如果限定了模组名单/.test(txt(top()))); ok('会改哪些文件', /新增 SAIN\.ZhCN\.dll.*新增 zh-cn\.tsv/.test(txt(top())));
      put().click(); ok('装好', await w(() => /已安装 SAIN 汉化补丁 3\.0\.0，重启游戏后生效/.test(txt('#toasts')) && !DLG.length)); ok('详情里能管理', await w(() => /SAIN 汉化补丁 3\.0\.0按 F6 打开的窗口已经是中文/.test(side()))); ok('不再提示还是英文', !/窗口还是英文/.test(side())); await w(() => !LZ.busy);
      const s = () => $('.side [data-act=lz-plug-sw]'); s().click(); ok('停用', await w(() => /已停用，显示英文/.test(side()) && !LZ.busy && !s().disabled) && calls('mod_loc_patch_toggle')[0].on === false && /窗口还是英文/.test(side())); s().click(); ok('启用', await w(() => /已经是中文/.test(side()) && !LZ.busy && !$('.side [data-act=lz-plug-x]').disabled));
      $('.side [data-act=lz-plug-x]').click(); await w(() => DLG.length); ok('先确认', /卸载 SAIN 汉化补丁.*F12 译文不受影响/.test(txt(top()))); inTop('[data-act=dlg-ok]').click(); ok('卸载', await w(() => /已卸载 SAIN 汉化补丁/.test(txt('#toasts')) && /窗口还是英文/.test(side()))); await w(() => !LZ.busy); $$('#toasts .ta').at(-1).click(); ok('撤销卸载', await w(() => /已经是中文/.test(side())));
      $('[data-act=lz-tab][data-v=his]').click(); ok('记进安装记录', await w(() => /SAIN 汉化补丁 3\.0\.0 独立的汉化插件/.test(txt('#scr-lang tbody')) && /卸载汉化插件/.test(txt('#scr-lang tbody')))); $$('[data-act=lt-undo]').at(-1).click(); ok('撤销前说明', await w(() => /删除这个汉化插件的文件/.test(txt(top())))); inTop('[data-act=dlg-ok]').click(); ok('撤销安装', await w(() => /重启游戏后生效/.test(txt('#toasts')) && $$('#scr-lang tbody tr').at(-1).textContent.includes('已撤销'))); $('[data-act=lz-tab][data-v=mods]').click(); await w(() => locRow('SAIN'));
      ok('认出译文', await imp('SAIN', 'me.sol.sain_Manual.jsonc', 'language') && /对上 \d+ \/ \d+ 条，另外 2 条文件里没有/.test(txt(top())) && txt($('.lzt3 p', top()))); ok('先看内容', $$('.lzi', top()).length > 10 && /AI 译文会保留/.test(txt(top())) && /游戏开着也能装/.test(txt($('.df', top())))); put().click(); ok('用上社区的', await w(() => /已安装 SAIN .*的 F12 译文，游戏里按 F12 查看/.test(txt('#toasts')) && /正在使用社区汉化/.test(side()))); await w(() => !LZ.busy); $$('#toasts .ta').at(-1).click(); ok('撤销', await w(() => !/正在使用社区汉化/.test(side())));
      ok('替换本体', await imp('SAIN', 'SAIN-4.1.0-汉化版.7z') && /会替换模组本体.*版本对不上汉化版是 4\.1\.0，已安装的是 4\.1\.2/.test(txt(top())) && put().disabled); inTop('[data-change=lz-mok]').click(); ok('勾了才能点', await w(() => !put().disabled)); put().click(); ok('说明会失效', await w(() => /SAIN .*更新后会失效/.test(side()) && !$('.side [data-act=lz-plug-sw]'))); await w(() => !LZ.busy);
      $('.side [data-act=lz-plug-x]').click(); await w(() => DLG.length); inTop('[data-act=dlg-ok]').click(); ok('换回原版', await w(() => /已换回原版 SAIN/.test(txt('#toasts')) && !/更新后会失效/.test(side()))); await w(() => !LZ.busy); $$('#toasts .ta').at(-1).click(); ok('撤销就是再换上', await w(() => /更新后会失效/.test(side()) && calls('community_redo').length === 1));
      ok('版本一致就不提版本', await imp('SAIN', 'SAIN-4.1.2-汉化版.7z') && !/版本/.test(txt($('.lzc2', top()))) && !$('.note.bad', top())); closeDlg(); await sleep(250);
      ok('选错模组', await imp('SAIN', 'waypoints-zh.jsonc') && /这是给 Waypoints 的汉化，不是 SAIN .*的/.test(txt(top()))); inTop('[data-act=lz-mto]').click(); ok('换到对的模组', await w(() => LZ.M.r.kind === 'text' && !LZ.M.ld && txt($('h2', top())) === '给 Waypoints 导入汉化') && calls('mod_loc_read').at(-1).token); closeDlg(); await sleep(250);
      ok('同一个模组的另一个插件不算选错', await imp('Looting Bots', 'looting-debug.jsonc', 'language') && LZ.M.r.kind === 'text' && LZ.M.r.guid === 'com.lootingbots.debug'); closeDlg(); await sleep(250);
      ok('认不出', await imp('SAIN', 'readme.zip') && /没有认出汉化内容.*说明\.txt/.test(txt(top())) && !put()); set(inTop('[data-bind="LZ.M.url"]'), 'https://example.com/123.html'); await shown(() => !LZ.M.r); inTop('[data-act=lz-mgo]').click(); ok('网页要先下载', await w(() => /这是网页，不是能直接下载的文件example\.com/.test(txt(top())) && inTop('[data-act=ext]')));
      set(inTop('[data-bind="LZ.M.url"]'), 'E:\\坏的.zip'); await shown(() => !LZ.M.r); inTop('[data-act=lz-mgo]').click(); ok('读不出来说明原因', await w(() => /没有读出来压缩包损坏/.test(txt(top())))); closeDlg(); await sleep(250);
      $('[data-act=lz-tab][data-v=add]').click(); await w(() => $('[data-bind="LT.url"]')); set($('[data-bind="LT.url"]'), 'E:\\Downloads\\SAIN.ZhCN-v3.zip'); await w(() => !$('[data-act=lt-go]').disabled); $('[data-act=lt-go]').click(); ok('添加汉化页也认得', await w(() => /识别为 SAIN 的汉化里面有程序文件/.test(txt('#scr-lang')))); $('[data-act=lt-dll]').click(); ok('走同一个窗口', await w(() => /独立的汉化插件，给 SAIN .*用/.test(txt(top())))); put().click(); ok('装好后清空', await w(() => !DLG.length && !LT.url && !/识别为/.test(txt('#scr-lang'))));
      ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    pages: suite(async ok => {
      const off = () => $$('.mpg .btn').filter(b => b.disabled).length, say = () => txt('.stk3 .sec .dim'), y = () => $('#h-ends').getBoundingClientRect().top;
      await ready(); go('launch'); ok('没启动时也列出来，不能点', await w(() => $$('.mpg li').length === 3 && off() === 3) && say() === '启动服务端后可以打开'); const a = y();
      await canLaunch(); await startOne('server'); ok('启动了、还没就绪时不能点', await w(() => calls('mod_pages').some(x => x.up) && say() === '服务端就绪后可以打开') && off() === 3); ROLE.web = true;
      ok('就绪后自动变成能点', await w(() => !off() && say() === '在浏览器里打开')); ok('下面的内容没有挪动', y() === a);
      const names = $$('.mpg b').map(x => x.textContent).join(); ok('用模组页的名称，对不上时用模组自己报的', names === "Acid's Bot Placement System,MoreBots,SVM Server" && names);
      ok('写着完整网址', $$('.mpg small').map(x => x.textContent).join() === 'https://127.0.0.1:6969/botplacementsystem,https://127.0.0.1:6969/morebots,https://127.0.0.1:6969/svm');
      const n = calls('mod_pages').length; await pollProcs(); await pollProcs(); ok('就绪后不再反复问', calls('mod_pages').length === n);
      $('.mpg [data-act=page-open]').click(); ok('打开', await w(() => calls('open_external').at(-1)?.url === 'https://127.0.0.1:6969/botplacementsystem' && /已在浏览器打开 Acid/.test(txt('.toasts')))); ok('记进日志', LOGS.some(l => /已在浏览器打开 .* 的网页：https/.test(l.m)));
      await control('server', 'stop'); ok('停止后不能点，列表留着', await w(() => $$('.mpg li').length === 3 && off() === 3 && say() === '启动服务端后可以打开'));
      await startOne('server'); ok('再启动又能点', await w(() => !off())); go('mods'); await sleep(300); go('launch'); ok('切走再回来还在', await w(() => $$('.mpg li').length === 3 && !off()));
      $('[data-act=launch-help]').click(); ok('说明里有', await w(() => /带自己的设置网页/.test(txt(top())))); closeDlg(); ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    pagesfar: suite(async ok => {
      const off = () => $$('.mpg .btn').filter(b => b.disabled).length, say = () => txt('.stk3 .sec .dim');
      await ready(); go('launch'); await w(() => $('.seq')); await sleep(400); ok('还没连过，不知道有哪些', !$('.mpg') && !calls('mod_pages').length);
      await canLaunch(); $('#scr-launch [data-act=launch-all]').click(); ok('连上后列出来', await w(() => $$('.mpg li').length === 3 && !off())); ok('用那台电脑的地址', /https:\/\/192\.168\.1\.20:6969\/svm/.test(txt('.mpg')));
      ok('不拿本机的模组去对', $$('.mpg b').some(x => x.textContent === 'server') && !/MoreBots/.test(txt('.mpg'))); await w(() => !LN.running); await control('all', 'stop'); ok('断开后留着上次的，不能点', await w(() => $$('.mpg li').length === 3 && off() === 3 && say() === '连上服务器后可以打开'));
      await farSet(false); ok('改回这台电脑就换成本机的', await w(() => /127\.0\.0\.1:6969\/svm/.test(txt('.mpg')) && /MoreBots/.test(txt('.mpg'))));
    }),
    pagesno: suite(async ok => {
      await ready(); go('launch'); await w(() => calls('mod_pages').length); await sleep(400); ok('不占地方', !$('.mpg') && $$('.stk3 h2').map(x => x.textContent).join() === '游戏目录,建议处理,最近安装'); ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?running */
    locrun: suite(async ok => {
      await locReady(); locRow('SAIN').click(); await w(() => txt('#scr-lang .side h2') === N('SAIN')); const open = async f => { $('.side [data-act=lz-imp]').click(); await w(() => LZ.M); window.__pick = 'E:\\' + f; inTop('[data-act=lz-mpick]').click(); await shown(() => LZ.M?.r && !LZ.M.ld); };
      await open('SAIN.ZhCN-v3.zip'); ok('要先停止', inTop('[data-act=lz-mput]').disabled && /程序正在运行，先停止再装/.test(txt($('.df', top())))); closeDlg(); await sleep(250); await open('sain.jsonc'); ok('译文可以装', !inTop('[data-act=lz-mput]').disabled); inTop('[data-act=lz-mput]').click(); ok('装好', await w(() => /已安装 SAIN .*的 F12 译文/.test(txt('#toasts'))));
    }),
    /* ?ai&locfresh */
    locai: suite(async ok => {
      await locReady(); const it = n => AIT.get(n), j = x => x.list.map(l => [].concat(l).join('=')).join('｜'), fail = async f => { try { await f(); return ''; } catch (e) { return e.message; } };
      const a = await it('list_mod_translations').run({}); ok('汉化情况', /没装它/.test(a.d.f12_plugin) && a.d.mods.some(m => m.mod === N('SAIN')) && a.s + '；' + a.d.f12_plugin);
      ok('没译文时不能安装', /还没有译文/.test(await fail(() => it('manage_mod_translations').plan({ action: 'install', mods: ['SAIN'] }))));
      const fd = await it('find_mod_chinese').run({ mods: ['Waypoints'] }); ok('查有没有中文', it('find_mod_chinese').level === 'read' && fd.s === '1.3.0 起自带中文' && fd.list.length === 4 && fd.d.searched_web === false && fd.list.join('｜')); const f2 = await it('find_mod_chinese').run({ mods: ['SAIN', 'Waypoints'] }); ok('一次查几个', /2 个模组，1 个有现成的中文/.test(f2.s) && /F6/.test(f2.d.mods[0].still_english) && !DLG.length && !txt('#toasts'));
      ok('没有设置界面的说清楚', await fail(() => it('read_mod_translation').run({ mod: D.unified.find(x => !lzMods('main').some(m => m.it === x)).name })));
      const p = await it('translate_mod_settings').plan({ mods: ['SAIN'] }); ok('翻译前列出内容和模型', /SAIN.*条，约 \d+ 次请求.*mini/.test(j(p)) && j(p));
      const r = await it('translate_mod_settings').run({ mods: ['SAIN'] }, p); ok('翻译完说还没有安装', /还没有安装/.test(r.s) && r.d.next && r.s); ok('没动游戏目录', !calls('mod_loc_install').length);
      const c = await it('read_mod_translation').run({ mod: 'SAIN', query: 'flashlight' }); ok('按文字查找', c.d.rows.length === 1 && c.d.rows[0].zh && c.list.join());
      ok('条目写错时提示', /先用 read_mod_translation/.test(await fail(() => it('edit_mod_translation').plan({ mod: 'SAIN', items: [{ key: 'x|y', zh: '1' }] }))));
      const q = { mod: 'SAIN', items: [{ key: c.d.rows[0].key, zh: '手电致盲' }] }, p2 = await it('edit_mod_translation').plan(q); ok('修改前列出', j(p2)); await it('edit_mod_translation').run(q, p2);
      const s = calls('mod_loc_save').at(-1); ok('记成自己改的，说明不变', s.by === 'me' && s.items.length === 1 && s.items[0].z === '手电致盲' && s.items[0].dz === (c.d.rows[0].about_zh || '')); ok('读回来是新的', (await it('read_mod_translation').run({ mod: 'SAIN', query: '手电致盲' })).d.rows[0]?.source);
      const i = { action: 'install', mods: ['SAIN'] }, p3 = await it('manage_mod_translations').plan(i); ok('安装要确认，说明一起装插件', it('manage_mod_translations').level === 'change' && /F12 中文插件.*github/.test(j(p3)) && j(p3)); const r3 = await it('manage_mod_translations').run(i, p3); ok('装好了', lzState(lzMods('main').find(m => m.name === N('SAIN'))).at && r3.list.join());
      for (const [action, on] of [['disable', false], ['enable', true]]) { const b = { action, mods: ['SAIN'] }; await it('manage_mod_translations').run(b, await it('manage_mod_translations').plan(b)); ok(action, calls('mod_loc_toggle').at(-1).on === on); }
      const u = { action: 'uninstall', mods: ['SAIN'] }; await it('manage_mod_translations').run(u, await it('manage_mod_translations').plan(u)); ok('卸载', !lzState(lzMods('main').find(m => m.name === N('SAIN'))).at); ok('没有弹窗', !DLG.length);
      ok('再卸载就说没装', /没有装汉化/.test(await fail(() => it('manage_mod_translations').plan(u)))); ok('没有错误', !LOGS.some(l => l.c === 'err') || LOGS.filter(l => l.c === 'err').map(l => l.m).join());
    }),
    locnone: suite(async ok => {
      await w(() => D.state && D.unified.length); go('lang'); ok('空状态', await w(() => /还没有带设置界面的模组/.test(txt('.lzt~.empty'))) && /没有带设置界面的模组/.test(txt('.lzp')));
      $('[data-act=lz-tab][data-v=add]').click(); ok('添加汉化', await w(() => /SPT 官方中文语言库/.test(txt('#scr-lang')) && $('[data-bind="LT.url"]') && $('[data-act=lib-lang]') && $('#ltJsonFile'))); $('[data-act=lt-refs]').click(); ok('去哪里找', await w(() => $$('#scr-lang [data-act=ext]').length === 6)); $('[data-act=lz-tab][data-v=his]').click(); ok('没有记录', await w(() => /还没有安装过汉化/.test(txt('#scr-lang'))));
    }),
    core: suite(async ok => {
      await ready(); go('mods'); await w(() => $$('#scr-mods tbody tr').length > 0);
      const row = $$('#scr-mods tbody tr').find(r => r.textContent.includes('sptushonka-prepatch'));
      ok('列表带强制核心标签与被顶替提示', !!row && !!row.querySelector('.utag.core') && /核心/.test(row.querySelector('.utag.core').textContent) && /已被 Chinese PrePatch Fix 替换/.test(row.textContent) && !row.querySelector('.sw'));
      const helper = $$('#scr-mods tbody tr').find(r => r.textContent.includes('Chinese PrePatch Fix'));
      ok('替换模组自身正常独立显示且可开关', !!helper && !helper.querySelector('.utag.core') && !!helper.querySelector('.sw'));
      row.click(); await w(() => $('.side h2')?.textContent === 'sptushonka-prepatch');
      ok('详情显示核心标签、不可卸载说明与替换卡片', !!$('.side .utag.core') && !$('.side [data-act=mod-rm]') && /SPT 核心组件，不能在这里关闭或卸载/.test(txt('.side')) && /已被「Chinese PrePatch Fix」替换/.test(txt('.side')) && !!$('.side [data-act=core-restore]'));
      $('.side [data-act=tag-pick]').click(); await w(() => DLG.length);
      ok('标签弹窗里核心标签锁定不可取消', !!top().querySelector('.pk.sys input[disabled][checked]') && /系统强制，不可更改/.test(txt(top())));
      const inp = top().querySelector('input.fld'); inp.value = '核心'; inp.dispatchEvent(new Event('input', { bubbles: true })); await sleep(80);
      ok('不能新建名为核心的自定义标签', !top().querySelector('[data-act=tp-new]'));
      closeDlg(); await w(() => !DLG.length);
      helper.click(); await w(() => $('.side h2')?.textContent === 'Chinese PrePatch Fix');
      ok('替换模组详情列出替换的核心文件', /替换核心/.test(txt('.side')) && /sptushonka-prepatch\.dll/.test(txt('.side')) && !!$('.side [data-act=mod-rm]'));
      row.click(); await w(() => $('.side h2')?.textContent === 'sptushonka-prepatch');
      $('.side [data-act=core-restore]').click(); await w(() => DLG.length);
      ok('恢复原版先确认', /恢复 sptushonka-prepatch 原版核心文件/.test(txt(top())));
      inTop('[data-act=dlg-ok]').click();
      ok('恢复后被顶替提示消失但核心标签与保护保留', await w(() => !$('.side [data-act=core-restore]') && !!$('.side .utag.core') && !$('.side [data-act=mod-rm]') && /已恢复 sptushonka-prepatch 原版核心文件/.test(txt('#toasts'))));
      $('[data-act=mods-sub][data-v=tag]').click(); await w(() => $('.cats'));
      ok('分类页置顶系统强制核心分类', /核心/.test(txt('.cats')) && /系统强制/.test(txt('#scr-mods .view')) && !$('[data-act=tag-edit]') && !$('[data-act=tag-del]'));
      ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?noarc=1 */
    arcempty: suite(async ok => {
      await ready();
      $('[data-act=mods-sub][data-v=arc]').click();
      await w(() => /还没有设置模组压缩包目录/.test(txt('#scr-mods')));
      ok('未设置提示与按钮', /未设置压缩包目录/.test(txt('.pth')) && /选择目录…/.test(txt('[data-act=arc-dir]')) && $('[data-act=arc-refresh]').disabled && /选择压缩包目录…/.test(txt('.empty')));
      $('[data-act=arc-dir]').click();
      await w(() => DLG.length && $$('.fdl [data-act=fd-pick]').length >= 2);
      ok('初始弹出此电脑磁盘列表', /选择模组压缩包目录/.test(txt('.dlg h2')) && /此电脑/.test(txt('.cr')) && !$('[data-act=fd-ok]').disabled === false);
      inTop('[data-act=dlg-x]').click(); await w(() => !DLG.length);
      go('lib'); await w(() => $$('.li button').length > 0);
      $$('.li button')[0].click(); await w(() => $('[data-act=lib-dl]:not([disabled])'));
      $('[data-act=lib-dl]').click();
      await w(() => DLG.length && /选择模组压缩包目录/.test(txt('.dlg h2')));
      ok('模组库下载前引导选择目录', /选择模组压缩包目录/.test(txt('.dlg h2')));
      $$('.fdl [data-act=fd-pick]')[1].click(); await sleep(60); inTop('[data-act=fd-ok]').click();
      ok('选好目录后自动保存并继续', await w(() => D.state.archiveDir === 'E:\\' && D.state.archiveDirExists === true));
      ok('没有错误', !LOGS.some(l => l.c === 'err'));
    }),
    /* ?badarc=1 */
    arcbad: suite(async ok => {
      await ready();
      $('[data-act=mods-sub][data-v=arc]').click();
      await w(() => /压缩包目录不存在/.test(txt('#scr-mods')));
      ok('失效目录提示与重选按钮', /E:\\Missing\\downloads/.test(txt('.pth')) && /重新选择目录…/.test(txt('.empty')));
      $('[data-act=arc-dir]').click();
      await w(() => DLG.length && $$('.fdl [data-act=fd-pick]').length > 0);
      ok('自动回退且无读取报错', !/无法读取这个目录/.test(txt('.dlg')) && /原目录不存在/.test(txt('.dlg')) && /E:/.test(txt('.cr')));
      inTop('[data-act=fd-go][data-p=""]').click(); await w(() => $$('.fdl [data-act=fd-pick]').some(b => b.dataset.p === 'D:\\\\'));
      inTop('[data-act=fd-go][data-p="D:\\\\"]').click(); await w(() => $$('.fdl [data-act=fd-pick]').some(b => b.dataset.p === 'D:\\\\Denied'));
      inTop('[data-act=fd-go][data-p="D:\\\\Denied"]').click(); await w(() => /无法读取这个目录/.test(txt('.dlg')));
      ok('报错时保留上一级并禁用确认', !inTop('.df [data-act=fd-go]').disabled && inTop('[data-act=fd-ok]').disabled && /回到此电脑/.test(txt('.fdl')));
      inTop('.fdl [data-act=fd-go][data-p=""]').click(); await w(() => $$('.fdl [data-act=fd-pick]').some(b => b.dataset.p === 'E:\\\\'));
      $$('.fdl [data-act=fd-pick]').find(b => b.dataset.p === 'E:\\').click(); await sleep(60); inTop('[data-act=fd-ok]').click();
      ok('回到此电脑并重新选定目录', await w(() => D.state.archiveDir === 'E:\\' && D.state.archiveDirExists === true && !/压缩包目录不存在/.test(txt('#scr-mods'))));
      ok('只产生预期的 Denied 读取错误', LOGS.filter(l => l.c === 'err').length === 1 && /拒绝访问/.test(LOGS.find(l => l.c === 'err').m));
    }),
  };
  return Object.keys(T).join(' ');
})();
