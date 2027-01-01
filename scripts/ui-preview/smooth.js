'use strict';
// 切换顺滑检查：把动画放慢 10 倍，逐帧截图，量每一种切换。用本机 Chrome 或 Edge 无头运行，约一分钟：
//   node scripts/ui-preview/smooth.js            全部切换
//   node scripts/ui-preview/smooth.js 页签 详情   只跑名字里带这些字的
//   SCALE=1 node …   显示缩放，默认 1.75（不是整数倍、又开着 ClearType 时，文字最容易露馅）
//   SIZE=1120x720 THEME=dark Q=nofika=1 PORT=5191 node …   换窗口大小、主题、演示数据；同时跑几份时端口要不同
//   SHOT=目录 node scripts/ui-preview/smooth.js   另外把中间画面存成图片
// 另外检查：过渡没放完就点也有效、连着切以最后一次为准、「减少动画」时直接换。
// 三个数，规则见 docs/DEVELOPMENT.md「动效」：
//   余量  过渡途中最空的一帧还剩多少内容（按文字和线条的明暗变化算，和切换前后较少的那个比）。低于 70% 就是「旧的没了、新的还没来」，看着像闪了一下
//   误动  切换前后都一样的地方，途中变了多少（占全部有内容的像素）。超过 2% 就是没被操作的东西跟着闪或挪了
//   过渡  途中有几帧不同的画面。0 是硬切
// 再把动画停在两个时刻各拍一张，只出现一帧的问题也逃不掉：
//   首帧  刚开始时，还没动的内容和切换前比，变了几个像素。多了就是文字的平滑方式变了
//   末帧  放完的那一刻和切换后比，变了几个像素。多了就是收尾会跳一下，比如旧画面闪回
const http = require('http'), fs = require('fs'), os = require('os'), path = require('path'), zlib = require('zlib');
const { spawn } = require('child_process');
// 一份检查最多开三个窗口，每个占一个调试端口。相邻的 PORT 不能重叠，否则两份检查会操作到对方的窗口
const PORT = Number(process.env.PORT || 5190), DBG = 9390 + (PORT - 5190) * 10, SLOW = 0.1, SCALE = Number(process.env.SCALE || 1.75), [W, H] = (process.env.SIZE || '1460x950').split('x').map(Number), THEME = process.env.THEME || 'light';
const sleep = ms => new Promise(r => setTimeout(r, ms));
const EXE = [process.env.CHROME, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/usr/bin/google-chrome', '/usr/bin/chromium'].find(f => f && fs.existsSync(f));

const DEMO = `many=20&svbad=1&svtwin=fork&spt5=1&tags=1&names=1&ai=1&plans=1${process.env.Q ? '&' + process.env.Q : ''}`;
/** 第一次打开的页面。下面的切换都先把每一页看过一遍才量，只在第一次出现的问题要另外查 */
const FRESH = ['mods', 'save', 'lib', 'lang', 'fika', 'set', 'spt', 'setup'];

/** 汉化页里 SAIN 的条目标识。读取完才有；按 GUID 找，因为显示的名称会跟着关联的来源、改过的名称变 */
const SAIN = `(await (async()=>{const f=()=>lzByGuid('me.sol.sain','main');for(let i=0;i<100&&!f();i++)await new Promise(r=>setTimeout(r,60));if(!f())throw new Error('汉化列表里没有 SAIN');return f().id})())`;
/** 名字、准备（到切换前的样子）、切换、截哪一块；move 表示内容本来就会整体平移，不算误动；look 是整屏换外观，看亮度；dir 是换了游戏目录，导航栏上的模组数量会跟着变，不算；turn 是换导航位置，滑动而不是淡化 */
const CASES = [
  ['页面：启动 → 模组', `go('launch')`, `go('mods')`, '#main', { move: 1, ind: 1, fly: 1 }],
  ['启动页：侧边，缩到导航栏', `setLook('layout','side');go('launch')`, `go('mods')`, '#app', { move: 1, fly: 1 }],
  ['启动页：侧边，从导航栏回来', `setLook('layout','side');go('mods')`, `go('launch')`, '#app', { move: 1, fly: 1 }],
  ['启动页：顶部，缩到导航栏', `setLook('layout','top');go('launch')`, `go('set')`, '#app', { move: 1, fly: 1, after: `setLook('layout','side')` }],
  ['启动页：顶部，从导航栏回来', `setLook('layout','top');go('set')`, `go('launch')`, '#app', { move: 1, fly: 1, after: `setLook('layout','side')` }],
  ['页面：模组 → 设置', `go('mods')`, `go('set')`, '#main', { move: 1, ind: 1 }],
  ['页面：存档 → 模组库', `go('save')`, `go('lib')`, '#main', { move: 1, ind: 1 }],
  ['页签：已安装 → 压缩包', `MU.sub='inst';go('mods');rerender('mods')`, `$('.tab[data-v=arc]').click()`, '#main', { move: 1 }],
  ['页签：压缩包 → 安装记录', `MU.sub='arc';go('mods');rerender('mods')`, `$('.tab[data-v=his]').click()`, '#main', { move: 1 }],
  ['页签：安装记录 → 方案', `MU.sub='his';go('mods');rerender('mods')`, `$('.tab[data-v=plan]').click()`, '#main', { move: 1, after: `MU.sub='inst'` }],
  ['筛选：全部 → 已关闭', `MU.sub='inst';MU.f='all';go('mods');rerender('mods')`, `$('[data-act=mf][data-v=off]').click()`, '#scr-mods .view'],
  ['详情：换一个模组', `MU.sub='inst';MU.f='all';go('mods');rerender('mods');setTimeout(()=>$$('.tn')[0].click(),60)`, `$$('.tn')[4].click()`, '#scr-mods .side', { ind: 1 }],
  ['详情：换一个模组时工具栏不动', `MU.sub='inst';MU.f='all';go('mods');rerender('mods');setTimeout(()=>$$('.tn')[0].click(),60)`, `$$('.tn')[6].click()`, '#scr-mods .mf', { fixed: 1 }],
  ['模组库：换一个模组', `go('lib');setTimeout(()=>$$('[data-act=lib-sel]')[0].click(),60)`, `$$('[data-act=lib-sel]')[2].click()`, '#scr-lib .side', { ind: 1 }],
  ['模组库：搜常用词', `LB.qs.mods='';go('lib');browse(1)`, `$$('[data-act=lib-kw]').find(e=>e.dataset.v==='SAIN').click()`, '#scr-lib .view'],
  ['分类：换一个标签', `MU.sub='tag';go('mods');rerender('mods')`, `$$('[data-act=tag-sel]').find(b=>b.getAttribute('aria-current')!=='true').click()`, '#scr-mods .view'],
  ['版本：总览 → 更新页', `await openV('');`, `verOpen('5.0.0')`, '#main', { move: 1 }],
  ['版本：更新页 → 总览', `await openV('5.0.0');`, `verOpen()`, '#main', { move: 1 }],
  ['版本：模组的筛选', `await openV('5.0.0');VP.f='all';rerender('spt');$('.vact').scrollIntoView()`, `$('[data-act=ver-f][data-v=up]').click()`, '#scr-spt .view', { after: `VP.f='all'` }],
  ['命名：换一组', `MU.sub='arc';go('mods');rerender('mods');nmOpen('arc')`, `$('[data-act=nm-only][data-v=all]').click()`, '.scrim .dlg', { after: `closeDlg()` }],
  ['命名：起好名字', `MU.sub='arc';go('mods');rerender('mods');nmOpen('arc')`, `nmTop().items.forEach(i=>Object.assign(i,{st:'ok',zh:'中文名',en:'English Name',v:'1.2.0',by:'forge'}));soft('dlg');nmDraw()`, '.scrim .dlg', { after: `closeDlg()` }],
  ['命名：整理目录', `MU.sub='arc';go('mods');rerender('mods');nmOpen('arc');for(const i of nmTop().items)i.td={state:'ok'}`, `$('[data-change=nm-tidy]').click()`, '.scrim .dlg', { after: `closeDlg()`, move: 1 }],
  ['汉化：换一个模组', `LZ.tab='mods';LZ.f='all';LZ.sel='';go('lang');rerender('lang')`, `$$('.lzt .tn')[4].click()`, '#scr-lang .side', { ind: 1 }],
  ['汉化：筛选', `LZ.tab='mods';LZ.f='all';go('lang');rerender('lang')`, `$('[data-act=lz-f][data-v=on]').click()`, '#scr-lang .view'],
  ['汉化：筛选时准备条不动', `LZ.tab='mods';LZ.f='all';go('lang');rerender('lang')`, `$('[data-act=lz-f][data-v=no]').click()`, '#scr-lang .lzp', { fixed: 1, after: `LZ.f='all'` }],
  ['汉化：换到 Fika 端', `LZ.tab='mods';LZ.f='all';LT.to='main';go('lang');loadLoc('headless');rerender('lang')`, `$('[data-act=lt-to][data-v=headless]').click()`, '#scr-lang .view', { after: `LT.to='main';rerender('lang')`, move: 1 }],
  ['页签：模组汉化 → 添加汉化', `LZ.tab='mods';go('lang');rerender('lang')`, `$('[data-act=lz-tab][data-v=add]').click()`, '#main', { move: 1, after: `LZ.tab='mods'` }],
  ['弹窗：汉化内容的筛选', `LZ.tab='mods';go('lang');rerender('lang');if(!LZ.V){lzOpen(${SAIN},'main')}LZ.V.f='all';rerender('loc')`, `$('.dlg [data-act=lz-vf][data-v=no]').click()`, '.scrim .dlg', { after: `if(LZ.V)closeDlg()`, move: 1 }],
  ['弹窗：翻译窗口的筛选', `LZ.tab='mods';go('lang');rerender('lang');if(!LZ.T)lzPick();LZ.T.only='need';rerender('loc')`, `$('.dlg [data-act=lz-only][data-v=all]').click()`, '.scrim .dlg', { after: `if(LZ.T)closeDlg()`, move: 1 }],
  ['汉化：详情里开始查找', `LZ.tab='mods';LZ.f='all';LZ.ev=false;go('lang');LZ.sel=${SAIN};rerender('lang');window.__find||=modLocFind;modLocFind=()=>new Promise(r=>{window.__fin=()=>r({kind:'pack',at:new Date().toISOString(),mode:'web',title:'演示汉化',text:'独立插件',url:'https://example.com',proofs:[{from:'local',mark:'no',text:'设置文件是英文'}]})})`, `$('.side [data-act=lz-look]').click()`, '#scr-lang .side', { after: `window.__fin?.();modLocFind=window.__find` }],
  ['汉化：详情里出结果', `LZ.tab='mods';LZ.f='all';LZ.ev=false;go('lang');LZ.sel=${SAIN};rerender('lang');window.__find||=modLocFind;modLocFind=()=>new Promise(r=>{window.__fin=()=>r({kind:'pack',at:new Date().toISOString(),mode:'web',title:'演示汉化',text:'独立插件',url:'https://example.com',proofs:[{from:'local',mark:'no',text:'设置文件是英文'}]})});for(let i=0;i<90&&$('#scr-lang .side [data-act=lz-look]')?.dataset.id!==LZ.sel;i++)await new Promise(r=>setTimeout(r,16));if(!LZ.look)$('#scr-lang .side [data-act=lz-look]').click()`, `__fin()`, '#scr-lang .side', { after: `window.__fin?.();modLocFind=window.__find` }],
  ['弹窗：查找窗口的筛选', `LZ.tab='mods';go('lang');rerender('lang');if(!LZ.S)lzFind();LZ.S.only='need';rerender('loc')`, `$('.dlg [data-act=lz-sonly][data-v=all]').click()`, '.scrim .dlg', { after: `if(LZ.S)closeDlg()`, move: 1 }],
  ['弹窗：开始查找', `LZ.tab='mods';go('lang');rerender('lang');window.__find||=modLocFind;modLocFind=()=>new Promise(r=>{window.__fin=()=>r({kind:'pack',at:new Date().toISOString(),mode:'web',title:'演示汉化',text:'独立插件',url:'https://example.com',proofs:[{from:'local',mark:'no',text:'设置文件是英文'}]})});if(!LZ.S)lzFind();LZ.S.on=new Set(lzMods('main').slice(0,1).map(m=>m.id));LZ.S.only='all';rerender('loc')`, `$('.dlg [data-act=lz-sgo]').click()`, '.scrim .dlg .db', { after: `window.__fin?.();modLocFind=window.__find;if(LZ.S)closeDlg()`, move: 1 }],
  ['弹窗：导入窗口换成结果', `LZ.tab='mods';go('lang');rerender('lang');if(!LZ.M)lzImp(${SAIN});LZ.M.r=null;LZ.M.url='E:\\\\SAIN.ZhCN-v3.zip';rerender('loc')`, `post('/api/mod-loc/read',{project:'main',guid:'me.sol.sain',source:LZ.M.url}).then(r=>{LZ.M.r=r;soft('dlg');rerender('loc')})`, '.scrim .dlg', { after: `if(LZ.M)closeDlg()`, move: 1 }],
  ['存档：换一个', `go('save')`, `$$('[data-act=sv-pick]').find(b=>b.getAttribute('aria-current')!=='page').click()`, '#scr-save .view'],
  ['联机：这台电脑 → 别的电脑', `if(farOn())await farSet(false);go('fika')`, `$('[data-act=far-set][data-v=far]').click()`, '#scr-fika .view', { after: `if(farOn())await farSet(false);`, move: 1 }],
  ['联机：别的电脑 → 这台电脑', `if(!farOn())await farSet(true);go('fika')`, `$('[data-act=far-set][data-v=here]').click()`, '#scr-fika .view', { move: 1 }],
  ['用途：玩游戏 → 只当服务器', `if(srvOnly())await setRole('play','E:\\\\Games\\\\SPT');go('set')`, `setRole('server','D:\\\\SPT-Server')`, '#main', { after: `if(srvOnly())await setRole('play','E:\\\\Games\\\\SPT');`, move: 1, dir: 1 }],
  ['用途：只当服务器 → 玩游戏', `if(!srvOnly())await setRole('server','D:\\\\SPT-Server');go('set')`, `setRole('play','E:\\\\Games\\\\SPT')`, '#main', { move: 1, dir: 1 }],
  ['存档：看另一端的', `SV.alt=false;go('save');$$('[data-act=sv-pick]')[0].click();rerender('save')`, `$$('[data-change=sy-end]')[1].click()`, '#scr-save .view'],
  ['存档：开关自动同步', `go('save')`, `$('[data-act=sy-auto]').click()`, '#scr-save .view', { after: `$('[data-act=sy-auto]').click();await new Promise(r=>setTimeout(r,800))` }], // 打开以后还要同步、重读列表，等它换完再量下一次
  ['日志：按级别筛选', `setLogOpen(true);setLogFilter('all')`, `$('[data-lf=warn]').click()`, '#logBody', { after: `setLogOpen(false)` }],
  ['日志：换一天', `setLogOpen(true);setLogFilter('all');await loadLogDays();await setLogDay(LG.days[0])`, `setLogDay(LG.days[1])`, '#logBody', { after: `setLogDay('');setLogOpen(false)` }],
  ['外观：浅色 → 深色', `setLook('theme','light');go('set')`, `setLook('theme','dark')`, '#app', { after: `setLook('theme','${THEME}')`, look: 1 }],
  ['外观：侧边 → 顶部导航', `setLook('layout','side');go('mods')`, `setLook('layout','top')`, '#app', { after: `setLook('layout','side')`, look: 1, turn: 1 }],
  ['外观：顶部 → 侧边导航', `setLook('layout','top');go('save')`, `setLook('layout','side')`, '#app', { look: 1, turn: 1 }],
];

/** 只认 8 位 RGB / RGBA 的 PNG，浏览器截图就是这种 */
function rgb(buf) {
  let w = 0, h = 0, bpp = 0; const parts = [];
  for (let p = 8; p < buf.length;) {
    const n = buf.readUInt32BE(p), t = buf.toString('latin1', p + 4, p + 8), d = buf.subarray(p + 8, p + 8 + n);
    if (t === 'IHDR') { w = d.readUInt32BE(0); h = d.readUInt32BE(4); bpp = d[9] === 6 ? 4 : 3; }
    if (t === 'IDAT') parts.push(d);
    p += 12 + n;
  }
  const raw = zlib.inflateSync(Buffer.concat(parts)), row = w * bpp, out = Buffer.alloc(row * h);
  for (let y = 0; y < h; y++) {
    const f = raw[y * (row + 1)], s = y * (row + 1) + 1, o = y * row;
    for (let x = 0; x < row; x++) {
      const a = x >= bpp ? out[o + x - bpp] : 0, b = y ? out[o - row + x] : 0, c = x >= bpp && y ? out[o - row + x - bpp] : 0;
      let v = raw[s + x];
      if (f === 1) v += a; else if (f === 2) v += b; else if (f === 3) v += (a + b) >> 1;
      else if (f === 4) { const q = a + b - c, pa = Math.abs(q - a), pb = Math.abs(q - b), pc = Math.abs(q - c); v += pa <= pb && pa <= pc ? a : pb <= pc ? b : c; }
      out[o + x] = v;
    }
  }
  return { w, h, bpp, o: out };
}
/** 裁出 box 这一块，返回灰度 */
function png(buf, box) {
  const { w, bpp, o: out } = rgb(buf), row = w * bpp, g = new Uint8Array(box.w * box.h);
  for (let y = 0, i = 0; y < box.h; y++) for (let x = 0; x < box.w; x++, i++) { const o = (y + box.y) * row + (x + box.x) * bpp; g[i] = (out[o] * 3 + out[o + 1] * 6 + out[o + 2]) / 10; }
  return g;
}
/** 两张图有几个像素看得出不同（任一颜色差超过 16）。只看 zones，跳过 skip */
function far(p, q, zones = [[0, 0, p.w, p.h]], skip = []) {
  const seen = new Uint8Array(p.w * p.h); let n = 0;
  for (const [x0, y0, x1, y1] of skip) for (let y = Math.max(0, Math.floor(y0)); y < Math.min(p.h, y1); y++) seen.fill(1, y * p.w + Math.max(0, Math.floor(x0)), y * p.w + Math.min(p.w, Math.ceil(x1)));
  for (const [x0, y0, x1, y1] of zones) for (let y = Math.max(0, Math.ceil(y0)); y < Math.min(p.h, Math.floor(y1)); y++) for (let x = Math.max(0, Math.ceil(x0)); x < Math.min(p.w, Math.floor(x1)); x++) {
    const k = y * p.w + x, i = k * p.bpp;
    if (seen[k]) continue;
    seen[k] = 1;
    if (Math.abs(p.o[i] - q.o[i]) > 16 || Math.abs(p.o[i + 1] - q.o[i + 1]) > 16 || Math.abs(p.o[i + 2] - q.o[i + 2]) > 16) n++;
  }
  return n;
}
/** 两张图不同的地方在哪一块：左、上、右、下 */
function where(p, q) {
  const b = [p.w, p.h, 0, 0];
  for (let i = 0; i < p.o.length; i += p.bpp) if (Math.abs(p.o[i] - q.o[i]) > 16 || Math.abs(p.o[i + 2] - q.o[i + 2]) > 16) {
    const k = i / p.bpp, x = k % p.w, y = k / p.w | 0;
    b[0] = Math.min(b[0], x); b[1] = Math.min(b[1], y); b[2] = Math.max(b[2], x); b[3] = Math.max(b[3], y);
  }
  return b;
}
/** 出现最多的灰度当作底色 */
const ground = g => { const n = new Uint32Array(256); for (const v of g) n[v]++; return n.indexOf(Math.max(...n)); };
/** 画面里有多少文字和线条：相邻像素的明暗差加起来 */
const ink = g => { let s = 0; for (let i = 1; i < g.length; i++) { const d = Math.abs(g[i] - g[i - 1]); if (d > 3) s += d; } return s; };
const light = g => { let s = 0; for (const v of g) s += v; return s / g.length; };
const apart = (a, b) => { let n = 0; for (let i = 0; i < a.length; i++) if (Math.abs(a[i] - b[i]) > 6) n++; return n; };

/** 打开一个浏览器窗口，返回发命令、执行脚本的函数。不能用同一个窗口里的多个标签页：后台标签页不出画面，过渡拍不到旧样子 */
async function open(n, errs) {
  // 浏览器配置放在系统临时目录的固定位置，每次复用
  const port = DBG + n, proc = spawn(EXE, ['--headless=new', '--remote-debugging-port=' + port, '--user-data-dir=' + path.join(os.tmpdir(), 'spt-smooth-' + (PORT === 5190 ? '' : PORT + '-') + n), '--no-first-run', '--force-color-profile=srgb', '--force-device-scale-factor=' + SCALE, 'about:blank'], { stdio: 'ignore' });
  const list = () => new Promise((res, rej) => http.get({ host: '127.0.0.1', port, path: '/json/list' }, r => { let b = ''; r.on('data', c => { b += c; }); r.on('end', () => res(JSON.parse(b))); }).on('error', rej));
  let tab; for (let i = 0; i < 60 && !tab; i++) { tab = (await list().catch(() => [])).find(x => x.type === 'page'); if (!tab) await sleep(150); }
  if (!tab) { proc.kill(); throw new Error('浏览器没有启动'); }
  const ws = new WebSocket(tab.webSocketDebuggerUrl); await new Promise(r => { ws.onopen = r; });
  let id = 0; const wait = new Map();
  ws.onmessage = e => {
    const m = JSON.parse(e.data);
    if (m.id) { wait.get(m.id)(m); wait.delete(m.id); } else if (m.method === 'Runtime.exceptionThrown') errs.add(String(m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text).split('\n')[0]);
  };
  const send = (method, params = {}) => new Promise(r => { wait.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
  const ev = async x => { const r = (await send('Runtime.evaluate', { expression: x, awaitPromise: true, returnByValue: true, replMode: true })).result; if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text); return r.result.value; };
  const until = async (x, ms = 3000) => { for (const t = Date.now(); Date.now() - t < ms;) { if (await ev(x).catch(() => 0)) return true; await sleep(40); } return false; };
  const load = q => send('Page.navigate', { url: `http://127.0.0.1:${PORT}/?${q}` });
  const speed = playbackRate => send('Animation.setPlaybackRate', { playbackRate });
  await send('Page.enable'); await send('Runtime.enable'); await send('Animation.enable');
  await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: SCALE, mobile: false });
  await load(DEMO);
  // 电脑忙的时候后面的脚本会晚一点才到
  if (!await until(`document.readyState==='complete'&&typeof go==='function'&&typeof D!=='undefined'&&!!D.state&&D.unified.length>0`, 20000)) throw new Error('预览页 20 秒还没打开');
  await ev(`window.openV=async v=>{verOpen(v);for(let i=0;i<100&&!(v?VP.chk[v]?.st==='ok'&&$('.sgr'):VP.ov);i++)await new Promise(r=>setTimeout(r,50))};1`);
  await ev(`setLook('theme','${THEME}');APP.classList.add('live');document.head.append(Object.assign(document.createElement('style'),{textContent:'.toasts,#dlBtn,.spin{visibility:hidden}'}));1`); // 提示条、下载任务和加载图标自己会动，不算
  /** 等动画放完、没有加载中的内容 */
  const calm = async () => { await sleep(60); await until(`!document.getAnimations().some(a=>a.playState==='running'&&a.effect.getComputedTiming().endTime!==Infinity)&&!$('.screen:not([hidden]) .spin,.scrim .spin,.dimmed,[data-vt]')`); };
  for (const pg of ['lib', 'fika', 'save', 'set', 'launch', 'mods']) { await ev(`go('${pg}');1`); await calm(); }
  return { send, ev, until, speed, calm, load, close: () => proc.kill() };
}

