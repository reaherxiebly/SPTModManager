# 开发与构建

## 技术架构

| 层 | 实现 | 说明 |
|---|---|---|
| 界面 | `public/index.html` + `app.css` + `compat.js` + `api.js` + `core.js` + `data.js` + `launch.js` + `mods.js` + `library.js` + `env.js` + `boot.js` | 单页应用，无框架、无构建步骤，脚本按这个顺序以普通 `<script>` 加载，共用一个全局作用域（顶层名字不能重复）。`app.css` 是全部样式；`api.js` 把 `/api/*` 调用桥接为 Tauri `invoke` 命令，并负责外链、拖拽和远程图片代理；`core.js` 是界面底座（渲染调度、事件委托、弹窗、提示、日志面板、下载面板、外观）；`data.js` 是共享状态与模组数据整理；`launch.js`、`mods.js`、`library.js`、`env.js` 分别是启动、模组、模组库，以及汉化 / 联机 / 安装 SPT / 设置 / 上报问题；`boot.js` 最后加载，负责启动 |
| 后端 | `src-tauri/src/*.rs` | 全部业务逻辑，见下表 |
| 外壳 | Tauri 2 + WebView2 | 原生窗口、单实例、系统托盘、NSIS 安装包 |

前端没有打包工具：`tauri.conf.json` 的 `frontendDist` 直接指向 `public/`，改完刷新即可看到效果。

### Rust 模块

| 文件 | 职责 |
|---|---|
| `main.rs` / `lib.rs` | 入口；注册插件、托盘、单实例和全部命令 |
| `commands.rs` | 全部前端命令入口（对应旧 HTTP 路由） |
| `state.rs` / `paths.rs` / `config.rs` | 全局状态；数据目录解析（便携优先）；配置读写 |
| `detect.rs` | 目录探测、SPT 版本识别、模组扫描，服务端模组名称从日志富化 |
| `archive.rs` | 解压（系统 tar → 内置 ZIP（GBK 文件名）→ 7-Zip）、结构识别（按程序集引用分拣 DLL、包中包、多组件合并）、安装状态、写入 |
| `download.rs` | 下载器：断点续传、自动重试、并发抢连、代理与 GitHub 镜像、文件头识别、下载任务列表与连接测试 |
| `install_tx.rs` | 模组安装事务：备份、日志、回滚、中断后的恢复 |
| `upgrade.rs` | 升级时的写入位置（启用 / 停用目录）与旧文件清理判断 |
| `mods.rs` | 启用、禁用、卸载、安装清单 |
| `compat.rs` | SPT 版本约束解析与匹配（与 `public/compat.js` 语义一致） |
| `forge.rs` / `forge_ops.rs` | Forge API、缓存、图标代理；依赖解析与下载安装 |
| `library.rs` | 下载复用与分析缓存 |
| `procs.rs` | 进程识别与停止（Win32 原生） |
| `prefs.rs` | 画面设置快照、恢复、显示模式（注册表 + `Graphics.ini`） |
| `server_probe.rs` | 服务端选择、日志解析、就绪探测、启动 |
| `monitor.rs` | 后台轮询：主端退出后处理 Headless、检测 Headless 写入画面设置 |
| `headless.rs` | Headless 报错日志归因 |
| `instances.rs` | Headless 实例创建（交接点 / 硬链接 / 硬拷贝） |
| `localization.rs` / `community_loc.rs` | JSON 语言包；社区汉化包导入、备份、撤销 |
| `installer.rs` | SPT 安装向导、官方包下载与 MD5 校验 |
| `jobs.rs` | 长任务的日志与状态 |
| `util.rs` / `error.rs` | 通用工具（含 `APP_VERSION`）；统一错误类型 |

### 设计要点

