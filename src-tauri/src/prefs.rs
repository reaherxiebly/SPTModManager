//! Unity PlayerPrefs 画面设置快照/恢复/显示模式（替代 scripts/graphics-prefs.ps1）。

use crate::config::{display_mode_value, Config};
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::{now_iso, read_json_safe, write_json};
use base64::Engine;
use serde_json::{json, Map, Value};
use std::path::Path;
use base64::engine::general_purpose::STANDARD as BASE64;
use winreg::enums::{RegType, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
use winreg::{RegKey, RegValue};

const REG_PATH: &str = r"Software\Battlestate Games\EscapeFromTarkov";
const MODE_PREFIX: &str = "Screenmanager Fullscreen mode";
/// SPT 4.1.5 的 SaveSettingsToSptFolderPatch 把画面设置存到这里（JSON 格式的 .ini）。
const GRAPHICS_INI_REL: &str = "user\\sptSettings\\Graphics.ini";

pub fn snapshot_path(paths: &Paths) -> std::path::PathBuf {
    paths.data_dir.join("graphics-prefs.json")
}

fn open_read() -> AppResult<Option<RegKey>> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    match hkcu.open_subkey_with_flags(REG_PATH, KEY_READ) {
        Ok(key) => Ok(Some(key)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(AppError::new(format!("读取注册表失败: {err}"))),
    }
}

/// 快照格式版本。2 起每个值带原始字节 `raw`（base64），恢复时原样写回。
/// 更早的快照只有解码后的 `value`：类型名取自 winreg 的 Debug 输出（`REG_DWORD`），
/// 和写回时认的名字（`DWord`）对不上，DWORD 还会被截成 4 字节，所以不再用来恢复。
const SNAPSHOT_FORMAT: u64 = 2;

/// 注册表值类型的固定名称（与 .NET 的 RegistryValueKind 一致），不依赖 winreg 的 Debug 输出。
fn kind_name(vtype: &RegType) -> &'static str {
    match vtype {
        RegType::REG_SZ => "String",
        RegType::REG_EXPAND_SZ => "ExpandString",
        RegType::REG_BINARY => "Binary",
        RegType::REG_DWORD => "DWord",
        RegType::REG_MULTI_SZ => "MultiString",
        RegType::REG_QWORD => "QWord",
        _ => "Unknown",
    }
}

fn kind_type(name: &str) -> Option<RegType> {
    Some(match name {
        "String" => RegType::REG_SZ,
        "ExpandString" => RegType::REG_EXPAND_SZ,
        "Binary" => RegType::REG_BINARY,
        "DWord" => RegType::REG_DWORD,
        "MultiString" => RegType::REG_MULTI_SZ,
        "QWord" => RegType::REG_QWORD,
        _ => return None,
    })
}

fn utf16_text(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    String::from_utf16_lossy(&units)
}

/// 方便查看的值，只用于显示；恢复只用 `raw`。
fn readable_value(value: &RegValue) -> Value {
    let bytes = &value.bytes;
    match value.vtype {
        // Unity 的浮点设置也存成 REG_DWORD，但数据是 8 字节的 double，这里只显示前 4 字节。
        RegType::REG_DWORD => {
            let mut buf = [0u8; 4];
            for (slot, byte) in buf.iter_mut().zip(bytes.iter()) {
                *slot = *byte;
            }
            json!(u32::from_le_bytes(buf))
        }
        RegType::REG_QWORD => {
            let mut buf = [0u8; 8];
            for (slot, byte) in buf.iter_mut().zip(bytes.iter()) {
                *slot = *byte;
            }
            json!(u64::from_le_bytes(buf))
        }
        RegType::REG_BINARY => json!(BASE64.encode(bytes)),
        RegType::REG_MULTI_SZ => json!(utf16_text(bytes)
            .trim_end_matches('\0')
            .split('\0')
            .filter(|s| !s.is_empty())
            .collect::<Vec<&str>>()),
        _ => json!(utf16_text(bytes).trim_end_matches('\0')),
    }
}

/// 把一个注册表值存成快照条目：{ kind, value, raw }。
fn encode_value(value: &RegValue) -> Value {
    json!({
        "kind": kind_name(&value.vtype),
        "value": readable_value(value),
        "raw": BASE64.encode(&value.bytes),
    })
}

/// 从快照条目还原注册表值；没有 `raw`、类型不认识或数据损坏时返回 None（不写这一项）。
fn decode_value(entry: &Value) -> Option<RegValue> {
    let vtype = kind_type(entry.get("kind")?.as_str()?)?;
    let bytes = BASE64.decode(entry.get("raw")?.as_str()?).ok()?;
    Some(RegValue { bytes, vtype })
}

/// 读取全部 PlayerPrefs 值：{ name: { kind, value, raw } }。
pub fn read_values() -> AppResult<Map<String, Value>> {
    let mut out = Map::new();
    let Some(key) = open_read()? else { return Ok(out) };
    for item in key.enum_values() {
        let (name, value) = item.map_err(|e| AppError::new(format!("读取注册表值失败: {e}")))?;
        out.insert(name, encode_value(&value));
    }
    Ok(out)
}

