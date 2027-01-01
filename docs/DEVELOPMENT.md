# 开发与构建

## 技术架构

| 层 | 实现 | 说明 |
|---|---|---|
| 界面 | `public/index.html` + `app.css` + `compat.js` + `api.js` + `core.js` + `data.js` + `launch.js` + `record.js` + `pages.js` + `mods.js` + `github.js` + `updates.js` + `library.js` + `env.js` + `loc.js` + `loc-find.js` + `role.js` + `upgrade.js` + `version.js` + `saves.js` + `save-sync.js` + `tags.js` + `ai.js` + `names.js` + `ai-tools.js` + `ai-chat.js` + `boot.js`（`plans.js` 紧跟在 `mods.js` 后面）| 单页应用，无框架、无构建步骤，脚本按这个顺序以普通 `<script>` 加载，共用一个全局作用域（顶层名字不能重复）。`app.css` 是全部样式；`api.js` 把 `/api/*` 调用桥接为 Tauri `invoke` 命令，并负责外链、拖拽和远程图片代理；`core.js` 是界面底座（渲染调度、事件委托、弹窗、提示、日志面板、下载面板、外观）；`data.js` 是共享状态与模组数据整理；`launch.js`、`mods.js`、`github.js`、`updates.js`、`library.js`、`env.js`、`loc.js`、`loc-find.js` 分别是启动、模组、GitHub 项目与下载、模组更新与关联、模组库，联机 / 安装 SPT / 设置 / 上报问题，汉化，查找和按模组导入汉化；`plans.js` 是模组的批量操作、方案和没装上的前置；`pages.js` 是启动页的「模组网页」；`role.js` 是这台电脑的用途、连别的电脑上的服务端和共享文件夹的提示；`version.js` 是「版本」页（更新 SPT 的三步、换一套、退回），`upgrade.js` 是更新 SPT 时模组的检查、清单和找替代；`tags.js`、`ai.js`、`names.js`、`ai-tools.js`、`ai-chat.js` 是标签、AI 设置与翻译、命名与整理目录、对话能用的操作和对话界面；`boot.js` 最后加载，负责启动 |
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
| `conflicts.rs` | 安装前的跨模组与核心组件文件冲突预览：扫描、同批互相覆盖、覆盖或跳过的选择 |
| `core_replace.rs` | SPT 核心文件替换备份与恢复：原版 SHA-256 备份、多模组先后替换保留最初原版、SPT 升级自动失效、卸载或一键恢复原版 |
| `upgrade.rs` | 升级时的写入位置（启用 / 停用目录）与旧文件清理判断 |
| `mods.rs` | 启用、禁用、卸载、安装清单 |
| `plans.rs` | 模组方案：按主端目录分开存开关状态，只存取和校验，差异由界面算好后交给 `toggle_mods` |
| `gh_token.rs` | GitHub 访问令牌（DPAPI 加密）和查询次数：带上令牌、记下剩余次数和恢复时间、失效后改成不带令牌 |
| `receipts.rs` | 上报过的问题和编号，最多留 50 条 |
| `compat.rs` | SPT 版本约束解析与匹配（与 `public/compat.js` 语义一致） |
| `forge.rs` / `forge_ops.rs` | Forge API、缓存、图标代理；依赖解析与下载安装 |
| `github.rs` | GitHub Releases：从自由填写的标签和文件名里认版本号、SPT 版本和文件种类，判断更新，下载安装 |
| `library.rs` | 下载复用与分析缓存 |
| `source.rs` | 来源编号（Forge 的数字，或 `github:作者/项目#文件种类`）以及它在清单里的字段 |
| `links.rs` | 已装模组和来源的关联：读取、修改、按模组开关自动更新 |
| `updates.rs` | 版本号比较、检查适配当前 SPT 的新版本、更新、Forge 搜索与同名匹配；两种来源共用的部分在这里 |
| `spt_upgrade.rs` | 升级 SPT 前的检查：`outlook` 按来源上写的适配版本判断模组升级后能用、要换新版、不能用还是说不准（纯函数）；只读取发布信息，不改文件 |
| `spt_update.rs` | 更新 SPT：更新前的检查、把补丁写进两端、取消、退回、更新前的备份、换成另一套、断电后的还原；规则见 [SPT-UPDATE.md](SPT-UPDATE.md) |
| `savefile.rs` | 存档内容（纯函数）：概况、找模组留下的内容和结构问题、修复、前后核对、按路径查看和修改 |
| `saves.rs` | 存档管理：列出、对照某个 SPT 检查、修复、从旧目录带过来、换算后核对；写入都经过 `profile_backup::replace` |
| `mod_meta.rs` | 模组标签、显示名称与说明译文的存储 |
| `mod_pages.rs` | 模组自己的设置网页：问服务端有哪些，或者从模组的 DLL 里读 |
| `rename.rs` | 给压缩包改名，并让安装清单、下载记录、分析缓存和标签跟着新文件名走 |
| `tidy.rs` | 整理压缩包的目录：看内容、按规则或 AI 的安排重新摆放、检查、打包、撤销 |
| `ai/` | AI 接入：`config.rs` 设置、`secret.rs` Key 加密（DPAPI）、`catalog.rs` 模型列表解析、`chat.rs` / `responses.rs` / `claude.rs` / `gemini.rs` 四种格式的请求与流式解析、`fix.rs` 按报错调整参数、`trim.rs` 上下文裁剪、`http.rs` 发送与 SSE、`chats.rs` 对话记录、`logs.rs` 脱敏日志 |
| `procs.rs` | 进程识别与停止（Win32 原生） |
| `prefs.rs` | 画面设置快照、恢复、显示模式（注册表 + `Graphics.ini`） |
| `server_probe.rs` | 服务端选择、日志解析、就绪探测、启动 |
| `remote.rs` | 服务端在别的电脑上：地址写法、测试连接、比较版本；给朋友的地址；看有没有朋友连着；认出别的电脑上的共享文件夹 |
| `role.rs` | 这台电脑的用途（玩游戏 / 只当服务器）：检查目录、切换，以及安装清单、来源关联和档案备份换到另一端 |
| `monitor.rs` | 后台轮询：主端退出后处理 Headless（有朋友连着时先等）、检测 Headless 写入画面设置 |
| `headless.rs` | Headless 报错日志归因 |
| `save_versions.rs` | 两端同一个存档谁的进度更多（纯函数）：指纹、轨迹、编号、分叉 |
| `save_sync.rs` | 两端同步、换回、删除、从回收站恢复，以及 Fika 端存档的副本；台账 `save-versions.json` |
| `save_auto.rs` | 自动同步：什么时候做、什么时候停下来问；用户改动一端后另一端跟上 |
| `save_bin.rs` | 存档的回收站，以及和存档成组的文件 |
| `save_owner.rs` | 存档归谁：玩家正在用的、没在用的、Headless 的；上次进游戏连的哪台服务端。「存档」页和战绩共用 |
| `records.rs` | 战绩与对局：读存档，识别每一局，计算收益 |
| `instances.rs` | Headless 实例创建（交接点 / 硬链接 / 硬拷贝） |
| `localization.rs` / `community_loc.rs` | JSON 语言包；社区汉化包导入、备份、撤销（模组汉化的安装和卸载也用它的事务和记录） |
| `mod_loc.rs` + `mod_loc/` | 模组汉化：读设置文件里的原文、管理译文、写成 F12 中文插件的格式。`own.rs` 认自带中文和写在程序里的文字，`find.rs` 查找现成的中文，`import.rs` 认出并安装导入的汉化，`patch.rs` 管理带程序文件的汉化 |
| `installer.rs` | SPT 安装向导、官方包下载与 MD5 校验 |
| `jobs.rs` | 长任务的日志与状态 |
| `util.rs` / `error.rs` | 通用工具（含 `APP_VERSION`）；统一错误类型 |

