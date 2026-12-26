---
name: feature-workflow
description: 给 SPT 模组管理器新增或修改用户能看到的功能时必须先走的流程：先确认设计画布（Artifact）里已有这个功能的原型，没有就先做原型，再按原型改 public/ 前端并完善 src-tauri/ 后端。凡是要加功能、加页面、加弹窗、改界面布局或交互，都先读这个。只修 bug、不改界面样子和操作方式的改动不用走。
---

# 功能开发流程：先原型，再前端，再后端

给用户看的内容全部用中文，不用 emoji。总说明和「功能与画板对照表」在 `docs/WORKFLOW.md`。

## 0. 开工前的关卡（每次都做，不能跳过）

1. 跑 `node scripts/check-design.js "<功能名>"`。通过说明画布里已有这个功能的场景、并且已经更新到画布，直接进第 2 步。
2. 没通过就先做第 1 步。**原型没有更新到画布之前，不改 `public/` 和 `src-tauri/`。**
3. 看画布有没有被手动改过：`get_artifact` 取当前版本，和 `published.json` 里的版本不同就 `list_files`，逐个比对 `project/` 下文件的 sha256。内容有不同就停下来告诉用户是哪几张画板，不要覆盖。
4. 看有没有别的会话或每日打磨任务（`spt-frontend-daily-polish`，每天 22 点左右）正在改同一份原型：看 `D/design` 下文件的修改时间、`CHANGELOG.md` 顶部和 `claude/daily-polish-*` 分支。检查脚本说「在本地改过」而你没有动过，就是别人正在改：不要重新生成、不要覆盖，等它更新到画布后再开工。

画布：https://claude.ai/artifact/6qa39ReDkZiBxdaDMoagZo ，slug `2f45c107-e47a-435d-860e-2704a35d5ff2`。
原型源码在 `E:/Games/Mods/ModDesign`（仓库主目录旁边，下称 D，可用环境变量 `SPT_DESIGN_DIR` 指到别处）。命令、模板语法、更新画布的步骤都在 `D/README.md`，动手前完整读一遍。

## 1. 原型

1. 把 `D/design/src2` 备份到本次会话的临时目录。
2. 只改 `D/design/src2` 里的源码。画布上的 `Next-*` 画板是同一个原型，按区域分成 14 张，每张在画布的「微调」（Tweaks）里用「场景」下拉框切换状态。新功能要在 `scenes.mjs` 里加自己的场景（按名字自动归到对应区域的画板，不要一个状态开一张画板），至少包括：主要状态、进行中的状态、需要用户确认的状态。
3. 原型要能真的操作，不是静态图；失败、空、处理中、没有 Fika 端这几种情况都要能看到。
   换内容的地方（页签、筛选、详情、读取完成）用 `soft()` 交叉淡化，不要先清空再淡入。
4. 在 `D/cap/flows.mjs` 里给新交互补测试，然后按 README 把全部检查跑一遍：flows 0 失败，audit「没有发现问题」，1460×950 和 1120×720 都没有溢出，画板里换场景 0 处不一致（`boards.mjs`）。看截图确认。
5. 更新到画布，写回 `published.json`，在 `D/CHANGELOG.md` 顶部记一条。对用户说「更新了画布」，不说「发布」。
6. 在 `docs/WORKFLOW.md` 的对照表里加一行，状态写「原型」，再跑一次第 0 步的检查。

## 2. 前端

- 按对应的场景实现到 `public/`，文案、布局、操作顺序以原型为准，写法以真实前端为准（`R.页面名`、`morph()`、`on()`、`openDlg()`、`ask()`，见 `docs/DEVELOPMENT.md`「设计要点」）。不照抄原型的模板语法和演示数据。
- 做的时候发现画板有问题：先改原型并更新画布，再改前端，不要让两边各走各的。
- 原有功能一个都不能少，改完对照 `docs/FEATURES.md`。
- 切换要顺，也不能闪，两条都要满足：
  - 顺：换内容之前调 `soft(种类, 方向)`，会换内容的区域写 `data-blend`。直接 `rerender()` 是硬切；给已有内容加从全透明开始的动画会空一拍。打字搜索例外，结果立刻出来。
  - 不闪、不跳位：控件按最长的文字留宽度，重新读取时沿用上一次的结果。
  - 具体规则见 `docs/DEVELOPMENT.md`「动效」和「尺寸稳定」。

## 3. 后端

- 业务判断放在 `src-tauri/`，前端只负责展示和确认。新命令要在 `lib.rs` 的 `generate_handler!` 和 `public/api.js` 里各注册一次。
- 判断类的逻辑写成纯函数并补单元测试。
- 必须照顾：没有 Fika / Headless 的用户；目录是硬链接、交接点（junction）或符号链接；断网；程序正在运行时不能改模组。
- 凡是会改动游戏目录的操作都走现有的安装事务（`install_tx.rs`），失败能还原。

## 4. 验证

```bash
node scripts/check-ui.js
node scripts/check-design.js
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo clippy --manifest-path src-tauri/Cargo.toml --lib --tests -- -D warnings
```

再用界面预览（`scripts/ui-preview/`，端口 5178，用法见 `docs/DEVELOPMENT.md`「界面预览」）在浏览器里把流程走一遍：浅色、深色、1120×720、没有 Fika 端，控制台没有报错，并和画板对照。

- 加了筛选、下拉框、页签或会变字的按钮时，跑一遍 `scripts/ui-preview/steady.js`，不能有「!!」。规则见 `docs/DEVELOPMENT.md`「尺寸稳定」。
- 加了或改了任何会换内容的操作时，在 `scripts/ui-preview/smooth.js` 的 `CASES` 里补一行，再跑 `node scripts/ui-preview/smooth.js`，不能有「!!」。它和 `steady.js` 一起跑：一个保证不生硬，一个保证不跳位。只看途中的截图会漏掉一闪而过的问题，要看它报的「首帧」「末帧」；报出差异时先查原因，不要放宽标准。
- 新功能的演示数据加到 `scripts/ui-preview/`，流程检查加到 `flow.js`，以后改到同一块时可以直接重跑。
- 流程检查里要等状态出现（`w(() => …)`），不要用固定的短延时；一闪而过的状态，把演示数据里的耗时调长再检查。
- 预览的后端是模拟的，不检查参数类型和真实返回值，**预览通过不等于功能可用**。改了前后端之间的接口，必须再在真实程序里跑一遍：`npm run build:debug -- --no-bundle`，然后 `node scripts/smoke-updates.js`（关联与更新）。新功能照着它补一段，用临时目录和本机假接口，不碰用户的游戏目录。管理器同时只能开一个，运行前先确认用户没有开着它。
- `.claude/launch.json` 不进仓库。新工作树里没有时自己建一份：名称 `ui-preview`，命令 `node scripts/ui-preview/server.js`，端口 5178。

## 5. 收尾

- 更新 `docs/FEATURES.md`、`docs/DEVELOPMENT.md`，把对照表里这一行的状态改成「已实现」并填上界面文件和后端命令。
- 不改版本号：版本号变了，合并到 main 会自动公开发布，要用户同意。
- 提交、推送、开 PR 前先问用户。
- 提交和 PR 的标题用「新增项：」「优化项：」「修复项：」开头，PR 正文按 `.github/pull_request_template.md` 分这三类写。
- 发新版本时，更新说明只用这三类，顺序不变：复制 `docs/changelog/TEMPLATE.md` 和 `docs/release-notes/TEMPLATE.md` 来写，再跑 `scripts/check-version.ps1`，没按三类写会报错。细节见 `docs/DEVELOPMENT.md`「打包发布」。