- **界面渲染**：每页一个渲染函数 `R.页面名`，状态变了调用 `rerender('页面名')`，同一帧内的多次请求合并成一次，隐藏的页面不渲染。渲染函数生成 HTML 字符串，由 `core.js` 的 `morph()` 与现有 DOM 比对后只改有变化的节点（列表项按 `data-key` 对应，正在输入的输入框不会被改写），所以开关、选中条等元素会保留下来，CSS 过渡能连续播放。带 `data-ind` 的容器（导航、标签、分段按钮）渲染后写入 `--x/--y/--w/--h`，选中条据此滑动。
- **事件**：按钮写 `data-act="动作名"`，由 `on('动作名', (el, e) => …)` 注册；输入框写 `data-bind="对象.字段"`（`data-input` 输入时触发，`data-change` 改变时触发，`data-enter` 回车时触发）。没有逐个元素绑定的监听器，重新渲染不会丢事件。
- **弹窗与提示**：确认用 `ask()`（返回 `true / false`），多选一用 `choose()`，选目录用 `pickFolder()`，都不用系统的 `confirm` / `prompt`。弹窗可以叠加，打开时页面其余部分设为 `inert`，焦点限制在弹窗内，关闭后回到打开它的按钮；操作进行中（`busy()` 为真）时 Esc 和点空白处不会关闭。`log(文字, 级别)` 写日志并按天落盘，`err` 级别同时弹出带「查看日志」的提示。
- **动效**：过渡时长用 `--t1`（0.12 秒）、`--t2`（0.18 秒）、`--t3`（0.24 秒）三档；首次操作前不播放过渡，避免启动时闪动；系统开启「减少动画」时全部关闭。
- **界面外壳**：主题可选「跟随系统 / 浅色 / 深色」，原生标题栏同步切换（需要 `capabilities/default.json` 中的 `core:window:allow-set-theme`）。导航有侧边栏和顶部两种布局，点左上角按钮或 `Ctrl+B` 切换；`` Ctrl+` `` 打开底部日志面板，最新一条日志显示在状态栏。主题、主题色、对比度、动画、导航位置、日志面板开关与高度保存在 WebView 的 `localStorage`（键名前缀 `spt-mm.`），不写入 `config.json`；`index.html` 里的内联脚本在首帧前读取这些值，避免主题闪烁。
- **远程图片代理**：Forge 图床 `files.sp-mod.com` 有防盗链，只接受 `Referer: https://sp-mod.com/`，WebView 直接写 `<img src>` 会得到 403。所以远程图标统一写成 `data-remote-src`，由后端 `forge_icon` 取回并转成 data URL 后再显示。该命令只允许 https，拒绝内网和本地地址，并限制响应必须是不超过 4 MB 的图片。
- **两端进程区分**：主端和 Headless 端的进程同名，按完整可执行文件路径区分；操作前核对 PID、路径和创建时间。
- **模组安装事务**：`install_to_project_filtered` 先算出全部改动，再由 `install_tx.rs` 备份并一次写好日志（`<数据目录>\transactions\<编号>\journal.json`），之后才动游戏目录；日志为 `applying` 时按它还原，为 `committed` 时只清理。备份优先用硬链接，跨磁盘才复制，还原后文件身份和与另一端的硬链接关系不变。写入前总是先移走原文件，不原地覆盖。清单的 `files` 始终记录启用时的路径，实际位置由 `ModLayout::physical` 换算；`retainedFiles` 记录升级时决定保留的旧文件，以后升级不再重新判断。
- **模组来源**：只有清单里的 `forgeVersion` 非空才算来源可靠，可以据此清理旧文件。它来自 Forge 下载、手动关联，或压缩包列表安装时查到的下载记录（`library::record_of`）；界面按名称匹配到的编号不算可靠来源。没有编号的旧清单由 `upgrade::identify_by_download` 在安装时按下载记录补认，只改内存里的副本。
- **数据目录优先级**：环境变量 `SPT_MM_DATA_DIR` → 可执行文件旁的 `data\`（便携模式）→ `%APPDATA%\com.sptmodmanager.desktop\`。

---

## 目录结构

```
SPTModManager\
├─ README.md                 本文：项目说明与开发文档
├─ package.json              只用于调用 Tauri CLI（npm run dev / build）
├─ .cargo\config.toml        crates.io 换用 rsproxy 国内镜像（不需要时可删除）
├─ src-tauri\                Rust 后端与 Tauri 配置
│  ├─ Cargo.toml
│  ├─ tauri.conf.json        窗口 / 托盘 / NSIS 打包配置
│  ├─ capabilities\          前端权限声明
│  ├─ icons\                 应用图标
│  ├─ gen\schemas\           Tauri 生成的权限 schema
│  ├─ src\                   Rust 源码（见上表）
│  └─ target\                编译缓存与输出（构建时生成，已在 .gitignore 中；删除后下次需完整重新编译）
├─ public\                   前端页面（由 Tauri 直接打包）：index.html、app.css、core.js、api.js 等
├─ scripts\                  端到端验证、截图、演示环境脚本（开发用，不打包）
├─ packaging\portable\       便携版模板：使用说明.txt + data\ 空骨架
├─ docs\                     功能说明、路线图、各版本更新说明与截图
├─ dist\                     最终分发产物（安装包 / 便携版）
├─ data\                     开发运行时数据（个人配置、缓存，不分发）
└─ node_modules\             Tauri CLI
```

`.gitignore` 已排除 `target/`、`node_modules/`、`dist/`、`data/`、`*.log`。

---

## 开发环境与构建

**前置条件**

- Windows 10 / 11 x64
- Rust stable（MSVC 工具链），`rust-version >= 1.89`（Cargo.lock 里锁定的依赖最低要求 1.89，来自 zip 9）；本机为 cargo 1.98
- WebView2 运行时（Win11 和大部分 Win10 已内置）
- Node.js：用于运行 Tauri CLI 和界面检查脚本

**常用命令**

```powershell
npm ci                             # 安装 @tauri-apps/cli
node scripts\check-ui.js           # 界面脚本语法检查，PR 检查也会跑
npm run dev                        # 开发模式（前端改动刷新即生效）
npm run build:debug                # debug 构建 → src-tauri\target\debug\spt-mod-manager.exe
npm run build                      # release 构建 + NSIS 安装包
cargo test --manifest-path src-tauri\Cargo.toml --lib   # 后端单元测试
cargo clippy --manifest-path src-tauri\Cargo.toml --lib --tests -- -D warnings   # 代码检查，PR 检查也会跑
```

release 配置为 `lto = true`、`opt-level = "s"`、`strip = true`、`panic = "abort"`，产出的 exe 约 9 MB。首次完整编译较慢，增量编译很快。

---

## 打包发布

**1. 改版本号**（以下 4 处必须一致）

| 文件 | 字段 |
|---|---|
| `package.json` | `version` |
| `src-tauri/Cargo.toml` | `version` |
| `src-tauri/tauri.conf.json` | `version` |
| `src-tauri/src/util.rs` | `APP_VERSION`（界面左上角显示的版本） |

另外 `src-tauri/Cargo.lock` 和 `package-lock.json` 里本项目的 `version` 也顺手改掉（构建或 `npm install` 时也会自动同步；2.10.0 之前 `package-lock.json` 一直停在 2.8.0）。同时更新 `README.md` 的下载链接、`docs/QuickStart-zh-CN.txt` 第一行的版本号、`packaging/portable/使用说明.txt` 里的版本号和「更新」段落，并在 `docs/changelog/` 下新增 `vX.Y.Z.md`；Release 页面要用不同的说明时，再在 `docs/release-notes/` 下新增 `vX.Y.Z.md`。

改完运行 `powershell -ExecutionPolicy Bypass -File scripts\check-version.ps1`，会列出漏改的地方。PR 检查和发布前也会运行它。

**2. 本地打包**

```powershell
powershell -ExecutionPolicy Bypass -File scripts\package-release.ps1
```

脚本先核对各处版本号是否一致，再执行 `npm run build -- --bundles nsis`，然后在 `dist\` 生成与 GitHub Release 相同的 4 个文件：

| 文件 | 说明 |
|---|---|
| `SPTModManager-X.Y.Z-windows-x64-setup.exe` | 安装版（NSIS） |
| `SPTModManager-X.Y.Z-windows-x64-portable.zip` | 便携版：顶层文件夹 `SPT模组管理器-X.Y.Z-便携版/`，含 `packaging\portable\` 的内容、`data\` 下的空目录 `forge-cache`、`library`、`manifests`、`temp`，以及改名为 `SPT模组管理器.exe` 的主程序 |
| `SHA256SUMS.txt` | 上面两个文件的 SHA-256 |
| `QuickStart-zh-CN.txt` | 中文快速入门 |

已经构建过、只想重新组装时加 `-SkipBuild`。设置了 `CARGO_TARGET_DIR` 时从该目录取构建产物。

> 便携版 ZIP 用 `ZipArchive.CreateEntry` 逐项写入，条目名统一用 `/`，并保留空目录。不要改用 `Compress-Archive` 或 `[IO.Compression.ZipFile]::CreateFromDirectory`：它们在 Windows PowerShell 5.1（.NET Framework）上会写出反斜杠路径，部分解压工具会解成一层扁平文件。

**3. 云端发布（GitHub Actions）**

| 时机 | 云端做什么 | 工作流 |
|---|---|---|
| PR 有新提交 | 自动检查：版本号、界面脚本语法、clippy 代码检查（有警告即失败）、Rust 单元测试。不打包 | `check.yml` |
| 合并到 `main`，版本号是新的 | 测试 → 打包 → 建立 `vX.Y.Z` 标签并发布 GitHub Release，上传 4 个文件 | `release.yml` |
| 合并到 `main`，版本号没变 | 看到对应标签已经存在，直接跳过，不编译 | `release.yml` |

Dependabot（`.github/dependabot.yml`）每月检查一次 Rust、npm 和 GitHub Actions 依赖，有新版本时自动开 PR；小版本和补丁合成一个 PR，大版本单独开。这些 PR 不改版本号，合并后不会发布，跟着下一次发版带给用户。

所以每个版本只编译一次。**合并带新版本号的 PR 就会自动公开发布**，不需要也不要手动推送标签（标签已存在时会被当成已经发布过）。发布失败时，修好后重新运行失败的任务，或再合并一个 PR，都会继续发布同一个版本。

Release 标题和正文取自 `docs/release-notes/vX.Y.Z.md`（第一行 `# 标题`，其余为正文）；该文件不存在时用 `docs/changelog/vX.Y.Z.md`。

