---
name: feature-workflow
description: SPT 模组管理器功能开发与界面改动的标准五步工作流（纯 Stitch 驱动）：先完成前后端协同契约与 Stitch 原型更新（项目 15701802658604385906），过关卡后再按 Stitch 画板同步实现 src-tauri/ 后端与 public/ 前端，执行全量前后端与动效验证，最后将最终设计结果回同步至 Stitch 与项目文档。凡涉及新增功能、新增页面或弹窗、修改界面布局样式或交互逻辑时必须先读；仅修底层 bug 且不改变界面与操作方式时跳过。
---

# 功能开发流程：先 Stitch 原型，再协同实现前后端，验证后回同步设计

面向用户的所有输出必须用中文，中英文与数字之间留空格，禁止使用 emoji。总说明与「功能与画板对照表」见 `docs/WORKFLOW.md`；完整 Stitch 画板清单见 `.agents/skills/feature-workflow/references/stitch-canvas.md`，验证清单见 `.agents/skills/feature-workflow/references/verification-checklist.md`（与 Antigravity 技能 `.agents/skills/feature-workflow/SKILL.md` 及根目录规则 `AGENTS.md` 保持完全一致）。

唯一设计源：Stitch 项目 `15701802658604385906`（<https://stitch.google.com/projects/15701802658604385906>，可通过环境变量 `STITCH_PROJECT_ID` 覆盖），包含 23 张 `v2-*` 画板、`DESIGN.md` 与 `docs/2005292360297992131.md`（`ARCH.md`）。

## 0. 开工前关卡（强制，不可跳过）

1. 运行设计关卡脚本：
   ```powershell
   node scripts/check-design.js "<功能名>"
   ```
   通过说明该功能已在 `docs/WORKFLOW.md` 登记，且对应画板文件和画布节点均已就绪于 Stitch 项目 `15701802658604385906`。未通过则先完成第 1、2 步；**Stitch 原型未更新到位前，禁止改动 `public/` 与 `src-tauri/`**。
2. 防覆盖核查：动手修改 Stitch 前，先检查目标画板当前内容、最新 `etag` 与未解决评论（Stitch MCP `canvas_list` / `comment_list_threads` 或 `stitch find files --project 15701802658604385906 --json`）。若发现手工改动或未处理评论，先向用户说明，严禁直接覆盖。

## 1. 前后端协同规划

开始改 Stitch 原型前，先一次性对齐前端状态与后端契约：

- 列出目标页面的全部状态：正常、空、加载 / 处理中、报错、需要用户确认、无 Fika 端、只当服务器、断网、服务端运行中锁定。
- 明确 Tauri IPC 契约：新增或变更的命令名、参数与返回结构、错误提示文案，确保后续在 `src-tauri/src/lib.rs` 的 `generate_handler!` 与 `public/api.js` 两处同步注册。
- 明确数据流与并发边界：安装 / 卸载走 `install_tx.rs` 安装事务，存档读写遵守 `save_sync.rs` 锁与状态机。

## 2. 先改 Stitch 原型

1. 确定要修改或新增的 `v2-*` 画板（画板 slug 见 `docs/WORKFLOW.md` 与 `.agents/skills/feature-workflow/references/stitch-canvas.md`），遵循 Stitch 项目 `DESIGN.md` 的色彩、字体与组件令牌，覆盖第 1 步列出的所有状态，并保持 `v2-*` 画板间的交互与顶部 / 侧边导航切换一致。
2. 通过 Stitch 工具保存画板（写入时携带最新 `etag` 防覆盖），新增画板需合理摆放到画布且不与现有节点重叠，同时保持 `interactionMode: "interact"`。
3. 在 `docs/WORKFLOW.md` 对照表中登记或更新功能与画板 slug（状态先标 `原型`），重跑 `node scripts/check-design.js "<功能名>"` 确认通过。
4. 渲染核验并用预览呈现给用户确认。对用户表述为「更新了 Stitch 画布」，不说「发布」。

## 3. 据此协同修改后端与前端

1. **Rust 后端（`src-tauri/`）**：
   - 业务判断抽为纯函数并补单元测试；在 `src-tauri/src/lib.rs` 与 `public/api.js` 同步注册命令。
   - 照顾无 Fika 端 / Headless 用户、硬链接 / 交接点 / 符号链接、断网回退、运行中禁止改模组。
   - 若实现中发现后端限制导致原型方案需调整，先回改 Stitch 画板，再继续改代码，不让设计与实现脱节。
2. **原生 JS 前端（`public/`）**：
   - 严格按 Stitch 画板和 `DESIGN.md` 实现，保持无框架零构建，遵循 `R.页面名`、`morph()`、`on()`、`openDlg()`、`ask()`、`choose()`、`pickFolder()`、`modsAt()`、`sideLabel()`、`hlEnd()` 等现有约定。
   - 窗口默认 `1460×950`、最小 `1120×720`；侧边导航与顶部导航（`.rail.hz`）两种布局下均不得溢出、裁切或重叠。
   - 动效时长 `120–240 ms`，位移不超过 `10 px`，遵守「不生硬 / 不闪 / 不跳位 / 两种导航都对 / 不挡手」五条规则，开启「减少动画」时全部关闭（写法见 `docs/DEVELOPMENT.md`）。

## 4. 全量验证

按 `.agents/skills/feature-workflow/references/verification-checklist.md` 逐项验证（全部通过且无新报错）：

1. 静态、对照表与 Rust 检查（注意 Stitch CLI 核验顺序执行，避免并发）：
   - `node scripts/check-ui.js`
   - `node scripts/check-design.js`
   - `cargo test --manifest-path src-tauri/Cargo.toml --lib`
   - `cargo clippy --manifest-path src-tauri/Cargo.toml --lib --tests -- -D warnings`
2. 界面预览与动效 / 排布检查：补齐 `scripts/ui-preview/` 模拟数据后，运行 `run-flow.js`、`run-steady.js`、`smooth.js`、`layout.js`。
3. 实机冒烟验证：凡新增或修改前后端接口，构建 debug 程序并在隔离目录中运行对应 `scripts/smoke-*.js`。

## 5. 回同步最终设计结果与文档

1. 把实现与验证中落地的最终文案、状态、布局或令牌变化回同步到 Stitch 对应画板、`DESIGN.md` 与 `docs/2005292360297992131.md`（`ARCH.md`），渲染核验后向用户展示最终效果。
2. 更新 `docs/WORKFLOW.md`（将功能状态改为 `已实现`，补齐 `public/` 文件与 `src-tauri/src/lib.rs` 命令）、`docs/FEATURES.md` 与 `docs/DEVELOPMENT.md`。
3. 重跑 `node scripts/check-design.js` 与 `powershell -ExecutionPolicy Bypass -File scripts/check-version.ps1` 收尾。

## 不可逾越的红线

- 严禁擅自修改版本号（`package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json`、`src-tauri/src/util.rs`）。
- 发版一律在云端（`.github/workflows/release.yml`）打包发布，不要在本地打包；云端发布完成后运行 `powershell -ExecutionPolicy Bypass -File scripts\pull-release.ps1` 将云端 Release 文件拉回本地 `dist\`。
- 提交、推送、开 PR 前必须先征求用户同意；标题以 `新增项：`、`优化项：`、`修复项：` 开头。
- 不要提交 `.work/`、`.stitch/`、截图临时产物或个人数据。
