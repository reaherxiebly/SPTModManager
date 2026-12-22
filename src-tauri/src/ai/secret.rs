//! API Key 的加密保存：用 Windows DPAPI，绑定当前 Windows 账户，换电脑或换账户都解不开。

use crate::error::{AppError, AppResult};
use base64::Engine;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

const B64: base64::engine::general_purpose::GeneralPurpose = base64::engine::general_purpose::STANDARD;

fn run(data: &[u8], protect: bool) -> windows::core::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: input 指向的切片在调用期间有效；output 由系统分配，复制后用 LocalFree 释放。
    unsafe {
        if protect {
            CryptProtectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output)?;
        } else {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output)?;
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(output.pbData.cast()));
        Ok(bytes)
    }
}

pub fn seal(key: &str) -> AppResult<String> {
    run(key.as_bytes(), true)
        .map(|bytes| B64.encode(bytes))
        .map_err(|err| AppError::new(format!("API Key 加密失败，没有保存: {err}")))
}

/// 解密保存的 Key；空字符串表示没有填。
pub fn open(sealed: &str) -> AppResult<String> {
    if sealed.is_empty() {
        return Ok(String::new());
    }
    B64.decode(sealed)
        .ok()
        .and_then(|bytes| run(&bytes, false).ok())
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(|| AppError::new("保存的 API Key 解不开（可能换了电脑或 Windows 账户），请在「设置 › AI」里重新填写"))
}

/// 末尾 4 位。Key 太短时不显示，免得露出大半。
pub fn tail(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() < 12 {
        return String::new();
    }
    chars[chars.len() - 4..].iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip_and_are_not_stored_in_clear() {
        let sealed = seal("sk-很长的密钥-1234").unwrap();
        assert!(!sealed.contains("1234"));
        assert_eq!(open(&sealed).unwrap(), "sk-很长的密钥-1234");
        assert_eq!(open("").unwrap(), "");
        assert!(open("bm90IHNlYWxlZA==").is_err());
        assert_eq!(tail("sk-0123456789abcd"), "abcd");
        assert_eq!(tail("short"), "");
    }
}
