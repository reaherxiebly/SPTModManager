//! 只诊断 Headless 启动和注册。运行中警告、战局报错和任意堆栈均不能作为禁用依据。
use crate::config::Project;
use crate::detect::{find_file_recursive, scan_client_mods, ModRow};
use crate::error::{AppError, AppResult};
use crate::server_probe::headless_log_files;
use crate::util::{norm_key, read_tail};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;

static SESSION: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?im)^.*?\[Message\s*:\s*BepInEx\]\s+BepInEx\s+\d").unwrap());
static CONNECTED: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
    r"(?im)^\s*\[(?:Message|Info)\s*:\s*Fika\.HeadlessWebSocket\]\s+Connected to HeadlessWebSocket\b"
).unwrap()
});
static WARNING: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)\[\s*(?:warn(?:ing)?|debug|info|message)\s*[:\]]|\|(?:warn(?:ing)?|debug|info)\|",
    )
    .unwrap()
});
static REJECT: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
    r"(?i)\binvalid plugins? found\b.*?(?:remove these mods?:\s*|will not be available for hosting)"
).unwrap()
});
static PLUGIN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)([^;,\r\n]+?)\s*,\s*GUID:\s*([\w.-]+)").unwrap());
static CORE_LOAD: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
    r"(?i)(?:could not|failed to|cannot|unable to|skipping)\s+(?:load(?:ing)?\s+)?\[?(?:com\.)?(?:fika[. ](?:core|headless)|(?:spt|sptushonka)[. ](?:core|custom|aki|singleplayer))\b|(?:Fika\.Core|Fika\.Headless).{0,60}(?:missing dependenc|failed to (?:initialize|load)|is incompatible with)"
).unwrap()
});
static FATAL: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
    r"(?i)\[fatal\s*[:\]]|\|fatal\||\bunhandled exception\b|fatal error during (?:startup|initialization)"
).unwrap()
});
static PRIVATE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
    r"(?i)(?:https?|wss?)://\S+|\b(?:\d{1,3}\.){3}\d{1,3}\b|[a-f0-9]{24,}|(?:token|secret|password|profileid|sessionid)\s*[:=]\s*\S+"
).unwrap()
});

// FikaHeadlessPlugin.VerifyPlugins 的 GUID 仅用于定位已被当前版本明确拒绝的插件。
// https://github.com/project-fika/Fika-Headless/blob/main/Fika.Headless/FikaHeadlessPlugin.cs
fn plugin_aliases(guid: &str) -> &'static [&'static str] {
    match guid.to_ascii_lowercase().as_str() {
        "com.amanda.graphics" => &["amandsgraphics"],
        "com.amanda.sense" => &["amandssense"],
        "vip.tommysoucy.morecheckmarks" => &["morecheckmarks", "viptommysoucymorecheckmarks"],
        "com.kmyuhkyuk.eftapi" => &["eftapi"],
        "com.mpstark.dynamicmaps" => &["dynamicmaps", "mpstarkdynamicmaps"],
        "ihanamies.lootvalue" => &["lootvalue"],
        "com.cactuspie.ramcleanerinterval" => &["ramcleanerinterval"],
        "com.tyr.declutter" => &["declutter"],
        "sptvramcleaner.uniqueguid" => &["sptvramcleaner", "vramcleaner"],
        "harmonyzt.sptleaderboard" => &["sptleaderboard"],
        "com.acidphantasm.stattrack" => &["stattrack", "acidphantasmstattrack"],
        _ => &[],
    }
}

fn protected(row: &ModRow) -> bool {
    let key = norm_key(&row.key);
    row.protected
        || row.component != "client"
        || key.contains("fika")
        || matches!(
            key.as_str(),
            "spt" | "sptcore" | "sptcustom" | "sptsingleplayer" | "bepinex"
                | "sptushonka" | "sptushonkacore" | "sptushonkacustom"
        )
}

#[derive(Default)]
struct Report {
    issues: Vec<Value>,
    checks: Vec<Value>,
    connected: bool,
    verified: bool,
    stale: bool,
}

impl Report {
    fn manual(&mut self, title: &str, advice: &str, source: &str, line: &str) {
        if self.checks.len() >= 16 || self.checks.iter().any(|c| c["title"] == title) {
            return;
        }
        let detail: String = PRIVATE.replace_all(line, "…").chars().take(300).collect();
        self.checks
            .push(json!({"title": title, "advice": advice, "source": source, "detail": detail}));
    }