/// 把快照里能还原的值原样写回，返回写入的项数。一项都还原不了时不碰注册表。
fn write_values(values: &Map<String, Value>) -> AppResult<usize> {
    let decoded: Vec<(&String, RegValue)> = values
        .iter()
        .filter_map(|(name, entry)| decode_value(entry).map(|value| (name, value)))
        .collect();
    if decoded.is_empty() {
        return Ok(0);
    }
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(REG_PATH)
        .map_err(|e| AppError::new(format!("写入注册表失败: {e}")))?;
    for (name, value) in &decoded {
        key.set_raw_value(name.as_str(), value)
            .map_err(|e| AppError::new(format!("写入注册表值 {name} 失败: {e}")))?;
    }
    Ok(decoded.len())
}

fn is_current_snapshot(snapshot: &Value) -> bool {
    snapshot.get("format").and_then(Value::as_u64).is_some_and(|f| f >= SNAPSHOT_FORMAT)
}

/// 保存当前画面设置快照；没有 Screenmanager 值时视为无效，不覆盖旧快照。
pub async fn snapshot(paths: &Paths) -> AppResult<Value> {
    let values = read_values()?;
    if !values.keys().any(|k| k.starts_with("Screenmanager ")) {
        return Ok(json!({ "saved": false }));
    }
    tokio::fs::create_dir_all(&paths.data_dir).await?;
    let saved_at = now_iso();
    write_json(
        snapshot_path(paths),
        &json!({ "format": SNAPSHOT_FORMAT, "savedAt": saved_at, "values": values }),
    )
    .await?;
    Ok(json!({ "saved": true, "savedAt": saved_at, "keys": values.len() }))
}

/// 用快照恢复画面设置。旧格式的快照不用来恢复，等主端游戏下次退出时自动换成新格式。
pub async fn restore(paths: &Paths) -> bool {
    let Some(snapshot) = read_json_safe(snapshot_path(paths)).await else { return false };
    if !is_current_snapshot(&snapshot) {
        return false;
    }
    let Some(values) = snapshot.get("values").and_then(|v| v.as_object()) else { return false };
    matches!(write_values(values), Ok(count) if count > 0)
}

/// 只覆盖显示模式（0=独占全屏 1=无边框 3=窗口化）。
pub fn set_fullscreen_mode(mode: u32) -> AppResult<usize> {
    if ![0, 1, 3].contains(&mode) {
        return Err(AppError::new("无效的显示模式"));
    }
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey_with_flags(REG_PATH, KEY_READ | KEY_WRITE)
        .map_err(|_| AppError::new("注册表中没有游戏设置键 (游戏尚未运行过?)"))?;
    let names: Vec<String> = key
        .enum_values()
        .filter_map(|v| v.ok().map(|(name, _)| name))
        .filter(|name| name.starts_with(MODE_PREFIX))
        .collect();
    if names.is_empty() {
        return Err(AppError::new("注册表中找不到画面模式设置项 (游戏尚未运行过?)"));
    }
    for name in &names {
        key.set_raw_value(
            name,
            &RegValue {
                bytes: mode.to_le_bytes().to_vec(),
                vtype: RegType::REG_DWORD,
            },
        )
        .map_err(|e| AppError::new(format!("写入显示模式失败: {e}")))?;
    }
    Ok(names.len())
}

/// 恢复快照 + 按管理器选择覆盖显示模式。
///
/// 快照恢复只用于撤销 Headless 客户端对共享注册表画面设置的修改；
/// 没有配置 Fika / Headless 端的用户不做恢复，以免覆盖他们在管理器外改过的画面设置。
pub async fn apply_display_prefs(paths: &Paths, config: &Config) -> bool {
    let restored = if config.headless_path.is_empty() { false } else { restore(paths).await };
    let mode_applied = match display_mode_value(config) {
        Some(mode) => set_fullscreen_mode(mode).is_ok(),
        None => false,
    };
    // SPT 4.1.5+ 用 user\sptSettings\Graphics.ini 保存显示设置（优先于注册表）。
    // 只覆盖主端：Headless 端由 Fika.Headless 自行强制窗口化，不应干预。
    let mut ini_applied = false;
    if let Some(mode) = display_mode_value(config) {
        let ini_mode = if mode == 3 { 2 } else { mode }; // 0=独占 1=无边框 3=窗口化 → ini: 0/1/2
        let root = &config.main_path;
        if !root.is_empty() {
            for base in ["SPT_Runtime", "SPT"] {
                let file = Path::new(root).join(base).join(GRAPHICS_INI_REL);
                if file.exists() && set_ini_fullscreen_mode(&file, ini_mode).await.is_ok() {
                    ini_applied = true;
                }
            }
        }
    }
    restored || mode_applied || ini_applied
}

