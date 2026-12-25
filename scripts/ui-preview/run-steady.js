'use strict';
// 用本机 Chrome 或 Edge 无头运行 steady.js，三个页面分着查：
//   node scripts/ui-preview/run-steady.js            全部页面
//   node scripts/ui-preview/run-steady.js lang mods  只查这几页（launch / mods / save / lib / lang / fika / set / nav / spt）
//   Q=nofika=1 PORT=5195 node …                      换演示数据；同时跑几份时端口要不同
process.env.PORT ||= '5195';
const { open, PORT, EXE } = require('./smooth.js');
async function main() {
  if (!EXE) { console.error('没有找到 Chrome 或 Edge，用环境变量 CHROME 指定'); process.exit(2); }
  process.env.PORT = String(PORT); require('./server.js');
  const jobs = process.argv.slice(2).length ? process.argv.slice(2) : ['mods', 'lang', 'save', 'spt', 'lib', 'launch', 'nav', 'fika', 'set'], lines = [], errs = new Set();
  let next = 0;
  await Promise.all([0, 1, 2].slice(0, jobs.length).map(async n => {
    const c = await open(n, errs);
    while (next < jobs.length) { const p = jobs[next++]; let r; try { r = await c.ev(`await (async()=>{if(!window.STEADY)eval(await(await fetch('/__steady.js')).text());return STEADY('${p}')})()`); } catch (e) { r = `!! ${p} 中断：${e.message.split('\n')[0]}`; } lines.push(r); }
    c.close();
  }));
  for (const e of errs) lines.push('!! 页面报错：' + e);
  const out = lines.join('\n'), bad = (out.match(/^!!/gm) || []).length;
  console.log(out + `\n${bad ? `有 ${bad} 处移动` : '没有发现问题'}`);
  process.exit(bad ? 1 : 0);
}
main().catch(e => { console.error(e); process.exit(1); });
