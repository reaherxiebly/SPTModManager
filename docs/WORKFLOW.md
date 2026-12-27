# 功能开发流程

每个用户能看到的功能都按同一个顺序做：

```
确认画布里有原型 ──没有──> 做原型 → 测试 → 更新画布
        │有                                   │
        └──────────────<──────────────────────┘
        ↓
   按原型改界面（public/） → 完善后端（src-tauri/） → 验证 → 更新文档和对照表
```

- 设计画布（仅维护者可见）：https://claude.ai/artifact/6qa39ReDkZiBxdaDMoagZo
- 原型源码在维护者电脑上、仓库主目录旁边的 `ModDesign`（`E:\Games\Mods\ModDesign`），不在这个仓库里；放在别处时用环境变量 `SPT_DESIGN_DIR` 指定。
- 用 Claude Code 开发时，仓库自带的技能 `.claude/skills/feature-workflow` 写着每一步的具体做法，会在加功能时自动用上。

## 关卡

开始写代码前先跑：

```bash
node scripts/check-design.js "模组更新"
```

它检查下面的对照表里有没有这个功能、对应的场景是否存在、所在的画板是否已经更新到画布。没通过就先回去做原型。

所有画板共用一份原型源码，别人正在改任何一处，这一关都会拦下来。这时不要重新生成或覆盖，等对方更新到画布后再开工。

不带功能名时检查整张表：场景和界面文件都在，后端命令都已注册；本地有还没更新到画布的改动时只提示，不算失败。PR 检查里也会跑一遍；CI 上没有原型源码，会跳过和画板文件有关的部分。

只修 bug、不改变界面样子和操作方式的改动，不需要走这个流程。

## 切换和动效

做原型和改界面时都要满足，缺一条就不算做完：

1. **不生硬**：换页面、页签、筛选、详情，以及读取完成时，旧内容淡出的同时新内容淡入，不硬切。
2. **不闪**：途中不能先变空，前后都有的内容不能变；第一帧和最后一帧要和切换前后完全一样，旧画面不能闪回，文字粗细不能变。
3. **不跳位**：没被操作的控件不移动、不变宽。
4. **两种导航都对**：侧边和顶部导航、大小窗口下，内容不挤出去、不被切掉、不叠在一起。
5. **不挡手**：点下去马上有反应，过渡没放完也能接着点；打字搜索不加过渡。

规则和写法见 [DEVELOPMENT.md](DEVELOPMENT.md)「动效」「尺寸稳定」。改完跑 `node scripts/ui-preview/smooth.js`（1、2、5）、`scripts/ui-preview/steady.js`（3）和 `node scripts/ui-preview/layout.js`（4）。

## 功能与画板对照表

画布上的优化版按区域分成 14 张画板，每张画板在画布的「微调」（Tweaks）里用「场景」下拉框切换不同的状态。下表「场景」一列写的是状态名（原型里 `scenes.mjs` 的名字），不是画板名。

状态只有两种：「原型」表示画布上已有、代码还没做完；「已实现」表示界面和后端都已完成。「后端命令」是 `src-tauri/src/lib.rs` 里注册的名字，只列主要的。