    fn rejected(&mut self, mods: &[ModRow], name: &str, guid: &str, source: &str) {
        let display = norm_key(name);
        let id = norm_key(guid);
        let aliases = plugin_aliases(guid);
        let matches = |row: &&ModRow| {
            let key = norm_key(&row.key);
            row.component == "client"
                && !key.is_empty()
                && (key == display || key == id || aliases.contains(&key.as_str()))
        };
        let mut candidates = mods.iter().filter(matches).filter(|m| m.enabled);
        let row = candidates.next();
        if row.is_none() && mods.iter().filter(matches).any(|m| !m.enabled) {
            self.stale = true;
            return;
        }
        let Some(row) = row.filter(|m| !protected(m) && candidates.next().is_none()) else {
            self.manual(
                &format!("Fika 拒绝了插件 {name}"),
                "无法唯一匹配到可禁用的插件，请按 GUID 核对 Headless 客户端文件。",
                source,
                guid,
            );
            return;
        };
        if !self.issues.iter().any(|i| i["key"] == row.key) {
            self.issues.push(json!({
                "key":row.key, "name":name, "component":"client", "guid":guid,
                "enabled":true, "core":false, "sources":[source],
                "reasons":["Fika 的插件校验明确拒绝了此插件，Headless 无法托管。"]
            }));
        }
    }

    fn inspect(&mut self, source: &str, text: &str, mods: &[ModRow]) {
        for line in text.lines().map(str::trim).filter(|s| !s.is_empty()) {
            let lower = line.to_ascii_lowercase();
            let has = |s: &str| lower.contains(s);
            if has("getpublicip")
                || has("could not get public ip address")
                || has("showfikamessage") && has("non-main thread")
                || has("cleanuplogfiles")
                || has("fallback to ")
            {
                continue;
            }
            // 即使记录级别是 Warning，也只有明确拒绝托管的校验结果才能进入禁用列表。
            if REJECT.is_match(line)
                && (has("fika.headless") || has("this headless host will not be available"))
            {
                if self.verified {
                    continue;
                }
                let mut named = false;
                if let Some((_, list)) = lower.split_once("remove these mods:") {
                    for pair in PLUGIN.captures_iter(&line[line.len() - list.len()..]) {
                        self.rejected(mods, pair[1].trim(), &pair[2], source);
                        named = true;
                    }
                }
                if !named {
                    self.manual(
                        "插件校验未通过",
                        "查看 BepInEx 日志中 Fika 点名的插件，核对 Headless 支持情况。",
                        source,
                        line,
                    );
                }
                continue;
            }
            if WARNING.is_match(line) {
                continue;
            }
            let fika = has("fika") || has("headless");
            let (title, advice) = if has("could not reach spt.server")
                || has("unable to connect to spt.server")
                || has("failed to connect to spt.server")
            {
                ("无法连接 SPT.Server", "先启动 SPT.Server，检查 HeadlessConfig.json 的 BackendUrl 是否指向可访问的服务端。")
            } else if has("ensure fika server mod is installed")
                || has("fika server mod is not installed")
            {
                (
                    "服务端缺少 Fika 或接口不可用",
                    "检查实际运行的 SPT.Server 是否加载了 Fika Server，并核对 BackendUrl。",
                )
            } else if has("customaipatch") && (has("failed") || has("type initializer")) {
                ("SPT.Custom 的 AI 补丁初始化失败", "更新 Fika Headless Manager，确认无头客户端能连接 SPT.Server，检查 VPN 和防火墙。")
            } else if has("failed to verify server mod version")
                || fika
                    && (has("version mismatch")
                        || has("version check failed")
                        || has("incompatible version")
                        || has("server version is not compatible"))
            {
                (
                    "Fika 版本校验失败",
                    "用 Fika Installer 更新参与联机的 Fika 和 Headless 组件，并核对服务端版本。",
                )
            } else if has("headlesswebsocket")
                && (has("failed to connect")
                    || has("could not connect")
                    || has("connection refused")
                    || has("unable to connect")
                    || has("unauthorized")
                    || has("connection failed"))
            {
                (
                    "Headless 注册连接失败",
                    "检查服务端是否可用、BackendUrl 与 ProfileId 是否匹配，再重启 Headless。",
                )
            } else if has("profileid was null")
                || has("backendurl was null")
                || has("could not start the headless client")
                || has("unable to find")
                    && (has("headlessconfig.json")
                        || has("fika.headless.dll")
                        || has("escapefromtarkov.exe"))
            {
                (
                    "Headless Manager 无法启动客户端",
                    "检查 Headless 安装目录和配置，必要时用 Fika Installer 重新生成。",
                )
            } else if CORE_LOAD.is_match(line)
                || has("a patch in spt") && has("failed")
                || has("could not load file or assembly")
                    && (has("fika.core") || has("fika.headless"))
            {
                (
                    "核心插件加载失败",
                    "按日志补齐依赖，检查 SPT、Fika.Core 和 Fika.Headless 的版本与安装位置。",
                )
            } else if fika
                && (has("plugin validation failed")
                    || has("missing required plugin")
                    || has("runchecks:") && has("verification failed"))
            {
                (
                    "插件校验未通过",
                    "核对服务端要求的插件及其依赖，补齐缺失的客户端文件。",
                )
            } else if FATAL.is_match(line) && !has("raid init") {
                (
                    "启动期间发生致命错误",
                    "查看原始日志中的首个异常。可在 Headless Manager 启动时按 G 使用图形模式排查。",
                )
            } else {
                continue;
            };
            self.manual(title, advice, source, line);
        }
    }
}

