//! Unity PlayerPrefs 画面设置快照/恢复/显示模式（替代 scripts/graphics-prefs.ps1）。

use crate::config::{display_mode_value, Config};
use crate::error::{AppError, AppResult};
use crate::paths::Paths;
use crate::util::{now_iso, read_json_safe, write_json};
use base64::Engine;
use serde_json::{json, Map, Value};
use std::path::Path;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
use winreg::RegKey;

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

/// 读取全部 PlayerPrefs 值：{ name: { kind, value } }。
pub fn read_values() -> AppResult<Map<String, Value>> {
    let mut out = Map::new();
    let Some(key) = open_read()? else { return Ok(out) };
    for item in key.enum_values() {
        let (name, value) = item.map_err(|e| AppError::new(format!("读取注册表值失败: {e}")))?;
        let kind = format!("{:?}", value.vtype);
        let json_value = match value.vtype {
            winreg::enums::RegType::REG_DWORD => {
                let bytes = value.bytes;
                let raw = u32::from_le_bytes([
                    *bytes.first().unwrap_or(&0),
                    *bytes.get(1).unwrap_or(&0),
                    *bytes.get(2).unwrap_or(&0),
                    *bytes.get(3).unwrap_or(&0),
                ]);
                json!(raw)
            }
            winreg::enums::RegType::REG_QWORD => {
                let mut buf = [0u8; 8];
                for (i, byte) in value.bytes.iter().take(8).enumerate() {
                    buf[i] = *byte;
                }
                json!(u64::from_le_bytes(buf))
            }
            winreg::enums::RegType::REG_BINARY => json!(base64::engine::general_purpose::STANDARD
                .encode(&value.bytes)),
            winreg::enums::RegType::REG_MULTI_SZ => {
                let text = String::from_utf16_lossy(
                    &value
                        .bytes
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|c| u16::from_le_bytes(*c))
                        .collect::<Vec<u16>>(),
                );
                json!(text
                    .trim_end_matches('\0')
                    .split('\0')
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<&str>>())
            }
            _ => {
                let text = String::from_utf16_lossy(
                    &value
                        .bytes
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|c| u16::from_le_bytes(*c))
                        .collect::<Vec<u16>>(),
                );
                json!(text.trim_end_matches('\0'))
            }
        };
        out.insert(name, json!({ "kind": kind, "value": json_value }));
    }
    Ok(out)
}

fn write_values(values: &Map<String, Value>) -> AppResult<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(REG_PATH)
        .map_err(|e| AppError::new(format!("写入注册表失败: {e}")))?;
    for (name, entry) in values {
        let kind = entry.get("kind").and_then(|v| v.as_str()).unwrap_or("String");
        let value = entry.get("value").cloned().unwrap_or(Value::Null);
        let reg_value = match kind {
            "DWord" => winreg::RegValue {
                bytes: (value.as_u64().unwrap_or(0) as u32).to_le_bytes().to_vec(),
                vtype: winreg::enums::RegType::REG_DWORD,
            },
            "QWord" => winreg::RegValue {
                bytes: value.as_u64().unwrap_or(0).to_le_bytes().to_vec(),
                vtype: winreg::enums::RegType::REG_QWORD,
            },
            "Binary" => winreg::RegValue {
                bytes: base64::engine::general_purpose::STANDARD
                    .decode(value.as_str().unwrap_or(""))
                    .unwrap_or_default(),
                vtype: winreg::enums::RegType::REG_BINARY,
            },
            "MultiString" => {
                let mut text = String::new();
                if let Some(list) = value.as_array() {
                    for item in list {
                        text.push_str(item.as_str().unwrap_or(""));
                        text.push('\0');
                    }
                }
                text.push('\0');
                winreg::RegValue {
                    bytes: text.encode_utf16().flat_map(|c| c.to_le_bytes()).collect(),
                    vtype: winreg::enums::RegType::REG_MULTI_SZ,
                }
            }
            "ExpandString" => winreg::RegValue {
                bytes: format!("{}\0", value.as_str().unwrap_or(""))
                    .encode_utf16()
                    .flat_map(|c| c.to_le_bytes())
                    .collect(),
                vtype: winreg::enums::RegType::REG_EXPAND_SZ,
            },
            _ => winreg::RegValue {
                bytes: format!("{}\0", value.as_str().unwrap_or(""))
                    .encode_utf16()
                    .flat_map(|c| c.to_le_bytes())
                    .collect(),
                vtype: winreg::enums::RegType::REG_SZ,
            },
        };
        key.set_raw_value(name, &reg_value)
            .map_err(|e| AppError::new(format!("写入注册表值 {name} 失败: {e}")))?;
    }
    Ok(())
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
        &json!({ "savedAt": saved_at, "values": values }),
    )
    .await?;
    Ok(json!({ "saved": true, "savedAt": saved_at, "keys": values.len() }))
}

pub async fn restore(paths: &Paths) -> bool {
    let Some(snapshot) = read_json_safe(snapshot_path(paths)).await else { return false };
    let Some(values) = snapshot.get("values").and_then(|v| v.as_object()) else { return false };
    if values.is_empty() {
        return false;
    }
    write_values(values).is_ok()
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
            &winreg::RegValue {
                bytes: mode.to_le_bytes().to_vec(),
                vtype: winreg::enums::RegType::REG_DWORD,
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

/// 判断快照文件是否已存在。
pub fn has_snapshot(paths: &Paths) -> bool {
    snapshot_path(paths).exists()
}

pub fn snapshot_file_size(paths: &Paths) -> u64 {
    std::fs::metadata(snapshot_path(paths)).map(|m| m.len()).unwrap_or(0)
}

pub fn snapshot_dir(paths: &Paths) -> &Path {
    &paths.data_dir
}
