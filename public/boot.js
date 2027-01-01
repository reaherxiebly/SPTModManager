'use strict';
/* 启动顺序：外壳就位 → 读取状态 → 首次渲染 → 进程轮询与下载任务 → 检查模组更新 */
(async function boot() {
  setLogOpen(LG.open);
  renderLogMeta();
  placeToasts();
  go('launch', { force: true });
  try {
    await loadState();
    log('就绪。', 'ok');
  } catch (e) {
    log('读取状态失败：' + e.message, 'err');
  }
  pollProcs();
  watchDownloads();
  ENTER[U.page]?.({});
  loadReleasesForTip(); // 读取状态时可能已经切到别的页面，那些页面不会去读
  rerender();
  startupCheck();
  setTimeout(warmSaves, 800);
  setTimeout(() => { for (const e of ENDS()) if (!LZ.data[e]) loadLoc(e); }, 1200);
})();