### 设计要点

- **界面渲染**：每页一个渲染函数 `R.页面名`，状态变了调用 `rerender('页面名')`，同一帧内的多次请求合并成一次，隐藏的页面不渲染。渲染函数生成 HTML 字符串，由 `core.js` 的 `morph()` 与现有 DOM 比对后只改有变化的节点（列表项按 `data-key` 对应，正在输入的输入框不会被改写），所以开关、选中条等元素会保留下来，CSS 过渡能连续播放。带 `data-ind` 的容器（导航、标签、分段按钮）渲染后写入 `--x/--y/--w/--h`，选中条据此滑动。
- **事件**：按钮写 `data-act="动作名"`，由 `on('动作名', (el, e) => …)` 注册；输入框写 `data-bind="对象.字段"`（`data-input` 输入时触发，`data-change` 改变时触发，`data-enter` 回车时触发）。没有逐个元素绑定的监听器，重新渲染不会丢事件。
- **弹窗与提示**：确认用 `ask()`（返回 `true / false`），多选一用 `choose()`，选目录用 `pickFolder()`，都不用系统的 `confirm` / `prompt`。弹窗可以叠加，打开时页面其余部分设为 `inert`，焦点限制在弹窗内，关闭后回到打开它的按钮；操作进行中（`busy()` 为真）时 Esc 和点空白处不会关闭。`log(文字, 级别)` 写日志并按天落盘，`err` 级别同时弹出带「查看日志」的提示。
- **动效**：过渡时长用 `--t1`（0.12 秒）、`--t2`（0.18 秒）、`--t3`（0.24 秒）三档；首次操作前不播放过渡，避免启动时闪动；系统开启「减少动画」时全部关闭。换内容时照这几条做，改完跑 `smooth.js`（见「界面预览」）：
  - **不空一拍**：旧内容淡出的同时新内容淡入，前后都有的内容全程不变。不要给已经显示的区域加从全透明开始的动画，那样旧内容会先消失，看着就是闪一下。只有新冒出来的东西（弹窗、提示、菜单）才从透明开始。
  - **用法**：改完状态，在 `rerender()` 之前调 `soft(种类, 方向)`。`side` 换详情，`list` 换筛选、排序和读取结果，`tab` 换页签，`dlg` 换弹窗里的页签，`load` 读取完成；换页面由 `go()` 自己处理，换外观由 `setLook()` 处理（导航位置例外，见下）。方向大于 0 往后、小于 0 往前，新内容顺着挪 8 px，只有页面和页签用。
  - **标出区域**：会换内容的列表外层写 `data-blend="list"`，详情外层写 `data-blend="side"`。这个元素本身要一直在，只换里面的内容；搜索框、筛选按钮放在它外面，选中条才能照常滑动。
  - **先给反馈**：点下去选中条和按下效果马上出现，内容随后跟上。打字搜索不加过渡，结果立刻出来。
  - **不挡操作**：过渡没放完就点，会立刻放完，再把这一下交给指针下面的按钮（`core.js` 的「切换过渡」一节）。调了 `soft()` 以后，新内容要晚一两帧才出现，要马上找新元素时用 `setTimeout(…, 80)`，不要用 `requestAnimationFrame`。
  - **进出启动页**：步骤名、状态和启动按钮在启动页和导航栏的运行状态之间移动、缩放，0.38 秒，其余内容照常淡化。种类是 `fly`，由 `go()` 决定，不用自己调。两边的元素写同样的类：名称 `fxn`、状态 `fxs`、按钮 `fxb`、按钮里的字 `fxl`，名字在 `app.css` 里配对。同名的元素同一时刻只能有一处看得见，否则浏览器会放弃整个过渡，所以运行状态在启动页上一定要隐藏。步骤被滚上去或被日志面板挡住时，退回普通淡化。
  - **收尾不闪回**：淡化的动画要一直停在最后的样子（`app.css` 里 `::view-transition-old/new` 的 `animation-fill-mode:both`）。少了它，旧画面会在最后一帧整个闪回来。v2.24.0 就漏了这个。
  - **文字前后一致**：开着 ClearType 时，浏览器在动画期间会把相关文字换成灰度平滑，放完再换回来，看着就是文字闪一下。所以 `.app` 写了 `will-change:transform`，文字始终用灰度平滑，不要去掉。`[data-blend]` 也一直单独成层，否则缩放 125%、175% 时，过渡开始的那一帧整块会偏一个像素。
  - **选中条**：换选项时滑过去，进入页面时直接就位。位置由 `syncInd()` 写在 `[data-ind]` 的 `style` 里，`morph()` 会替它留着。第一次就位后才有 `data-m`，选中条的过渡都要写在 `[data-m]` 后面，否则第一次出现时会从 0×0 长出来，看着就是闪一下。
  - **导航换位置**：整个界面都要挪，交叉淡化会出重影，看着就是一闪。所以由 `core.js` 的 `turn()` 单独处理：旧导航滑出、新导航滑入，页面用真实界面跟着边缘挪动、变宽，0.38 秒；途中再点从当前位置往回走，途中改窗口大小就直接到位。滑出去的那份是带 `.was` 的复制品，点不中，放完就删。`.rail` 要一直写着 `will-change:transform`，否则放完那一刻文字会跳一个像素。
  - **读取数据**：读好时用 `arrive(页面, 种类)`，不用 `soft()`：已经离开那一页就不做，页面还在切换就等它放完。已有的列表刷新时留着，只在按钮上转圈。页面里的加载提示（`.empty` 里放 `.spin`）等 0.25 秒才淡入，读得快就看不到。从启动页离开时（`fly`）要等动画放完才开始算。
  - **先占好位置**：读完会变高的地方，先用占位行（`.ph`）把位置占住，下面的内容才不会往下掉。行数不固定的记住上一次的，例如 `spt-mm.prepRows`（组件表）、`spt-mm.svRows`（存档检查结果）。占位期间相关按钮不能点。
  - **从头看起**：换一个详情、换筛选条件、翻页后回到顶部，写在 `soft()` 或 `arrive()` 的第三个参数里，填 `side` 或 `list`。
  - 底层是浏览器的 `Element.startViewTransition`。WebView2 太旧、不支持时直接换，功能不受影响。