/// 更新 Graphics.ini 的 DisplaySettings.FullScreenMode（0=独占 1=无边框 2=窗口化）。
async fn set_ini_fullscreen_mode(file: &Path, mode: u32) -> AppResult<()> {
    if !file.exists() {
        return Err(AppError::new(format!("未找到 {}", file.display())));
    }
    let text = tokio::fs::read_to_string(file).await?;
    let mut value: Value = serde_json::from_str(&text)
        .map_err(|e| AppError::new(format!("解析 Graphics.ini 失败: {e}")))?;
    let display = value
        .get_mut("DisplaySettings")
        .and_then(|v| v.as_object_mut())
        .ok_or_else(|| AppError::new("Graphics.ini 缺少 DisplaySettings"))?;
    display.insert("FullScreenMode".to_string(), json!(mode));
    let out = serde_json::to_string_pretty(&value)?;
    // 保留原有行尾风格：原文件若以 \r\n 结尾则沿用
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let final_text = out.replace('\n', nl);
    // 只改主端：若该文件与其他实例共享硬链接，先解除，避免连带修改 Headless 端。
    crate::util::break_hard_link(file);
    tokio::fs::write(file, final_text).await?;
    Ok(())
}

/// 判断是否已有能用来恢复的快照（旧格式的快照不算）。
pub fn has_snapshot(paths: &Paths) -> bool {
    std::fs::read_to_string(snapshot_path(paths))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .is_some_and(|snapshot| is_current_snapshot(&snapshot))
}

pub fn snapshot_file_size(paths: &Paths) -> u64 {
    std::fs::metadata(snapshot_path(paths)).map(|m| m.len()).unwrap_or(0)
}

pub fn snapshot_dir(paths: &Paths) -> &Path {
    &paths.data_dir
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 存进快照再从 JSON 文本读回来，模拟写文件、下次启动读文件。
    fn round_trip(value: &RegValue) -> Option<RegValue> {
        let text = serde_json::to_string(&encode_value(value)).unwrap();
        decode_value(&serde_json::from_str(&text).unwrap())
    }

    fn assert_same(original: RegValue) {
        let back = round_trip(&original).expect("应能还原");
        assert_eq!(back.vtype, original.vtype);
        assert_eq!(back.bytes, original.bytes);
    }

    #[test]
    fn every_kind_is_written_back_byte_for_byte() {
        let utf16 = |s: &str| s.encode_utf16().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>();
        assert_same(RegValue { bytes: 3u32.to_le_bytes().to_vec(), vtype: RegType::REG_DWORD });
        assert_same(RegValue { bytes: u64::MAX.to_le_bytes().to_vec(), vtype: RegType::REG_QWORD });
        assert_same(RegValue { bytes: b"Ultra\0".to_vec(), vtype: RegType::REG_BINARY });
        assert_same(RegValue { bytes: utf16("1920x1080\0"), vtype: RegType::REG_SZ });
        assert_same(RegValue { bytes: utf16("%TEMP%\0"), vtype: RegType::REG_EXPAND_SZ });
        assert_same(RegValue { bytes: utf16("a\0b\0\0"), vtype: RegType::REG_MULTI_SZ });
    }

    #[test]
    fn eight_byte_dword_keeps_all_bytes() {
        // Unity 的浮点设置：类型是 REG_DWORD，数据是 8 字节的 double。
        assert_same(RegValue { bytes: 0.75f64.to_le_bytes().to_vec(), vtype: RegType::REG_DWORD });
    }

    #[test]
    fn kind_names_are_stable() {
        let entry = encode_value(&RegValue { bytes: 1u32.to_le_bytes().to_vec(), vtype: RegType::REG_DWORD });
        assert_eq!(entry["kind"], "DWord");
        assert_eq!(entry["value"], 1);
    }

    #[test]
    fn old_snapshot_entries_are_not_written() {
        // 旧版快照：类型名来自 Debug 输出，没有原始字节。以前会被当成空字符串写回。
        assert!(decode_value(&json!({ "kind": "REG_DWORD", "value": 1 })).is_none());
        assert!(decode_value(&json!({ "kind": "REG_BINARY", "value": "VWx0cmEA" })).is_none());
        assert!(decode_value(&json!({ "kind": "DWord", "value": 1 })).is_none());
        assert!(decode_value(&json!({ "kind": "Unknown", "raw": "AAAA" })).is_none());
        assert!(decode_value(&json!({ "kind": "DWord", "raw": "不是 base64" })).is_none());
        let values = json!({ "Screenmanager Fullscreen mode_h3630240806": { "kind": "REG_DWORD", "value": 1 } });
        assert_eq!(write_values(values.as_object().unwrap()).unwrap(), 0);
    }

    #[test]
    fn only_current_format_snapshots_are_used() {
        assert!(is_current_snapshot(&json!({ "format": SNAPSHOT_FORMAT, "values": {} })));
        assert!(!is_current_snapshot(&json!({ "savedAt": "2026-12-01T00:00:00Z", "values": {} })));
    }
}
