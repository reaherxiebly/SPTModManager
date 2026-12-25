'use strict';
// 用本机 Chrome 或 Edge 无头运行 flow.js 里的流程，同时开三个页面，不用自己换地址：
//   node scripts/ui-preview/run-flow.js            全部
//   node scripts/ui-preview/run-flow.js loc sv     只跑名字以这些开头的
//   PORT=5194 node …                               同时跑几份时端口要不同
// 每个流程用的地址参数从 flow.js 开头的说明里读。「!!」开头的是没通过的。
process.env.PORT ||= '5194';
const fs = require('fs'), path = require('path');
const { open, PORT, EXE } = require('./smooth.js');

const text = fs.readFileSync(path.join(__dirname, 'flow.js'), 'utf8');
const LIST = [...text.matchAll(/^\/\/ {3}T\.(\w+)\s+\/(\?\S+)?/gm)].map(m => [m[1], (m[2] || '?').slice(1)]);
async function main() {
  if (!EXE) { console.error('没有找到 Chrome 或 Edge，用环境变量 CHROME 指定'); process.exit(2); }
  process.env.PORT = String(PORT); require('./server.js');
  const only = process.argv.slice(2), jobs = LIST.filter(([n]) => !only.length || only.some(k => n.startsWith(k))), lines = [], errs = new Set();
  let next = 0;
  await Promise.all([0, 1, 2].slice(0, jobs.length).map(async n => {
    const c = await open(n, errs);
    while (next < jobs.length) {
      const [name, q] = jobs[next++];
      await c.ev(`for(const k of Object.keys(localStorage))if(k.startsWith('spt-mm.'))localStorage.removeItem(k);1`);
      // 旧页面本来就是加载完的，电脑忙时会被当成新页面；先做个记号，记号没了才算换过去
      let fresh = false;
      for (let i = 0; i < 3 && !fresh; i++) { await c.ev('window.__old=1').catch(() => 0); await c.load(q); fresh = await c.until(`!window.__old&&document.readyState==='complete'&&typeof D!=='undefined'`, 8000); }
      if (!fresh) { lines.push(`== ${name}\n!! 页面没有打开`); continue; }
      let r; try { r = await c.ev(`await (async()=>{eval(await(await fetch('/__flow.js')).text());return T.${name}()})()`); } catch (e) { r = '!! 中断：' + e.message.split('\n')[0]; }
      lines.push(`== ${name}\n${r}`);
    }
    c.close();
  }));
  for (const e of errs) lines.push('!! 页面报错：' + e);
  const out = lines.join('\n'), bad = (out.match(/^!!/gm) || []).length;
  console.log(out + `\n${jobs.length} 个流程，${bad ? `${bad} 处没通过` : '全部通过'}`);
  process.exit(bad ? 1 : 0);
}
main().catch(e => { console.error(e); process.exit(1); });
