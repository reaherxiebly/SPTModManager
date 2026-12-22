'use strict';
// 通过 WebView2 远程调试端口检查界面是否正常启动，并调用后端命令。
// 只读取，不改配置。连接方式与端口设置见 cdp.js。
const { openApp } = require('./cdp');

(async () => {
  const app = await openApp();
  const { evaluate, events } = app;

  console.log('URL:', await evaluate('location.href'));
  console.log('title:', await evaluate('document.title'));
  console.log('api 类型:', await evaluate('typeof window.api'));
  console.log('__TAURI__:', await evaluate('typeof window.__TAURI__'));
  console.log('导航项:', await evaluate('document.querySelectorAll("#nav [data-go]").length'));
  console.log('可见页面:', await evaluate('[...document.querySelectorAll(".screen")].filter(p=>!p.hidden).map(p=>p.id).join(",")'));
  console.log('app_state:', JSON.stringify(await evaluate('window.api("/api/state").then(r=>({v:r.appVersion,main:r.mainPath,archive:r.archiveDir,target:r.serverTarget&&r.serverTarget.label})).catch(e=>"ERR: "+e.message)')));
  console.log('procs:', JSON.stringify(await evaluate('window.api("/api/procs").then(r=>({game:r.game,server:r.server,groups:Object.keys(r.groups)})).catch(e=>"ERR: "+e.message)')));
  console.log('mods:', JSON.stringify(await evaluate('window.api("/api/mods?project=main").then(r=>({server:r.server.length,client:r.client.length,manifests:r.manifests.length})).catch(e=>"ERR: "+e.message)')));
  console.log('archives:', JSON.stringify(await evaluate('window.api("/api/archives").then(r=>({dir:r.dir,files:r.files.length})).catch(e=>"ERR: "+e.message)')));
  console.log('browse:', JSON.stringify(await evaluate('window.api("/api/browse?path=").then(r=>({drives:r.entries.length})).catch(e=>"ERR: "+e.message)')));
  console.log('spt/releases:', JSON.stringify(await evaluate('window.api("/api/spt/releases").then(r=>r.releases.map(x=>x.version)).catch(e=>"ERR: "+e.message)')));

  const errors = events
    .filter(e => e.method === 'Runtime.exceptionThrown' || (e.method === 'Log.entryAdded' && ['error', 'warning'].includes(e.params.entry.level)) || (e.method === 'Runtime.consoleAPICalled' && e.params.type === 'error'))
    .map(e => JSON.stringify(e.params).slice(0, 400));
  console.log('--- 控制台错误 ---');
  console.log(errors.length ? errors.join('\n') : '(无)');
  app.close();
})().catch(err => { console.error('SMOKE FAILED:', err.message); process.exit(1); });
