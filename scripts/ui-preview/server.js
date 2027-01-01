'use strict';
// 开发用界面预览：静态托管 public/，并在 index.html 中注入模拟的 Tauri 后端 (mock-tauri.js)。
// 只用来在浏览器里查看和操作界面，不会读写真实的游戏目录。用法见 docs/DEVELOPMENT.md「界面预览」。
const http = require('http');
const fs = require('fs');
const path = require('path');

const PUBLIC = path.resolve(__dirname, '..', '..', 'public');
const MOCK = path.join(__dirname, 'mock-tauri.js');
const PORT = Number(process.env.PORT || 5178);
const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8', '.png': 'image/png', '.svg': 'image/svg+xml' };

http.createServer((req, res) => {
  const url = decodeURIComponent(req.url.split('?')[0]);
  if (url === '/__mock-tauri.js') {
    res.writeHead(200, { 'Content-Type': TYPES['.js'], 'Cache-Control': 'no-store' });
    return fs.createReadStream(MOCK).pipe(res);
  }
  if (url === '/__mock-updates.js' || url === '/__mock-github.js' || url === '/__mock-saves.js' || url === '/__mock-records.js' || url === '/__mock-names.js' || url === '/__mock-role.js' || url === '/__mock-loc.js' || url === '/__mock-ver.js' || url === '/__mock-plans.js' || url === '/__flow.js' || url === '/__steady.js') {
    res.writeHead(200, { 'Content-Type': TYPES['.js'], 'Cache-Control': 'no-store' });
    return fs.createReadStream(path.join(__dirname, url.slice(3))).pipe(res);
  }
  const file = path.join(PUBLIC, url === '/' ? 'index.html' : url);
  if (!file.startsWith(PUBLIC) || !fs.existsSync(file) || fs.statSync(file).isDirectory()) { res.writeHead(404); return res.end('not found'); }
  res.writeHead(200, { 'Content-Type': TYPES[path.extname(file)] || 'application/octet-stream', 'Cache-Control': 'no-store' });
  if (path.basename(file) === 'index.html') {
    const html = fs.readFileSync(file, 'utf8').replace('<script src="/api.js', '<script src="/__mock-tauri.js"></script>\n<script src="/__mock-updates.js"></script>\n<script src="/__mock-github.js"></script>\n<script src="/__mock-saves.js"></script>\n<script src="/__mock-records.js"></script>\n<script src="/__mock-names.js"></script>\n<script src="/__mock-role.js"></script>\n<script src="/__mock-loc.js"></script>\n<script src="/__mock-ver.js"></script>\n<script src="/__mock-plans.js"></script>\n<script src="/api.js');
    return res.end(html);
  }
  fs.createReadStream(file).pipe(res);
}).listen(PORT, '127.0.0.1', () => console.log(`UI preview on http://127.0.0.1:${PORT}`));