/** 量一种切换，返回一行结果 */
async function measure(c, [name, prep, run, area, o = {}]) {
  await c.ev(`${prep};1`); await c.calm(); await sleep(150); await c.calm();
  const box = await c.ev(`(r=>({x:Math.ceil(r.x*${SCALE}),y:Math.ceil(r.y*${SCALE}),w:Math.floor(r.width*${SCALE})-2,h:Math.floor(r.height*${SCALE})-2}))($(${JSON.stringify(area)}).getBoundingClientRect())`);
  // 选中条会滑过别的选项，不算误动
  const inds = await c.ev(`$$('[data-ind]',$(${JSON.stringify(area)})).filter(e=>e.offsetWidth).map(e=>{const r=e.getBoundingClientRect();return[r.x,r.y,r.right,r.bottom].map(v=>v*${SCALE})})`);
  // 截整屏再裁：让浏览器裁剪或缩放会改动画面表面，撞上过渡拍旧样子的时刻就会拍成空的
  const shot = async tag => {
    const b = Buffer.from((await c.send('Page.captureScreenshot', { format: 'png', optimizeForSpeed: true })).result.data, 'base64');
    if (process.env.SHOT) fs.writeFileSync(path.join(process.env.SHOT, `${name.replace(/[^\p{L}\d]+/gu, '-')}-${tag}.png`), b);
    return b;
  };
  const a0 = await shot('00'), raw = [];
  await sleep(120); await c.speed(SLOW); await c.ev(`${run};1`);
  for (const t0 = Date.now(); Date.now() - t0 < (o.ms || 1700);) { raw.push(await shot(String(raw.length + 1).padStart(2, '0'))); await sleep(60); }
  await c.speed(1); await c.calm(); await sleep(120);
  const see = b => png(b, box), a = see(a0), z = see(await shot('99')), mid = raw.map(see), bg = ground(a), base = Math.min(ink(a), ink(z)) || 1;
  const steps = mid.filter(f => apart(f, a) > 20 && apart(f, z) > 20).length, still = apart(a, z) <= 20;
  const left = o.look ? 1 : Math.min(1, ...mid.map(f => ink(f) / base));
  const same = []; let full = 1; for (let i = 0; i < a.length; i++) if (Math.abs(a[i] - bg) > 16) { full++; if (Math.abs(a[i] - z[i]) <= 2 && !inds.some(([x0, y0, x1, y1]) => { const x = i % box.w + box.x, y = (i / box.w | 0) + box.y; return x >= x0 && x <= x1 && y >= y0 && y <= y1; })) same.push(i); }
  const off = o.move || o.look || !same.length ? 0 : Math.max(0, ...mid.map(f => same.filter(i => Math.abs(f[i] - a[i]) > 16).length / full));
  // 整屏换外观：途中不能比切换前后都亮，或者都暗
  const la = light(a), lz = light(z), over = o.look ? Math.max(0, ...mid.map(f => Math.max(Math.min(la, lz) - light(f), light(f) - Math.max(la, lz)))) : 0;
  const fail = left < 0.7 || off > 0.02 || over > 4 || (o.fixed ? !still || steps : !still && steps < 2);
  if (o.after) await c.ev(`${o.after};1`);
  const end = await ends(c, prep, run, o);
  return `${fail || end.bad ? '!! ' : ''}${name}：余量 ${Math.round(left * 100)}%，误动 ${(off * 100).toFixed(1)}%，过渡 ${still ? '画面没有变化' : steps + ' 帧'}${o.look ? `，亮度越界 ${over.toFixed(1)}` : ''}，${end.text}`;
}