- **尺寸稳定**：切换选项时，没被操作的控件不能移动或变宽。写界面时照这几条做，改完跑 `STEADY()`（见「界面预览」）：
  - 下拉框用 `sel()`、分段按钮用 `seg()`，会按最长的选项和总数的位数留宽度；联网后才有选项的下拉框给 `sel()` 传固定宽度。选中后加粗的文字用 `lb()`，文字会变的按钮用 `hold(当前内容, [其他可能的文字])`。
  - 按钮里放 `<span class="spin"></span>` 时，加载圈盖在文字上，按钮不变宽；要和文字一起显示就写 `class="spin on"`。
  - 列表页的工具栏加 `mf` 类，顺序固定为搜索框、下拉框、分段按钮；表格加 `fx` 类，列宽固定，放不下的名称省略并写 `title`。没有结果时表头留着，提示放在表格下面。
  - 滚动区的滚动条槽位一直留着，宽度在启动时量好写进 `--sb`，再从右边距里扣掉。能切换内容的弹窗加 `fix` 类，高度固定。
  - 重新读取两端模组期间，显示用 `modsAt(端)`（会沿用上一次的结果），不要直接读 `D.mods`，否则列表和数量会闪成空的。
- **导航的样式只管导航**：横过来的样子写在 `.rail.hz` 上，并且用 `.hz>.nav` 只选它的直接内容。页面里也有用 `.nav` 的列表（存档页左侧），写成 `.top .nav` 会把它们一起改成横排，v2.24.0 就是这样错位的。改了外壳或某一页的布局后跑 `node scripts/ui-preview/layout.js`。
- **界面外壳**：主题可选「跟随系统 / 浅色 / 深色」，原生标题栏同步切换（需要 `capabilities/default.json` 中的 `core:window:allow-set-theme`）。导航有侧边栏和顶部两种布局，点左上角按钮或 `Ctrl+B` 切换；`` Ctrl+` `` 打开底部日志面板，最新一条日志显示在状态栏。主题、主题色、对比度、动画、导航位置、日志面板开关与高度保存在 WebView 的 `localStorage`（键名前缀 `spt-mm.`），不写入 `config.json`；`index.html` 里的内联脚本在首帧前读取这些值，避免主题闪烁。
- **远程图片代理**：Forge 图床 `files.sp-mod.com` 有防盗链，只接受 `Referer: https://sp-mod.com/`，WebView 直接写 `<img src>` 会得到 403。所以远程图标统一写成 `data-remote-src`，由后端 `forge_icon` 取回并转成 data URL 后再显示。该命令只允许 https，拒绝内网和本地地址，并限制响应必须是不超过 4 MB 的图片。
- **两端进程区分**：主端和 Headless 端的进程同名，按完整可执行文件路径区分；操作前核对 PID、路径和创建时间。
- **模组安装事务**：`install_to_project_filtered` 先算出全部改动，再由 `install_tx.rs` 备份并一次写好日志（`<数据目录>\transactions\<编号>\journal.json`），之后才动游戏目录；日志为 `applying` 时按它还原，为 `committed` 时只清理。备份优先用硬链接，跨磁盘才复制，还原后文件身份和与另一端的硬链接关系不变。写入前总是先移走原文件，不原地覆盖。清单的 `files` 始终记录启用时的路径，实际位置由 `ModLayout::physical` 换算；`retainedFiles` 记录升级时决定保留的旧文件，以后升级不再重新判断。
- **安装前的冲突预览**：`archive::stage` 只读地算出写入计划，安装和预览共用。`install_to_sides` 的 `on_conflict` 为 `None` 时先检查全部端，有冲突就返回 `SidesOutcome::Conflicts`，不写任何文件；界面用 `installAsking()` 弹窗询问，再带 `onConflict: 'overwrite' | 'skip'` 重新提交。批量安装、「连同前置一起安装」、GitHub 下载和模组更新会先解压全部压缩包、查完冲突才开始写；自动更新遇到冲突不安装，留给用户手动处理。只看安装清单里记着的文件，内容相同的不算冲突。
- **模组来源**：只有清单里的 `forgeVersion` 或 `githubVersion` 非空才算来源可靠（`upgrade::is_confirmed`），可以据此清理旧文件。它来自 Forge 或 GitHub 下载、手动关联，或压缩包列表安装时查到的下载记录（`library::record_of`）；界面按名称匹配到的编号不算可靠来源。没有编号的旧清单由 `upgrade::identify_by_download` 在安装时按下载记录补认，只改内存里的副本。
- **模组编号**：由后端解释。界面把编号当成不透明的值，比较时转成文字，传回后端时用原值；后端统一用 `source::Source` 解析，Forge 是数字（写成字符串也认），GitHub 是 `github:` 开头的文字；只对 Forge 有意义的命令用 `commands::mod_id_of`。
- **模组关联**：有安装清单的模组，关联直接写在清单里（Forge：`forgeId` / `forgeName` / `forgeVersion`；GitHub：`githubId` / `githubRepo` / `githubFile` / `githubVersion`，两组只会有一组），和直接从那里安装的一样；没有清单的（手动拷进去的）记在 `<数据目录>\library\mod-links.json`，按「端 + 组件 + 目录名」对应，更新后有了清单就删掉。自动更新按来源编号记在同一个文件里，因为清单每次升级都会重写。用户说不清版本时记为 `?`，按旧版本处理。
- **更新判断**：`updates::judge` 只认写明支持当前系列的版本，从中取版本号最高的；没有约束的版本不推荐，有正式版时不推荐测试版。作者换系列后重新编号、版本号反而变小时，改按发布时间判断。前端只展示后端给出的结论，不自己判断。版本列表缓存在 `<数据目录>\library\update-cache.json`，断网时用上次的结果。更新先用 `prepare_forge` / `GitHub::prepare_update` 准备好全部安装包，再按端安装各自原有的组件，每一端都经过安装事务。
- **GitHub 来源**（`github.rs`）：Releases 没有结构化的适配信息，规则按真实项目的写法总结，改之前先看单元测试里的例子。
  - **文件种类**：文件名去掉扩展名、版本号、SPT 标记、编译哈希和 `beta`、`release` 这类词后剩下的部分。各版本里种类相同的是同一个文件；同一个项目的不同种类互不相干，也不互相当旧版本清理。
  - **SPT 版本**：依次看文件名、标签、标题；都没有时看说明文字，且只在通篇说的是同一个系列时才采信。SPT 大版本只认 3–6，免得把 `SPT-1.2.0` 里的模组版本当成 SPT 版本。
  - **判断**：写明适配的按版本号取最高；没写的先按前后发布推断是否肯定不适配（SPT 只会越来越新），推断不出来就是 `Status::Ask`，由用户确认，自动更新不处理。包里自己写的适配版本比发布说明优先（`Fetched::prefer_own_compat`）。
  - **次数限制**：匿名每小时 60 次。每个项目只发一个请求，结果和恢复时间缓存在 `<数据目录>\library\github-cache.json`，恢复之前不再请求。解析规则变了要把 `SCHEMA` 加一，让旧缓存作废。
  - 下载后核对 GitHub 给出的 SHA-256；单个 DLL 会打包成 zip，内容变了，不核对。
