'use strict';
// 排布检查：侧边和顶部两种导航、几种窗口大小，把每个页面都打开一遍，找出挤出去、被切掉、叠在一起的内容。
// 用本机 Chrome 或 Edge 无头运行，约一分钟：
//   node scripts/ui-preview/layout.js            全部页面
//   node scripts/ui-preview/layout.js 存档 模组   只看名字里带这些字的
//   Q=nofika=1 THEME=dark PORT=5191 node …       没有 Fika 端、深色；同时跑几份时端口要不同
//   SHOT=目录 node …                             每个页面存一张图
// 「!!」开头的是有问题的，没有就是通过。三种问题：
//   横向滚动  不该左右滚的区域放不下，出现横向滚动条或者被切掉
//   出界      按钮、文字跑到窗口或所在区域外面
//   重叠      两段文字或两个按钮叠在一起
process.env.PORT ||= '5192';
const fs = require('fs'), path = require('path');
const { open, PORT, EXE, SAIN } = require('./smooth.js');

// 1143×715 是 2000 像素宽的窗口配 175% 缩放；最后两个比允许的最小窗口还小，屏幕放不下时才会遇到
const SIZES = [[1460, 950], [1301, 800], [1143, 715], [1120, 720], [1024, 700], [960, 640]];
const PAGE = [
  ['启动', `go('launch')`],
  ['启动 · 对局详情', `go('launch');for(let i=0;i<50&&!$('[data-act=rec-open]:not([disabled])');i++)await new Promise(r=>setTimeout(r,60));$('[data-act=rec-open]').click()`, `closeDlg()`],
  ['模组 · 已安装', `MU.sub='inst';go('mods');rerender('mods')`],
  ['模组 · 分类', `MU.sub='tag';go('mods');rerender('mods')`],
  ['模组 · 压缩包', `MU.sub='arc';go('mods');rerender('mods')`],
  ['模组 · 安装记录', `MU.sub='his';go('mods');rerender('mods')`],
  ['模组 · 选了几个', `MU.sub='inst';go('mods');rerender('mods');pickMods(D.unified.filter(canBatch).slice(0,3).map(i=>i.id),true)`, `pickMods([...MU.msel],false)`],
  ['模组 · 方案', `MU.sub='plan';go('mods');rerender('mods')`],
  ['模组 · 换方案窗口', `MU.sub='plan';go('mods');rerender('mods');await new Promise(r=>setTimeout(r,80));ACT['pl-go']({dataset:{id:'solo'}})`, `closeDlg()`],
  ['模组 · 存成方案窗口', `MU.sub='plan';go('mods');rerender('mods');ACT['pl-edit']({dataset:{}})`, `closeDlg()`],
  ['命名 · 压缩包', `MU.sub='arc';go('mods');rerender('mods');nmOpen('arc');nmTop().tidy=true;nmTop().items.forEach((i,k)=>Object.assign(i,{st:'ok',zh:'一个比较长的中文名称',en:'A Rather Long English Mod Name',v:'1.2.0-beta.3',by:['forge','github','web','guess'][k%4],td:k%2?{state:'ok'}:{state:'fix',moves:[{from:'CombatSounds-main\\\\client\\\\sounds\\\\',to:'BepInEx\\\\plugins\\\\CombatSounds\\\\sounds\\\\',files:36}]}}));nmTop().x=nmTop().items[0].id;nmDraw()`, `closeDlg()`],
  ['命名 · 模组', `MU.sub='inst';go('mods');rerender('mods');nmOpen('mod')`, `closeDlg()`],
  ['命名 · 单个模组', `MU.sub='inst';go('mods');rerender('mods');ACT['nm-one']({dataset:{id:D.unified.find(x=>x.anyInstalled).id}})`, `closeDlg()`],
  ['存档', `go('save')`],
  ['存档 · 同步窗口', `go('save');for(let i=0;i<80&&!$('[data-act=sy-open]');i++)await new Promise(r=>setTimeout(r,60));$('[data-act=sy-open]')?.click();for(let i=0;i<80&&DLG.length&&!SY.v;i++){await new Promise(r=>setTimeout(r,60));if(!SY.from)$('[data-change=sy-pick]')?.click()}`, `closeDlg()`],
  ['联机 · 不再使用 Fika 端窗口', `go('fika');await new Promise(r=>setTimeout(r,200));$('[data-act=fk-off]')?.click();for(let i=0;i<60&&!DLG.length&&hasFika();i++)await new Promise(r=>setTimeout(r,60))`, `closeDlg()`],
  ['存档 · 删除窗口', `go('save');for(let i=0;i<80&&!$('[data-act=sv-del]');i++)await new Promise(r=>setTimeout(r,60));$('[data-act=sv-del]').click()`, `closeDlg()`],
  ['存档 · 检查的明细', `go('save');SV.rows=true;rerender('save');for(let i=0;i<80&&!$('[data-act=sv-rows]');i++)await new Promise(r=>setTimeout(r,60))`, `SV.rows=false`],
  ['模组库', `go('lib')`],
  ['汉化 · 模组汉化', `LZ.tab='mods';go('lang');for(let i=0;i<50&&!$('.lzt .tn');i++)await new Promise(r=>setTimeout(r,60));if(LZ.ck.size<2)$$('.lzt tbody .ck').slice(0,2).forEach(e=>e.click())`, `LZ.ck.clear()`],
  ['汉化 · 添加汉化', `LZ.tab='add';go('lang');LT.refs=true;rerender('lang')`],
  ['汉化 · 安装记录', `LZ.tab='his';go('lang');rerender('lang')`, `LZ.tab='mods'`],
  ['汉化 · 翻译窗口', `go('lang');lzPick()`, `closeDlg()`],
  ['汉化 · 查看内容', `go('lang');lzOpen(${SAIN},'main');for(let i=0;i<50&&!$('.dlg .lzg');i++)await new Promise(r=>setTimeout(r,60));$$('.dlg [data-act=lz-ed]')[1].click()`, `closeDlg()`],
  ['汉化 · 详情里的查找结果', `LZ.tab='mods';go('lang');for(let i=0;i<50&&!$('.lzt .tn');i++)await new Promise(r=>setTimeout(r,60));LZ.sel=${SAIN};LZ.ev=true;rerender('lang');if(!lzHit(lzMod(LZ.sel,'main')))await lzLook([LZ.sel],'main',{one:true})`, `LZ.ev=false`],
  ['汉化 · 查找窗口', `go('lang');lzFind()`, `closeDlg()`],
  ['汉化 · 查找的结果', `go('lang');lzFind();await lzLook(lzMods('main').map(m=>m.id),'main')`, `closeDlg()`],
  ['汉化 · 导入窗口', `go('lang');lzImp(${SAIN})`, `closeDlg()`],
  ['汉化 · 导入译文', `go('lang');lzImp(${SAIN});lzImpRead('E:\\\\a.jsonc');for(let i=0;i<50&&!LZ.M?.r;i++)await new Promise(r=>setTimeout(r,60))`, `closeDlg()`],
  ['汉化 · 导入插件', `go('lang');lzImp(${SAIN});lzImpRead('E:\\\\SAIN.ZhCN-v3.zip');for(let i=0;i<50&&!LZ.M?.r;i++)await new Promise(r=>setTimeout(r,60))`, `closeDlg()`],
  ['汉化 · 替换本体', `go('lang');lzImp(${SAIN});lzImpRead('E:\\\\SAIN-4.1.0-汉化版.7z');for(let i=0;i<50&&!LZ.M?.r;i++)await new Promise(r=>setTimeout(r,60))`, `closeDlg()`],
  ['汉化 · 怎么用', `go('lang');ACT['lz-help']()`, `closeDlg()`],
  ['联机', `go('fika')`],
  ['联机 · 别的电脑上的服务端', `go('fika');if(!srvOnly()){await farSet(true);Object.assign(FAR,{st:'diff',v:'4.1.6',local:'4.1.5'});rerender('fika')}`],
  ['启动 · 别的电脑上的服务端', `go('launch');if(!srvOnly()){LN.fail='192.168.1.99:6969 没有回应。确认那台电脑开着、服务端已经启动，并且防火墙放行了这个端口。';LN.farBad=true;rerender('launch')}`, `LN.fail='';LN.farBad=false;if(farOn())await farSet(false)`],
  ['启动 · 朋友还连着', `go('launch');if(PS.p){PS.p.guests=true;for(const k of ['server','headless'])PS.p.groups[k]={...PS.p.groups[k],status:'running',running:true,count:1};rerender('launch')}`, `await pollProcs()`],
  ['AI 助手', `go('ai')`],
  ['设置', `go('set')`],
  ['设置 · 访问令牌窗口', `go('set');ACT['tk-open']()`, `closeDlg()`],
  ['设置 · 上报过的问题', `go('set');await loadReceipts();ACT['rc-open']()`, `closeDlg()`],
  ['安装 SPT', `go('setup')`],
  ['版本', `go('spt');verOpen();for(let i=0;i<60&&!VP.ov;i++)await new Promise(r=>setTimeout(r,60))`],
  ['版本 · 更新补丁', `verOpen(newerSpts()[0].v);for(let i=0;i<80&&!(VP.chk[VP.on]?.st==='ok'&&$('.sgr'));i++)await new Promise(r=>setTimeout(r,60))`],
  ['版本 · 更新大版本', `verOpen(newerSpts().at(-1).v);for(let i=0;i<80&&!(VP.chk[VP.on]?.st==='ok'&&$('.sgr'));i++)await new Promise(r=>setTimeout(r,60))`],
  ['版本 · 模组清单', `verOpen(newerSpts().at(-1).v);for(let i=0;i<80&&!(VP.chk[VP.on]?.st==='ok'&&$('.sgr'));i++)await new Promise(r=>setTimeout(r,60));$('.vact').scrollIntoView()`],
  ['日志打开', `MU.sub='inst';go('mods');rerender('mods');setLogOpen(true)`, `setLogOpen(false)`],
  ['日志 · 以前的', `go('set');setLogOpen(true);await loadLogDays();await setLogDay(LG.days.at(-1))`, `setLogDay('');setLogOpen(false)`],
];