/** 停在第一刻和最后一刻，跟切换前、切换后比 */
async function ends(c, prep, run, o) {
  const shot = async () => rgb(Buffer.from((await c.send('Page.captureScreenshot', { format: 'png', optimizeForSpeed: true })).result.data, 'base64'));
  const rects = q => c.ev(`$$(${JSON.stringify(q)}).filter(e=>e.offsetWidth).map(e=>{const r=e.getBoundingClientRect();return[r.x,r.y,r.right,r.bottom].map(v=>v*${SCALE})})`);
  await c.ev(`${prep};1`); await sleep(120); await c.calm(); await sleep(200);
  const idle = '.brand,.ni:not([aria-current])', a = await shot(), was = await rects(idle), cur = o.fly ? await rects('.ni[aria-current]') : [];
  // 过渡一出现就停住，等轮询会错过：有的操作会接着触发第二次过渡
  const info = await c.ev(`await (async()=>{
    ${run};
    for(let t=performance.now();performance.now()-t<1500;){
      const l=window.__held=document.getAnimations().filter(a=>a.effect.getComputedTiming().endTime!==Infinity);
      if(l.some(a=>/view-transition/.test(a.effect.pseudoElement||'')${o.turn ? "||a.effect.target.id==='main'" : ''})){
        for(const a of l){a.pause();a.currentTime=0}
        // 停住期间先不重画：有的操作会接着触发第二次过渡，撞上停住的那次浏览器会卡死
        window.__raf=requestAnimationFrame;window.__late=[];window.requestAnimationFrame=f=>(__late.push(f),-1);
        return{n:l.length,ind:l.filter(a=>/^::(before|after)$/.test(a.effect.pseudoElement||'')&&a.effect.target.closest('#stage [data-ind]')).length};
      }
      await new Promise(r=>setTimeout(r,4));
    }
    return{n:0,ind:0};
  })()`);
  await sleep(150);
  // 前后都没选中的导航项和标题一直不该变；正在过渡的区域第一刻还是旧样子。页签条、分段按钮和运行状态是马上换的，不算；进出启动页（fly）时导航的选中项也是
  // 小窗口里弹窗会盖住导航栏右边一截，那里露出来的是弹窗，不是导航项
  const over = Math.min(Infinity, ...(await rects('.scrim .dlg')).map(r => r[0]));
  const s = await shot(), now = await rects(idle), still = was.filter(p => now.some(q => p.every((v, i) => Math.abs(v - q[i]) < 1)));
  const zone = o.fixed || o.look ? [] : await rects('[data-vt]'), skip = [...await rects('.tabs,.seg,.run'), ...cur, ...o.fly ? await rects('.ni[aria-current]') : [], ...o.dir ? await rects('#navModsN') : []];
  await c.ev('for(const a of __held)a.currentTime=a.effect.getComputedTiming().endTime;1'); await sleep(150);
  const e = await shot();
  await c.ev('for(const a of __held){a.currentTime=Math.max(0,a.effect.getComputedTiming().endTime-1);a.play()}1');
  await c.until(`!$('[data-vt],.rail.was')&&!__held.some(a=>a.playState==='running')`); await sleep(200);
  const z = await shot();
  await c.ev('if(window.__raf){window.requestAnimationFrame=__raf;__late.forEach(f=>__raf(f));window.__raf=null}1'); await c.calm();
  if (o.after) { await c.ev(`${o.after};1`); await c.calm(); }
  const first = o.turn ? far(a, s) : o.look ? 0 : far(a, s, [...still.map(([x0, y0, x1, y1]) => [x0, y0, Math.min(x1, over), y1]), ...zone], skip), last = far(e, z);
  const bad = info.n ? first > 60 || last > 60 || (o.ind && info.ind) : !o.fixed;
  if (process.env.SHOT && first > 60) console.log('首帧不同的位置', where(a, s).map(v => Math.round(v / SCALE)).join('，'), run);
  if (process.env.SHOT && last > 60) console.log('末帧不同的位置', where(e, z).map(v => Math.round(v / SCALE)).join('，'), run);
  return { bad, text: !info.n && !o.fixed ? '没有等到过渡' : `首帧 ${first}，末帧 ${last}${o.ind && info.ind ? '，选中条没有直接就位' : ''}` };
}