- **覆盖用户配置前先备份**：`archive::keep_replaced_configs` 在安装事务开始之前，把用户改过、又会被新版覆盖的配置复制到 `<数据目录>\config-backups\<端>\<时间>-<模组名>\`；复制失败就放弃安装。
- **AI 分工**：后端 `ai_chat` 只负责一次请求（过程经 `tauri::ipc::Channel` 逐条发给界面，返回这一步的完整结果），循环在 `public/ai-chat.js`：把模型要的操作交给 `public/ai-tools.js` 执行，再带着结果发下一次。工具执行的都是界面已有的命令，和手动操作排同一个队。新增工具时写明 `level`：`read` 只查看、`mark` 改标签和译文、`change` 改动、`danger` 删除或来源不明；后两类要有 `plan()`，在询问用户之前检查参数并列出要做什么。工具的 `s` 给用户看，`d` 给模型看。
- **AI 接口兼容**：服务商返回的原始内容（思考签名、加密的推理、不认识的字段）存在消息的 `raw` 里，同一个模型继续对话时原样带回；换了模型就按统一格式重新生成。各家不支持的参数不预先判断，先按标准发，被拒后由 `fix.rs` 看报错决定去掉或替换，用户在「额外参数」里自己加的不动。
- **压缩包改名**（`rename.rs`）：文件名是好几处记录的索引（清单的 `archive`、`library\` 下的下载记录和分析缓存、标签的 `a:` 键），只改文件会让它们全部失效，所以改名一律走 `rename::follow`，记录没改全就把文件名改回去。散装 DLL 的安装目录取自压缩包名，因此另外记住最早的文件名（`library\origin-*.json`，清单里是 `archiveOrigin`），改名后重装仍然装到原来的文件夹。
- **模组的两个名称**：`it.rawName` 是模组自己的名称，匹配来源、标签、更新都用它；`it.name` 是显示的名称，可能被用户改过，只用来显示和搜索。新写的代码里，要拿名称去认模组或传给后端时一律用 `rawName`。
- **整理目录**（`tidy.rs`）：能不能装由现有的结构识别说了算。先解压识别，规则排得出就用规则的结果；排不出才把目录清单交给 AI，它只回答「从哪里搬到哪里」。`plan` 检查每个目标是否在允许的位置、有没有越界和互相覆盖，再把排好的目录重新识别一遍，确认主程序都放对了才算通过。打包后重新读一遍，核对文件数和大小，之后才移动原来的压缩包。
- **联网搜索**：`ai_chat` 的 `web` 为真时，在请求里加各家自带的搜索工具（Claude `web_search_20250305`、Responses `web_search`、Gemini `google_search`），搜索由服务商执行，不经过管理器。对方拒绝时 `fix.rs` 只去掉搜索再试；记住的调整和不带搜索的请求分开存，不影响普通对话。
- **译文安全**：说明是 HTML，翻译前去掉全部属性换成编号，代码不发出去；译完按编号还原，原文里没有的标签一律拆掉，显示前仍经过 `sanitizeHtml()`。
- **模组汉化**（`mod_loc.rs`、`mod_loc/`、`public/loc.js`、`public/loc-find.js`）：翻译的是 ConfigurationManager 的设置界面。
  - **原文**：`BepInEx\config\<GUID>.cfg` 由 BepInEx 在模组第一次运行时生成，里面有分类、名称、说明和枚举选项。GUID、名称和版本从 DLL 的 `BepInPlugin` 特性里读，不加载程序集；读过的 DLL 按大小和修改时间缓存。
  - **译文放在哪**：F12 中文插件读 `BepInEx\plugins\zh-cn\translations\`，同一条按 `_Manual.overrides`（游戏里改的）→ `_Manual`（社区汉化）→ `_API`（AI）→ `_MT`（机翻）的顺序取。管理器只写 `_API.jsonc`，停用时改名加 `.disabled`。规则来自插件 2.14.2 的源码，插件改了格式要重新核对。
  - **跟踪记录**：插件在译文文件里记着译的时候的原文，对不上就不显示。写入时去掉 `LayerTrackingVersion`、`Tracking`，并清掉 `cache\baselines` 里这几条过期的记录，否则新装的译文会被藏起来。
  - **译文库**：`<数据目录>\library\mod-loc\<GUID>.json`，两端共用。每条都存当时的原文，原文变了这一条就重新算没有译文。`by` 是 `ai` 或 `me`，`me` 的不会被 AI 盖掉。
  - **翻译**：循环在 `loc.js`，每批最多 40 条或 5000 字。第一批单独译，译出来的分类和常用词作为后面几批的参考，用词才一致。每批逐条校验占位符、标签和数字，没过的重试一次；回答太长或 JSON 坏了就对半拆开再问。
  - **运行时**：根目录有 `GameAssembly.dll` 就是 IL2CPP（SPT 5.0），否则是 Mono。两种插件包不能混用，装错时页面会提示更换。
  - **认自带中文**（`own.rs`）：设置文件里要翻译的不到五分之一算自带中文；模组目录里有中文语言文件的，既看文件名也看内容里有没有汉字。只看文件名的判断（`lang_path`）同时用在 GitHub 的文件清单上。
  - **写在程序里的文字**（`own.rs`）：读 .NET 元数据的 `#US` 堆，不加载程序集。要同时有自绘窗口、打开窗口的快捷键，并且去掉 F12 里已有的以后还剩至少 40 句英文，才提示「按某键打开的窗口还是英文」；宁可漏掉也不误报。这类文字不做 AI 翻译。
  - **查找**（`find.rs`）：本机、Forge、GitHub 按关键词和文件名判断，每条依据都留着；没查成的和没查的不能写成「没有」。接了 AI 就把线索交给它核对，能联网搜索的格式再查一次网上（`ai::ask`），模型给出的网页必须出现在搜索结果里。结果存在 `library\mod-loc-finds.json`，两端共用。批量查找的循环在 `loc-find.js`，一次查一个，GitHub 次数用完就停。
  - **导入**（`import.rs`、`patch.rs`）：先读到临时目录，给一个编号，确认后按编号安装，不重新下载。F12 译文写成 `_Manual.jsonc`，格式标准时原样保存；带 DLL 的靠 `BepInDependency` 和 GUID 认出是给谁的。装过什么记在 `library\mod-loc-patches.json`，现在在不在以磁盘为准，所以撤销和手动删除以后不用改记录。写文件、备份和撤销都走 `community_loc.rs` 的事务；带 DLL 的要求程序都已停止。
  - 想核对真实目录（只读）：`SPT_LOC_ROOT=<游戏目录> cargo test --lib real_root -- --ignored --nocapture`。
