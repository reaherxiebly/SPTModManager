// 检查「先原型、再代码」的流程：对照 docs/WORKFLOW.md 里的表格
//   node scripts/check-design.js              检查整张表
//   node scripts/check-design.js "模组更新"    开工前的关卡：这个功能的原型场景必须已经做好并更新到画布
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const { execFileSync } = require('child_process');

const root = path.join(__dirname, '..');
// 原型源码在仓库主目录旁边的 ModDesign。从工作树里运行时也要找到主目录，所以用 git 的公共目录来定位
function mainRepo() {
  try {
    const dir = execFileSync('git', ['rev-parse', '--path-format=absolute', '--git-common-dir'], { cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
    return path.dirname(dir);
  } catch { return root; }
}
const design = process.env.SPT_DESIGN_DIR || path.join(mainRepo(), '..', 'ModDesign');
const only = (process.argv[2] || '').trim();
const read = file => fs.readFileSync(path.join(root, file), 'utf8');
const list = cell => cell.split('、').map(x => x.trim()).filter(Boolean);
const problems = [], editing = new Set();

const rows = read('docs/WORKFLOW.md').split(/\r?\n/)
  .filter(line => /^\|.*Next-/.test(line))
  .map(line => line.split('|').slice(1, -1).map(x => x.trim()))
  .map(([name, boards, ui, commands, status]) => ({ name, boards: list(boards), ui: list(ui), commands: list(commands), status }));
const commands = new Set([...read('src-tauri/src/lib.rs').matchAll(/commands::(\w+)/g)].map(m => m[1]));

const picked = only ? rows.filter(r => r.name === only) : rows;
if (only && !picked.length) {
  problems.push(`对照表里没有「${only}」。先在画布上做好原型，再到 docs/WORKFLOW.md 加一行（现有：${rows.map(r => r.name).join('、')}）`);
}

const hasDesign = fs.existsSync(path.join(design, 'published.json'));
if (!hasDesign && only) problems.push(`找不到原型源码：${design}。可以用环境变量 SPT_DESIGN_DIR 指定位置`);
const published = hasDesign ? JSON.parse(fs.readFileSync(path.join(design, 'published.json'), 'utf8')).files : {};
// 画布上一张画板装着一个区域的多个场景。对照表写的是场景名，原型生成时记下了每个场景在哪张画板里
const statesFile = path.join(design, 'design', 'states.json');
const states = fs.existsSync(statesFile) ? JSON.parse(fs.readFileSync(statesFile, 'utf8')) : null;

for (const r of picked) {
  if (!['原型', '已实现'].includes(r.status)) problems.push(`「${r.name}」的状态只能写「原型」或「已实现」，现在是「${r.status}」`);
  if (!r.boards.length) problems.push(`「${r.name}」没有对应的场景`);
  if (hasDesign) for (const b of r.boards) {
    const board = states ? states[b] : b;
    const file = board && path.join(design, 'design', 'project', board + '.dc.html');
    if (!file || !fs.existsSync(file)) { problems.push(`「${r.name}」的场景 ${b} 不存在`); continue; }
    const sha = crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
    const live = published[`project/${board}.dc.html`];
    if (live === sha) continue;
    // 所有画板共用一份源码，别人改任何一处都会让全部画板变样。整表检查只提示，开工前的关卡仍然要求一致
    if (!live) problems.push(`「${r.name}」的场景 ${b} 所在的画板 ${board} 还没有更新到画布`);
    else if (only) problems.push(`「${r.name}」的场景 ${b} 所在的画板 ${board} 在本地改过，还没有更新到画布。如果不是你改的，说明有别的会话正在改原型，等它更新完再开工`);
    else editing.add(board);
  }
  if (r.status !== '已实现') continue;
  if (!r.ui.length || !r.commands.length) problems.push(`「${r.name}」标了已实现，但没有写界面文件或后端命令`);
  for (const f of r.ui) if (!fs.existsSync(path.join(root, 'public', f))) problems.push(`「${r.name}」的界面文件 public/${f} 不存在`);
  for (const c of r.commands) if (!commands.has(c)) problems.push(`「${r.name}」的后端命令 ${c} 没有在 lib.rs 注册`);
}

for (const p of problems) console.error('✗ ' + p);
if (editing.size) console.log(`提示：本地原型有还没更新到画布的改动（涉及 ${editing.size} 张画板），这不影响已经在画布上的版本`);
if (!hasDesign && !only) console.log('没有找到原型源码，跳过画板文件的检查');
console.log(problems.length ? `有 ${problems.length} 处问题` : only ? `「${only}」的原型已在画布上，可以开始写代码` : `已检查 ${picked.length} 项功能，没有发现问题`);
process.exit(problems.length ? 1 : 0);
