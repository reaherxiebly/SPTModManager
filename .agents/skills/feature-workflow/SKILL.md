---
name: feature-workflow
description: >-
  SPT 模组管理器功能开发与界面改动的标准五步工作流（纯 Stitch 驱动）：先完成前后端协同契约与 Stitch 原型更新（项目 15701802658604385906），过关卡后再按 Stitch 画板同步实现 src-tauri/ 后端与 public/ 前端，执行全量前后端与动效验证，最后将最终设计结果回同步至 Stitch 与项目文档。凡涉及新增功能、新增页面或弹窗、修改界面布局样式或交互逻辑时必须使用；仅修底层 bug 且不改变界面与操作方式时跳过。
---

# 功能开发流程：先 Stitch 原型，再协同实现前后端，验证后回同步设计

面向用户的所有输出必须用中文，中英文与数字之间留空格，禁止 emoji。总说明与「功能与画板对照表」见 [docs/WORKFLOW.md](../../../docs/WORKFLOW.md)。

唯一设计源：**Stitch 项目 `15701802658604385906`**（<https://stitch.google.com/projects/15701802658604385906>）。节点清单与安全读写命令见 [references/stitch-canvas.md](./references/stitch-canvas.md)，验证清单见 [references/verification-checklist.md](./references/verification-checklist.md)。

## 第 0 步：开工前关卡与前后端协同契约（必做，不可跳过）

1. **运行关卡脚本**：
   ```powershell
   node scripts/check-design.js "<功能名>"
   ```
   通过说明该功能已在 `docs/WORKFLOW.md` 登记，且对应画板文件和画布节点均已就绪于 Stitch 项目 `15701802658604385906`。未通过则直接进入第 1 步；**Stitch 原型未更新到位前，禁止改动 `public/` 和 `src-tauri/`**。
2. **防覆盖核查**：动手修改 Stitch 之前，先通过 Stitch MCP 的 `canvas_list`、`comment_list_threads` 与 `stitch find files --project 15701802658604385906 --json` 检查目标画板的当前内容、最新 `etag` 与未解决画布评论。若用户手工改过画板或留了评论，先读取并融合，绝不直接覆盖。
3. **前后端协同契约**（保证每次改动前后端相互配合）：在修改任何原型或代码前，先列出并对齐：
   - **目标页面与全部状态**：正常、空、加载/处理中、报错、用户确认、没有 Fika 端、只当服务器、断网、程序运行中锁定。
   - **后端契约（`src-tauri/`）**：涉及的新增或变更 Tauri 命令名、参数、返回字段、纯函数判断逻辑、是否涉及 `install_tx.rs` 安装事务或 `save_sync.rs` 锁与 `Touch::begin`。
   - **前端契约（`public/`）**：对应的 `public/*.js` 模块、弹窗/抽屉结构、`soft()` 交叉淡化范围（`data-blend`）以及控件尺寸占位方案（`sel()`、`seg()`、`lb()`、`hold()`、`.fix`、`.ph`）。

## 第 1 步：先改 Stitch 原型设计

按改动规模选择对应的 Stitch 技能与工具（命令细节见 [references/stitch-canvas.md](./references/stitch-canvas.md)）：

- **局部微调现有画板、改文案/样式/布局、落实画布评论**：使用 `edit-design` 技能，或先读取当前画板 HTML（`file_get`），修改后携带最新 `--etag` 执行 `stitch save file`（或 MCP `file_save`）。遇到 `ETAG_CONFLICT` 时重新拉取最新版本合并后再重试。
- **新增页面、新功能多方案对比、复杂多步流程**：使用 `explore-designs` 技能（基于项目 `DESIGN.md` 生成方案并给出推荐），确认方向后通过 `canvas_add` / `canvas_set` 摆放到无重叠网格位，并设置 `metadata: { interactionMode: "interact" }`。
- **调整颜色、字体、间距等设计令牌**：使用 `design-md` 技能同步更新 Stitch 的 `DESIGN.md`。
- **需要 UX / 可访问性评审**：使用 `design-critique` 技能将发现钉为画布评论。

**原型质量要求**：

- 画板必须可真实交互（保持 `interactionMode: "interact"`），不能只做静态图。
- 关键分支状态必须可见：正常、空、处理中、失败、需要用户确认、没有 Fika 端、只当服务器。
- 长画板必须留足节点高度，行与行之间保留至少 `200 px` 间距，防止画布重叠或底部裁切。
- 品牌版本与当前项目一致，文案全中文、中英文与数字间留空格、无 emoji。

**原型核验与入表**：

1. 调用 Stitch MCP `file_render` 检查渲染截图（桌面 `1460×1024`，长页 `heightPx: 0`，手机 `390×884`），确认无裁切、无乱码、无重叠。
2. 调用 `project_preview` 在对话中内联预览给用户确认。
3. 在 `docs/WORKFLOW.md` 对照表中登记或更新该功能与 Stitch 画板 slug（状态先写 `原型`），重跑 `node scripts/check-design.js "<功能名>"` 确认通过。
4. 对用户表述为「更新了 Stitch 画布」，不要说「发布」。

## 第 2 步：据此协同修改后端与前端

### 2.1 后端（`src-tauri/`）