- **对局收益**（`records.rs`）：SPT 没有战绩接口，存档里也没有收益。`monitor.rs` 每 3 秒调用 `Records::sync`，存档的大小和修改时间没变就不读。
  - **怎么认出一局**：`Stats.Eft.LastSessionDate` 是开局时间，变了就是新的一局。对局进行中存档里仍是开局时的装备，结算后的第一次保存是离局时的装备，两份相减就是收益。
  - **漏看的对局**：第一次看到一个存档时，按时间顺序补读 `profiles\backups`。只差一局、保存得又及时才估算（`Money::est`），否则不给收益，不猜。
  - **比较方法**（`profit`）：按物品编号比较；能堆叠的（子弹、钱）会拆开合并、换编号，按种类算净增减。始终满足「开局带入 + 收益 = 离局带出」。折旧算法和 SPT 的 `ItemHelper.GetItemQualityModifier` 一致。
  - **Scav 局**：物品在结算界面才提交，先记为等待（`Wait`），下一次保存后再算。
  - 数据变化时 `revision()` 加一，随 `procs` 返回，界面据此决定要不要重新读取。
- **服务端和游戏不在同一台电脑上**（`remote.rs`、`role.rs`、`public/role.js`）：
  - **只当服务器**：配置里 `serverOnly` 为真，目录放在 `mainPath`，`headlessPath` 为空。所以端的编号仍然是 `main`，只是界面上叫「服务器」。界面上写端名一律用 `sideLabel()`，不要直接写「主端」；Headless 装在哪一端用 `Config::headless_host()`、`hlEnd()`，不要假定是 `headless`。
  - **换用途**：清单、关联和备份是按端存的，目录换了端就由 `move_records` 移过去，只移属于这个目录的，中途失败会移回来。
  - **连别的电脑**：`Config::remote()` 返回正在连的地址，为空就是用本机的。这时启动页「服务端」一步看的是连没连上（`stepGrp()`、`FAR.conn`），不是本机的进程；后端也拒绝启动本机服务端。
  - **测试连接**：请求 `/launcher/v2/version`，先 https 后 http，接受自己签的证书，不走代理；要带请求头 `responsecompressed: 0`，否则返回的是压缩内容。4.0 的 `response` 是对象，4.1 起是文字。
  - **有没有朋友连着**：`remote::guests` 读系统的 TCP 连接表，只数从别的电脑连到服务端监听端口上的；服务端自己往外连的、本机的 Headless 和游戏不算。结果随 `procs` 返回（`guests`）。停止前要不要问，前端统一看 `stopHurts()`。
  - **退出游戏后等朋友离开**：`monitor.rs` 的 `friends_stay`。最后一次看到朋友满 `LEAVE_MS`（2 分钟）才停 Headless；画面快照在游戏退出时就存，不跟着等。
  - **共享文件夹**：`share_of` 先看是不是网络路径，再解析映射盘和符号链接，解析不出来时看盘符种类。本机自己的共享和 WSL 不算。所有会保存游戏目录的入口都要先过 `refuse_share`。
- **模组网页**（`mod_pages.rs`、`public/pages.js`）：
  - **来源**：4.1 起请求 `/launcher/v2/mod-pages`，返回 `{ response: [{ name, homePage, description }] }`，官方启动器用的也是它。4.0 没有这个接口，服务端没启动时也问不到，就从 DLL 的元数据里读：先看构造函数给 `HomePage` 填的文字；没有这一项（4.0 的写法）时，在 `Microsoft.AspNetCore.Components.RouteAttribute` 里挑层数最少、不带参数的。只读文件，不加载程序集。
  - **只认登记过的**：DLL 要引用 `IModBlazorMetadata`（4.1）或 `IModWebMetadata`（4.0），服务端才会带上它的页面。`HomePage` 留空是作者不想列出来。
  - **是哪个模组**：服务端只给名称，先按网址对上文件夹，再按日志里登记的名称；对不上就用服务端给的名称，不猜。
  - **网址**：列表可能来自别的电脑，`clean_path` 只收这个服务端上的普通路径，`//别的网站` 之类的丢掉。
  - **什么时候读**：`watchPages()` 跟着进程轮询走，换了服务端、刚就绪、刚停止时才重新读，就绪以后不再反复问。上次的结果存在 `spt-mm.pages`，打开程序时先用它占好位置。
  - 单元测试用的小程序集和源码在 `src-tauri/src/fixtures/`。