/** 用真实鼠标点一下 */
const tapper = c => async s => {
  const p = await c.ev(`(e=>{const r=e.getBoundingClientRect();return{x:r.x+r.width/2,y:r.y+r.height/2}})(${s})`);
  for (const type of ['mousePressed', 'mouseReleased']) await c.send('Input.dispatchMouseEvent', { type, x: p.x, y: p.y, button: 'left', clickCount: 1 });
};
/** 重新打开程序，第一次进某一页。lag 是每次向后端要数据另外多等的毫秒数 */
async function fresh(c, page, lag, cold) {
  await c.send('Emulation.setEmulatedMedia', { features: [] }); // 「点击」那一项最后开了减少动画，不还原就查不出问题
  await c.load(DEMO); await sleep(150);
  await c.until(`typeof D!=='undefined'&&!!D.state&&D.unified.length>0&&!!$('#scr-launch .go')`, 8000); await sleep(700);
  const r = await c.ev(`await (async()=>{
    setLook('theme','${THEME}');APP.classList.add('live');await new Promise(r=>setTimeout(r,350));
    ${cold ? "SV.req++;SV.st='';SV.list=[];SV.chk={};SV.baks={};" : ''}window.__lag=${lag};
    const grow=new Set(),moved=[],spins=[],cuts=[],name=e=>(e.closest('[data-key]')?.dataset.key||e.className||e.tagName)+'「'+(e.textContent||'').trim().replace(/\\s+/g,' ').slice(0,14)+'」';
    let t0=performance.now(),spin=0,vt=-1e9;
    const po=new PerformanceObserver(l=>{for(const e of l.getEntries())for(const s of e.sources){const a=s.previousRect,b=s.currentRect;if(!s.node||!a.width||!b.width)continue;const el=s.node.nodeType===1?s.node:s.node.parentElement;if(!el?.closest('.screen[data-page="${page}"]')||el.closest('.hold'))continue;const mv=(p,q)=>p*q>0?Math.sign(p)*Math.min(Math.abs(p),Math.abs(q)):0,dx=mv(b.x-a.x,b.right-a.right),dy=mv(b.y-a.y,b.bottom-a.bottom);/* 两边都往同一个方向动了才是挪动，只有一边动是内容变长变短 */if(Math.abs(dx)+Math.abs(dy)>1.5)moved.push(Math.round(e.startTime-t0)+'ms '+name(el)+' 横'+Math.round(dx)+' 纵'+Math.round(dy))}});
    po.observe({type:'layout-shift'});
    go('${page}');t0=performance.now();
    while(performance.now()-t0<${1500 + lag * 3}){
      await new Promise(r=>requestAnimationFrame(r));
      const now=performance.now()-t0,box=$('.screen[data-page="${page}"]');
      if($('[data-vt]'))vt=now;
      for(const b of $$('[data-ind]',box)){
        if(!b.offsetWidth||b.style.getPropertyValue('--o')!=='1')continue;
        const s=getComputedStyle(b,b.classList.contains('tabs')?'::after':'::before'),w=parseFloat(b.style.getPropertyValue('--w'));
        if(Math.abs(parseFloat(s.width)-w)>1)grow.add(b.getAttribute('aria-label')||b.textContent.trim().slice(0,12));
      }
      const e=$$('.empty>.spin',box).find(x=>x.offsetWidth),seen=e&&Number(getComputedStyle(e.parentElement).opacity)>.05;
      if(e){spin||={show:0};if(seen&&!spin.show)spin.show=now}
      else if(spin){if(spin.show)spins.push(Math.round(now-spin.show));if(now-vt>60)cuts.push(Math.round(now));spin=0}
    }
    po.disconnect();
    return{grow:[...grow],moved:[...new Set(moved)],spins,cuts};
  })()`);
  const flash = r.spins.filter(x => x < 180), say = [
    r.grow.length && `选中条从头长出来 ${r.grow.join('、')}`, flash.length && `加载提示一闪而过 ${flash.join('、')} 毫秒`,
    r.cuts.length && `读取完成时硬切（${r.cuts.join('、')} 毫秒）`, r.moved.length && `内容挪动 ${r.moved.slice(0, 5).join('；')}${r.moved.length > 5 ? ` 等 ${r.moved.length} 处` : ''}`].filter(Boolean);
  return `${say.length ? '!! ' : ''}首次进入 ${page}${cold ? '（还没提前读好）' : ''}${lag ? `（后端慢 ${lag} 毫秒）` : ''}：${say.join('；') || '没有问题'}`;
}

