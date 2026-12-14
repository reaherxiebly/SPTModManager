// 检查界面脚本的语法：public 下的 js 文件，以及 index.html 里的内嵌脚本
const fs = require('fs');
const path = require('path');
const vm = require('vm');

const dir = path.join(__dirname, '..', 'public');
const read = file => fs.readFileSync(path.join(dir, file), 'utf8');
const sources = fs.readdirSync(dir).filter(f => f.endsWith('.js')).map(file => ({ file, code: read(file), line: 0 }));
const html = read('index.html');
for (const m of html.matchAll(/<script>([\s\S]*?)<\/script>/g)) {
  sources.push({ file: 'index.html', code: m[1], line: html.slice(0, m.index).split('\n').length - 1 });
}

let failed = 0;
for (const { file, code, line } of sources) {
  try {
    new vm.Script(code, { filename: `public/${file}`, lineOffset: line });
  } catch (err) {
    failed++;
    console.error(err.stack.split('\n').slice(0, 5).join('\n'));
  }
}
console.log(`已检查 ${sources.length} 段脚本，${failed} 段有语法错误`);
process.exit(failed ? 1 : 0);
