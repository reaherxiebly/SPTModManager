// 检查「先 Stitch 原型、再代码」的工作流：对照 docs/WORKFLOW.md 里的「功能与画板对照表」
//   node scripts/check-design.js              检查整张表（CI 未登录 Stitch CLI 时自动跳过云端画板校验）
//   node scripts/check-design.js --offline    仅做本地表格、界面文件与后端命令检查
//   node scripts/check-design.js "模组更新"    开工前关卡：对应画板必须已在 Stitch 画布上就绪
const fs = require('fs');
const path = require('path');
const { execFileSync } = require('child_process');

const root = path.join(__dirname, '..');
const projectId = process.env.STITCH_PROJECT_ID || '15701802658604385906';
const rawArgs = process.argv.slice(2);
const offline = rawArgs.includes('--offline') || process.env.STITCH_OFFLINE === '1';
const only = rawArgs.filter(a => a !== '--offline').join(' ').trim();

const read = file => fs.readFileSync(path.join(root, file), 'utf8');
const list = cell => cell.split('、').map(x => x.trim()).filter(Boolean);
const toRemotePath = slug => (slug.startsWith('screens/') || slug.endsWith('.html')) ? slug.replace(/^\/+/, '') : `screens/${slug}/index.html`;

function parseWorkflowTable(md) {
  const lines = md.split(/\r?\n/);
  const rows = [];
  let inSection = false;
  let passedSeparator = false;
  for (const line of lines) {
    if (/^##\s+功能与画板对照表\s*$/.test(line)) {
      inSection = true;
      passedSeparator = false;
      continue;
    }
    if (!inSection) continue;
    if (/^##\s+/.test(line)) break;
    if (!/^\|.*\|$/.test(line.trim())) continue;
    if (/^\|\s*[-:]+/.test(line.trim())) {
      passedSeparator = true;
      continue;
    }
    if (!passedSeparator) continue;
    const cols = line.split('|').slice(1, -1).map(x => x.trim());
    if (cols.length < 5) continue;
    const [name, boards, ui, commands, status] = cols;
    rows.push({ name, boards: list(boards), ui: list(ui), commands: list(commands), status });
  }
  return rows;
}

function runStitch(args) {
  const cmd = process.platform === 'win32' ? 'cmd.exe' : 'stitch';
  const fullArgs = process.platform === 'win32' ? ['/c', 'stitch.cmd', ...args] : args;
  const out = execFileSync(cmd, fullArgs, {
    encoding: 'utf8',
    timeout: 20000,
    maxBuffer: 20 * 1024 * 1024,
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  return JSON.parse(out.replace(/^\uFEFF/, ''));
}

const problems = [];
const warnings = [];
const rows = parseWorkflowTable(read('docs/WORKFLOW.md'));
if (!rows.length) {
  problems.push('未在 docs/WORKFLOW.md 的「功能与画板对照表」中解析到任何功能行');
}

const commands = new Set([...read('src-tauri/src/lib.rs').matchAll(/commands::(\w+)/g)].map(m => m[1]));
const picked = only ? rows.filter(r => r.name === only) : rows;
if (only && !picked.length) {
  problems.push(`对照表里没有「${only}」。先在 Stitch 画布做好原型，再到 docs/WORKFLOW.md 加一行（现有：${rows.map(r => r.name).join('、')}）`);
}

let filesMap = null;
let nodesMap = null;
const verifiedScreens = [];

if (offline) {
  console.log('已启用 --offline，跳过 Stitch 云端画板校验');
} else {
  let authed = false;
  try {
    const status = runStitch(['status', '--json']);
    authed = !!status.authenticated;
  } catch {
    authed = false;
  }

  if (!authed) {
    if (only) {
      problems.push('未检测到已登录的 Stitch CLI，无法校验画板。请先登录 Stitch（或加 --offline 仅做本地检查）');
    } else {
      console.log('未检测到已登录的 Stitch CLI，跳过 Stitch 云端画板校验');
    }
  } else {
    try {
      const filesResp = runStitch(['find', 'files', '--project', projectId, '--json']);
      if (!filesResp.success) throw new Error(JSON.stringify(filesResp));
      filesMap = new Map();
      for (const f of filesResp.data?.items || []) {
        const key = (f.path || f.name || '').replace(/^\/+/, '');
        if (key) filesMap.set(key, f);
      }

      const nodesResp = runStitch(['find', 'nodes', '--project', projectId, '--json']);
      if (!nodesResp.success) throw new Error(JSON.stringify(nodesResp));
      nodesMap = new Map();
      for (const n of nodesResp.data?.items || []) {
        if (n.sourceType !== 'SCREEN') continue;
        const key = (n.sourceUri || '').replace(/^\/+/, '');
        if (key) nodesMap.set(key, n);
      }

      if (!filesMap.has('DESIGN.md')) {
        problems.push(`Stitch 项目 ${projectId} 缺少 DESIGN.md`);
      }
    } catch (err) {
      problems.push(`读取 Stitch 项目 ${projectId} 失败：${err.message}`);
      filesMap = null;
      nodesMap = null;
    }
  }
}

const seenBoardSummary = new Set();
for (const r of picked) {
  if (!['原型', '已实现'].includes(r.status)) {
    problems.push(`「${r.name}」的状态只能写「原型」或「已实现」，现在是「${r.status}」`);
  }
  if (!r.boards.length) {
    problems.push(`「${r.name}」没有对应的 Stitch 画板`);
  }

  if (filesMap && nodesMap) {
    for (const b of r.boards) {
      const remotePath = toRemotePath(b);
      const file = filesMap.get(remotePath);
      const node = nodesMap.get(remotePath);
      if (!file) {
        problems.push(`「${r.name}」的 Stitch 画板文件 ${remotePath} 不存在`);
        continue;
      }
      if (!node) {
        problems.push(`「${r.name}」的画板 ${b} 未摆放到 Stitch 画布上`);
        continue;
      }
      const mode = node.metadata?.interactionMode || 'unset';
      if (mode !== 'interact') {
        warnings.push(`画板 ${b} 的 interactionMode 为 ${mode}，建议改为 interact`);
      }
      if (only && !seenBoardSummary.has(b)) {
        seenBoardSummary.add(b);
        verifiedScreens.push({
          slug: b,
          nodeId: node.id || (node.name || '').split('/').pop(),
          size: `${node.width}×${node.height}`,
          mode,
          etag: file.etag || '',
          updateTime: node.updateTime || file.updateTime || '',
        });
      }
    }
  }

  if (r.status !== '已实现') continue;
  if (!r.ui.length || !r.commands.length) {
    problems.push(`「${r.name}」标了已实现，但没有写界面文件或后端命令`);
  }
  for (const f of r.ui) {
    if (!fs.existsSync(path.join(root, 'public', f))) {
      problems.push(`「${r.name}」的界面文件 public/${f} 不存在`);
    }
  }
  for (const c of r.commands) {
    if (!commands.has(c)) {
      problems.push(`「${r.name}」的后端命令 ${c} 没有在 src-tauri/src/lib.rs 注册`);
    }
  }
}

for (const w of warnings) console.warn('! ' + w);
for (const p of problems) console.error('✗ ' + p);

if (only && verifiedScreens.length && !problems.length) {
  console.log(`Stitch 项目 ${projectId} 已核验画板：`);
  for (const s of verifiedScreens) {
    console.log(`  - ${s.slug} (${s.nodeId}, ${s.size}, mode=${s.mode}, etag=${s.etag}, updated=${s.updateTime})`);
  }
}

if (problems.length) {
  console.log(`有 ${problems.length} 处问题`);
} else if (only) {
  console.log(`「${only}」的 Stitch 原型已就绪，可以开始协同修改前后端`);
} else if (filesMap && nodesMap) {
  console.log(`已检查 ${picked.length} 项功能（含 Stitch 项目 ${projectId}：${filesMap.size} 个文件、${nodesMap.size} 张画板、DESIGN.md），没有发现问题`);
} else {
  console.log(`已检查 ${picked.length} 项功能，没有发现问题`);
}
process.exit(problems.length ? 1 : 0);
