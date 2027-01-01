//! SPT 模组管理器 —— Tauri 桌面版入口。
//! 纯 Rust 后端，不依赖 Node.js；前端位于 ../public 并由 Tauri 打包。

// 迁移自 Node 实现的辅助函数保留完整语义，部分暂未被命令层调用。
#![allow(dead_code)]

mod ai;
mod applog;
mod archive;
mod commands;
mod community_loc;
mod compat;
mod config;
mod conflicts;
mod core_replace;
mod detect;
mod diagnostics;
mod discover;
mod download;
mod error;
mod forge;
mod forge_ops;
mod gh_token;
mod github;
mod headless;
mod install_tx;
mod instances;
mod installer;
mod jobs;
mod library;
mod links;
mod localization;
mod mod_loc;
mod mod_meta;
mod mod_pages;
mod modlist;
mod mods;
mod monitor;
mod paths;
mod plans;
mod prefs;
mod prep;
mod procs;
mod profile_backup;
mod receipts;
mod records;
mod rename;
mod remote;
mod role;
mod save_bin;
mod save_owner;
mod save_sync;
mod save_versions;
mod savefile;
mod saves;
mod server_probe;
mod source;
mod spt_update;
mod spt_upgrade;
mod state;
mod tidy;
mod updates;
mod upgrade;
mod util;

use tauri::Manager;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let app_dir = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|p| p.to_path_buf()))
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
            let fallback = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| app_dir.join("data"));
            let data_dir = paths::resolve_data_dir(&app_dir, &fallback);
            let portable = app_dir.join("data").is_dir();
            let paths = paths::Paths::new(app_dir, data_dir);
            applog::init(paths.log_root.clone());
            applog::install_panic_hook(paths.log_root.clone());
            applog::info(
                "app",
                format!(
                    "启动 SPT 模组管理器 v{} (便携模式={})",
                    util::APP_VERSION,
                    portable
                ),
            );
            let state = state::AppState::new(paths.clone());
            let monitor = state.monitor.clone();
            let net = state.net.clone();
            let recovery = state.recovery.clone();
            let records = state.records.clone();
            let paths_for_setup = paths.clone();
            app.manage(state);

            tauri::async_runtime::spawn(async move {
                let config = config::load_config(&paths_for_setup).await;
                net.apply(download::settings_from_config(&config));
                paths_for_setup.ensure().await;
                // 先恢复上次中途退出的安装，再做其他事
                recovery.run(&paths_for_setup).await;
                paths_for_setup.cleanup_temp().await;
                monitor.load_state(&paths_for_setup).await;
                monitor::start_monitor(paths_for_setup, monitor, records);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_state,
            commands::save_app_config,
            commands::prefs_snapshot,
            commands::browse_directory,
            commands::list_mods,
            commands::export_mod_list,
            commands::profile_backups,
            commands::restore_profile_backup,
            commands::open_profile_backup_dir,
            commands::saves,
            commands::open_saves_dir,
            commands::set_manifest_compat,
            commands::toggle_mod,
            commands::toggle_mods,
            commands::mod_plans,
            commands::github_token,
            commands::uninstall_mod,
            commands::restore_core_file,
            commands::batch_uninstall,
            commands::sync_mod,
            commands::copy_mod_to_project,
            commands::list_archives,
            commands::delete_archive,
            commands::rename_archives,
            commands::tidy_scan,
            commands::tidy_plan,
            commands::tidy_apply,
            commands::tidy_undo,
            commands::github_about,
            commands::archives_status,
            commands::analyze_archive,
            commands::install_archives,
            commands::upload_archive,
            commands::cancel_upload,
            commands::install_upload,
            commands::forge_browse,
            commands::forge_local,
            commands::forge_categories,
            commands::forge_spt_versions,
            commands::forge_latest,
            commands::forge_mod,
            commands::forge_dependencies,
            commands::forge_download,
            commands::forge_link_archive,
            commands::forge_compat,
            commands::forge_icon,
            commands::forge_install,
            commands::forge_search,
            commands::github_project,
            commands::github_download,
            commands::mod_updates,
            commands::spt_upgrade_check,
            commands::mod_update_needs,
            commands::mod_update,
            commands::link_mod,
            commands::unlink_mod,
            commands::set_mod_auto_update,
            commands::suggest_mod_links,
            commands::download_tasks,
            commands::download_cancel,
            commands::download_dismiss,
            commands::network_test,
            commands::spt_releases,
            commands::spt_download,
            commands::spt_prepare,
            commands::spt_install,
            commands::spt_discard,
            commands::spt_auto_install,
            commands::spt_overview,
            commands::spt_update_check,
            commands::spt_update_apply,
            commands::spt_update_cancel,
            commands::spt_update_undo,
            commands::spt_update_drop,
            commands::spt_switch,
            commands::spt_find_installs,
            commands::prep_runtimes,
            commands::prep_install_runtime,
            commands::prep_catalog,
            commands::prep_install_item,
            commands::prep_official_zh,
            commands::prep_download_url,
            commands::localization_files,
            commands::localization_history,
            commands::localization_preview,
            commands::localization_apply,
            commands::localization_restore,
            commands::community_folders,
            commands::community_history,
            commands::community_preview,
            commands::community_apply,
            commands::community_restore,
            commands::mod_loc_list,
            commands::mod_loc_content,
            commands::mod_loc_save,
            commands::mod_loc_install,
            commands::mod_loc_toggle,
            commands::mod_loc_remove,
            commands::mod_loc_find,
            commands::mod_loc_find_stop,
            commands::mod_loc_read,
            commands::mod_loc_import,
            commands::mod_loc_patch_toggle,
            commands::mod_loc_patch_remove,
            commands::community_redo,
            commands::create_instance_job,
            commands::job_state,
            commands::procs,
            commands::procs_control,
            commands::raid_records,
            commands::server_ready_state,
            commands::headless_issues,
            commands::disable_headless_issues,
            commands::launch,
            commands::pick_archive,
            commands::pick_folder,
            commands::open_external,
            commands::remote_test,
            commands::server_addresses,
            commands::mod_pages,
            commands::check_game_folder,
            commands::inspect_server_folder,
            commands::set_role,
            commands::ping_server,
            commands::app_paths,
            commands::append_client_log,
            commands::open_log_dir,
            commands::app_log_days,
            commands::app_log_read,
            commands::report_receipts,
            commands::diagnostics_scan,
            commands::diagnostics_pick_files,
            commands::diagnostics_upload,
            commands::diagnostics_export,
            commands::mod_tags,
            commands::mod_tags_apply,
            commands::translations,
            commands::translation_text,
            commands::translations_save,
            commands::ai_config,
            commands::ai_save,
            commands::ai_provider_save,
            commands::ai_provider_delete,
            commands::ai_models,
            commands::ai_test,
            commands::ai_chat,
            commands::ai_cancel,
            commands::ai_chats,
            commands::ai_chat_load,
            commands::ai_chat_save,
            commands::ai_chat_delete,
            commands::ai_logs,
            commands::ai_log_read,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
