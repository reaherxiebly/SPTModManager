# 功能开发流程

每个用户能看到的功能都按同一个五步顺序做（纯 Stitch 驱动，前后端协同）：

```
前后端协同契约与防覆盖检查
        ↓
确认 Stitch 画布里有原型 ──没有或需调整──> 先改 Stitch 原型（含多状态与交互）→ 渲染核验与预览
        │有                                                │
        └──────────────────────<───────────────────────────┘
        ↓
   据此协同修改后端（src-tauri/）与前端（public/） → 全量验证（含实机冒烟）
        ↓
   回同步最终设计结果至 Stitch（画板 / DESIGN.md / ARCH.md）并更新文档与对照表
```

- **唯一设计源**：Stitch 项目 [SPT 模组管理器](https://stitch.google.com/projects/15701802658604385906)（Project ID：`15701802658604385906`，可通过环境变量 `STITCH_PROJECT_ID` 覆盖）。
- **AI 协作工作流**：仓库自带根目录规则 `AGENTS.md` 与技能 `.agents/skills/feature-workflow/SKILL.md`（Antigravity），同时 `.claude/skills/feature-workflow/SKILL.md`（Claude Code）已同步为同一套纯 Stitch 驱动五步流程，新增或修改界面功能时都会自动遵循。

## 关卡

开始写代码前先跑：

```bash
node scripts/check-design.js "模组更新"
```

它检查下面的对照表里有没有这个功能，并通过 Stitch CLI 核验对应的画板文件、画布节点以及 `DESIGN.md` 是否已存在于 Stitch 项目 `15701802658604385906` 中。未通过就先去更新 Stitch 原型。

- 修改 Stitch 画板前，先用 `canvas_list`、`comment_list_threads` 和 `stitch find files` 检查最新 `etag`、手工修改与未解决评论，不要直接覆盖。
- 不带功能名时检查整张表：画板、界面文件与后端命令登记。GitHub CI 上没有登录 Stitch CLI，会自动跳过云端画板核验，但仍严格检查表格格式、`public/` 文件与 `src-tauri/src/lib.rs` 命令注册；本地也可加 `--offline`（或环境变量 `STITCH_OFFLINE=1`）只做本地检查。

只修 bug、不改变界面样子和操作方式的改动，不需要走这个流程。

## 切换和动效

做原型和改界面时都要满足，缺一条就不算做完：

1. **不生硬**：换页面、页签、筛选、详情，以及读取完成时，旧内容淡出的同时新内容淡入，不硬切。
2. **不闪**：途中不能先变空，前后都有的内容不能变；第一帧和最后一帧要和切换前后完全一样，旧画面不能闪回，文字粗细不能变。
3. **不跳位**：没被操作的控件不移动、不变宽。
4. **两种导航都对**：侧边和顶部导航、大小窗口下，内容不挤出去、不被切掉、不叠在一起。
5. **不挡手**：点下去马上有反应，过渡没放完也能接着点；打字搜索不加过渡。

规则和写法见 [DEVELOPMENT.md](DEVELOPMENT.md)「动效」「尺寸稳定」。改完跑 `node scripts/ui-preview/smooth.js`（1、2、5）、`node scripts/ui-preview/steady.js`（3）和 `node scripts/ui-preview/layout.js`（4）。

## 功能与画板对照表

状态只有两种：「原型」表示 Stitch 画布上已有、代码还没做完；「已实现」表示界面和后端都已完成。「画板」列填写 Stitch 画板 slug（对应 `screens/<slug>/index.html`），「后端命令」是 `src-tauri/src/lib.rs` 里注册的名字，只列主要的。

| 功能 | 画板 | 界面 | 后端命令 | 状态 |
|---|---|---|---|---|
| 启动 | v2-launch、v2-top-nav、v2-launching-dark | launch.js | launch、procs、procs_control、server_ready_state | 已实现 |
| 模组网页 | v2-launch、v2-srv-launch | pages.js、launch.js | mod_pages、open_external | 已实现 |
| 已安装模组 | v2-mods | mods.js、data.js | list_mods、toggle_mod、uninstall_mod、sync_mod、copy_mod_to_project | 已实现 |
| 核心组件保护与替换 | v2-mods、v2-mods-tags | mods.js、tags.js、data.js | list_mods、install_archives、uninstall_mod、restore_core_file | 已实现 |
| 模组分类与标签 | v2-mods-tags、v2-mods | tags.js、mods.js | mod_tags、mod_tags_apply | 已实现 |
| 压缩包 | v2-mods-archives | mods.js | save_app_config、browse_directory、list_archives、analyze_archive、install_archives、upload_archive、install_upload | 已实现 |
| 安装记录 | v2-mods-history | mods.js | list_mods | 已实现 |
| 兼容性检查 | v2-mods | mods.js | forge_compat | 已实现 |
| 模组库 | v2-library | library.js | forge_browse、forge_mod、forge_dependencies、forge_download、forge_install | 已实现 |
| AI 助手 | v2-ai、v2-settings | ai.js、ai-chat.js、ai-tools.js | ai_config、ai_save、ai_provider_save、ai_chat、ai_chats、ai_logs | 已实现 |
| AI 命名与整理目录 | v2-mods-archives、v2-mods、v2-ai | names.js、mods.js、ai-tools.js | rename_archives、mod_tags_apply、tidy_scan、tidy_plan、tidy_apply、tidy_undo、github_about、ai_chat | 已实现 |
| 下载任务 | v2-library | core.js | download_tasks、download_cancel、download_dismiss | 已实现 |
| 汉化 | v2-loc | loc.js | localization_preview、localization_apply、community_preview、community_apply | 已实现 |
| 模组汉化 | v2-loc、v2-ai | loc.js、ai-tools.js、mods.js | mod_loc_list、mod_loc_content、mod_loc_save、mod_loc_install、mod_loc_toggle、mod_loc_remove、community_restore | 已实现 |
| 查找和导入现成汉化 | v2-loc、v2-ai | loc-find.js、loc.js、ai-tools.js | mod_loc_find、mod_loc_find_stop、mod_loc_read、mod_loc_import、mod_loc_patch_toggle、mod_loc_patch_remove、community_redo | 已实现 |
| 联机 | v2-fika | env.js | prep_catalog、prep_install_item、create_instance_job、headless_issues | 已实现 |
| 安装 SPT | v2-setup | env.js | spt_releases、spt_auto_install、spt_prepare、spt_install、prep_runtimes | 已实现 |
| 设置 | v2-settings | env.js | save_app_config、browse_directory、network_test、prefs_snapshot | 已实现 |
| 日志与上报 | v2-launching-dark、v2-settings | core.js、env.js | append_client_log、diagnostics_scan、diagnostics_upload、diagnostics_export | 已实现 |
| 外壳与规范 | v2-design-kit、v2-top-nav、v2-interactive-proto | index.html、app.css、core.js | app_state | 已实现 |
| 模组更新 | v2-mods、v2-library | updates.js、mods.js、env.js | mod_updates、mod_update_needs、mod_update、set_mod_auto_update | 已实现 |
| 关联 Forge | v2-mods、v2-mods-archives | updates.js、mods.js | link_mod、unlink_mod、suggest_mod_links、forge_search、forge_link_archive | 已实现 |
| GitHub 来源 | v2-mods、v2-mods-archives | github.js、updates.js、mods.js | github_project、github_download、mod_updates、mod_update、link_mod | 已实现 |
| SPT 版本与更新 | v2-ver、v2-ver-upgrade、v2-setup | version.js、upgrade.js、launch.js、env.js | spt_overview、spt_update_check、spt_update_apply、spt_update_cancel、spt_update_undo、spt_update_drop、spt_switch、spt_find_installs、spt_upgrade_check、forge_browse、spt_releases | 已实现 |
| 存档 | v2-save、v2-ver-upgrade、v2-ai | saves.js、version.js、launch.js | saves、open_saves_dir、restore_profile_backup | 已实现 |
| 存档同步与删除 | v2-save、v2-fika、v2-launch | save-sync.js、saves.js、launch.js、env.js | saves | 已实现 |
| 战绩与对局 | v2-launch | record.js、launch.js | raid_records | 已实现 |
| 服务器在另一台电脑上 | v2-srv-launch、v2-fika、v2-launch | role.js、launch.js、env.js | set_role、inspect_server_folder、check_game_folder、remote_test、server_addresses、save_app_config、procs | 已实现 |
| 网页管理 | v2-web-login、v2-web-launch、v2-web-phone、v2-web-phone-mods、v2-settings | | | 原型 |
| 批量管理模组 | v2-mods | plans.js、mods.js、updates.js | toggle_mods、mod_update、uninstall_mod | 已实现 |
| 模组方案 | v2-mods | plans.js、mods.js | mod_plans、toggle_mods | 已实现 |
| 前置重试 | v2-library、v2-mods | plans.js、library.js、mods.js、updates.js | forge_dependencies、forge_install | 已实现 |
| 联机组件版本与安装位置 | v2-fika | env.js | prep_catalog、prep_install_item | 已实现 |
| GitHub 访问令牌 | v2-settings、v2-fika | env.js | github_token、app_state | 已实现 |
| 历史日志与上报记录 | v2-launching-dark、v2-settings | core.js、env.js | app_log_days、app_log_read、report_receipts、diagnostics_upload | 已实现 |
| AI 更新、关联与换方案 | v2-ai | ai-tools.js、ai-chat.js、ai.js、updates.js、version.js、plans.js、loc.js | mod_updates、mod_update、link_mod、set_mod_auto_update、spt_update_check、spt_update_apply、spt_update_undo、mod_plans、raid_records、prep_official_zh、community_apply | 已实现 |
| 存档检查明细 | v2-save | saves.js | saves | 已实现 |
