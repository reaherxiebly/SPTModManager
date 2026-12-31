# SPT 模组管理器项目规范（Antigravity）

本项目是一个 Tauri 2 + Rust 后端（`src-tauri/`）+ 零构建原生 JS 前端（`public/`）的桌面应用。面向用户的所有输出必须使用中文，中英文与数字之间留空格，禁止使用 emoji。

## 1. 核心开发流程（纯 Stitch 驱动，强制关卡）

凡是新增或修改用户可见功能、页面、弹窗、布局、样式或交互逻辑的需求，开工前必须先读取并执行 `.agents/skills/feature-workflow/SKILL.md`：

1. **前后端协同规划**：先明确目标页面全部状态（正常、空、加载/处理中、报错、确认、无 Fika 端、只当服务器、断网、运行中锁定）与 IPC 契约（`src-tauri/src/lib.rs`、`public/api.js`）。
2. **前端先改 Stitch 原型**：唯一设计源为 Stitch 项目 `15701802658604385906`（<https://stitch.google.com/projects/15701802658604385906>）。在 Stitch 画板更新完成并通过 `node scripts/check-design.js "<功能名>"` 前，**禁止改动 `public/` 与 `src-tauri/`**。
3. **据此协同修改后端与前端**：业务判断放在 `src-tauri/`（纯函数 + 单元测试 + `install_tx.rs` 安装事务 / `save_sync.rs` 锁保护），前端按 Stitch 画板与 `DESIGN.md` 写入 `public/`；实现中若发现设计缺陷或能力冲突，先回改 Stitch 再改代码，不让两边脱节。
4. **多层验证**：依次通过静态/单测/clippy 检查、`scripts/ui-preview/` 浏览器预览与 `run-flow.js` / `run-steady.js` / `smooth.js` / `layout.js` 检查；凡改动前后端接口，必须在 debug 实机程序中运行 `scripts/smoke-*.js` 冒烟验证。
5. **回同步最终设计结果**：把落地后的最终文案、交互、令牌回写到 Stitch 对应画板、`DESIGN.md` 与 `docs/2005292360297992131.md`（`ARCH.md`），用 `file_render` 核验并 `project_preview` 呈现，再更新 `docs/WORKFLOW.md`、`docs/FEATURES.md`、`docs/DEVELOPMENT.md`。

**例外**：仅修复底层 bug、不改变界面外观和操作方式的改动无需走 Stitch 原型关卡。

## 2. 界面、交互与代码底线

- 窗口尺寸：默认 `1460×950`，最小 `1120×720`；侧边导航与顶部导航（`.rail.hz`）两种布局下均不得溢出、裁切或重叠。
- 动效与稳定性：动效时长 `120–240 ms`，位移不超过 `10 px`，遵守「不生硬 / 不闪 / 不跳位 / 两种导航都对 / 不挡手」五条规则，开启「减少动画」时全部关闭。具体写法见 `docs/DEVELOPMENT.md`「动效」「尺寸稳定」。
- 前端约定：保持无框架零构建，遵循 `R.页面名`、`morph()`、`on()`、`openDlg()`、`ask()`、`choose()`、`pickFolder()`、`modsAt()`；端名统一调用 `sideLabel()`，Headless 所在端统一调用 `hlEnd()`（兼容「只当服务器」）。
- 后端约定：新命令必须在 `src-tauri/src/lib.rs` 的 `generate_handler!` 与 `public/api.js` 两处同步注册；照顾无 Fika / Headless 用户、硬链接/交接点/符号链接、断网回退和运行中禁止改模组。
- 对外表述：更新 Stitch 原型时对用户说「更新了 Stitch 画布」，不说「发布」。

## 3. 版本与 Git 安全规则

- 严禁擅自修改版本号（`package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json`、`src-tauri/src/util.rs`）：合并带新版本号的 PR 到 `main` 会触发 `release.yml` 自动公开发布。
- **发版一律在云端打包，不要在本地打包**：经用户确认修改版本号并提交/推送至 `main` 后，由 GitHub Actions（`.github/workflows/release.yml`）完成测试、打包、建标签与创建 GitHub Release；日常发版禁止在本地运行 `scripts/package-release.ps1` 或 `npm run build` 打包，也不要手动创建或推送 `v*` 标签。
- **云端打包发布完成后必须拉回本地**：待云端 `release.yml` 成功发布后，运行 `powershell -ExecutionPolicy Bypass -File scripts\pull-release.ps1` 将云端 Release 附件拉取到本地 `dist\`，自动核对 SHA-256 并解压/更新便携版目录（保留原有 `data`）。
- 提交、推送、开 PR 前必须先征求用户同意。
- 提交与 PR 标题以 `新增项：`、`优化项：`、`修复项：` 开头，PR 正文按 `.github/pull_request_template.md` 分为这三类。
- 发版更新说明复制 `docs/changelog/TEMPLATE.md` 与 `docs/release-notes/TEMPLATE.md` 撰写，并运行 `scripts/check-version.ps1` 校验。
- 不要向仓库提交 `.work/`、`.stitch/`、截图临时产物或个人数据，测试一律使用隔离目录与合成数据。
