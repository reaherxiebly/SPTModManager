# 验证清单与常用命令

## 1. 静态检查、对照表与 Rust 后端

```powershell
node scripts/check-ui.js
node scripts/check-design.js
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo clippy --manifest-path src-tauri/Cargo.toml --lib --tests -- -D warnings
```

`check-design.js` 支持的参数：

- `node scripts/check-design.js "<功能名>"`：开工前关卡，核验对照表登记以及 Stitch 云端对应画板文件、画布节点与 `DESIGN.md`。
- `node scripts/check-design.js`：检查整张对照表；若环境未登录 Stitch CLI（例如 GitHub CI），自动跳过云端检查并继续核验表格、`public/` 文件与 `src-tauri/src/lib.rs` 命令注册。
- `node scripts/check-design.js --offline`（或环境变量 `STITCH_OFFLINE=1`）：仅做本地表格与代码一致性检查。

## 2. 浏览器界面预览（Mock 后端）

启动预览服务（端口 `5178`）：

```powershell
node scripts/ui-preview/server.js
```

常用场景参数：

| 参数 | 场景 |
| :--- | :--- |
| `?nofika=1` | 没有 Fika 端 |
| `?srv=1` / `?srv=1&lite=1` | 这台电脑只当服务器（含无 Headless） |
| `?far=1` | 服务端在别的电脑上 |
| `?guest=1` | 自己玩又开服，有朋友连着 |
| `?offline=1` | 断网 / 连不上 Forge |
| `?running=1` | 程序正在运行（锁定改模组） |
| `?gh=1` | 含 GitHub 来源模组 |
| `?spt5=1` | SPT 5.0.0 已发布，大版本跨系列升级 |
| `?names=1` | 演示 AI 命名与整理目录（另有 `noai`、`nmweb`、`nmbad`、`nmmiss`、`locked`、`tdtwice`） |
| `?ai=1&locfresh=1` | 演示 AI 模组汉化（`?ai=1&aiweb=1&locmore=1` 为联网查证） |
| `?svtwin=old` / `new` / `fork` / `same` / `bad` | 存档双端同步与冲突场景 |
| `?rec=none` / `old` / `err` / `new` / `one` | 战绩不同状态 |
| `?empty=1` | 尚未设置目录（首次安装流程） |

## 3. 自动化流程、尺寸稳定、动效与排布

```powershell
# 交互流程（可传名称前缀只跑部分，例如 loc）
node scripts/ui-preview/run-flow.js

# 尺寸稳定（默认与最小窗口都要跑，不能有 "!!"）
node scripts/ui-preview/run-steady.js
$env:SIZE = '1120x720'; node scripts/ui-preview/run-steady.js

# 动效与过渡（新切换先补进 smooth.js 的 CASES，关注首帧和末帧，不能有 "!!"）
node scripts/ui-preview/smooth.js
$env:SIZE = '1143x715'; node scripts/ui-preview/smooth.js

# 侧边/顶部双导航排布（含无 Fika 与只当服务器）
node scripts/ui-preview/layout.js
$env:Q = 'nofika=1'; node scripts/ui-preview/layout.js
$env:Q = 'srv=1'; node scripts/ui-preview/layout.js
```

编写流程检查时的注意点：

- 等待状态出现用条件轮询（`w(() => ...)`），不要用固定短延时。
- 一闪而过的过渡状态，把 mock 数据里的耗时调长再断言。
- 发现 `smooth.js` 或 `steady.js` 报出 `!!` 时先查根因，不要放宽阈值。

## 4. 实机 Debug 冒烟验证（改动前后端接口必做）

界面预览使用 mock 后端，不校验真实 IPC 参数类型与返回值。**预览通过不等于功能可用**。

1. 确认用户当前没有运行管理器（应用为单实例）。
2. 编译 debug 版本：
   ```powershell
   npm run build:debug -- --no-bundle
   ```
3. 使用 `.work/` 下的隔离目录启动，严禁碰触用户真实游戏目录：
   ```powershell
   $env:SPT_MM_DATA_DIR = "$PWD\.work\test-data"
   $env:WEBVIEW2_USER_DATA_FOLDER = "$PWD\.work\test-webview"
   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'
   .\src-tauri\target\debug\spt-mod-manager.exe
   ```
4. 在另一终端运行对应的冒烟脚本（新功能参照 `scripts/smoke-updates.js` 补脚本）：
   - `node scripts/smoke-ui.js`
   - `node scripts/smoke-flows.js`
   - `node scripts/smoke-updates.js`
   - `node scripts/smoke-ai.js`
   - `node scripts/smoke-names.js`
   - `node scripts/smoke-loc.js`
   - `node scripts/smoke-plans.js`
   - `node scripts/smoke-role.js`

## 5. 收尾、版本与 PR 检查

- **回同步 Stitch**：核验最终画板 `file_render` 截图与 `interactionMode: "interact"`，确保 `DESIGN.md` 与 `docs/2005292360297992131.md`（`ARCH.md`）与实现一致。
- **版本核对**（发版或改版本号后必跑，平时开发不改版本号）：
  ```powershell
  powershell -ExecutionPolicy Bypass -File scripts/check-version.ps1
  ```
- **提交与 PR**：先征求用户同意；标题用 `新增项：` / `优化项：` / `修复项：` 开头；PR 正文按 `.github/pull_request_template.md` 分类填写。
