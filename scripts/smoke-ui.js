'use strict';
// 通过 WebView2 远程调试端口检查界面是否正常启动，并调用后端命令。
const http = require('http');
const crypto = require('crypto');
const net = require('net');

function getJson(path) {
  return new Promise((resolve, reject) => {
    http.get({ host: '127.0.0.1', port: 9222, path }, res => {
      let body = '';
      res.on('data', c => (body += c));
      res.on('end', () => { try { resolve(JSON.parse(body)); } catch (e) { reject(e); } });
    }).on('error', reject);
  });
}

function connect(wsUrl) {
  return new Promise((resolve, reject) => {
    const url = new URL(wsUrl);
    const key = crypto.randomBytes(16).toString('base64');
    const socket = net.connect(Number(url.port), url.hostname, () => {
      socket.write(
        `GET ${url.pathname}${url.search} HTTP/1.1\r\n` +
        `Host: ${url.host}\r\n` +
        'Upgrade: websocket\r\nConnection: Upgrade\r\n' +
        `Sec-WebSocket-Key: ${key}\r\nSec-WebSocket-Version: 13\r\n\r\n`
      );
    });
    let handshake = '';
    const onData = chunk => {
      handshake += chunk.toString('latin1');
      if (!handshake.includes('\r\n\r\n')) return;
      socket.removeListener('data', onData);
      if (!/101/.test(handshake.split('\r\n')[0])) return reject(new Error('WS handshake failed: ' + handshake.split('\r\n')[0]));
      const rest = Buffer.from(handshake.slice(handshake.indexOf('\r\n\r\n') + 4), 'latin1');
      resolve({ socket, rest });
    };
    socket.on('data', onData);
    socket.on('error', reject);
  });
}

function encodeFrame(text) {
  const payload = Buffer.from(text, 'utf8');
  const mask = crypto.randomBytes(4);
  const len = payload.length;
  let header;
  if (len < 126) header = Buffer.from([0x81, 0x80 | len]);
  else if (len < 65536) { header = Buffer.alloc(4); header[0] = 0x81; header[1] = 0xfe; header.writeUInt16BE(len, 2); }
  else { header = Buffer.alloc(10); header[0] = 0x81; header[1] = 0xff; header.writeBigUInt64BE(BigInt(len), 2); }
  const masked = Buffer.alloc(payload.length);
  for (let i = 0; i < payload.length; i++) masked[i] = payload[i] ^ mask[i % 4];
  return Buffer.concat([header, mask, masked]);
}

function createReader(socket, initial) {
  let buffer = initial;
  const pending = [];
  const messages = [];
  const waiters = [];
  const tryParse = () => {
    while (buffer.length >= 2) {
      const first = buffer[0], second = buffer[1];
      const opcode = first & 0x0f;
      let length = second & 0x7f;
      let offset = 2;
      if (length === 126) { if (buffer.length < 4) return; length = buffer.readUInt16BE(2); offset = 4; }
      else if (length === 127) { if (buffer.length < 10) return; length = Number(buffer.readBigUInt64BE(2)); offset = 10; }
      if (buffer.length < offset + length) return;
      const payload = buffer.slice(offset, offset + length);
      buffer = buffer.slice(offset + length);
      if (opcode === 0x1) {
        const text = payload.toString('utf8');
        if (waiters.length) waiters.shift()(text);
        else messages.push(text);
      } else if (opcode === 0x8) {
        socket.end();
        return;
      }
    }
  };
  socket.on('data', chunk => { buffer = Buffer.concat([buffer, chunk]); tryParse(); });
  tryParse();
  return {
    next: () => messages.length ? Promise.resolve(messages.shift()) : new Promise(res => waiters.push(res)),
  };
}

(async () => {
  const targets = await getJson('/json/list');
  const page = targets.find(t => t.type === 'page');
  if (!page) throw new Error('未找到页面目标: ' + JSON.stringify(targets).slice(0, 300));
  const { socket, rest } = await connect(page.webSocketDebuggerUrl);
  const reader = createReader(socket, rest);
  let id = 0;
  const pending = new Map();
  const events = [];
  (async () => {
    for (;;) {
      const raw = await reader.next();
      const msg = JSON.parse(raw);
      if (msg.id && pending.has(msg.id)) { pending.get(msg.id)(msg); pending.delete(msg.id); }
      else if (msg.method) events.push(msg);
    }
  })().catch(() => { });

  const send = (method, params) => new Promise(resolve => {
    const callId = ++id;
    pending.set(callId, resolve);
    socket.write(encodeFrame(JSON.stringify({ id: callId, method, params: params || {} })));
  });

  await send('Runtime.enable');
  await send('Console.enable');
  await send('Log.enable');

  const evaluate = async expression => {
    const result = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (result.result && result.result.exceptionDetails) return 'EXCEPTION: ' + JSON.stringify(result.result.exceptionDetails.exception);
    return result.result && result.result.result ? result.result.result.value : null;
  };

  console.log('URL:', await evaluate('location.href'));
  console.log('title:', await evaluate('document.title'));
  console.log('api 类型:', await evaluate('typeof window.api'));
  console.log('__TAURI__:', await evaluate('typeof window.__TAURI__'));
  console.log('导航项:', await evaluate('document.querySelectorAll("#nav [data-page]").length'));
  console.log('可见页面:', await evaluate('[...document.querySelectorAll(".page")].filter(p=>p.offsetParent!==null).map(p=>p.id).join(",")'));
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
  socket.end();
})().catch(err => { console.error('SMOKE FAILED:', err.message); process.exit(1); });