- **存档**：规则和依据写在 [SAVE-FORMAT.md](SAVE-FORMAT.md)。版本之间的换算交给服务端，不重复实现。`Catalog` 只读数据库文件的键，按文件大小和时间缓存。服务端的能力看 `SPTarkov.Server.Core.dll` 里有没有对应的类名，不靠版本号猜。改了 `savefile.rs` 以后，用真实目录的**副本**核对：`SPT_SAVES_DIR=<副本> cargo test --lib reads_real_saves -- --ignored --nocapture` 只读；`runs_one_action_on_a_copy` 会写入，改完再启动副本里的服务端看能不能读。
- **存档同步**：
  - 所有改动存档的操作（同步、恢复备份、修复、AI 修改、带过来、删除）都经过 `save_sync.rs` 的同一把锁。新加会改存档的操作时，用 `Touch::begin` 开头，结束时按情况调 `swapped`（整个换掉）、`edited`（改了几处）、`trimmed`（移出内容）或 `brought`（带过来），不然另一端会被当成有冲突。它们返回的 `{ to, ok }` 说明另一端跟上了没有，放进结果的 `followed`，界面用 `syAlso` 说出来。
  - 换服务端所在的目录分两步：存下新设置之前调 `save_sync::leaving(paths, 之前的设置, 之后的设置)` 记住原来的 Fika 目录，存好以后调 `switched(paths, records, 之前的设置, 之后的设置)` 按原来的设置同步。少了第一步，后台可能先按新设置看一遍，以为原来那边的进度没有了。
  - 后台每 3 秒看一次目录列表，有变化才读存档；服务端在运行时只看不动。需要用户决定的事写进台账的 `asks`，同一件事只提醒一次。文件没变、但用户刚做过决定时，用 `AGAIN_NOW` 让它再看一遍。`savesRev` 随 `procs` 返回，变了界面就重新读列表。
  - 数据目录里的文件：`save-versions.json`（编号台账，读坏了用旁边的 `.bak`）、`save-copies\`（Fika 端存档的副本）、`save-bin\`（回收站）、`save-undo\<存档编号>\`（能换回的上一份）、`save-undo-failed-*`（换回到一半失败时挪开的唯一一份，不会自动清掉）、`save-removed\`（移出内容的清单）。
  - 改了 `save_versions.rs` 里指纹的算法，要把 `RULES` 加一。
  - 用真实目录的副本复验：`SPT_SAVES_DIR=<主端副本> SPT_SAVES_TO=<Fika 端副本> SPT_SAVES_RUN='[{"action":"list"},{"action":"auto"},{"action":"list"}]' cargo test --lib runs_one_action_on_a_copy -- --ignored --nocapture`，再启动副本里的服务端看能不能读。装着 fika-server 时，端口以它的 `assets\configs\fika.jsonc` 为准，先改掉，免得占用正在用的 6969。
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
├─ AGENTS.md                 Antigravity 项目规范与 Stitch 驱动工作流入口
├─ .agents\skills\           Antigravity 功能开发流程技能与画板 / 验证参考
├─ .claude\skills\           同步为同一套 Stitch 流程的 Claude Code 技能
├─ scripts\                  端到端验证、截图、演示环境脚本（开发用，不打包）
│  └─ ui-preview\            浏览器里的界面预览：模拟后端、演示数据和流程检查
├─ packaging\portable\       便携版模板：使用说明.txt + data\ 空骨架
├─ docs\                     功能说明、路线图、各版本更新说明与截图
├─ dist\                     最终分发产物（安装包 / 便携版）
├─ data\                     开发运行时数据（个人配置、缓存，不分发）
└─ node_modules\             Tauri CLI
```