/** 没放完就点、连着切、减少动画 */
async function eager(c) {
  const out = [], ok = (n, v) => out.push((v ? '' : '!! ') + n), tap = tapper(c);
  await c.ev(`MU.sub='inst';MU.f='all';MU.q='';go('mods');rerender('mods');1`); await c.calm(); await c.speed(0.03);
  await tap(`$$('#scr-mods .tn')[3]`); ok('点击：详情开始过渡', await c.until(`!!$('.side[data-vt]')&&$('#scr-mods .side h2').textContent===$$('#scr-mods .tn')[3].textContent`));
  await tap(`$('#scr-mods .side [data-act=tag-pick]')`); ok('点击：没放完就点里面的按钮也有效', await c.until(`DLG.length===1`)); await c.ev(`closeDlg();1`);
  await tap(`$('.tab[data-v=his]')`); await c.until(`!!$('#stage[data-vt]')`); await tap(`$('.tab[data-v=arc]')`); ok('点击：连着切页签以最后一次为准', await c.until(`$('#scr-mods').dataset.sub==='arc'`));
  await tap(`$('[data-go=lib]')`); await tap(`$('[data-go=fika]')`); ok('点击：连着切页面以最后一次为准', await c.until(`U.page==='fika'&&!$('#scr-fika').hidden&&$('#scr-lib').hidden`));
  // 换导航位置：页面始终贴着两条导航的边，途中再换从现在的位置往回走
  const at = `(()=>{const q=s=>$(s)?.getBoundingClientRect(),w=q('.rail.was'),r=q('#rail'),m=q('#main');return{n:$$('.rail.was').length,m:[m.left,m.top,m.right,m.bottom],w:w&&[w.right,w.bottom],r:[r.right,r.bottom]}})()`, near = (a, b) => Math.abs(a - b) < 1.5;
  await c.speed(1); await c.ev(`setLook('layout','side');go('save');1`); await c.calm(); await c.speed(0.05);
  await tap(`$('#layoutBtn')`); await c.until(`$('#main').getBoundingClientRect().left<60`, 8000); const p = await c.ev(at);
  ok('导航：页面贴着两条导航的边', p.n === 1 && near(p.m[0], p.w[0]) && near(p.m[1], p.r[1]) && near(p.m[2], W) && near(p.m[3], H));
  await tap(`$('#layoutBtn')`); const q = await c.ev(at); ok('导航：途中再换从现在的位置往回走', q.n === 1 && Math.abs(q.m[0] - p.m[0]) < 25 && near(q.m[0], q.r[0]) && near(q.m[1], q.w[1]));
  await tap(`$('.sva[aria-current=false]')`); ok('导航：途中也能照常点', await c.until(`$$('.sva')[0].getAttribute('aria-current')==='false'`));
  await c.speed(1); ok('导航：放完后回到原处', await c.until(`!$('.rail.was')&&!$('#rail').style.zIndex&&Math.abs($('#main').getBoundingClientRect().left-212)<1&&!turned`));
  await c.speed(1); ok('放完后不留标记', await c.until(`!$('[data-vt],[data-dir]')&&SOFT.on.size===0`));
  await c.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
  await tap(`$('[data-go=set]')`); ok('减少动画：直接换', await c.until(`!$('#scr-set').hidden`) && await c.ev(`!$('[data-vt]')`));
  await tap(`$('#layoutBtn')`); ok('减少动画：导航直接换', await c.until(`APP.classList.contains('top')`) && await c.ev(`!$('.rail.was')&&$('#main').getBoundingClientRect().left===0`)); await c.ev(`setLook('layout','side');1`);
  return out.join('\n');
}

