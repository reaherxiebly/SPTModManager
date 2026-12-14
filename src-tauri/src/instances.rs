//! 创建 Headless 实例：软连接（目录交接点）共享游戏数据 + 配置目录实体复制。

use crate::detect::detect_project;
use crate::error::{AppError, AppResult};
use crate::util::{copy_tree_follow, normalize_path, path_exists, real_path, relative_string};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const COPY_DIRS: [&str; 3] = ["bepinex", "spt_runtime", "spt"];
const SKIP_CONTENT: [&str; 1] = ["logs"];

type Logger = Box<dyn Fn(String) + Send>;

pub async fn create_instance(
    src: &str,
    dst: &str,
    mode: &str,
    log: Logger,
) -> AppResult<Value> {
    let src_path = normalize_path(Path::new(src));
    let dst_path = normalize_path(Path::new(dst));
    if crate::util::same_location(&src_path, &dst_path) {
        return Err(AppError::new("目标不能与主端相同（含经符号链接/交接点指向同一目录的情况）"));
    }
    if crate::util::is_under(&src_path, &dst_path)
        || crate::util::is_under(&real_path(&src_path), &real_path(&dst_path))
    {
        return Err(AppError::new("目标不能在主端目录内部"));
    }
    let detected = detect_project(&src_path.to_string_lossy()).await;
    if !detected.valid {
        return Err(AppError::new("主端目录无效"));
    }
    if dst_path.exists() {
        if !crate::util::dir_is_empty(&dst_path).await {
            return Err(AppError::new(format!("目标文件夹必须为空: {}", dst_path.display())));
        }
    } else {
        tokio::fs::create_dir_all(&dst_path).await?;
    }

    let mut entries = tokio::fs::read_dir(&src_path).await?;
    while let Some(entry) = entries.next_entry().await? {
        // 主端里本身就是链接的目录/文件（用户自建的共享布局）按其指向的实际内容处理。
        let Some(kind) = crate::util::entry_type(&entry).await else {
            log(format!("跳过断开的链接: {}", entry.file_name().to_string_lossy()));
            continue;
        };
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_lowercase();
        let from = entry.path();
        // 交接点/硬链接都指向真实位置，避免“链接套链接”或硬链接到符号链接文件本身。
        let real_from = real_path(&from);
        let to = dst_path.join(&name);
        if kind.is_dir() {
            if COPY_DIRS.contains(&lower.as_str()) {
                log(format!("实体复制 (配置独立): {name}"));
                let mut written = Vec::new();
                copy_tree_follow(&from, &to, &dst_path, &mut written).await?;
                log(format!("{name} 完成, {} 个文件", written.len()));
            } else if SKIP_CONTENT.contains(&lower.as_str()) {
                tokio::fs::create_dir_all(&to).await?;
                log(format!("空目录: {name}"));
            } else if mode == "symlink" {
                tokio::fs::create_dir_all(&to).await?;
                create_junction(&real_from, &to)?;
                log(format!("软连接: {name}"));
            } else {
                log(format!("复制目录: {name}"));
                let mut written = Vec::new();
                copy_tree_follow(&from, &to, &dst_path, &mut written).await?;
                log(format!("{name} 完成, {} 个文件", written.len()));
            }
        } else if kind.is_file() {
            if mode == "symlink" {
                if std::fs::hard_link(&real_from, &to).is_err() {
                    tokio::fs::copy(&from, &to).await?;
                    log(format!("复制 (硬链接失败回退): {name}"));
                }
            } else {
                tokio::fs::copy(&from, &to).await?;
            }
        }
    }

    let result = detect_project(&dst_path.to_string_lossy()).await;
    let mut notes = Vec::new();
    if !path_exists(&dst_path.join("FikaHeadlessManager.exe")) {
        notes.push("目标缺少 FikaHeadlessManager.exe —— 请用 Fika-Installer 在该目录执行 Install Fika Headless, 或从原 Headless 目录复制该文件".to_string());
    }
    if mode == "symlink" {
        notes.push("软连接模式: 游戏数据与主端共享 (节省约 50GB); BepInEx 与 SPT_Runtime / SPT 实体复制, 两端配置互不影响".to_string());
    }
    Ok(json!({ "detected": result, "notes": notes }))
}