async fn check_install(root: &Path, report: &mut Report) {
    if !root.is_dir() {
        report.manual(
            "Headless 目录不可用",
            "请在设置中重新选择已安装 Headless 的目录。",
            "目录检查",
            "",
        );
        return;
    }
    let mut missing: Vec<_> = ["FikaHeadlessManager.exe", "EscapeFromTarkov.exe"]
        .into_iter()
        .filter(|file| !root.join(file).is_file())
        .collect();
    // Fika.Headless.dll 可以放在 BepInEx\plugins 的任意子目录（与 detect.rs 的识别一致，禁用目录里的不算）
    if crate::detect::find_fika_headless_dll(root).await.is_none() {
        missing.push("Fika.Headless.dll");
    }
    // Fika.Headless 声明的两个硬依赖可以放在不同的插件子目录。
    static CORE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^fika\.core\.dll$").unwrap());
    static CUSTOM: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^(?:spt|sptushonka)[-.]custom\.dll$").unwrap());
    let plugins = root.join("BepInEx/plugins");
    for (pattern, name) in [(&*CORE, "Fika.Core.dll"), (&*CUSTOM, "spt-custom.dll（5.0 为 SPTushonka.Custom.dll）")] {
        if find_file_recursive(&plugins, pattern, 5).await.is_none() {
            missing.push(name);
        }
    }
    if !missing.is_empty() {
        report.manual(
            "缺少启动文件",
            "确认选择的是 Headless 游戏根目录，用 Fika Installer 补齐缺失文件。",
            "目录检查",
            &missing.join("、"),
        );
    }
    let config = "HeadlessConfig.json";
    let error = match tokio::fs::read_to_string(root.join(config)).await {
        Err(_) => "未找到或无法读取配置文件",
        Ok(text) => match serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) {
            Err(_) => "配置文件不是有效的 JSON",
            Ok(v) if v["ProfileId"].as_str().unwrap_or("").trim().is_empty() => "缺少 ProfileId",
            Ok(v)
                if !reqwest::Url::parse(v["BackendUrl"].as_str().unwrap_or(""))
                    .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host()) =>
            {
                "BackendUrl 缺失或无效"
            }
            _ => return,
        },
    };
    report.manual(
        "Headless 配置不可用",
        "用 Fika Installer 创建或修复 Headless 配置，核对后端地址和角色 ID。",
        config,
        error,
    );
}

pub async fn headless_issues(project: &Project) -> AppResult<Value> {
    let mut report = Report::default();
    check_install(Path::new(&project.path), &mut report).await;
    let mut sources = Vec::new();
    let mut logs = Vec::new();
    for (name, path) in headless_log_files(project).await {
        let text = read_tail(&path, 2 * 1024 * 1024).await;
        if text.trim().is_empty() {
            continue;
        }
        if name == "BepInEx/LogOutput.log" {
            let session = last_session(&text);
            report.connected = CONNECTED.is_match(session);
            report.verified = session.contains("Plugins verified successfully");
            logs.push((name.clone(), session.to_string()));
        } else {
            logs.push((name.clone(), text));
        }
        sources.push(name);
    }
    // 已连接是本次启动成功的证据。运行中的事件以及较旧错误日志不参与归因。
    if !report.connected {
        let mods = scan_client_mods(&project.path).await;
        for (name, text) in logs {
            report.inspect(&name, &text, &mods);
        }
    }
    let status = if !report.checks.is_empty() || !report.issues.is_empty() {
        "blocked"
    } else if report.connected {
        "connected"
    } else {
        "unconfirmed"
    };
    Ok(json!({
        "status":status, "issues":report.issues, "checks":report.checks,
        "logFiles":sources, "stale":report.stale, "projectPath":project.path,
    }))
}