/** 进出启动页：两处不同时出现；步骤和按钮从一处移到另一处；途中能往回点；放不下时退回普通淡化 */
async function flights(c) {
  await c.send('Emulation.setEmulatedMedia', { features: [] }); // 上一项检查可能还开着「减少动画」
  const out = [], ok = (n, v) => out.push((v ? '' : '!! ') + n), tap = tapper(c);
  const names = `document.getAnimations().map(a=>/group\\((f\\w+)\\)/.exec(a.effect.pseudoElement||'')?.[1]).filter(Boolean).sort().join()`;
  for (const l of ['side', 'top']) {
    const w = l === 'side' ? '侧边' : '顶部', all = l === 'side' ? 'fb,fl,fn1,fn2,fn3,fn4,fs1,fs2,fs3,fs4' : 'fb,fl,fn1,fn2,fn3,fn4';
    await c.speed(1); await c.ev(`setLook('layout','${l}');go('launch');1`); await c.calm(); ok(`启动页（${w}）：导航栏不重复显示`, await c.ev(`$('#run').hidden&&!!$('.go .fxb').offsetWidth`));
    await c.speed(0.05); await tap(`$('[data-go=mods]')`); const t0 = Date.now(), got = await c.until(`${names}==='${all}'`, 6000); ok(`启动页（${w}）：每一项都移过去` + (got ? '' : `（实际：${await c.ev(`[${names},U.page,APP.dataset.vt,$('#stage').dataset.vt,SOFT.on.size].join(' ')`)}，等了 ${Date.now() - t0} 毫秒）`), got); if (l === 'top') ok('启动页：移动时不丢项', await c.ev(`!!$('#run .fxb').offsetWidth`));
    await tap(`$('[data-go=launch]')`); ok(`启动页（${w}）：途中能往回点`, await c.until(`U.page==='launch'&&!$('#scr-launch').hidden&&$('#run').hidden`)); await c.speed(1); await c.calm();
  }
  await c.ev(`setLook('layout','side');setLogOpen(true);LG.h=700;APP.style.setProperty('--lh','700px');$('#log').style.setProperty('--lh','700px');1`); await c.calm(); await c.speed(0.05);
  await tap(`$('[data-go=mods]')`); ok('启动页：被日志挡住时普通淡化', await c.until(`!!$('#stage[data-vt=page]')`) && await c.ev(`${names}===''`)); await c.speed(1); await c.calm(); await c.speed(0.05);
  await tap(`$('[data-go=launch]')`); ok('启动页：回来时被挡住也普通淡化', await c.until(`APP.dataset.vt==='page'&&U.page==='launch'`)); await c.speed(1); await c.calm(); await c.ev(`setLogOpen(false);1`); await c.calm();
  await c.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
  await tap(`$('[data-go=mods]')`); ok('启动页：减少动画时直接换', await c.until(`!$('#scr-mods').hidden&&!$('#run').hidden`) && await c.ev(`!$('[data-vt]')`));
  await c.send('Emulation.setEmulatedMedia', { features: [] });
  return out.join('\n');
}