/** 在页面里执行：返回这一屏的问题 */
function inspect() {
  const app = document.querySelector('#app'), out = new Set(), W = innerWidth, narrow = W <= 1000;
  const label = e => e.tagName.toLowerCase() + (typeof e.className === 'string' && e.className ? '.' + e.className.trim().split(/\s+/)[0] : '') + '「' + (e.getAttribute('aria-label') || e.textContent || '').replace(/\s+/g, ' ').trim().slice(0, 14) + '」';
  const seen = e => e.checkVisibility({ visibilityProperty: true, opacityProperty: true }) && e.offsetWidth !== 0;
  const boxes = [];
  // 有弹窗时只看弹窗，它本来就盖在页面上面
  const dlg = [...document.querySelectorAll('#dlgRoot .dlg')].at(-1);
  for (const root of dlg ? [dlg] : document.querySelectorAll('#rail,.screen:not([hidden]),#log.open,#foot')) for (const e of [root, ...root.querySelectorAll('*')]) {
    if (e.closest('svg,.wg,.sr') || !seen(e)) continue;
    const s = getComputedStyle(e), r = e.getBoundingClientRect(), button = e.matches('button,input,select');
    if (s.overflowX !== 'visible' && e.scrollWidth > e.clientWidth + 1 && s.textOverflow !== 'ellipsis' && !button && !e.matches('.tw,.tags,.utags,.who,textarea')) out.add(`横向滚动 ${label(e)}：内容宽 ${e.scrollWidth}，只有 ${e.clientWidth}`);
    // 放不下又不能滚动，下面的内容看不到也点不到
    if (s.overflowY === 'hidden' && !button && e.scrollHeight > e.clientHeight + 2 && s.webkitLineClamp === 'none' && !e.matches('.tags,.utags')) out.add(`切掉下面 ${label(e)}：内容高 ${e.scrollHeight}，只有 ${e.clientHeight}`);
    // 自己带文字的元素，按文字真正占的位置算
    const text = [...e.childNodes].filter(n => n.nodeType === 3 && n.nodeValue.trim());
    if (!text.length && !button) continue;
    let rects = [r];
    if (!button) { const g = document.createRange(); g.setStartBefore(text[0]); g.setEndAfter(text.at(-1)); rects = [...g.getClientRects()]; }
    // 被外层切掉的部分看不见
    const clip = [-1e6, -1e6, 1e6, 1e6]; let scroll = false;
    for (let p = button ? e.parentElement : e; p && p !== app.parentElement; p = p.parentElement) {
      const c = getComputedStyle(p); if (c.overflowX === 'visible' && c.overflowY === 'visible') continue;
      const q = p.getBoundingClientRect();
      clip[0] = Math.max(clip[0], q.x); clip[1] = Math.max(clip[1], q.y); clip[2] = Math.min(clip[2], q.right); clip[3] = Math.min(clip[3], q.bottom);
      if (/auto|scroll/.test(c.overflowX) && p.scrollWidth > p.clientWidth + 1) scroll = true;
    }
    for (const q of rects) {
      if (q.width < 1) continue;
      const v = [Math.max(q.x, clip[0]), Math.max(q.y, clip[1]), Math.min(q.right, clip[2]), Math.min(q.bottom, clip[3])];
      if (button && !scroll && (q.right > Math.min(W, clip[2]) + 1 || q.x < Math.max(0, clip[0]) - 1)) out.add(`出界 ${label(e)}：${Math.round(q.x)} 到 ${Math.round(q.right)}`);
      else if (v[2] > W + 1 || v[0] < -1) out.add(`出界 ${label(e)}：${Math.round(v[0])} 到 ${Math.round(v[2])}`);
      if (v[2] - v[0] > 1 && v[3] - v[1] > 1) boxes.push([e, v]);
    }
  }
  // 批量操作栏、窄窗口的底栏本来就浮在内容上面；输入框里的图标和清除按钮也是
  const lift = e => { if (e.closest('.srch,label')) return true; for (let p = e; p && p !== app; p = p.parentElement) if (/sticky|fixed/.test(getComputedStyle(p).position)) return true; return false; };
  for (let i = 0; i < boxes.length; i++) for (let j = i + 1; j < boxes.length; j++) {
    const [a, p] = boxes[i], [b, q] = boxes[j];
    if (a.contains(b) || b.contains(a)) continue;
    const w = Math.min(p[2], q[2]) - Math.max(p[0], q[0]), h = Math.min(p[3], q[3]) - Math.max(p[1], q[1]);
    if (w > 2 && h > 5 && !lift(a) && !lift(b)) out.add(`重叠 ${label(a)} 和 ${label(b)}：${Math.round(w)}×${Math.round(h)}`);
  }
  if (document.documentElement.scrollWidth > W + 1) out.add(`横向滚动 整个窗口：内容宽 ${document.documentElement.scrollWidth}，窗口 ${W}`);
  if (!narrow && app.classList.contains('top')) { const h = document.querySelector('#rail').offsetHeight; if (h > 60) out.add(`顶部导航折行了：高 ${h}`);
    for (const e of document.querySelectorAll('#rail li,#rail button')) if (e.offsetWidth) { const g = document.createRange(); g.selectNodeContents(e); const y = [...g.getClientRects()].filter(r => r.width > 1 && r.height > 9).map(r => (r.top + r.bottom) / 2); if (Math.max(...y) - Math.min(...y) > 8) out.add(`折行 ${label(e)}`); } }
  return [...out];
}

