/*
 * Tauri 桥接层：把旧的 HTTP /api/* 调用映射为 Rust invoke 命令。
 * 后端已全部改为 Rust，不再有本地 HTTP 服务；本文件同时接管外链与拖拽。
 */
(function () {
  'use strict';
  const tauri = window.__TAURI__ || {};
  const invoke = tauri.core ? tauri.core.invoke : tauri.invoke;
  const events = tauri.event;

  function toError(payload) {
    const j = payload && typeof payload === 'object' ? payload : { error: String(payload == null ? '调用失败' : payload) };
    const err = new Error(j.error || '调用失败');
    if (j.topEntries) err.topEntries = j.topEntries;
    if (j.mismatches) err.mismatches = j.mismatches;
    if (j.status) err.status = j.status;
    return err;
  }

  const splitUrl = url => {
    const index = String(url).indexOf('?');
    return index < 0 ? { path: String(url), query: {} } : { path: String(url).slice(0, index), query: Object.fromEntries(new URLSearchParams(String(url).slice(index + 1))) };
  };
  const jsonBody = opts => {
    try { return opts && opts.body ? JSON.parse(opts.body) : {}; } catch { return {}; }
  };

  async function dispatch(url, opts) {
    opts = opts || {};
    const { path, query } = splitUrl(url);
    const body = jsonBody(opts);

    // 状态 / 配置
    if (path === '/api/state') return invoke('app_state');
    if (path === '/api/config') return invoke('save_app_config', { body });
    if (path === '/api/prefs/snapshot') return invoke('prefs_snapshot');
    if (path === '/api/browse') return invoke('browse_directory', { path: query.path || '', fallback: query.fallback === '1' });
    if (path === '/api/check-folder') return invoke('check_game_folder', { path: query.path || '' });
    if (path === '/api/role') return invoke('set_role', { body });
    if (path === '/api/role/inspect') return invoke('inspect_server_folder', { path: query.path || '' });
    if (path === '/api/far/test') return invoke('remote_test', { address: body.address || '' });
    if (path === '/api/server-addresses') return invoke('server_addresses');
    if (path === '/api/pick-archive') return invoke('pick_archive', { kind: body.kind || 'mod' });
    if (path === '/api/pick-folder') return invoke('pick_folder', { title: body.title || '选择文件夹' });
    if (path === '/api/app-paths') return invoke('app_paths');

    // 模组
    if (path === '/api/mods') return invoke('list_mods', { project: query.project || 'main' });
    if (path === '/api/mods/export') return invoke('export_mod_list', { project: body.project || 'main' });
    if (path === '/api/manifests/compat') return invoke('set_manifest_compat', { body });
    if (path === '/api/mods/toggle') return invoke('toggle_mod', { body });
    if (path === '/api/mods/toggle-many') return invoke('toggle_mods', { body });
    if (path === '/api/mods/plans') return invoke('mod_plans', { body });
    if (path === '/api/mods/uninstall') return invoke('uninstall_mod', { body });
    if (path === '/api/mods/restore-core') return invoke('restore_core_file', { body });
    if (path === '/api/mods/batch-uninstall') return invoke('batch_uninstall', { body });
    if (path === '/api/mods/sync') return invoke('sync_mod', { body });
    if (path === '/api/mods/copy') return invoke('copy_mod_to_project', { body });

    // 模组更新与关联
    if (path === '/api/updates') return invoke('mod_updates', { body });
    if (path === '/api/updates/needs') return invoke('mod_update_needs', { body });
    if (path === '/api/updates/install') return invoke('mod_update', { body });
    if (path === '/api/links') return invoke('link_mod', { body });
    if (path === '/api/links/remove') return invoke('unlink_mod', { body });
    if (path === '/api/links/auto') return invoke('set_mod_auto_update', { body });
    if (path === '/api/links/suggest') return invoke('suggest_mod_links', { body });

    // GitHub 项目
    if (path === '/api/github/token') return invoke('github_token', { body });
    if (path === '/api/github/project') return invoke('github_project', { url: query.url || '' });
    if (path === '/api/github/download') return invoke('github_download', { body });
    if (path === '/api/github/about') return invoke('github_about', { body });
    if (path === '/api/forge/search') return invoke('forge_search', { query: query.q || '' });

    // 压缩包
    if (path === '/api/archives') return invoke('list_archives');
    if (path === '/api/archives/delete') return invoke('delete_archive', { body });
    if (path === '/api/archives/rename') return invoke('rename_archives', { body });
    if (path === '/api/tidy/scan') return invoke('tidy_scan', { body });
    if (path === '/api/tidy/plan') return invoke('tidy_plan', { body });
    if (path === '/api/tidy/apply') return invoke('tidy_apply', { body });
    if (path === '/api/tidy/undo') return invoke('tidy_undo', { body });
    if (path === '/api/archives/status') return invoke('archives_status', { body });
    if (path === '/api/archives/analyze') return invoke('analyze_archive', { body });
    if (path === '/api/archives/install') return invoke('install_archives', { body });
    if (path === '/api/upload') return invoke('upload_archive', { path: opts.filePath || body.path || '' });
    if (path === '/api/install') return invoke('install_upload', { body });
    if (/^\/api\/upload\/[^/]+\/cancel$/.test(path)) return invoke('cancel_upload', { uploadId: path.split('/')[3] });

    // Forge 在线模组库
    if (path === '/api/forge/browse') return invoke('forge_browse', { query });
    if (path === '/api/forge/local') return invoke('forge_local');
    if (path === '/api/forge/categories') return invoke('forge_categories');
    if (path === '/api/forge/spt-versions') return invoke('forge_spt_versions');
    if (path === '/api/forge/latest') return invoke('forge_latest', { id: query.id || '' });
    if (path === '/api/forge/mod') return invoke('forge_mod', { id: query.id || '' });
    if (path === '/api/forge/dependencies') return invoke('forge_dependencies', { id: query.id || '', version: query.version || '', spt: query.spt || null });
    if (path === '/api/forge/download') return invoke('forge_download', { body });
    if (path === '/api/forge/link-archive') return invoke('forge_link_archive', { body });
    if (path === '/api/forge/compat-check') return invoke('forge_compat');
    if (path === '/api/forge/install') return invoke('forge_install', { body });

    // 标签与译文
    if (path === '/api/tags') return invoke('mod_tags');
    if (path === '/api/tags/apply') return invoke('mod_tags_apply', { body });
    if (path === '/api/translations') return invoke('translations');
    if (path === '/api/translations/text') return invoke('translation_text', { id: query.id || '' });
    if (path === '/api/translations/save') return invoke('translations_save', { body });

    // AI
    if (path === '/api/ai/config') return invoke('ai_config');
    if (path === '/api/ai/save') return invoke('ai_save', { body });
    if (path === '/api/ai/provider') return invoke('ai_provider_save', { body });
    if (path === '/api/ai/provider/delete') return invoke('ai_provider_delete', { id: body.id || '' });
    if (path === '/api/ai/models') return invoke('ai_models', { body });
    if (path === '/api/ai/test') return invoke('ai_test', { body });
    if (path === '/api/ai/cancel') return invoke('ai_cancel', { runId: body.runId || '' });
    if (path === '/api/ai/chats') return invoke('ai_chats');
    if (path === '/api/ai/chat') return invoke('ai_chat_load', { id: query.id || '' });
    if (path === '/api/ai/chat/save') return invoke('ai_chat_save', { body });
    if (path === '/api/ai/chat/delete') return invoke('ai_chat_delete', { id: body.id || '' });
    if (path === '/api/ai/logs') return invoke('ai_logs');
    if (path === '/api/ai/log') return invoke('ai_log_read', { id: query.id || '', lines: Number(query.lines) || 200, find: query.find || '' });

    // 下载任务 / 网络诊断
    if (path === '/api/downloads') return invoke('download_tasks');
    if (path === '/api/downloads/cancel') return invoke('download_cancel', { body });
    if (path === '/api/downloads/dismiss') return invoke('download_dismiss', { body });
    if (path === '/api/network/test') return invoke('network_test', { body });
    if (path === '/api/open-external') return invoke('open_external', { url: body.url || '' });

    // SPT 安装向导与准备工作直链下载
    if (path === '/api/spt/releases') return invoke('spt_releases', { refresh: query.refresh === '1' });
    if (path === '/api/spt/download') return invoke('spt_download', { body });
    if (path === '/api/spt/auto-install') return invoke('spt_auto_install', { body });
    if (path === '/api/spt/prepare') return invoke('spt_prepare', { body });
    if (path === '/api/spt/install') return invoke('spt_install', { body });
    if (path === '/api/spt/discard') return invoke('spt_discard', { body });
    if (path === '/api/spt/upgrade-check') return invoke('spt_upgrade_check', { body });
    if (path === '/api/spt/find') return invoke('spt_find_installs', { dir: query.dir || null });
    if (path === '/api/spt/overview') return invoke('spt_overview');
    if (path === '/api/spt/update-check') return invoke('spt_update_check', { version: query.version || '' });
    if (path === '/api/spt/update-apply') return invoke('spt_update_apply', { body });
    if (path === '/api/spt/update-cancel') return invoke('spt_update_cancel', { version: body.version });
    if (path === '/api/spt/update-undo') return invoke('spt_update_undo', { body });
    if (path === '/api/spt/update-drop') return invoke('spt_update_drop', { id: body.id });
    if (path === '/api/spt/switch') return invoke('spt_switch', { main: body.main });
    if (path === '/api/prep/runtimes') return invoke('prep_runtimes', { channel: query.channel || '10.0' });
    if (path === '/api/prep/install-runtime') return invoke('prep_install_runtime', { body });
    if (path === '/api/prep/catalog') return invoke('prep_catalog', { refresh: query.refresh === '1' });
    if (path === '/api/prep/install-item') return invoke('prep_install_item', { body });
    if (path === '/api/prep/official-zh') return invoke('prep_official_zh', { body });
    if (path === '/api/prep/download-url') return invoke('prep_download_url', { body });

    // 语言与汉化
    if (path === '/api/localization/files') return invoke('localization_files', { project: query.project || 'main' });
    if (path === '/api/localization/history') return invoke('localization_history', { project: query.project || 'main' });
    if (path === '/api/localization/preview') return invoke('localization_preview', { body });
    if (path === '/api/localization/apply') return invoke('localization_apply', { body });
    if (path === '/api/localization/restore') return invoke('localization_restore', { body });
    if (path === '/api/community-language/folders') return invoke('community_folders', { project: query.project || 'main' });
    if (path === '/api/community-language/history') return invoke('community_history', { project: query.project || 'main' });
    if (path === '/api/community-language/preview') return invoke('community_preview', { body });
    if (path === '/api/community-language/apply') return invoke('community_apply', { body });
    if (path === '/api/community-language/restore') return invoke('community_restore', { body });
    if (path === '/api/mod-loc/list') return invoke('mod_loc_list', { body });
    if (path === '/api/mod-loc/content') return invoke('mod_loc_content', { body });
    if (path === '/api/mod-loc/save') return invoke('mod_loc_save', { body });
    if (path === '/api/mod-loc/install') return invoke('mod_loc_install', { body });
    if (path === '/api/mod-loc/toggle') return invoke('mod_loc_toggle', { body });
    if (path === '/api/mod-loc/remove') return invoke('mod_loc_remove', { body });
    if (path === '/api/mod-loc/find/stop') return invoke('mod_loc_find_stop', { runId: body.runId || '' });
    if (path === '/api/mod-loc/read') return invoke('mod_loc_read', { body });
    if (path === '/api/mod-loc/import') return invoke('mod_loc_import', { body });
    if (path === '/api/mod-loc/patch/toggle') return invoke('mod_loc_patch_toggle', { body });
    if (path === '/api/mod-loc/patch/remove') return invoke('mod_loc_patch_remove', { body });
    if (path === '/api/community-language/redo') return invoke('community_redo', { body });

    // 实例 / 任务 / 进程 / 启动
    if (path === '/api/instances/create') return invoke('create_instance_job', { body });
    if (path === '/api/jobs') return invoke('job_state', { id: query.id || '' });
    if (path === '/api/server-ready') return invoke('server_ready_state');
    if (path === '/api/mod-pages') return invoke('mod_pages', { up: !!body.up });
    if (path === '/api/headless/issues') return invoke('headless_issues');
    if (path === '/api/headless/disable-issues') return invoke('disable_headless_issues', { body });
    if (path === '/api/launch') return invoke('launch', { body });
    if (path === '/api/procs/control') return invoke('procs_control', { body });
    if (path === '/api/procs') return invoke('procs');
    if (path === '/api/raid-records') return invoke('raid_records');

    // 本地日志与诊断上报
    if (path === '/api/logs/append') return invoke('append_client_log', { body });
    if (path === '/api/logs/open-dir') return invoke('open_log_dir');
    if (path === '/api/logs/days') return invoke('app_log_days');
    if (path === '/api/logs/day') return invoke('app_log_read', { day: query.day || '' });
    // 存档
    if (path.startsWith('/api/saves/')) return invoke('saves', { action: path.slice(11), body });
    if (path === '/api/saves-dir') return invoke('open_saves_dir', { body });
    if (path === '/api/profile-backups') return invoke('profile_backups', { project: query.project || 'main' });
    if (path === '/api/profile-backups/restore') return invoke('restore_profile_backup', { body });
    if (path === '/api/profile-backups/open-dir') return invoke('open_profile_backup_dir', { project: body.project || 'main' });
    if (path === '/api/diagnostics/scan') return invoke('diagnostics_scan', { body });
    if (path === '/api/diagnostics/pick-files') return invoke('diagnostics_pick_files');
    if (path === '/api/diagnostics/receipts') return invoke('report_receipts');
    if (path === '/api/diagnostics/upload') return invoke('diagnostics_upload', { body });
    if (path === '/api/diagnostics/export') return invoke('diagnostics_export', { body });

    throw new Error('未实现的后端调用: ' + path);
  }

  var api = async function (url, opts) {
    if (typeof invoke !== 'function') throw new Error('Tauri 桥接不可用，请通过桌面应用启动');
    try {
      return await dispatch(url, opts);
    } catch (err) {
      throw toError(err);
    }
  };
  window.api = api;

  async function stream(command, body, onEvent) {
    if (!tauri.core || !tauri.core.Channel) throw new Error('Tauri 桥接不可用，请通过桌面应用启动');
    const channel = new tauri.core.Channel();
    channel.onmessage = onEvent;
    try { return await invoke(command, { body, onEvent: channel }); } catch (err) { throw toError(err); }
  }
  /** 发一次 AI 请求：过程逐条交给 onEvent，返回这一步的完整结果 */
  window.aiStream = (body, onEvent) => stream('ai_chat', body, onEvent);
  /** 查一个模组有没有现成的中文：正在看哪个地方逐条交给 onEvent */
  window.modLocFind = (body, onEvent) => stream('mod_loc_find', body, onEvent);

  // 远程图片（Forge 图床有防盗链、部分简介插图也可能被墙）统一由后端取回并缓存，
  // 换成 data URL 显示。仅处理 http(s) 外链，不碰应用自身资源。
  const REMOTE_IMAGE = /^https?:\/\//i;
  const LOCAL_ORIGIN = /^https?:\/\/(?:tauri|asset|localhost|127\.0\.0\.1)(?::\d+)?\//i;
  const iconCache = new Map();
  const iconPending = new Set();

  function loadForgeIcon(img) {
    // 远程图优先取 data-remote-src (页面故意不写 src, 避免先发一次 403 请求)
    const remote = img.getAttribute('data-remote-src');
    if (remote) {
      if (img.dataset.forgeIcon === 'done') return;
      img.dataset.forgeIcon = 'done';
      if (iconCache.has(remote)) {
        img.src = iconCache.get(remote);
        return;
      }
      if (iconPending.has(remote)) return;
      iconPending.add(remote);
      invoke('forge_icon', { url: remote })
        .then(result => {
          if (result && result.dataUrl) {
            iconCache.set(remote, result.dataUrl);
            img.src = result.dataUrl;
          }
        })
        .catch(err => {
          img.style.opacity = '0.35';
          img.src = 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==';
          img.title = '图片加载失败（网络不可达）: ' + remote + '\n' + (err && err.message ? err.message : err);
        })
        .finally(() => iconPending.delete(remote));
      return;
    }
    const src = img.getAttribute('src') || '';
    if (!REMOTE_IMAGE.test(src) || LOCAL_ORIGIN.test(src) || img.dataset.forgeIcon === 'done') return;
    img.dataset.forgeIcon = 'done';
    if (iconCache.has(src)) {
      img.src = iconCache.get(src);
      return;
    }
    if (iconPending.has(src)) return;
    iconPending.add(src);
    invoke('forge_icon', { url: src })
      .then(result => {
        if (result && result.dataUrl) {
          iconCache.set(src, result.dataUrl);
          // 图标已在本地缓存为 data URL，没必要再懒加载（否则视口外的会一直空白）
          img.loading = 'eager';
          img.src = result.dataUrl;
        }
      })
      .catch(err => {
        // 网络不可达时用透明占位，避免显示浏览器默认的"碎图"图标
        img.style.opacity = '0.35';
        img.src = 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==';
        img.title = '图片加载失败（网络不可达）: ' + src + '\n' + (err && err.message ? err.message : err);
      })
      .finally(() => iconPending.delete(src));
  }

  function scanForgeIcons(root) {
    if (!root || root.nodeType !== 1) return;
    if (root.tagName === 'IMG') loadForgeIcon(root);
    root.querySelectorAll('img[src],img[data-remote-src]').forEach(loadForgeIcon);
  }

  function sweepForgeIcons() {
    document.querySelectorAll('img[src],img[data-remote-src]').forEach(loadForgeIcon);
  }

  if (typeof MutationObserver === 'function') {
    const observer = new MutationObserver(records => {
      for (const record of records) {
        if (record.type === 'attributes') {
          loadForgeIcon(record.target);
          continue;
        }
        for (const node of record.addedNodes) scanForgeIcons(node);
      }
    });
    // childList 捕获新插入的节点，attributes 捕获插入后才赋 src 的图标
    observer.observe(document.documentElement, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ['src', 'data-remote-src'],
    });
  }
  // 兜底：某些视图在异步回调里改 src，低频扫一遍
  setInterval(sweepForgeIcons, 2000);
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', () => scanForgeIcons(document.body));
  } else {
    scanForgeIcons(document.body);
  }

  // 外链交给系统浏览器打开（WebView 内导航会被 Tauri 拦截）
  document.addEventListener('click', event => {
    const anchor = event.target && event.target.closest ? event.target.closest('a[target="_blank"],a[href^="http"]') : null;
    if (!anchor) return;
    event.preventDefault();
    invoke('open_external', { url: anchor.href }).catch(() => { });
  }, true);

  // 原生拖拽：Tauri 拦截窗口拖放事件，这里把文件路径交给页面处理
  if (events && typeof events.listen === 'function') {
    const dropzone = () => document.querySelector('#dropzone');
    events.listen('tauri://drag-enter', () => { const dz = dropzone(); if (dz) dz.classList.add('drag'); }).catch(() => { });
    events.listen('tauri://drag-leave', () => { const dz = dropzone(); if (dz) dz.classList.remove('drag'); }).catch(() => { });
    events.listen('tauri://drag-drop', event => {
      const dz = dropzone();
      if (dz) dz.classList.remove('drag');
      const paths = (event && event.payload && event.payload.paths) || [];
      if (paths.length && typeof window.__handleDroppedPaths === 'function') window.__handleDroppedPaths(paths);
    }).catch(() => { });
  }
})();