`.gitignore` 已排除 `target/`、`node_modules/`、`dist/`、`data/`、`.work/`、`.stitch/`、`*.log`。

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
node scripts\check-design.js       # 功能与画板对照表检查，PR 检查也会跑
node scripts\ui-preview\server.js  # 界面预览，见下文
node scripts\smoke-ai.js           # 在 debug 程序里用本机的假 AI 服务走一遍四种格式，用法见文件开头
node scripts\smoke-names.js        # 同上，走一遍 AI 命名、改名、整理目录和撤销
node scripts\smoke-loc.js          # 在 debug 程序里走一遍模组汉化、查找和导入，核对写进游戏目录的文件
node scripts\smoke-plans.js        # 在 debug 程序里走一遍批量开关、方案、GitHub 访问令牌、以前的日志和上报记录
npm run dev                        # 开发模式（前端改动刷新即生效）
npm run build:debug                # debug 构建 → src-tauri\target\debug\spt-mod-manager.exe
npm run build                      # release 构建 + NSIS 安装包
cargo test --manifest-path src-tauri\Cargo.toml --lib   # 后端单元测试
cargo clippy --manifest-path src-tauri\Cargo.toml --lib --tests -- -D warnings   # 代码检查，PR 检查也会跑
```

**加功能的顺序**

采用纯 Stitch 驱动的五步协同流程：先对齐前后端契约并更新 Stitch 原型（项目 `15701802658604385906`），过关卡后按画板协同修改 `src-tauri/` 后端与 `public/` 前端，完成静态、预览动效与实机冒烟验证，最后将最终设计结果回同步至 Stitch 与项目文档。每一步怎么做、哪个功能对应哪张 Stitch 画板，见 [功能开发流程](WORKFLOW.md)（Antigravity 会自动遵循 `AGENTS.md` 与 `.agents/skills/feature-workflow/SKILL.md`）。

**界面预览**

`node scripts\ui-preview\server.js` 会在 <http://127.0.0.1:5178> 打开真实的 `public/` 界面，后端换成 `mock-tauri.js`、`mock-updates.js`、`mock-github.js`、`mock-saves.js`、`mock-records.js`、`mock-names.js`、`mock-role.js`、`mock-loc.js`、`mock-ver.js`、`mock-plans.js` 里的演示数据，不会读写游戏目录。地址后面加参数切换场景，例如 `?nofika=1`（没有 Fika 端）、`?offline=1`（连不上 Forge）、`?running=1`（程序正在运行）、`?gh=1`（有几个模组来自 GitHub）、`?spt5=1`（SPT 5.0.0 已发布，另外还有补丁 4.1.7）、`?oldpc=1`（本机还有别的 SPT 和更新前的备份；更新失败、下载慢、缺运行库等参数见 `mock-ver.js` 开头）、`?rec=none`（战绩：没有存档，另有 old、err、new、one）、`?svleft=1`（Fika 端还没有存档，主端有没在用的）、`?remote=1`（上次连的是别的电脑上的服务端）、`?names=1`（接入了演示用的 AI，看命名和整理目录，另有 noai、nmweb、nmbad、nmmiss、locked、tdtwice）、`?srv=1`（这台电脑只当服务器，另有 lite、off）、`?guest=1`（自己玩又开服，有朋友连着）、`?far=1`（连别的电脑上的服务端，也可以写地址）、`?pages=none`（没有带网页的模组，另有 many）、`?pagewait=1`（服务端启动后一直没就绪，直到把 `ROLE.web` 设成 `true`）、`?empty=1`（还没有设置目录）、`?svtwin=old`（两端各有一份，另有 new、fork、same、bad）、`?svoff=user`（自动同步关着，另有 undo、back、who）、`?svlack=1`（另一端缺模组）、`?plans=1`（已经存了模组方案，另有 planerr、swfail）、`?tok=1`（已填 GitHub 访问令牌，`tok=bad` 是失效）、`?ghfail=limit`（查不到联机组件的最新版本，另有 net）、`?fikaver=4.1.4`（Fika 端的 SPT 版本和主端不一样）、`?norcpt=1`（没有上报过）、`?deplost=1`（前置没装上，`deplost=net` 是下载失败，可以重试）。存档的后台自动同步平时不会自己动，要在控制台调 `__mock.tick()`，或者加 `svauto=1`、`?ai=1&locfresh=1`（接入了 AI，还没有汉化过）、`?ai=1&aiweb=1&locmore=1`（AI 能联网搜索，多两个自带中文的模组；其余参数见 `mock-loc.js` 开头）。`flow.js` 是「模组更新」「关联来源」、GitHub 下载、「SPT 版本与更新」「存档」「战绩」「AI 命名与整理目录」「服务器在另一台电脑上」和「模组汉化」的流程检查，用法和各流程对应的地址写在文件开头；`node scripts\ui-preview\run-flow.js` 用无头浏览器一次跑完全部流程，一两分钟，后面写名字开头只跑一部分，例如 `run-flow.js loc`。`steady.js` 检查尺寸稳定：把每个筛选、下拉框、页签挨个切一遍，列出跟着移动或变宽的控件；建议用 `/?many=40&tags=1&names=1` 打开，在 1700×950、1460×950、1120×720 三种窗口下各跑一次；`node scripts\ui-preview\run-steady.js` 用无头浏览器自动跑，窗口大小用环境变量 `SIZE` 指定，例如 `SIZE=1120x720`。`node scripts\ui-preview\layout.js` 检查排布：侧边和顶部两种导航、六种窗口大小，把每个页面打开一遍，列出挤出去、被切掉和叠在一起的内容，约半分钟；没有 Fika 端用 `Q=nofika=1`、只当服务器用 `Q=srv=1` 各再跑一次。`node scripts\ui-preview\smooth.js` 检查切换顺不顺：自己打开无头浏览器，把动画放慢逐帧截图，再停在第一帧和最后一帧和切换前后对照，列出中途变空的、跟着闪的、收尾闪回的和硬切的切换。默认按 175% 缩放，约一分钟；换窗口大小用环境变量 `SIZE=1143x715`，小窗口也要跑一次；新加切换时在文件开头的 `CASES` 里补一行。它还会检查「首次进入」：重新打开程序后第一次进每一页，后端快和慢（多等 0.5 秒）各一遍，列出从头长出来的选中条、一闪而过的加载提示、硬切和被推走的内容；只跑其中一部分时把名字写在后面，例如 `smooth.js 首次进入`。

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

另外 `src-tauri/Cargo.lock` 和 `package-lock.json` 里本项目的 `version` 也顺手改掉（构建或 `npm install` 时也会自动同步；2.10.0 之前 `package-lock.json` 一直停在 2.8.0）。同时更新 `README.md` 的下载链接、`docs/QuickStart-zh-CN.txt` 第一行的版本号、`packaging/portable/使用说明.txt` 里的版本号和「更新」段落，并写好更新说明（见下）。

**更新说明按三类写**：复制 `docs/changelog/TEMPLATE.md` 和 `docs/release-notes/TEMPLATE.md`，改名为 `vX.Y.Z.md`。前者写全，后者是 Release 页面的正文，只留重点。

| 分类 | 写什么 |
|---|---|
| 新增项 | 以前没有、现在能做的事 |
| 优化项 | 以前就有、现在更好用的地方 |
| 修复项 | 以前出错、现在正常的地方，写用户看到的现象 |

顺序不变，没有内容的分类整段删掉，不另起别的分类；没测过的内容写在最后的「还没有实测的部分」。提交和 PR 的标题也用「新增项：」「优化项：」「修复项：」开头，发版时照着归类。发版提交写「发布 vX.Y.Z：一句话说明」。

改完运行 `powershell -ExecutionPolicy Bypass -File scripts\check-version.ps1`，会列出漏改的地方，更新说明没按三类写也会报错。PR 检查和发布前也会运行它。本地发版前仅运行检查脚本与单元测试，**不需要也不要在本地打包**。

**2. 云端打包发布（GitHub Actions，唯一正式打包方式）**

正式发版一律在云端打包，不要在本地打包。

| 时机 | 云端做什么 | 工作流 |
|---|---|---|
| PR 有新提交 | 自动检查：版本号、界面脚本语法、clippy 代码检查（有警告即失败）、Rust 单元测试。不打包 | `check.yml` |
| 合并或推送到 `main`，版本号是新的 | 测试 → 调用 `scripts/package-release.ps1` 打包 → 建立 `vX.Y.Z` 标签并发布 GitHub Release，上传 4 个文件 | `release.yml` |
| 合并或推送到 `main`，版本号没变 | 看到对应标签已经存在，直接跳过，不编译 | `release.yml` |

云端 `release.yml` 会在 GitHub Release 上传以下 4 个文件：

| 文件 | 说明 |
|---|---|
| `SPTModManager-X.Y.Z-windows-x64-setup.exe` | 安装版（NSIS） |
| `SPTModManager-X.Y.Z-windows-x64-portable.zip` | 便携版：顶层文件夹 `SPT模组管理器-X.Y.Z-便携版/`，含 `packaging\portable\` 的内容、`data\` 下的空目录 `forge-cache`、`library`、`manifests`、`temp`，以及改名为 `SPT模组管理器.exe` 的主程序 |
| `SHA256SUMS.txt` | 上面两个文件的 SHA-256 |
| `QuickStart-zh-CN.txt` | 中文快速入门 |

> 便携版 ZIP 用 `ZipArchive.CreateEntry` 逐项写入，条目名统一用 `/`，并保留空目录。不要改用 `Compress-Archive` 或 `[IO.Compression.ZipFile]::CreateFromDirectory`：它们在 Windows PowerShell 5.1（.NET Framework）上会写出反斜杠路径，部分解压工具会解成一层扁平文件。

`scripts/package-release.ps1` 主要供云端工作流调用，仅在排错构建问题时才手动在本地运行（已经构建过、只想重新组装时可加 `-SkipBuild`，设置了 `CARGO_TARGET_DIR` 时从该目录取构建产物）。

Dependabot（`.github/dependabot.yml`）每月检查一次 Rust、npm 和 GitHub Actions 依赖，有新版本时自动开 PR；小版本和补丁合成一个 PR，大版本单独开。这些 PR 不改版本号，合并后不会发布，跟着下一次发版带给用户。

所以每个版本只编译一次。**合并带新版本号的 PR 就会自动公开发布**，不需要也不要手动推送标签（标签已存在时会被当成已经发布过）。发布失败时，修好后重新运行失败的任务，或再合并一个 PR，都会继续发布同一个版本。

Release 标题和正文取自 `docs/release-notes/vX.Y.Z.md`（第一行 `# 标题`，其余为正文）；该文件不存在时用 `docs/changelog/vX.Y.Z.md`。