| 功能 | 场景 | 界面 | 后端命令 | 状态 |
|---|---|---|---|---|
| 启动 | Next-Launch、Next-Launch-Top、Next-Launching、Next-Launch-Solo、Next-Launch-Failed、Next-Launch-Blocked | launch.js | launch、procs、procs_control、server_ready_state | 已实现 |
| 模组网页 | Next-Launch、Next-Launch-Pages、Next-Launch-Pages-Wait、Next-Launch-Pages-Many、Next-Launch-Pages-Far、Next-Launch-Pages-None、Next-Srv-Far-Run | pages.js、launch.js | mod_pages、open_external | 已实现 |
| 已安装模组 | Next-Mods、Next-Remove | mods.js、data.js | list_mods、toggle_mod、uninstall_mod、sync_mod、copy_mod_to_project | 已实现 |
| 压缩包 | Next-Archives、Next-Folder、Next-Drop、Next-Install | mods.js | save_app_config、browse_directory、list_archives、analyze_archive、install_archives、upload_archive、install_upload | 已实现 |
| 安装记录 | Next-History | mods.js | list_mods | 已实现 |
| 兼容性检查 | Next-Check | mods.js | forge_compat | 已实现 |
| 模组库 | Next-Library | library.js | forge_browse、forge_mod、forge_dependencies、forge_download、forge_install | 已实现 |
| AI 命名与整理目录 | Next-Name-Pick、Next-Name-Run、Next-Name-Arcs、Next-Name-Tidy、Next-Name-Err、Next-Name-Mods、Next-Name-Done、Next-Name-One、Next-Name-Manual、Next-Name-Drop、Next-Name-Fix、Next-Name-Chat | names.js、mods.js、ai-tools.js | rename_archives、mod_tags_apply、tidy_scan、tidy_plan、tidy_apply、tidy_undo、github_about、ai_chat | 已实现 |
| 下载任务 | Next-Downloads | core.js | download_tasks、download_cancel、download_dismiss | 已实现 |
| 汉化 | Next-Lang、Next-Lang-Json | loc.js | localization_preview、localization_apply、community_preview、community_apply | 已实现 |
| 模组汉化 | Next-Loc、Next-Loc-First、Next-Loc-Help、Next-Loc-Pick、Next-Loc-Run、Next-Loc-Done、Next-Loc-View、Next-Loc-Edit、Next-Loc-Need、Next-Loc-Batch、Next-Loc-Error、Next-Loc-Empty、Next-Loc-Headless、Next-Loc-History、Next-Loc-Chat | loc.js、ai-tools.js、mods.js | mod_loc_list、mod_loc_content、mod_loc_save、mod_loc_install、mod_loc_toggle、mod_loc_remove、community_restore | 已实现 |
| 查找和导入现成汉化 | Next-Loc-Own、Next-Loc-Part、Next-Loc-Found、Next-Loc-Find-Pick、Next-Loc-Find-Run、Next-Loc-Find-Done、Next-Loc-Find-Err、Next-Loc-Find-NoAI、Next-Loc-Find-Chat、Next-Loc-Import、Next-Loc-Import-Text、Next-Loc-Import-Plug、Next-Loc-Import-Swap、Next-Loc-Import-Other、Next-Loc-Import-Bad、Next-Loc-Plugged | loc-find.js、loc.js、ai-tools.js | mod_loc_find、mod_loc_find_stop、mod_loc_read、mod_loc_import、mod_loc_patch_toggle、mod_loc_patch_remove、community_redo | 已实现 |
| 联机 | Next-Fika、Next-Fika-None、Next-Fika-Create、Next-Fika-Loading | env.js | prep_catalog、prep_install_item、create_instance_job、headless_issues | 已实现 |
| 安装 SPT | Next-Setup、Next-Setup-Manual、Next-Setup-Checking | env.js | spt_releases、spt_auto_install、spt_prepare、spt_install、prep_runtimes | 已实现 |
| 设置 | Next-Settings | env.js | save_app_config、browse_directory、network_test、prefs_snapshot | 已实现 |
| 日志与上报 | Next-Log、Next-Report、Next-Report-Failed、Next-Report-Done | core.js、env.js | append_client_log、diagnostics_scan、diagnostics_upload、diagnostics_export | 已实现 |
| 外壳与规范 | Next-Kit、Next-Top | index.html、app.css、core.js | app_state | 已实现 |
| 模组更新 | Next-Updates、Next-Updating、Next-Detail-Update | updates.js、mods.js、env.js | mod_updates、mod_update_needs、mod_update、set_mod_auto_update | 已实现 |
| 关联 Forge | Next-Link、Next-Unlinked、Next-Install、Next-Archives | updates.js、mods.js | link_mod、unlink_mod、suggest_mod_links、forge_search、forge_link_archive | 已实现 |
| GitHub 来源 | Next-Link-GitHub、Next-GitHub-Get、Next-Updates-Confirm、Next-GitHub-None、Next-GitHub-Limit | github.js、updates.js、mods.js | github_project、github_download、mod_updates、mod_update、link_mod | 已实现 |
| SPT 版本与更新 | Next-Spt、Next-Spt-Notes、Next-Spt-Last、Next-Spt-Fix、Next-Spt-Fix-Live、Next-Spt-Fix-Run、Next-Spt-Fix-Err、Next-Spt-Fix-Done、Next-Spt-Back、Next-Spt-Busy、Next-Spt-Big、Next-Spt-Big-Run、Next-Spt-Alt、Next-Spt-Plan、Next-Spt-Saves、Next-Spt-Left、Next-Spt-Late、Next-Spt-Setup | version.js、upgrade.js、launch.js、env.js | spt_overview、spt_update_check、spt_update_apply、spt_update_cancel、spt_update_undo、spt_update_drop、spt_switch、spt_find_installs、spt_upgrade_check、forge_browse、spt_releases | 已实现 |
| 存档 | Next-Save、Next-Save-Others、Next-Save-Bot、Next-Save-Remote、Next-Save-Unused、Next-Save-Fix-Needed、Next-Save-Fix、Next-Save-Fixing、Next-Save-Fixed、Next-Save-New、Next-Save-Bring、Next-Save-Error、Next-Save-None、Next-Save-Top、Next-Save-AI | saves.js、version.js、launch.js | saves、open_saves_dir、restore_profile_backup | 已实现 |
| 存档同步与删除 | Next-Save、Next-Save-Auto、Next-Save-Auto-Off、Next-Save-Sync、Next-Save-Syncing、Next-Save-Fork、Next-Save-Pick、Next-Save-Lack、Next-Save-Same、Next-Save-Back、Next-Save-Solo、Next-Fika-Off、Next-Fika-Off-Live、Next-Launch-Sync、Next-Save-Delete、Next-Save-Bin | save-sync.js、saves.js、launch.js、env.js | saves | 已实现 |
| 战绩与对局 | Next-Launch、Next-Record、Next-Record-Loss、Next-Record-Missing、Next-Record-New、Next-Record-None、Next-Record-Unused、Next-Record-Old、Next-Record-Error | record.js、launch.js | raid_records | 已实现 |
| 服务器在另一台电脑上 | Next-Srv-Pick、Next-Srv-Launch、Next-Srv-Run、Next-Srv-Plain、Next-Srv-Mods、Next-Srv-Fika、Next-Srv-Share、Next-Srv-Tip、Next-Srv-Far、Next-Srv-Far-Run、Next-Srv-Far-Down、Next-Srv-Host、Next-Srv-Host-Play、Next-Srv-Host-Left、Next-Srv-Host-Stop | role.js、launch.js、env.js | set_role、inspect_server_folder、check_game_folder、remote_test、server_addresses、save_app_config、procs | 已实现 |
| 网页管理 | Next-Web-Off、Next-Web-Set、Next-Web-Used、Next-Web-On、Next-Web-Login、Next-Web-Wrong、Next-Web-Lock、Next-Web-Launch、Next-Web-Stop、Next-Web-Upload、Next-Web-Upload-Err、Next-Web-Folder、Next-Web-Lost、Next-Web-Expired、Next-Web-Phone、Next-Web-Phone-Mods | | | 原型 |
