'use strict';
/* AI 助手页：对话、逐步执行工具、动手前的确认、历史对话。模型每说完一步，这里执行它要的操作，再把结果发回去 */
PAGES.ai = 'AI 助手';
const AC = { id: '', title: '', msgs: [], files: [], run: null, live: null, ask: null, allow: false, note: '', err: '', more: false, open: new Set(), hist: null, histOpen: false, usage: null, stick: true, loading: false };
const AI_ROUNDS = 40;            // 一条消息最多走多少步，防止一直绕圈
const AI_RESULT = 24000;         // 一个结果最多发给模型多少字
const FILE_MAX = 20 * 1048576;
/** 截断文字，不把一个表情从中间切开（半个表情没法编码，整段对话都会发不出去） */
const clip = (s, n) => s.length > n ? s.slice(0, n).replace(/[\uD800-\uDBFF]$/, '') : s;

// ---------------- Markdown：先转义再加格式，只认常用写法，链接只允许 http(s) ----------------
function mdInline(s) {
  // 代码和链接先换成占位符，加粗、斜体就不会伸进网址里
  const kept = [], keep = html => { kept.push(html); return `\u0001${kept.length - 1}\u0001`; };
  const mark = t => t.replace(/\*\*([^*\n]+)\*\*/g, '<b>$1</b>').replace(/(^|[^\w*])\*([^*\s][^*\n]*)\*(?!\w)/g, '$1<em>$2</em>').replace(/~~([^~\n]+)~~/g, '<s>$1</s>');
  const link = (u, t) => keep(`<a href="${esc(u)}" target="_blank" rel="noopener" title="${esc(u)}">${t}</a>`);
  s = String(s).replace(/\u0001/g, '')
    .replace(/`([^`\n]+)`/g, (_, c) => keep(`<code>${esc(c)}</code>`))
    .replace(/!?\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)\)/g, (_, t, u) => link(u, mark(esc(t))))
    .replace(/(^|[\s（(：，。*~])(https?:\/\/[^\s<>"'`，。；、）)\u0001]+)/g, (_, a, u) => { const end = /[*~_.,;:!?]*$/.exec(u)[0]; return a + link(u.slice(0, u.length - end.length), esc(u.slice(0, u.length - end.length))) + end; });
  s = mark(esc(s));
  // 链接文字里可能还有代码，多换几层
  for (let k = 0; k < 3 && s.includes('\u0001'); k++) s = s.replace(/\u0001(\d+)\u0001/g, (_, i) => kept[i] ?? '');
  return s;
}
function md(text) {
  const out = [], lines = String(text || '').replace(/\r/g, '').split('\n');
  let i = 0;
  const LI = /^(\s*)([-*+•]|\d{1,3}[.)、])\s+(.*)$/, SEP = /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)*\|?\s*$/;
  const cells = l => l.trim().replace(/^\||\|$/g, '').split('|').map(c => mdInline(c.trim()));
  const special = l => /^\s*```/.test(l) || LI.test(l) || /^#{1,6}\s/.test(l) || /^\s*>/.test(l) || /^\s*([-*_])(\s*\1){2,}\s*$/.test(l);
  while (i < lines.length) {
    const l = lines[i];
    if (!l.trim()) { i++; continue; }
    if (/^\s*```/.test(l)) { const code = []; i++; while (i < lines.length && !/^\s*```/.test(lines[i])) code.push(lines[i++]); i++; out.push(`<pre>${esc(code.join('\n'))}</pre>`); continue; }
    if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(l)) { out.push('<hr>'); i++; continue; }
    const h = /^#{1,6}\s+(.*)$/.exec(l); if (h) { out.push(`<p><b>${mdInline(h[1].replace(/\s*#+$/, ''))}</b></p>`); i++; continue; }
    if (/^\s*>/.test(l)) { const q = []; while (i < lines.length && /^\s*>/.test(lines[i])) q.push(lines[i++].replace(/^\s*>\s?/, '')); out.push(`<blockquote>${md(q.join('\n'))}</blockquote>`); continue; }
    if (l.includes('|') && SEP.test(lines[i + 1] || '')) {
      const head = cells(l), rows = []; i += 2;
      while (i < lines.length && lines[i].includes('|') && lines[i].trim()) rows.push(cells(lines[i++]));
      out.push(`<div class="tw"><table><thead><tr>${head.map(c => `<th>${c}</th>`).join('')}</tr></thead><tbody>${rows.map(r => `<tr>${head.map((_, k) => `<td>${r[k] ?? ''}</td>`).join('')}</tr>`).join('')}</tbody></table></div>`);
      continue;
    }
    if (LI.test(l)) {
      const items = [];
      while (i < lines.length) {
        const m = LI.exec(lines[i]);
        if (m) items.push({ d: m[1].replace(/\t/g, '  ').length, o: /\d/.test(m[2]) ? parseInt(m[2], 10) : 0, t: [m[3]] });
        else if (lines[i].trim() && /^\s{2,}/.test(lines[i]) && !special(lines[i])) items.at(-1).t.push(lines[i].trim());
        else if (!lines[i].trim() && LI.test(lines[i + 1] || '')) { /* 列表项之间的空行 */ } else break;
        i++;
      }
      const build = (from, depth) => {
        let html = '', k = from; const o = items[from].o;
        while (k < items.length && items[k].d >= depth) {
          let li = items[k].t.map(mdInline).join('<br>'), next = k + 1;
          if (next < items.length && items[next].d > items[k].d) { const [sub, end] = build(next, items[next].d); li += sub; next = end; }
          html += `<li>${li}</li>`; k = next;
        }
        return [o ? `<ol start="${o}">${html}</ol>` : `<ul>${html}</ul>`, k];
      };
      let k = 0; while (k < items.length) { const [html, end] = build(k, items[k].d); out.push(html); k = Math.max(end, k + 1); }
      continue;
    }
    const p = []; while (i < lines.length && lines[i].trim() && !(p.length && special(lines[i]))) { p.push(lines[i++]); if (lines[i]?.includes('|') && SEP.test(lines[i + 1] || '')) break; }
    out.push(`<p>${p.map(mdInline).join('<br>')}</p>`);
  }
  return out.join('');
}

// ---------------- 消息区 ----------------
const mdCache = new WeakMap();
const mdOf = m => { if (!mdCache.has(m)) mdCache.set(m, md(m.text)); return mdCache.get(m); };
const partView = p => p.type === 'text' ? esc(p.text) : p.kind === 'image' && p.data ? `<img src="data:${esc(p.mime)};base64,${esc(p.data)}" alt="${esc(p.name)}">` : `<span class="att">${ic('file')}${esc(p.name || KIND[p.kind])}</span>`;
function resultRow(r, key) {
  const st = r.state, open = AC.open.has(key), more = r.list?.length, icon = st === 'run' ? '<span class="spin dim"></span>' : st === 'ok' ? `<span class="ok" style="display:grid">${ic('chk')}</span>` : `<span class="${st === 'bad' ? 'warn' : 'dim'}" style="display:grid">${ic(st === 'bad' ? 'warn' : 'x')}</span>`;
  const inner = `${icon}<span class="wrap">${esc(r.title || r.name)}</span><span class="r wrap">${esc(st === 'run' ? '正在处理' : r.short || '')}</span>`;
  return `<div class="mt" data-key="${esc(key)}">${more ? `<button type="button" data-act="ac-more" data-k="${esc(key)}" aria-expanded="${open}">${inner}<span class="cv" style="display:grid">${ic('chev', 'width:13px;height:13px')}</span></button>` : `<div>${inner}</div>`}${more ? fold(open, `<ul class="tips">${r.list.slice(0, 80).map(x => `<li>${esc(x)}</li>`).join('')}</ul>`) : ''}</div>`;
}
function askCard(a) {
  return `<div class="mc" role="group" aria-label="需要你确认" data-key="ask"><b>${esc(a.title)}？</b>${a.list.length ? `<dl class="dl">${a.list.map(([k, v]) => `<dt>${esc(k)}</dt><dd class="wrap">${esc(v)}</dd>`).join('')}</dl>` : ''}<div class="row" style="gap:8px"><button type="button" class="btn ${a.danger ? 'dan' : 'pri'}" data-act="ac-yes" id="acYes">${esc(a.ok)}</button><button type="button" class="btn" data-act="ac-no">不要</button>${a.danger ? '' : '<button type="button" class="btn gho push" data-act="ac-all" title="这次对话里不再逐项询问，卸载和删除除外">这次对话都允许</button>'}</div></div>`;
}
function msgHtml(m, i) {
  if (m.role === 'user') return `<div class="mu" data-key="m${i}">${m.parts.filter(p => !p.hidden).map(partView).join('<br>')}</div>`;
  if (m.role === 'assistant') {
    const pics = (m.images || []).filter(x => x.data).map(x => `<img src="data:${esc(x.mime)};base64,${esc(x.data)}" alt="生成的图片">`).join('');
    return (m.thinking ? `<div class="mt th" data-key="t${i}"><button type="button" data-act="ac-more" data-k="t${i}" aria-expanded="${AC.open.has('t' + i)}"><span class="dim">思考过程</span><span class="cv r" style="display:grid">${ic('chev', 'width:13px;height:13px')}</span></button>${fold(AC.open.has('t' + i), `<div class="tx">${esc(m.thinking.trim())}</div>`)}</div>` : '')
      + (m.text || pics ? `<div class="ma" data-key="m${i}">${mdOf(m)}${pics}</div>` : '');
  }
  return m.results.map((r, k) => {
    if (r.state === 'ask' || r.state === 'wait') return '';
    const said = r.asked ? `<p class="dim row" style="gap:8px" data-key="a${i}-${k}">${ic(r.state === 'no' ? 'x' : 'chk')}<span>${r.state === 'no' ? '你没有同意' : '你同意了'}：${esc(r.asked)}</span></p>` : '';
    return said + (r.state === 'no' ? '' : resultRow(r, `r${i}-${k}`));
  }).join('');
}
const SUGGEST = () => [['warn', '检查有没有不兼容的模组'], ['play', '启动游戏'], ['search', '找几个让 AI 更聪明的模组'], ['tag', '按用途给模组打标签'], ['lang', '把已安装模组的说明翻译成中文'], ['terminal', hasFika() ? 'Headless 起不来，看看日志' : '服务端报错了，看看日志'], ['download', '把能更新的模组都更新一下'], ['flag', '我最近打得怎么样']];
const liveHtml = () => { const L = AC.live; if (!L) return ''; return `${L.text ? `<div class="ma">${md(L.text)}</div>` : ''}${L.note ? `<p class="dim row" style="gap:8px">${ic('info')}<span class="wrap">${esc(L.note)}</span></p>` : ''}<p class="dim row" role="status" style="gap:10px"><span class="spin"></span><span class="think">${esc(L.tool ? `正在准备：${L.tool}` : L.text ? '正在回答' : L.think ? L.think.trim().split('\n').at(-1).replace(/[*#`]/g, '').slice(-60) || '正在思考' : '正在思考')}</span></p>`; };
R.ai = function renderAi() {
  const el = $('#scr-ai'), x = aiChatModel(), models = aiModels(), busy = !!AC.run;
  U.AIC = { m: keyOfRef(AI.cfg?.chat), e: x?.m.effort || '' };
  const head = `<header class="head"><h1>AI 助手</h1><div class="end">${x ? `${sel('AIC.m', models.map(o => [o.key, models.some(z => z !== o && z.m.name === o.m.name) ? `${o.m.name} · ${o.p.name}` : o.m.name]), U.AIC.m, '使用的模型')}${sel('AIC.e', effortsOf(x.m).map(e => [e, '思考：' + EFFORT[e]]), U.AIC.e, '思考强度')}` : ''}<button type="button" class="btn gho" data-act="ac-hist" id="acHist" aria-expanded="${AC.histOpen}">历史</button><button type="button" class="btn" data-act="ac-new"${attr('disabled', !AC.msgs.length)}>${ic('plus')}新对话</button></div></header>`;
  const hist = AC.histOpen ? `<section class="pop hp" id="acHp" aria-label="历史对话">${AC.hist === null ? '<div class="empty" style="padding:26px 20px"><span class="spin"></span></div>' : AC.hist.length ? `<ul style="max-height:340px;overflow:auto">${AC.hist.map(h => `<li data-key="${esc(h.id)}"><button type="button" data-act="ac-load" data-id="${esc(h.id)}"${h.id === AC.id ? ' aria-current="true"' : ''}><span>${esc(h.title)}</span><span class="dim num">${esc(fmtDate(h.updatedAt).replace(/^\d+\//, ''))}</span></button><button type="button" class="icb bare" data-act="ac-del" data-id="${esc(h.id)}" aria-label="删除 ${esc(h.title)}" title="删除">${ic('x')}</button></li>`).join('')}</ul>` : '<div class="empty" style="padding:26px 20px">还没有历史对话</div>'}</section>` : '';
  if (!x) { morph(el, `${head}<div class="view"><div class="pan empty"><b>还没有接入模型</b><p style="max-width:420px">填上你自己的 AI 服务地址和 API Key，再选要用的模型，就可以开始对话。</p><button type="button" class="btn pri" data-act="ai-add">添加 AI 服务…</button></div></div>${hist}`); return; }
  const kinds = ['image', 'pdf', 'audio', 'video'].filter(k => x.m.input.includes(k));
  const tok = AC.usage, limit = x.m.context, pct = tok && limit ? Math.min(100, tok / limit * 100) : 0;
  const body = !AC.msgs.length ? `<div class="chat" data-key="hello"><div class="hello"><h2>想做什么？</h2><p>可以查找、安装和更新模组，检查环境，看日志和战绩，启动游戏。${{ always: '查看以外的操作都会先问你。', change: '改动之前会先问你。', danger: '卸载和删除之前会先问你。' }[AI.cfg.confirm]}</p>${x.m.tools === false ? `<div class="note" style="margin-bottom:14px">${ic('warn')}<div><p>这个模型不能调用工具，只能聊天，不能替你操作。</p></div></div>` : `<div class="sug">${SUGGEST().map(([i, t]) => `<button type="button" data-act="ac-sug">${ic(i)}<span>${esc(t)}</span></button>`).join('')}</div>`}</div></div>`
    : `<div class="chat" id="acLog" role="log" aria-label="对话" data-key="log"><div class="cw1">${AC.msgs.map(msgHtml).join('')}${AC.ask ? askCard(AC.ask) : ''}<div id="acLive" data-key="live" class="lv1">${liveHtml()}</div>
    ${AC.err ? `<div class="note bad" role="alert" data-key="err">${ic('warn')}<div><p class="wrap">${esc(AC.err)}</p></div><button type="button" class="btn sm" data-act="ac-retry">重试</button></div>` : ''}${AC.more ? `<div class="note info" data-key="more">${ic('info')}<div><p>${esc(AC.more)}</p></div><button type="button" class="btn sm" data-act="ac-retry">继续</button></div>` : ''}</div></div>`;
  morph(el, `${head}${body}<div class="comp" data-key="comp"><div>${AC.files.length ? `<div class="row" style="gap:6px;margin-bottom:8px">${AC.files.map((f, i) => `<span class="att">${ic('file')}${esc(f.name)}<button type="button" class="icb bare" data-act="ac-unfile" data-i="${i}" aria-label="移除 ${esc(f.name)}">${ic('x')}</button></span>`).join('')}</div>` : ''}
  <div class="cbx">${kinds.length ? `<button type="button" class="icb bare" data-act="ac-file" aria-label="添加${kinds.map(k => KIND[k]).join('、')}" title="添加${kinds.map(k => KIND[k]).join('、')}">${ic('plus')}</button>` : ''}<textarea id="acIn" rows="1" placeholder="说说你想做什么" aria-label="输入消息" data-bind="ACX.draft" data-input="ac-draft"></textarea>${busy ? `<button type="button" class="btn" data-act="ac-stop"${attr('disabled', AC.run.stop)}${AC.run.stop ? ' title="做到一半的操作不能中断，做完就停"' : ''}>${hold(AC.run.stop ? '<span class="spin"></span>正在停止' : ic('stop') + '停止', ['正在停止'], true)}</button>` : `<button type="button" class="btn pri" id="acSend" data-act="ac-send"${attr('disabled', !U.ACX?.draft?.trim() && !AC.files.length)}>发送</button>`}</div>
  <div class="cft"><span>Enter 发送，Shift + Enter 换行</span>${AC.allow ? '<span class="warn">这次对话不再逐项确认</span><button type="button" class="lnk" data-act="ac-noall">恢复确认</button>' : ''}${tok ? `<span class="row push" style="gap:8px" title="这次对话占用的上下文，太长时会省略较早的内容"><span class="num">${fmtTok(tok)}${limit ? ' / ' + fmtTok(limit) : ''}</span>${limit ? `<span class="bar"><i style="width:${pct.toFixed(1)}%"></i></span>` : ''}</span>` : ''}</div></div></div>${hist}`);
  const box = $('#acLog');
  if (box && !box.dataset.spy) { box.dataset.spy = '1'; box.addEventListener('scroll', () => { AC.stick = box.scrollHeight - box.scrollTop - box.clientHeight < 40; }); }
  // 文字由用户输入，局部更新不覆盖正在编辑的内容
  const input = $('#acIn'); if (input && input.value !== (U.ACX?.draft || '')) input.value = U.ACX?.draft || '';
  stickDown();
};
const stickDown = () => { const box = $('#acLog'); if (box && AC.stick) box.scrollTop = box.scrollHeight; };
let liveTimer = 0;
/** 出字时只更新最后一小块，最多每 60 毫秒一次 */
function drawLive() {
  if (liveTimer) return;
  liveTimer = setTimeout(() => { liveTimer = 0; const el = $('#acLive'); if (el && U.page === 'ai' && AC.live) { morph(el, liveHtml()); stickDown(); } }, 60);
}
on('ac-more', el => { const k = el.dataset.k; AC.open.has(k) ? AC.open.delete(k) : AC.open.add(k); AC.stick = false; rerender('ai'); });
on('ac-sug', el => sendAi(el.textContent.trim()));
on('ac-draft', el => { const b = $('#acSend'); if (b) b.disabled = !el.value.trim() && !AC.files.length; });
on('ac-noall', () => { AC.allow = false; rerender('ai'); });
ACT['AIC.m'] = () => { const r = refOf(U.AIC.m); if (r) saveAi({ chat: r }); };
ACT['AIC.e'] = async () => {
  const x = aiChatModel(), effort = U.AIC.e; if (!x) return;
  x.m.effort = effort; rerender('ai');
  try { takeAi(await post('/api/ai/provider', { id: x.p.id, name: x.p.name, format: x.p.format, baseUrl: x.p.baseUrl, models: x.p.models })); } catch (e) { log('保存思考强度失败：' + e.message, 'err'); }
};
document.addEventListener('keydown', e => { if (e.target.id === 'acIn' && e.key === 'Enter' && !e.shiftKey && !e.isComposing && e.keyCode !== 229) { e.preventDefault(); if (!AC.run) sendAi(e.target.value); } });

// ---------------- 附件 ----------------
const kindOf = f => f.type === 'application/pdf' ? 'pdf' : ['image', 'audio', 'video'].find(k => f.type.startsWith(k + '/'));
const readB64 = blob => new Promise((res, rej) => { const r = new FileReader(); r.onload = () => res(String(r.result).split(',')[1] || ''); r.onerror = () => rej(new Error('读不出这个文件')); r.readAsDataURL(blob); });
/** 大图先缩小，清晰度够用也省不少费用；服务商只收 png、jpeg、webp、gif，别的格式转成 jpeg */
async function shrink(f) {
  const plain = /^image\/(png|jpeg|webp|gif)$/.test(f.type);
  if (plain && (f.size < 1048576 || f.type === 'image/gif')) return f;
  let bmp; try { bmp = await createImageBitmap(f); } catch { throw new Error('不支持这种图片，请转成 PNG 或 JPG'); }
  const k = Math.min(1, 1800 / Math.max(bmp.width, bmp.height)), c = document.createElement('canvas'), g = c.getContext('2d');
  c.width = Math.max(1, Math.round(bmp.width * k)); c.height = Math.max(1, Math.round(bmp.height * k));
  g.fillStyle = '#fff'; g.fillRect(0, 0, c.width, c.height); g.drawImage(bmp, 0, 0, c.width, c.height);
  return new Promise((res, rej) => c.toBlob(b => b ? res(b) : rej(new Error('图片转换失败')), 'image/jpeg', .88));
}
async function addFiles(files) {
  const x = aiChatModel(); if (!x) return;
  for (const f of files) {
    const kind = kindOf(f);
    if (!kind || !x.m.input.includes(kind)) { toast(`${x.m.name} 不能接收这种文件：${f.name}`, { k: 'warn' }); continue; }
    if (f.size > FILE_MAX) { toast(`${f.name} 超过 20 MB`, { k: 'warn' }); continue; }
    try { const b = kind === 'image' ? await shrink(f) : f; AC.files.push({ type: 'media', kind, mime: b.type || f.type, name: f.name || '图片', data: await readB64(b) }); } catch (e) { toast(`${f.name}：${e.message}`, { k: 'warn' }); }
  }
  rerender('ai');
}
on('ac-file', () => { const x = aiChatModel(), i = document.createElement('input'); i.type = 'file'; i.multiple = true; i.accept = ['image', 'audio', 'video'].filter(k => x.m.input.includes(k)).map(k => k + '/*').concat(x.m.input.includes('pdf') ? '.pdf' : []).join(','); i.onchange = () => addFiles(i.files); i.click(); });
on('ac-unfile', el => { AC.files.splice(+el.dataset.i, 1); rerender('ai'); });
document.addEventListener('paste', e => { if (e.target.id !== 'acIn') return; const fs = [...(e.clipboardData?.files || [])]; if (fs.length) { e.preventDefault(); addFiles(fs); } });

// ---------------- 确认 ----------------
/** 这个操作要不要先问：卸载、删除一类始终问 */
const needAsk = level => level === 'danger' || (!AC.allow && (AI.cfg.confirm === 'always' ? level !== 'read' : AI.cfg.confirm === 'change' && level === 'change'));
function askUser(plan, danger) {
  return new Promise(res => {
    AC.ask = { title: plan.title, ok: plan.ok || '继续', list: (plan.list || []).filter(Boolean).map(([k, v]) => [k, String(v)]), danger, res: v => { AC.ask = null; rerender('ai'); res(v); } };
    AC.stick = true; rerender('ai');
    // 不自动把焦点放到「同意」上：正在打字时顺手按下回车就会误同意
    if (U.page !== 'ai') toast(`AI 想要${plan.title}，等你确认`, { k: 'warn', act: '去看看', run: () => go('ai'), ms: 20000 });
  });
}
on('ac-yes', () => AC.ask?.res(true));
on('ac-no', () => AC.ask?.res(false));
on('ac-all', () => { AC.allow = true; AC.ask?.res(true); });

// ---------------- 执行一个工具 ----------------
const STOPPED = '用户停止了，这一步没有做。';
const dirsNow = () => `${D.state?.mainPath}|${D.state?.headlessPath}`;
/** 有的模型会把 true 写成 "true"、把单个值写成数组，先按说明转换；转不了的返回说明 */
function fixArgs(t, args) {
  for (const [k, v] of Object.entries(args)) {
    const want = t.parameters.properties[k];
    if (!want) continue;
    if (v === null) { delete args[k]; continue; }
    if (want.type === 'boolean' && typeof v !== 'boolean') { if (!/^(true|false)$/i.test(String(v))) return `${k} 要写 true 或 false`; args[k] = /^true$/i.test(String(v)); }
    else if (want.type === 'integer') { const n = Number(v); if (typeof v === 'object' || String(v).trim() === '' || !Number.isInteger(n)) return `${k} 要写整数`; args[k] = n; }
    else if (want.type === 'array') { let list = v; if (typeof v === 'string' && /^\s*\[/.test(v)) try { list = JSON.parse(v); } catch { /* 就当成一个值 */ } args[k] = (Array.isArray(list) ? list : [list]).map(x => want.items?.type === 'integer' ? Number(x) : String(x)); }
    else if (want.type === 'string' && typeof v !== 'string') { if (typeof v === 'object') return `${k} 要写文字`; args[k] = String(v); }
  }
  return '';
}
async function runTool(call, r, run) {
  const t = AIT.get(call.name), done = (state, short, content, more) => { Object.assign(r, { state, short, content: typeof content === 'string' ? content : JSON.stringify(content), error: state !== 'ok' }, more); if (r.content.length > AI_RESULT) r.content = clip(r.content, AI_RESULT) + '…（内容太长，后面省略了，可以缩小范围再查）'; rerender('ai'); };
  const args = call.args && typeof call.args === 'object' && !Array.isArray(call.args) ? { ...call.args } : {};
  if (!t) return done('bad', '没有这个功能', `没有名为 ${call.name} 的工具`);
  const wrong = args.__invalid === undefined ? fixArgs(t, args) : '参数不是有效的 JSON，请重新调用';
  r.title = aiToolLabel(t, args);
  if (wrong) return done('bad', '参数写错了', wrong);
  const lack = (t.parameters.required || []).filter(k => args[k] === undefined || (args[k] === '' && !t.allowEmpty?.includes(k)));
  if (lack.length) return done('bad', '参数不完整', `缺少参数：${lack.join('、')}`);
  try {
    const dirs = dirsNow();
    r.state = 'run'; rerender('ai');
    const plan = t.plan ? await t.plan(args) : null;
    if (plan) r.title = aiToolLabel(t, args, plan);
    if (plan?.skip) return done('ok', plan.skip.s, plan.skip.d);
    if (run.stop) return done('no', '已停止', STOPPED);
    if (needAsk(t.level)) {
      r.state = 'ask';
      const ok = await askUser(plan || { title: r.title }, t.level === 'danger');
      r.asked = plan?.title || r.title;
      if (!ok || run.stop) plan?.drop?.(); // 准备时留下的临时文件
      if (run.stop) { r.asked = ''; return done('no', '已停止', STOPPED); }
      if (!ok) return done('no', '没有同意', '用户没有同意这个操作，没有执行。不要重复请求，问问用户想怎么办。');
      // 确认卡不挡住别的页面，等确认的时候用户可能去换了目录
      if (dirsNow() !== dirs) return done('bad', '目录变了，没有执行', '等用户确认的时候，游戏目录换过了，这一步没有执行。请重新查看后再调用');
      r.state = 'run'; rerender('ai');
    }
    if (t.level !== 'read' || t.stop) run.tool = { stop: () => t.stop?.(plan) };
    const res = await t.run(args, plan, run);
    done('ok', res.s, res.d ?? '完成', { list: res.list?.length ? res.list.map(String) : undefined });
  } catch (e) { done(run.stop ? 'no' : 'bad', e.message, `出错：${e.message}`); }
  finally { if (t.level !== 'read' || t.stop) run.tool = null; }
}

// ---------------- 对话 ----------------
/** 发给后端的消息：去掉只给界面用的内容 */
const wire = msgs => msgs.map(m => m.role === 'user' ? { role: 'user', parts: m.parts } : m.role === 'assistant' ? { role: 'assistant', text: m.text, calls: m.calls, raw: m.raw } : { role: 'tool', results: m.results.map(r => ({ id: r.id, name: r.name, content: r.content || STOPPED, error: !!r.error })) });
async function sendAi(text) {
  text = String(text || '').trim();
  if (AC.run || (!text && !AC.files.length)) return;
  if (!aiChatModel()) { rerender('ai'); return; }
  const key = AC.key ||= {}, env = aiEnv();
  key.system ||= aiSystem(); key.env ||= env;
  const parts = [...AC.files, ...(text ? [{ type: 'text', text }] : [])];
  if (key.env !== env) { parts.push({ type: 'text', hidden: true, text: `（环境有变化，以这里为准）\n${env}` }); key.env = env; }
  AC.msgs.push({ role: 'user', parts });
  AC.title ||= clip(text.replace(/\s+/g, ' '), 40) || AC.files[0]?.name || '';
  AC.files = []; (U.ACX ||= {}).draft = ''; const i = $('#acIn'); if (i) i.value = '';
  AC.stick = true;
  await runAi();
}
/** 还没结束的运行。切到别的对话后，做到一半的操作会做完，做完再存进它自己的对话 */
const AIR = new Set();
async function runAi() {
  // 对话进行中可能切到另一段：消息和存档都跟着开始时的那一段走，不会串
  const msgs = AC.msgs, key = AC.key ||= {}, title = AC.title, run = AC.run = { stop: false, id: '', msgs, key, title }, save = () => saveChat(msgs, key, title), mine = () => AC.run === run;
  key.system ||= aiSystem(); AIR.add(run);
  AC.err = ''; AC.more = false;
  try {
    for (let round = 0; ; round++) {
      if (round >= AI_ROUNDS) { if (mine()) AC.more = `已经连续做了 ${AI_ROUNDS} 步，先停在这里。`; break; }
      const x = aiChatModel(); if (!x) throw new Error('没有可用的模型，请重新选择');
      run.id = 'c' + Math.random().toString(36).slice(2);
      const live = AC.live = { text: '', think: '', tool: '', note: '' };
      rerender('ai');
      const turn = await aiStream({ runId: run.id, provider: x.p.id, model: x.m.id, system: key.system, messages: wire(msgs), tools: x.m.tools === false ? [] : aiToolList(), effort: x.m.effort }, ev => {
        if (AC.live !== live) return;
        if (ev.t === 'text') live.text += ev.d; else if (ev.t === 'think') live.think += ev.d;
        else if (ev.t === 'tool') { const t = AIT.get(ev.name); live.tool = typeof t?.label === 'string' ? t.label : ''; }
        else if (ev.t === 'note') { live.note = ev.d; log('AI：' + ev.d, 'info'); }
        drawLive();
      });
      const note = live.note; if (mine()) AC.live = null;
      if (turn.usage && mine()) AC.usage = turn.usage.input + turn.usage.output;
      const calls = turn.stop === 'cancel' ? [] : turn.calls || [];
      if (turn.text || calls.length || turn.images?.length) msgs.push({ role: 'assistant', text: turn.text, thinking: turn.thinking, calls, raw: turn.raw, images: turn.images, model: x.m.name });
      if (turn.stop === 'cancel' || run.stop) { if (calls.length) msgs.push({ role: 'tool', results: calls.map(c => ({ id: c.id, name: c.name, title: aiToolLabel(AIT.get(c.name) || { name: c.name }, c.args), content: STOPPED, error: true, state: 'no', short: '已停止' })) }); break; }
      if (!calls.length) {
        if (mine() && turn.stop === 'length') AC.more = '回答太长，到了模型的最大输出就断了。';
        else if (mine() && turn.cut) AC.more = '连接提前结束了，回答可能不完整。';
        else if (turn.stop === 'refusal' && !turn.text) throw new Error('模型拒绝回答这条消息');
        else if (!turn.text && !turn.images?.length) throw new Error('模型没有返回内容' + (note ? `（${note}）` : ''));
        break;
      }
      // 结果必须和调用一一对应，先占好位置；只查看的一起做，会改动的按顺序来
      const msg = { role: 'tool', results: calls.map(c => ({ id: c.id, name: c.name, state: 'wait', content: '' })) };
      msgs.push(msg);
      for (let k = 0; k < calls.length;) {
        if (run.stop) break;
        const read = i => AIT.get(calls[i]?.name)?.level === 'read' && calls[i].name !== 'open_page';
        let end = k + 1; if (read(k)) while (end < calls.length && end - k < 4 && read(end)) end++;
        await Promise.all(calls.slice(k, end).map((c, j) => runTool(c, msg.results[k + j], run)));
        k = end;
      }
      for (const [k, r] of msg.results.entries()) if (r.state === 'wait') Object.assign(r, { state: 'no', title: aiToolLabel(AIT.get(calls[k].name) || { name: calls[k].name }, calls[k].args), short: '已停止', content: STOPPED, error: true });
      save();
      if (run.stop) break;
    }
  } catch (e) { if (mine()) AC.err = e.message; log('AI 对话出错：' + e.message, 'err', { quiet: U.page === 'ai' }); }
  if (mine()) AC.live = AC.run = null;
  rerender('ai');
  await save();
  AIR.delete(run);
  // 保存的这一会儿用户可能又切了回来
  if (mine()) { AC.live = AC.run = null; rerender('ai'); }
}
on('ac-send', () => sendAi($('#acIn').value));
on('ac-retry', () => {
  if (AC.run) return;
  // 有的模型不接受以自己的话结尾的对话，接着说也要由用户开口
  if (AC.msgs.at(-1)?.role === 'assistant') AC.msgs.push({ role: 'user', parts: [{ type: 'text', text: '接着上面没说完的地方继续。' }] });
  runAi();
});
on('ac-stop', stopAi);
function stopRun(run) { run.stop = true; if (run.id) post('/api/ai/cancel', { runId: run.id }).catch(() => {}); if (run.tool) run.tool.stop(); aiDropQueued(run); }
function stopAi() { if (!AC.run) return; stopRun(AC.run); AC.ask?.res(false); rerender('ai'); }

// ---------------- 保存与历史 ----------------
let saving = Promise.resolve();
const GONE = new Set(); // 已经删除的对话，还在收尾的操作不能再把它写回去
function saveChat(msgs, key, title) {
  if (!msgs.length || GONE.has(key.id)) return saving;
  const body = { title, model: msgs.findLast(m => m.model)?.model || '', messages: msgs, system: key.system, env: key.env };
  saving = saving.then(async () => { if (GONE.has(key.id)) return; try { const r = await post('/api/ai/chat/save', { ...body, id: key.id || '' }); key.id = r.id; if (AC.key === key) AC.id = r.id; } catch (e) { log('保存对话失败：' + e.message, 'warn'); } });
  return saving;
}
function resetChat() { stopAi(); Object.assign(AC, { run: null, id: '', key: null, title: '', msgs: [], files: [], ask: null, live: null, err: '', more: false, allow: false, usage: null, stick: true, histOpen: false }); AC.open.clear(); }
on('ac-new', () => { resetChat(); rerender('ai'); requestAnimationFrame(() => $('#acIn')?.focus()); });
async function loadHist() { try { AC.hist = (await api('/api/ai/chats')).chats || []; } catch (e) { AC.hist = []; log('读取历史对话失败：' + e.message, 'err'); } rerender('ai'); }
on('ac-hist', () => { AC.histOpen = !AC.histOpen; rerender('ai'); if (AC.histOpen) loadHist(); });
on('ac-load', async el => {
  const id = el.dataset.id;
  if (id === AC.id) { AC.histOpen = false; rerender('ai'); return; }
  // 这段对话还有操作没做完：接回原来那份，不从文件里另读一份，否则两份会互相覆盖
  const live = [...AIR].find(r => r.key.id === id);
  if (live) { resetChat(); Object.assign(AC, { id, key: live.key, title: live.title, msgs: live.msgs, run: live }); rerender('ai'); return; }
  const c = await api('/api/ai/chat?id=' + encodeURIComponent(id));
  resetChat();
  // 上次没做完就关掉的步骤，标成没有完成
  for (const m of c.messages) if (m.role === 'tool') for (const r of m.results) if (!['ok', 'bad', 'no'].includes(r.state)) Object.assign(r, { state: 'no', short: '没有完成', content: r.content || STOPPED, error: true });
  Object.assign(AC, { id: c.id, key: { id: c.id, system: c.system || undefined, env: c.env || undefined }, title: c.title, msgs: c.messages });
  rerender('ai');
});
on('ac-del', async el => {
  const id = el.dataset.id, h = AC.hist.find(x => x.id === id);
  if (!h || !await ask({ title: '删除这段对话？', text: h.title, ok: '删除', danger: true })) return;
  GONE.add(id); for (const r of AIR) if (r.key.id === id) stopRun(r);
  if (AC.id === id) resetChat();
  try { await saving; await post('/api/ai/chat/delete', { id }); } catch (e) { GONE.delete(id); log('删除对话失败：' + e.message, 'err'); }
  await loadHist(); AC.histOpen = true; rerender('ai');
});
document.addEventListener('pointerdown', e => { if (AC.histOpen && !DLG.length && !e.target.closest('#acHp,#acHist')) { AC.histOpen = false; rerender('ai'); } }, true);
document.addEventListener('keydown', e => { if (e.key === 'Escape' && AC.histOpen && !DLG.length) { AC.histOpen = false; rerender('ai'); $('#acHist')?.focus(); e.preventDefault(); e.stopPropagation(); } }, true);
ENTER.ai = () => { AC.stick = true; requestAnimationFrame(() => $('#acIn')?.focus({ preventScroll: true })); };
on('tag-ai', () => { go('ai'); if (AC.run) return; resetChat(); sendAi('把还没有标签的模组按用途分类，打上标签。标签不要太多，能用现有的就用现有的。'); });