需要在发布前核对安装包时，可在 Actions 页手动运行「打包发布」：只测试和打包，产物作为 Actions Artifact，不发布。

云端构建时会删除 `.cargo\config.toml`，直连 crates.io 官方源。

**3. 拉回云端 Release 文件到本地（发版必做）**

```powershell
powershell -ExecutionPolicy Bypass -File scripts\pull-release.ps1
```

云端 `release.yml` 发布完成后，必须运行该脚本将云端发布的全部附件拉取到本地 `dist\`。在 `main` 分支上会先更新代码，再用 GitHub CLI 下载当前版本的 Release 附件到 `dist\`，自动核对 SHA-256 后解压/更新便携版文件夹。便携版文件夹已经存在时只替换程序，不动其中的 `data`。云端还没发布完时会直接提示，稍后再运行即可；`-Tag vX.Y.Z` 可以指定版本。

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
| `scripts/smoke-flows.js` | 检查初始无预设压缩包目录、失效路径自动回退、配置、模组扫描、压缩包分析安装、启停和卸载。先运行 `scripts\make-fixtures.ps1`，脚本会自动在测试目录内创建临时压缩包目录并复制夹具 |
| `scripts/verify-2.9.0.js` | 在 `.work\verify-2.9.0\env` 生成两个游戏目录和 10 个模组压缩包，检查服务端模组名称解析、压缩包批量操作栏与布局、Forge 缩略图代理和控制台错误，截图留在 `.work\verify-2.9.0` |
| `scripts/capture-screenshots.js` | 先运行 `make-demo-env.ps1` 重建 `.work\demo`，再截 README 引用的 8 张 `docs/images/ui-*.png`（1460×950，2 倍像素，浅色主题，关闭动画）。`SPT_MM_SHOT_DIR` 可以改输出目录，试跑时避免覆盖文档配图 |

这些脚本都通过 `scripts/cdp.js` 连接，只连地址是 `tauri.localhost` 的页面。`smoke-flows.js`、`verify-2.9.0.js` 和 `capture-screenshots.js` 会改配置，所以先读取应用的数据目录：是默认的 `%APPDATA%\com.sptmodmanager.desktop` 或 exe 旁的 `data\` 时直接退出。它们把应用配置指向合成数据，结束时恢复原配置。9222 端口被占用（例如开了远程调试的 Chrome）时，启动应用时换一个端口，并用 `SPT_MM_CDP_PORT` 告诉脚本。

`scripts/smoke-updates.js` 不用先启动应用：它会自己建好临时目录、启动调试版程序，走一遍关联、更新、装前置、更新 SPT（检查、换成补丁、退回，发布包是临时做的）、自动更新和 GitHub 来源，再核对磁盘上的文件，不联网也不碰真实的游戏目录；用法写在文件开头。`smoke-ai.js`（AI 对话、翻译）和 `smoke-names.js`（命名、整理目录）也是这样，AI 服务换成本机的假接口。`scripts/smoke-role.js` 用同样的办法检查「服务器在另一台电脑上」：测试连接的每种结果、共享文件夹、换用途后磁盘上的记录，以及 4.0、4.1 两种服务端下的模组网页。`scripts/smoke-loc.js` 用同样的办法走一遍模组汉化、查找现成的中文和按模组导入。

## 版本历史

| 版本 | 日期 | 要点 |
|---|---|---|
| [v2.28.1](changelog/v2.28.1.md) | 2027-01-01 | 紧急修复：压缩包目录失效时，选择文件夹的窗口打不开上级目录；不再预设压缩包目录，没设置或失效时写明原因，下载、安装和更新前先让用户选 |
| [v2.28.0](changelog/v2.28.0.md) | 2027-01-01 | 模组可以多选批量操作，新增「方案」一次换一套开关；SPT 核心文件受保护，被替换时备份并可恢复原版；可填 GitHub 访问令牌；日志可搜索、可看以前的；AI 助手能更新模组和 SPT；修复前置全部被标成版本冲突、联机页装的 Fika 和 SPT 对不上、Fika 官方安装器取不到 |
| [v2.27.0](changelog/v2.27.0.md) | 2026-12-31 | 导航新增「版本」页，已装好的 SPT 可直接更新（补丁原地更新并自动备份可退回，大版本在旁另装可切回，SPT、存档、模组三步分开处理）；启动页新增「模组网页」一键打开模组自带设置网页；修复汉化、AI 命名与换替代模组弹窗列表无法独立滚动 |
| [v2.26.0](changelog/v2.26.0.md) | 2026-12-25 | 模组汉化：认出自带中文、查找和导入现成的汉化、AI 翻译 F12 设置界面；存档在主端和 Fika 端自动同步，新增删除和回收站；只当服务器、连别的电脑上的服务端；AI 命名与整理压缩包目录 |
| [v2.25.0](changelog/v2.25.0.md) | 2026-12-23 | 启动页显示战绩和对局详情；存档页分清正在用的、没在用的和 Headless 的存档；换导航位置改成滑动；修复顶部导航下存档列表错位、第一次进入页面时闪动 |
| [v2.24.1](changelog/v2.24.1.md) | 2026-12-23 | 修复切换界面时旧画面闪回一帧、文字粗细跳变；进入页面时选中条直接就位 |
| [v2.24.0](changelog/v2.24.0.md) | 2026-12-23 | 升级 SPT 前检查模组和存档；新增「存档」页，可以检查、修复存档并从旧版带过来；切换改为交叉淡化；压缩包目录在「模组 → 压缩包」里更改 |
| [v2.23.0](changelog/v2.23.0.md) | 2026-12-22 | 关联来源的搜索结果可以在浏览器打开 Forge 页面；更新模组前先检查会覆盖的其他模组文件，自动更新遇到冲突不安装；界面尺寸稳定，切换时不移位、不闪空 |
| [v2.22.0](changelog/v2.22.0.md) | 2026-12-22 | 模组更新检查与自动更新（Forge 或 GitHub 来源）；安装前列出会覆盖的其他模组文件；设置页恢复档案备份；标签与分类、模组说明翻译、AI 助手（默认关闭） |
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
