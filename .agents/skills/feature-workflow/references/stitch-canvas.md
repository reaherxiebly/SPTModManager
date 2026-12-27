# Stitch 画布参考与操作手册

- **项目名称**：SPT 模组管理器
- **Project ID**：`15701802658604385906`（可通过环境变量 `STITCH_PROJECT_ID` 覆盖）
- **画布链接**：[SPT 模组管理器 (Stitch)](https://stitch.google.com/projects/15701802658604385906)
- **项目设计规范**：`DESIGN.md`（`DESIGN_SYSTEM` 节点）
- **架构与交互说明**：`docs/2005292360297992131.md`（`DOCUMENT` 节点，`ARCH.md`）

## 1. 全量 23 张实时交互画板

| 行 | Slug | 远程路径 | Node ID | 设备与尺寸 | 说明 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 1 | `v2-launch` | `screens/v2-launch/index.html` | `node_11590218085032726765` | Desktop `1460×1024` | 启动 · 浅色默认（含模组网页与战绩） |
| 1 | `v2-launching-dark` | `screens/v2-launching-dark/index.html` | `node_2968859639447385250` | Desktop `1460×1024` | 启动中 · 深色与日志面板展开 |
| 1 | `v2-top-nav` | `screens/v2-top-nav/index.html` | `node_15874337614941192058` | Desktop `1460×1024` | 顶部导航布局（`Ctrl + B`） |
| 1 | `v2-save` | `screens/v2-save/index.html` | `node_5896690589753990398` | Desktop `1460×1024` | 存档 · 双端同步、检查与回收站 |
| 2 | `v2-mods` | `screens/v2-mods/index.html` | `node_6501446938117860301` | Desktop `1460×1024` | 模组 · 已安装（含更新/关联/标签） |
| 2 | `v2-mods-tags` | `screens/v2-mods-tags/index.html` | `node_13378648584877205173` | Desktop `1460×1024` | 模组 · 分类标签 |
| 2 | `v2-mods-archives` | `screens/v2-mods-archives/index.html` | `node_1036333923057634448` | Desktop `1460×1024` | 模组 · 压缩包（含 AI 命名与整理目录） |
| 2 | `v2-mods-history` | `screens/v2-mods-history/index.html` | `node_3488028888528324059` | Desktop `1460×1024` | 模组 · 安装记录 |
| 3 | `v2-library` | `screens/v2-library/index.html` | `node_38980364877290468` | Desktop `1460×1024` | 模组库 · Forge 在线浏览与下载队列 |
| 3 | `v2-loc` | `screens/v2-loc/index.html` | `node_2487630563591436767` | Desktop `1460×1024` | 汉化 · 模组汉化、联网查证与导入 |
| 3 | `v2-ai` | `screens/v2-ai/index.html` | `node_7974723234785899710` | Desktop `1460×1024` | AI 助手 · 工具调用与确认 |
| 3 | `v2-fika` | `screens/v2-fika/index.html` | `node_12308173715150995297` | Desktop `1460×1232` | 联机 · Fika 与 Headless（长页展开） |
| 4 | `v2-setup` | `screens/v2-setup/index.html` | `node_15690011568017442692` | Desktop `1460×1024` | 首次使用 · 安装 SPT |
| 4 | `v2-settings` | `screens/v2-settings/index.html` | `node_17484974940065272231` | Desktop `1460×2973` | 设置 · 完整分区（含网页管理与 AI） |
| 4 | `v2-design-kit` | `screens/v2-design-kit/index.html` | `node_9501770032117769354` | Desktop `1460×1442` | 设计规范 · Design Kit |
| 4 | `v2-interactive-proto` | `screens/v2-interactive-proto/index.html` | `node_12458821688359587838` | Desktop `1460×1024` | 动效与微交互体验 · 全页面原型总入口 |
| 5 | `v2-ver` | `screens/v2-ver/index.html` | `node_7649471328131813535` | Desktop `1460×1024` | 版本 · 升级与版本切换 |
| 5 | `v2-ver-upgrade` | `screens/v2-ver-upgrade/index.html` | `node_6841385825544327554` | Desktop `1460×1729` | 版本升级指导 · 大版本 5.0.0 |
| 5 | `v2-srv-launch` | `screens/v2-srv-launch/index.html` | `node_2793895951045160752` | Desktop `1460×1024` | 只当服务器 · 服务端与模组网页 |
| 5 | `v2-web-login` | `screens/v2-web-login/index.html` | `node_15140976301483759444` | Desktop `1460×1024` | 网页管理 · 浏览器登录（原型） |
| 6 | `v2-web-launch` | `screens/v2-web-launch/index.html` | `node_8032925459456074415` | Desktop `1460×1024` | 网页管理 · 浏览器控制台（原型） |
| 6 | `v2-web-phone` | `screens/v2-web-phone/index.html` | `node_12433060480354745072` | Mobile `390×2786` | 手机端 · 启动（原型） |
| 6 | `v2-web-phone-mods` | `screens/v2-web-phone-mods/index.html` | `node_5217742114461270841` | Mobile `390×2331` | 手机端 · 模组（原型） |

## 2. 常用 Stitch CLI 与 MCP 命令

Windows PowerShell 5.1 下调用 CLI 使用 `stitch.cmd`，用 `;` 分隔命令（不要用 `&&`）。

### 只读查询

```powershell
stitch.cmd status --json
stitch.cmd find files --project 15701802658604385906 --json
stitch.cmd find nodes --project 15701802658604385906 --json
```

注意 JSON 结构：

- `stitch status --json` 的 `authenticated` 位于顶层。
- `find files` 与 `find nodes` 的记录数组位于 `data.items`（不是 `data.files` 或 `data.nodes`），`etag` 字段包含双引号，回传 `--etag` 时原样传递。

### 乐观并发写入

```powershell
# 更新已有画板或文档前先从 find files 取最新 etag
stitch.cmd save file screens/v2-launch/index.html --file <本地绝对路径> --project 15701802658604385906 --etag "<最新etag>" --json
```

若遇到 `ETAG_CONFLICT`，重新拉取云端最新文件与 `etag`，融合手工修改后重试，禁止强制覆盖。

### MCP 协作工具

- `comment_list_threads` / `comment_resolve_thread`：读取和解决画布上的评审评论。
- `canvas_list` / `canvas_add` / `canvas_set`：查询、添加和调整画板坐标、宽高与 `metadata: { interactionMode: "interact" }`。
- `file_render`：云端渲染截图核验（桌面 `widthPx: 1460, heightPx: 1024`，长页 `heightPx: 0`，手机 `widthPx: 390, heightPx: 884`）。
- `project_preview`：在对话中内联预览最多 8 个画板 `node_ids`（不要同时调用 `project_open` 或生成 `.stitch` 卡片）。

## 3. 仓库清洁规则

- 临时生成、抓图或编辑 Stitch 画板的脚本统一放在 `.work/`（已被 `.gitignore` 忽略）或对话 scratch 目录，严禁提交进项目仓库。
- 新建画板时按每行 4 张、横向间距约 `120–160 px`、纵向行间距至少 `200 px` 摆放，避免重叠。
