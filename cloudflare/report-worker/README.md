# SPT 模组管理器问题日志收件 Worker

部署域名：`https://spt-report.reaherxiebly.com`  
架构：Cloudflare Worker (`spt-report-worker`) + Cloudflare KV (`spt-report-store`，绑定名 `REPORTS_KV`)。

- 桌面端仅在用户打开日志面板并点击「上传问题日志 → 确认上传提交」时调用 `POST /api/v1/reports` 上传脱敏后的 ZIP 诊断包（单包上限 8 MiB，按 IP 10 分钟最多 6 次，KV 保留 90 天）。
- 开发者在本地运行 `npm run reports:pull` 拉取并校验 SHA-256，解压落盘至 `reports/inbox/<reportId>/files/` 并自动生成 `reports/ISSUES-SUMMARY.md`，随后删除云端 KV 副本。
- 管理员密钥 `ADMIN_TOKEN` 与客户端上报键 `UPLOAD_KEY` 均为 Cloudflare Worker Secret，绝不写入本仓库。

## 接口

| 方法 | 路径 | 鉴权 | 说明 |
|---|---|---|---|
| `GET` | `/health` | 无 | 健康检查 |
| `POST` | `/api/v1/reports` | `X-Report-Key` | 上传诊断 ZIP 包 |
| `GET` | `/api/admin/reports` | `Authorization: Bearer <ADMIN_TOKEN>` | 分页列出待拉取上报 |
| `GET` | `/api/admin/reports/:id` | `Authorization: Bearer <ADMIN_TOKEN>` | 下载指定 ZIP 包 |
| `DELETE` | `/api/admin/reports/:id` | `Authorization: Bearer <ADMIN_TOKEN>` | 删除指定上报 |

## 重新部署与密钥轮换

本机可通过 Cloudflare MCP（或 `cf` CLI）更新 `spt-report-worker` 的 `worker.js` 模块并保持 `REPORTS_KV` 绑定、`observability` 日志/追踪开关和 Secret 不变。轮换 `ADMIN_TOKEN` 后，同步更新本地 gitignored 的 `.env.report`；轮换 `UPLOAD_KEY` 后，同步更新 `src-tauri/src/diagnostics.rs` 中的 `DEFAULT_UPLOAD_KEY`（或通过环境变量 `SPTMM_REPORT_KEY` 覆盖）。