async function main() {
  if (!EXE) { console.error('没有找到 Chrome 或 Edge，用环境变量 CHROME 指定'); process.exit(2); }
  process.env.PORT = String(PORT); require('./server.js');
  const shot = process.env.SHOT;
  if (shot) fs.mkdirSync(shot, { recursive: true });
  const only = process.argv.slice(2), pages = PAGE.filter(p => !only.length || only.some(k => p[0].includes(k))), errs = new Set(), lines = [];
  const jobs = SIZES.flatMap(s => ['side', 'top'].map(l => [s, l]));
  await Promise.all([0, 1, 2].map(async n => {
    const c = await open(n, errs);
    while (jobs.length) {
      const [[w, h], lay] = jobs.shift(), tag = `${w}×${h} ${lay === 'top' ? '顶部' : '侧边'}`;
      await c.send('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: 1.75, mobile: false });
      await c.ev(`setLook('layout','${lay}');1`); await c.calm();
      for (const [name, run, after] of pages) {
        await c.ev(`${run};1`); await c.calm();
        // 最挤的情况：AI 助手的入口也显示，模组有上百个
        await c.ev(`$('#navAi').hidden=false;$('#navModsN').textContent='128';syncInd();1`);
        for (const b of await c.ev(`(${inspect})()`)) lines.push(`!! ${name}（${tag}）：${b}`);
        if (shot) fs.writeFileSync(path.join(shot, `${name.replace(/[ ·]+/g, '-')}-${w}-${lay}.png`), Buffer.from((await c.send('Page.captureScreenshot', { format: 'png' })).result.data, 'base64'));
        if (after) { await c.ev(`${after};1`); await c.calm(); }
      }
    }
    c.close();
  }));
  for (const e of errs) lines.push('!! 页面报错：' + e);
  if (lines.length) console.log(lines.sort().join('\n'));
  console.log(lines.length ? `有 ${lines.length} 处排布不对` : `${pages.length} 个页面、${SIZES.length} 种窗口大小、两种导航，没有发现问题`);
  process.exit(lines.length ? 1 : 0);
}
main().catch(e => { console.error(e); process.exit(1); });