fn last_session(text: &str) -> &str {
    &text[SESSION.find_iter(text).last().map_or(0, |m| m.start())..]
}

pub async fn disable_issues(project: &Project, body: &Value) -> AppResult<Value> {
    if body["projectPath"].as_str() != Some(project.path.as_str()) {
        return Err(AppError::new("Headless 目录已变更，请重新检查"));
    }
    // 不信任前端缓存的键，也不从预补丁或其他目录模糊匹配。
    let report = headless_issues(project).await?;
    let mut results = Vec::new();
    for key in body["keys"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if !report["issues"]
            .as_array()
            .is_some_and(|items| items.iter().any(|i| i["key"] == key))
        {
            results
                .push(json!({"key":key, "ok":false, "error":"未确认此插件阻止托管，请重新检查"}));
            continue;
        }
        match crate::mods::toggle_mod(project, "client", key, false).await {
            Ok(_) => results.push(json!({ "key": key, "ok": true })),
            Err(err) => results.push(json!({ "key": key, "ok": false, "error": err.error })),
        }
    }
    Ok(json!({ "results": results }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const REJECTED: &str = "[Fatal :Fika.Headless] 2 invalid plugins found, this headless host will not be available for hosting! Remove these mods: Amands's Graphics, GUID: com.Amanda.Graphics; Dynamic Maps, GUID: com.mpstark.DynamicMaps";
    const READY: &str = "[Message:Fika.HeadlessWebSocket] Connected to HeadlessWebSocket";

    fn plugin(key: &str) -> ModRow {
        ModRow {
            key: key.into(),
            component: "client".into(),
            enabled: true,
            ..Default::default()
        }
    }

    #[test]
    fn warning_text_and_recoverable_errors_are_not_blockers() {
        let mut report = Report::default();
        report.inspect("test", "[Warning: Fika.Core] [GetPublicIP]: Could not get public IP address from [https://api.ipify.org]. Error: An error occurred while sending the request
[Warning: HarmonyX] Exception: Failed to load Fika.Core
[Error : Fika.Core] [ShowFikaMessage]: You are trying to show error screen from non-main thread!
[Error : SAIN] NullReferenceException: failed
[Error : BepInEx] Could not load [Optional 2.0] because it has missing dependencies
[Error : Fika.Headless] CleanupLogFiles: Fatal error: problem
[Error : Fika.Headless] Exception caught during raid init: failure
[Fatal :Fika.Headless] 1 invalid plugins found, this headless host will not be available for hosting! Remove these mods: Amands's Graphics, GUID: com.Amanda.Graphics", &[plugin("SAIN"), plugin("Optional"), plugin("AmandsGraphics")]);
        assert!(report.checks.is_empty());
        assert_eq!(report.issues.len(), 1);
        assert_eq!(report.issues[0]["key"], "AmandsGraphics");
    }

    #[test]
    fn only_unambiguous_active_client_plugins_are_actionable() {
        let mut r = Report::default();
        r.inspect(
            "test",
            REJECTED,
            &[
                plugin("AmandsGraphics"),
                plugin("DynamicMaps.dll"),
                plugin("DynamicMapsPlus"),
            ],
        );
        assert_eq!(r.issues.len(), 2);
        assert!(r.checks.is_empty());
        let mut r = Report::default();
        r.inspect(
            "test",
            REJECTED,
            &[
                plugin("AmandsGraphics.dll"),
                plugin("AmandsGraphics"),
                ModRow {
                    enabled: false,
                    ..plugin("DynamicMaps")
                },
            ],
        );
        assert!(r.issues.is_empty() && r.stale);
        assert_eq!(r.checks.len(), 1);
        let mut r = Report::default();
        r.inspect("test","[Fatal :Fika.Headless] Invalid plugins found. Remove these mods: Fika, GUID: com.fika.core; ABC, GUID: com.abc", &[plugin("Fika"), ModRow {component:"patcher".into(), ..plugin("ABC")}]);
        assert!(r.issues.is_empty());
        assert_eq!(r.checks.len(), 2);
    }

    #[test]
    fn startup_errors_are_manual_only() {
        let mut r = Report::default();
        r.inspect("test", "[Error : BepInEx] Could not load [Fika.Headless 1.5.1] because it has missing dependencies [SAIN]
Could not reach SPT.Server at https://127.0.0.1:6969
Could not access https://example.test Ensure Fika Server mod is installed.
[Error : Fika.Core] Server version check failed
[Error : Fika.HeadlessWebSocket] Failed to connect
|Error|A patch in SPTCustomPlugin FAILED. The type initializer for 'SPT.Custom.Patches.CustomAiPatch'
[Fatal : Engine] Initialisation failed", &[plugin("SAIN")]);
        assert!(r.issues.is_empty());
        assert_eq!(r.checks.len(), 7);
        assert!(!json!(r.checks).to_string().contains("127.0.0.1"));
    }

    #[test]
    fn rotate_and_ignore_previous_attempts() {
        let log = format!("{READY}\n[Message:   BepInEx] BepInEx 5.4.1\n{REJECTED}");
        assert!(!CONNECTED.is_match(last_session(&log)));
        assert!(REJECT.is_match(last_session(&log)));
    }

    #[tokio::test]
    async fn recheck_before_disable_and_preserve_other_components() -> AppResult<()> {
        let root = std::env::temp_dir().join(format!("spt-health-{}", crate::util::uid()));
        let project = Project {
            id: "headless".into(),
            path: root.to_string_lossy().into(),
            name: "test".into(),
            kind: "headless".into(),
        };
        for file in [
            "FikaHeadlessManager.exe",
            "EscapeFromTarkov.exe",
            "BepInEx/plugins/Fika/Fika.Headless.dll",
            "BepInEx/plugins/Fika/Fika.Core.dll",
            "BepInEx/plugins/spt/spt-custom.dll",
            "BepInEx/plugins/AmandsGraphics/plugin.dll",
            "BepInEx/plugins/DynamicMaps.dll",
            "BepInEx/patchers/DynamicMaps.dll",
            "BepInEx/plugins/SAIN.dll",
        ] {
            let path = root.join(file);
            tokio::fs::create_dir_all(path.parent().unwrap()).await?;
            tokio::fs::write(path, b"test").await?;
        }
        let config = root.join("HeadlessConfig.json");
        let bep = root.join("BepInEx/LogOutput.log");
        let report = headless_issues(&project).await?;
        assert_eq!(report["checks"].as_array().unwrap().len(), 1);
        tokio::fs::write(
            &config,
            r#"{"ProfileId":"test","BackendUrl":"https://example.test"}"#,
        )
        .await?;
        assert_eq!(headless_issues(&project).await?["status"], "unconfirmed");
        tokio::fs::write(&bep, REJECTED).await?;
        let body = json!({"keys":["DynamicMaps.dll","SAIN.dll","Fika"],"projectPath":project.path});
        let result = disable_issues(&project, &body).await?;
        assert_eq!(result["results"][0]["ok"], true);
        assert_eq!(result["results"][1]["ok"], false);
        assert_eq!(result["results"][2]["ok"], false);
        assert!(root.join("BepInEx/patchers/DynamicMaps.dll").exists());
        assert!(root
            .join("BepInEx/plugins_disabled/DynamicMaps.dll")
            .exists());
        let report = headless_issues(&project).await?;
        assert_eq!(report["issues"].as_array().unwrap().len(), 1);
        assert_eq!(report["stale"], true);
        tokio::fs::create_dir_all(root.join("Logs/session")).await?;
        tokio::fs::write(
            root.join("Logs/session/latest errors.log"),
            "Could not reach SPT.Server at https://example.test",
        )
        .await?;
        assert_eq!(
            headless_issues(&project).await?["checks"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        tokio::fs::write(&bep, format!("{REJECTED}\n{READY}")).await?;
        assert_eq!(headless_issues(&project).await?["status"], "connected");
        let result = disable_issues(
            &project,
            &json!({"keys":["AmandsGraphics"],"projectPath":project.path}),
        )
        .await?;
        assert_eq!(result["results"][0]["ok"], false);
        assert!(root
            .join("BepInEx/plugins/AmandsGraphics/plugin.dll")
            .exists());
        tokio::fs::remove_dir_all(root).await?;
        Ok(())
    }
}