async function main() {
  if (!EXE) { console.error('没有找到 Chrome 或 Edge，用环境变量 CHROME 指定'); process.exit(2); }
  process.env.PORT = String(PORT); require('./server.js');
  if (process.env.SHOT) fs.mkdirSync(process.env.SHOT, { recursive: true });
  const only = process.argv.slice(2), errs = new Set(), jobs = CASES.filter(c => !only.length || only.some(k => c[0].includes(k))).map(c => [c[0], tab => measure(tab, c)]);
  if (!only.length || only.some(k => '点击'.includes(k))) jobs.push(['点击', eager]);
  if (!only.length || only.some(k => '启动页衔接'.includes(k))) jobs.push(['启动页衔接', flights]);
  for (const page of FRESH) for (const lag of [0, 500]) if (!only.length || only.some(k => `首次进入 ${page}`.includes(k))) for (const cold of page === 'save' ? [0, 1] : [0]) jobs.push([`首次进入 ${page}`, tab => fresh(tab, page, lag, cold)]);
  const lines = new Array(jobs.length); let next = 0;
  await Promise.all([0, 1, 2].slice(0, jobs.length).map(async n => {
    const tab = await open(n, errs);
    while (next < jobs.length) { const i = next++; try { lines[i] = await jobs[i][1](tab); } catch (e) { lines[i] = `!! ${jobs[i][0]}：${e.message.split('\n')[0]}`; await tab.speed(1); } }
    tab.close();
  }));
  for (const e of errs) lines.push('!! 页面报错：' + e);
  const text = lines.join('\n'), bad = (text.match(/^!!/gm) || []).length;
  console.log(text + '\n' + (bad ? `有 ${bad} 处不够顺` : '没有发现问题'));
  process.exit(bad ? 1 : 0);
}
module.exports = { open, PORT, EXE, SAIN }; // layout.js 也用
if (require.main === module) main().catch(e => { console.error(e); process.exit(1); });
