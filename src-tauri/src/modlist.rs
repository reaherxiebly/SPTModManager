//! 导出某个端的模组清单：只记录名称、版本、来源和开关状态，不含任何文件和本机路径，
//! 用于备份对照、重装前留底，或发给别人参考。以后的「按清单导入」会读这个格式。

use crate::detect::ModRow;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// 清单格式标识与版本，导入时据此判断能不能读
pub const FORMAT: &str = "sptmodmanager-modlist";
pub const FORMAT_VERSION: u32 = 1;

const KEY_FIELDS: [(&str, &str); 3] = [("serverKeys", "server"), ("clientKeys", "client"), ("patcherKeys", "patcher")];

fn text(value: &Value, field: &str) -> String {
    value.get(field).and_then(Value::as_str).unwrap_or("").to_string()
}

/// 由安装清单和当前扫描到的模组目录生成导出内容。
/// `manifests` 只应包含属于这个端的清单；`rows` 是这个端扫描到的服务端、客户端和预加载模组。
pub fn build(
    project_name: &str,
    spt_version: &str,
    app_version: &str,
    exported_at: &str,
    manifests: &[Value],
    rows: &[ModRow],
) -> Value {
    let row_index: HashMap<(String, String), &ModRow> =
        rows.iter().map(|row| ((row.component.clone(), row.key.to_lowercase()), row)).collect();
    let mut claimed: HashSet<(String, String)> = HashSet::new();

    let mut mods: Vec<Value> = manifests
        .iter()
        .map(|manifest| {
            let mut components = Vec::new();
            for (field, side) in KEY_FIELDS {
                for key in manifest.get(field).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                    let id = (side.to_string(), key.to_lowercase());
                    let row = row_index.get(&id);
                    claimed.insert(id);
                    components.push(json!({
                        "side": side,
                        "key": key,
                        // 目录已经不在时为 null：清单还在，但文件被手动删掉了
                        "enabled": row.map(|r| r.enabled),
                    }));
                }
            }
            let mut name = text(manifest, "name");
            if name.is_empty() {
                name = text(manifest, "archive");
            }
            json!({
                "name": name,
                "version": text(manifest, "version"),
                "author": text(manifest, "author"),
                "forgeId": manifest.get("forgeId").and_then(Value::as_u64).filter(|id| *id > 0),
                "forgeName": text(manifest, "forgeName"),
                "forgeVersion": text(manifest, "forgeVersion"),
                "github": text(manifest, "githubRepo"),
                "githubVersion": text(manifest, "githubVersion"),
                "archive": text(manifest, "archive"),
                "installedAt": text(manifest, "installedAt"),
                "depFor": manifest.get("depFor").cloned().unwrap_or(Value::Null),
                "dependencies": manifest.get("dependencies").cloned().unwrap_or(json!([])),
                "components": components,
            })
        })
        .collect();
    mods.sort_by_key(|m| text(m, "name").to_lowercase());

    let mut unmanaged: Vec<Value> = rows
        .iter()
        .filter(|row| !row.protected && !claimed.contains(&(row.component.clone(), row.key.to_lowercase())))
        .map(|row| {
            json!({
                "side": row.component,
                "key": row.key,
                "name": row.name,
                "version": row.version,
                "author": row.author,
                "enabled": row.enabled,
            })
        })
        .collect();
    unmanaged.sort_by_key(|m| (text(m, "side"), text(m, "key").to_lowercase()));

    json!({
        "format": FORMAT,
        "formatVersion": FORMAT_VERSION,
        "app": app_version,
        "exportedAt": exported_at,
        "project": project_name,
        "sptVersion": spt_version,
        "mods": mods,
        "unmanaged": unmanaged,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(component: &str, key: &str, enabled: bool, protected: bool) -> ModRow {
        ModRow {
            key: key.into(),
            component: component.into(),
            enabled,
            name: key.into(),
            name_source: "folder".into(),
            protected,
            ..Default::default()
        }
    }

    #[test]
    fn exports_managed_and_unmanaged_mods_without_paths() {
        let manifests = vec![
            json!({
                "id": "a", "name": "Zeta Mod", "version": "1.2.0", "author": "z", "archive": "Zeta.zip",
                "forgeId": 77, "forgeVersion": "1.2.0", "installedAt": "2026-12-01T00:00:00Z",
                "serverKeys": ["ZetaServer"], "clientKeys": ["zeta"], "patcherKeys": [],
                "files": [r"SPT\user\mods\ZetaServer\Zeta.dll"], "projectPath": r"D:\Games\SPT",
            }),
            json!({ "id": "b", "name": "", "archive": "Alpha.7z", "forgeId": 0, "clientKeys": ["Gone"] }),
        ];
        let rows = vec![
            row("server", "zetaserver", true, false),
            row("client", "Zeta", false, false),
            row("client", "Manual", true, false),
            row("server", "spt-core", true, true),
        ];
        let out = build("主端", "4.0.11", "2.18.0", "2026-12-17T00:00:00Z", &manifests, &rows);

        assert_eq!(out["format"], FORMAT);
        assert_eq!(out["sptVersion"], "4.0.11");
        let mods = out["mods"].as_array().unwrap();
        assert_eq!(mods.len(), 2);
        // 按名称排序；没有名称时用压缩包名
        assert_eq!(mods[0]["name"], "Alpha.7z");
        assert_eq!(mods[0]["forgeId"], Value::Null);
        assert_eq!(mods[0]["components"][0]["enabled"], Value::Null, "目录已不在");
        assert_eq!(mods[1]["name"], "Zeta Mod");
        assert_eq!(mods[1]["forgeId"], 77);
        let parts = mods[1]["components"].as_array().unwrap();
        assert_eq!(parts[0], json!({ "side": "server", "key": "ZetaServer", "enabled": true }));
        assert_eq!(parts[1], json!({ "side": "client", "key": "zeta", "enabled": false }));

        // 不是管理器装的、也不是 SPT 自带的，单独列出
        let unmanaged = out["unmanaged"].as_array().unwrap();
        assert_eq!(unmanaged.len(), 1);
        assert_eq!(unmanaged[0]["key"], "Manual");

        // 不带文件列表和本机路径
        let text = out.to_string();
        assert!(!text.contains("Zeta.dll") && !text.contains(r"D:\\Games"), "{text}");
    }
}