- 业务判断放在 `src-tauri/`，尽量写成纯函数并补齐单元测试；前端只负责展示与确认。
- 新命令必须在 `src-tauri/src/lib.rs`（`generate_handler!`）和 `public/api.js` 两处同步注册，保证参数与返回值结构与契约一致。
- 必须照顾的边界：没有 Fika / Headless 的用户；硬链接、交接点（junction）或符号链接目录；断网与缓存回退；程序运行中禁止改动模组。
- 改动游戏目录的操作一律走 `install_tx.rs` 安装事务（失败可还原）；改动存档的操作一律走 `save_sync.rs` 锁与 `Touch::begin`（保证另一端不会误判冲突）。

### 2.2 前端（`public/`）

- 按 Stitch 画板与 `DESIGN.md`（遵循 `design-to-code` 技能原则）落地到 `public/`，文案、布局与操作顺序以 Stitch 为准，写法遵循真实前端规范（无框架零构建、`R.页面名`、`morph()`、`on()`、`openDlg()`、`ask()`、`choose()`、`pickFolder()`、`modsAt()`，见 `docs/DEVELOPMENT.md`「设计要点」）。
- 端名统一调用 `sideLabel()`，Headless 所在端统一调用 `hlEnd()`，不要写死「主端」或假定 Headless 都在 Fika 端。
- 原有功能一个都不能少，改完对照 `docs/FEATURES.md`。
- 严格满足切换和动效五条规则（详见 `docs/DEVELOPMENT.md`「动效」「尺寸稳定」）：
  - 换内容前调用 `soft(kind, dir, top)`，会换内容的区域标 `data-blend`；打字搜索立刻刷新不加过渡。
  - 控件用 `sel()`、`seg()`、`lb()`、`hold()` 锁定最大宽度，弹窗加 `.fix`，异步读数先用 `.ph` 占位。
  - 横排导航样式只写在 `.rail.hz` 与 `.hz>.nav` 上，不污染页面内其他 `.nav`。

### 2.3 双向纠偏铁律

在实现后端或前端时，如果发现 Stitch 画板存在设计漏洞、遗漏边界状态或与真实后端能力冲突，**立即先回改 Stitch 画板再继续改代码**，不要让原型与代码各走各的。

## 第 3 步：全量验证

按 [references/verification-checklist.md](./references/verification-checklist.md) 逐项执行并确认全部通过：

1. **静态、对照表与 Rust 检查**：`node scripts/check-ui.js`、`node scripts/check-design.js`、`cargo test --manifest-path src-tauri/Cargo.toml --lib`、`cargo clippy --manifest-path src-tauri/Cargo.toml --lib --tests -- -D warnings`。
2. **浏览器界面预览**（`node scripts/ui-preview/server.js`，端口 `5178`）：覆盖浅色、深色、`1120×720`、`?nofika=1`、`?srv=1`，确认控制台 0 报错并与 Stitch 画板逐项对照；新功能的演示数据与流程补进 `scripts/ui-preview/` 与 `flow.js`。
3. **自动化流程、稳定、动效与排布检查**：依次运行 `run-flow.js`、`run-steady.js`（含 `SIZE=1120x720`，0 个 `!!`）、`smooth.js`（新切换补进 `CASES`，含 `SIZE=1143x715`，关注首帧与末帧，0 个 `!!`）、`layout.js`（含 `Q=nofika=1`、`Q=srv=1`）。
4. **实机 Debug 冒烟验证（凡改动前后端接口必做）**：界面预览使用 mock 后端，不校验真实 IPC 参数与返回值。确认用户没有运行管理器后，执行 `npm run build:debug -- --no-bundle`，在 `.work/` 隔离目录运行对应的 `scripts/smoke-*.js`（新功能照 `smoke-updates.js` 补冒烟脚本，严禁碰用户真实游戏目录）。

## 第 4 步：回同步最终设计结果与收尾

1. **得出并回同步最终设计结果**：若实现与验证阶段调整了文案、字段、状态或样式，同步更新 Stitch 对应画板、`DESIGN.md`（若令牌有变）与 `docs/2005292360297992131.md`（`ARCH.md`）；调用 Stitch MCP `file_render` 核验最终画面、确认相关节点 `interactionMode` 为 `"interact"`，并调用 `project_preview` 向用户展示最终设计结果与可点击链接 `[SPT 模组管理器 (Stitch)](https://stitch.google.com/projects/15701802658604385906)`。
2. **更新项目文档与对照表**：更新 `docs/WORKFLOW.md`（将对应行状态改为 `已实现`，补全 `public/` 文件与 `src-tauri/src/lib.rs` 后端命令）、`docs/FEATURES.md`、`docs/DEVELOPMENT.md`，再跑一次 `node scripts/check-design.js` 确保整表 0 问题。
3. **版本与提交收尾**：不擅自修改版本号；提交、推送、开 PR 前先问用户；标题以 `新增项：` / `优化项：` / `修复项：` 开头；发版更新说明按三类撰写并运行 `scripts/check-version.ps1`。发版一律走云端 GitHub Actions（`release.yml`）打包发布，不要在本地打包；云端发布完成后必须运行 `powershell -ExecutionPolicy Bypass -File scripts\pull-release.ps1` 将云端 Release 文件拉回本地 `dist\`。