需要在发布前核对安装包时，可在 Actions 页手动运行「打包发布」：只测试和打包，产物作为 Actions Artifact，不发布。

云端构建时会删除 `.cargo\config.toml`，直连 crates.io 官方源。

**4. 拉回本地**

```powershell
powershell -ExecutionPolicy Bypass -File scripts\pull-release.ps1
```

在 `main` 分支上会先更新代码，再用 GitHub CLI 下载当前版本的 Release 附件到 `dist\`，核对 SHA-256 后解压便携版。便携版文件夹已经存在时只替换程序，不动其中的 `data`。云端还没发布完时会直接提示，稍后再运行即可；`-Tag vX.Y.Z` 可以指定版本。

## 测试环境

运行界面测试或截图脚本前，请设置独立的 `SPT_MM_DATA_DIR` 和 `WEBVIEW2_USER_DATA_FOLDER`。演示脚本会更改应用配置，请仅使用测试目录与合成数据。可选的 FilmLook 压缩包测试通过环境变量 `SPT_MM_TEST_FILMLOOK_ARCHIVE` 指定测试文件。

界面脚本通过 WebView2 远程调试端口驱动应用。先用测试目录启动 debug 版：

```powershell
$env:SPT_MM_DATA_DIR = "$PWD\.work\test-data"
$env:WEBVIEW2_USER_DATA_FOLDER = "$PWD\.work\test-webview"
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'
.\src-tauri\target\debug\spt-mod-manager.exe
```

再在另一个终端运行脚本：

| 脚本 | 作用 |
|---|---|
| `scripts/smoke-ui.js` | 检查页面、桥接与各接口是否正常，列出控制台错误；只读取，不改配置 |
| `scripts/smoke-flows.js` | 检查配置、模组扫描、压缩包分析安装、启停和卸载。先运行 `scripts\make-fixtures.ps1`，再把 `.work\smoke\SmokeMod-spt4.1.5.zip` 复制到应用的模组压缩包目录 |
| `scripts/verify-2.9.0.js` | 在 `.work\verify-2.9.0\env` 生成两个游戏目录和 10 个模组压缩包，检查服务端模组名称解析、压缩包批量操作栏与布局、Forge 缩略图代理和控制台错误，截图留在 `.work\verify-2.9.0` |
| `scripts/capture-screenshots.js` | 先运行 `make-demo-env.ps1` 重建 `.work\demo`，再截 README 引用的 8 张 `docs/images/ui-*.png`（1460×950，2 倍像素，浅色主题，关闭动画）。`SPT_MM_SHOT_DIR` 可以改输出目录，试跑时避免覆盖文档配图 |

这些脚本都通过 `scripts/cdp.js` 连接，只连地址是 `tauri.localhost` 的页面。`smoke-flows.js`、`verify-2.9.0.js` 和 `capture-screenshots.js` 会改配置，所以先读取应用的数据目录：是默认的 `%APPDATA%\com.sptmodmanager.desktop` 或 exe 旁的 `data\` 时直接退出。它们把应用配置指向合成数据，结束时恢复原配置。9222 端口被占用（例如开了远程调试的 Chrome）时，启动应用时换一个端口，并用 `SPT_MM_CDP_PORT` 告诉脚本。

## 版本历史

| 版本 | 日期 | 要点 |
|---|---|---|
| [v2.21.0](changelog/v2.21.0.md) | 2026-12-21 | 全新界面：导航减为启动、模组、模组库、汉化、联机、设置 6 项；模组页一张表管理两端，开关立即生效可撤销；界面内弹窗取代系统对话框，出错原因就地显示；统一的短过渡。删除 `@m3e/web` 组件库与 `build:ui`。只改前端 |
| [v2.20.0](changelog/v2.20.0.md) | 2026-12-19 | 日志按天落盘并记录崩溃堆栈，新增按需问题上报（脱敏、只在用户提交时上传）；装、卸服务端模组前自动备份 SPT 档案 |
| [v2.19.1](changelog/v2.19.1.md) | 2026-12-18 | 修复设置了 Fika Headless 端时，恢复画面设置快照会把设置写成空文本或编码字符；快照改存原始数据，旧格式快照不再用于恢复 |
| [v2.19.0](changelog/v2.19.0.md) | 2026-12-18 | 模组管理页新增「导出模组清单」；安装时覆盖了别的模组的文件，在安装结果里说明；依赖升级（zip 9、md-5 / sha2 0.11、winreg 0.55、rfd 0.18 等），最低 Rust 版本 1.89 |
| [v2.18.0](changelog/v2.18.0.md) | 2026-12-15 | 「概览 / 启动」新增「启动 Fika Headless」勾选框，取代 Fika 联机页的开关；卸载模组时保留其他模组还在用的文件；修复内置解压重试写出不完整文件；PR 检查加入 clippy，新增 Dependabot |
| [v2.17.1](changelog/v2.17.1.md) | 2026-12-14 | 修复下载记录和分析缓存偶尔无故失效，导致重复下载、升级时认不出旧版 |
| [v2.17.0](changelog/v2.17.0.md) | 2026-12-14 | 模组安装失败自动恢复原样，中断后下次启动自动恢复；升级时清理旧版遗留文件，保留用户配置并列出拿不准的文件 |
| [v2.16.0](changelog/v2.16.0.md) | 2026-12-14 | 安装 SPT 后自动设为主端并能查找本机已装的 SPT；新增「Fika 联机」「汉化」页，合并重复设置与「安装到」选择；修正多处误导提示；SPT 4.0 / 4.1 / 5.0 兼容修复，明确不支持 3.x |
| [v2.15.3](changelog/v2.15.3.md) | 2026-12-14 | 修复安装 SPT 时四段和五段 EFT 版本号误报不匹配的问题 |
| [v2.15.2](changelog/v2.15.2.md) | 2026-12-14 | 优化 Material 3 单选、多选、复选框与下拉菜单的交互和动效 |
| [v2.15.1](changelog/v2.15.1.md) | 2026-12-14 | 修复本地安装预览误报路径越界 |
| [v2.15.0](changelog/v2.15.0.md) | 2026-12-13 | 适配 SPT 5.0 测试版；不用 Fika 也能顺畅使用；兼容交接点 / 符号链接 / 硬链接目录；修复软连接模式创建 Headless 实例失败；GitHub Actions 云端打包发布 |
| [v2.14.3](changelog/v2.14.3.md) | 2026-12-12 | Headless 启动与注册检查，过滤可恢复警告，限制批量禁用范围 |
| [v2.14.2](changelog/v2.14.2.md) | 2026-12-12 | 四个独立目录标签、组件状态灯、逐项启停与卸载 |
| [v2.14.1](changelog/v2.14.1.md) | 2026-12-12 | 自适应导航轨、启动进度与模组启用比例、搜索快捷键、弹窗焦点管理和动效优化 |
| [v2.14.0](changelog/v2.14.0.md) | 2026-12-10 | 界面改用 Material Design 3 Expressive（`@m3e/web` 组件库离线打包、5 套动态主题色、对比度与动画效果）；复选框 / 下拉框 / 搜索框 / 筛选芯片按 M3 规范统一，模组管理勾选格改为「复选框 + 状态文字」；设置页按重要程度排列、主题只在「设置 → 外观」；最小窗口下模组管理表格不再横向滚动；只改前端 |
| [v2.13.0](changelog/v2.13.0.md) | 2026-12-01 | 界面按使用流程重排（准备工作在前、安装 SPT 三步、语言与汉化并入在线模组库、模组管理一张总表且勾选即生效）；兼容按 SPT 系列判断，在线模组库默认当前系列，适配 SPT 5.0 测试版；SPT 版本来源可筛选（新增 4.0.14）；修复兼容性检查 / 查询 Forge / Headless 检查报错一直加载 |
| [v2.12.0](changelog/v2.12.0.md) | 2026-11-30 | 模组管理合一 + 顶部标签与打勾分配槽位；安装 SPT 动态版本 / .NET 运行库 / 官方安装器、官方中文语言库、链接直下安装与社区工具（Fika / SuntionCore）均支持软件内直接下载并按目录结构安装 |
| [v2.11.0](changelog/v2.11.0.md) | 2026-11-30 | 界面改版：跟随系统 / 浅色 / 深色主题；侧边栏可收起到顶部（平滑过渡）；页面头部运行状态；概览双栏；底部日志面板与错误提示 |
| [v2.10.0](changelog/v2.10.0.md) | 2026-11-29 | 下载断点续传、自动重试、代理与 GitHub 镜像、下载面板；安装结构识别重写（DLL 按引用分拣、散装目录、包中包、多组件）；7-Zip 回退与 GBK 文件名；可拖入单个 DLL 或文件夹 |
| [v2.9.0](changelog/v2.9.0.md) | 2026-09-11 | 安装页操作集中到顶部「安装/选中」栏；修复服务端模组统一显示为 `server`；Forge 图标不再报 403 |
| [v2.8.0](changelog/v2.8.0.md) | 2026-09-07 ~ 09 | **迁移到 Tauri / Rust**；下载状态与复用；SPT 4.1.5 直链安装；汉化包导入；服务端闪退、压缩包分析回退、显示模式等修复 |
| [v2.7.0](changelog/v2.7.0.md) | 2026-09-06 | 管理器内直接指定显示模式（全屏 / 无边框 / 窗口化） |
| [v2.6.5](changelog/v2.6.5.md) | 2026-09-06 | 安全软件兼容性加固 |
| [v2.6.4](changelog/v2.6.4.md) | 2026-09-06 | 修复画面快照恢复时机过早，新增 Headless 污染检测 |
| [v2.6.3](changelog/v2.6.3.md) | 2026-09-06 | 画面设置快照（修复启动 Headless 后主端窗口化） |
| [v2.6.2](changelog/v2.6.2.md) | 2026-09-06 | 删除压缩包；Headless 报错归因修复 |
| [v2.6.1](changelog/v2.6.1.md) | 2026-09-06 | 版本筛选适配显示修复；实例卡片上移并自动折叠 |
| [v2.6.0](changelog/v2.6.0.md) | 2026-09-06 | 拖拽入口置顶、兼容徽章悬停详情、前置依赖、进程界面调整 |
| [v2.5.1](changelog/v2.5.1.md) | 2026-09-06 | Fika 服务端选择规则 |
| [v2.5.0](changelog/v2.5.0.md) | 2026-09-06 | 进程控制与 Headless 自动清理 |
| [v2.4.0](changelog/v2.4.0.md) | 2026-09-06 | 在线库、版本约束、解压与服务端启动修复 |