/// 创建目录交接点（junction），无需管理员权限。
pub fn create_junction(target: &Path, link: &Path) -> AppResult<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;

    const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
    const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
    const GENERIC_WRITE: u32 = 0x4000_0000;

    let substitute: Vec<u16> = format!("\\??\\{}", normalize_path(target).display())
        .encode_utf16()
        .collect();
    let print: Vec<u16> = normalize_path(target)
        .to_string_lossy()
        .encode_utf16()
        .collect();

    // REPARSE_DATA_BUFFER.MountPointReparseBuffer：4 个 USHORT 之后紧跟 PathBuffer。
    // 注意交接点没有 Flags 字段（那是 SymbolicLinkReparseBuffer 才有的），多写会被系统判为无效缓冲区。
    let path_bytes = (substitute.len() + 1 + print.len() + 1) * 2;
    let reparse_data_length = 8 + path_bytes;
    let mut buffer = vec![0u8; 8 + reparse_data_length];
    buffer[0..4].copy_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    buffer[4..6].copy_from_slice(&(reparse_data_length as u16).to_le_bytes());
    buffer[6..8].copy_from_slice(&0u16.to_le_bytes()); // Reserved
    buffer[8..10].copy_from_slice(&0u16.to_le_bytes()); // SubstituteNameOffset
    buffer[10..12].copy_from_slice(&((substitute.len() * 2) as u16).to_le_bytes());
    buffer[12..14].copy_from_slice(&(((substitute.len() + 1) * 2) as u16).to_le_bytes()); // PrintNameOffset
    buffer[14..16].copy_from_slice(&((print.len() * 2) as u16).to_le_bytes());
    let mut offset = 16;
    for unit in substitute.iter().chain(std::iter::once(&0u16)).chain(print.iter()).chain(std::iter::once(&0u16)) {
        buffer[offset..offset + 2].copy_from_slice(&unit.to_le_bytes());
        offset += 2;
    }

    let wide: Vec<u16> = link
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let handle = CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
        .map_err(|e| AppError::new(format!("创建交接点失败: {e}")))?;
        let mut returned = 0u32;
        let result = DeviceIoControl(
            handle,
            FSCTL_SET_REPARSE_POINT,
            Some(buffer.as_ptr() as *const core::ffi::c_void),
            buffer.len() as u32,
            None,
            0,
            Some(&mut returned),
            None,
        );
        let _ = CloseHandle(handle);
        result.map_err(|e| AppError::new(format!("写入交接点失败: {e}")))?;
    }
    Ok(())
}

pub fn instance_dirs(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(mut entries) = std::fs::read_dir(root) {
        while let Some(Ok(entry)) = entries.next() {
            out.push(entry.path());
        }
    }
    out
}

pub fn relative(path: &Path, root: &Path) -> String {
    relative_string(root, path)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn symlink_mode_shares_game_data_and_copies_linked_plugins() -> AppResult<()> {
        let root = std::env::temp_dir().join(format!("spt-instance-{}", crate::util::uid()));
        let main = root.join("main");
        let shared_plugins = root.join("shared-plugins");
        tokio::fs::create_dir_all(main.join("EscapeFromTarkov_Data")).await?;
        tokio::fs::write(main.join("EscapeFromTarkov_Data").join("data.bin"), b"d").await?;
        tokio::fs::write(main.join("EscapeFromTarkov.exe"), b"exe").await?;
        tokio::fs::write(main.join("doorstop_config.ini"), b"main").await?;
        tokio::fs::create_dir_all(main.join(r"SPT\user\mods")).await?;
        tokio::fs::create_dir_all(main.join("BepInEx")).await?;
        tokio::fs::create_dir_all(shared_plugins.join("Mod")).await?;
        tokio::fs::write(shared_plugins.join("Mod").join("m.dll"), b"m").await?;
        tokio::fs::create_dir_all(main.join(r"BepInEx\plugins")).await?;
        create_junction(&shared_plugins, &main.join(r"BepInEx\plugins"))?;

        let dst = root.join("headless");
        // 目标经交接点指回主端时应被拒绝
        let alias = root.join("alias");
        tokio::fs::create_dir_all(&alias).await?;
        create_junction(&main, &alias)?;
        assert!(create_instance(&main.to_string_lossy(), &alias.to_string_lossy(), "symlink", Box::new(|_| {})).await.is_err());

        create_instance(&main.to_string_lossy(), &dst.to_string_lossy(), "symlink", Box::new(|_| {})).await?;
        assert!(crate::util::is_link(&dst.join("EscapeFromTarkov_Data")));
        assert!(dst.join("EscapeFromTarkov_Data").join("data.bin").exists());
        // BepInEx 实体复制，主端里以交接点共享的 plugins 内容也要复制过来
        assert!(!crate::util::is_link(&dst.join(r"BepInEx\plugins")));
        assert!(dst.join(r"BepInEx\plugins\Mod\m.dll").exists());
        // 根目录文件是硬链接；之后往 Headless 端安装同名文件不能改到主端
        assert_eq!(crate::util::hard_link_count(&dst.join("doorstop_config.ini")), 2);
        let incoming = root.join("incoming.ini");
        tokio::fs::write(&incoming, b"headless").await?;
        crate::util::copy_file_retry_dxgi(&incoming, &dst.join("doorstop_config.ini")).await?;
        assert_eq!(tokio::fs::read(main.join("doorstop_config.ini")).await?, b"main");

        crate::util::remove_link(&alias).await?;
        crate::util::remove_link(&dst.join("EscapeFromTarkov_Data")).await?;
        crate::util::remove_link(&main.join(r"BepInEx\plugins")).await?;
        tokio::fs::remove_dir_all(root).await?;
        Ok(())
    }
}
