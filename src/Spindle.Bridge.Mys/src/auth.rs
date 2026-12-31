use crate::error::MysError;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs;
use std::path::Path;

/// Miyoushe authentication credentials.
///
/// BBS API requests require `stuid`, `stoken`, and `mid` sent via `cookie: stuid=...;stoken=...;mid=...;`.
/// Sending only `cookie_token_v2` causes `retcode = -100`.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MysCredentials {
    pub stuid: String,
    pub stoken: String,
    pub mid: String,
    pub cookie_token_v2: Option<String>,
    pub ltoken_v2: Option<String>,
    pub account_mid_v2: Option<String>,
}

fn mask_secret(value: &str) -> String {
    if value.is_empty() {
        "<empty>".to_string()
    } else {
        format!("<redacted len={}>", value.len())
    }
}

impl fmt::Debug for MysCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MysCredentials")
            .field("stuid", &mask_secret(&self.stuid))
            .field("stoken", &mask_secret(&self.stoken))
            .field("mid", &mask_secret(&self.mid))
            .field(
                "cookie_token_v2",
                &self.cookie_token_v2.as_deref().map(mask_secret),
            )
            .field("ltoken_v2", &self.ltoken_v2.as_deref().map(mask_secret))
            .field(
                "account_mid_v2",
                &self.account_mid_v2.as_deref().map(mask_secret),
            )
            .finish()
    }
}

impl MysCredentials {
    /// True when `stuid`, `stoken`, and `mid` are all non-empty.
    pub fn is_bbs_ready(&self) -> bool {
        !self.stuid.trim().is_empty()
            && !self.stoken.trim().is_empty()
            && !self.mid.trim().is_empty()
    }

    /// Format the lowercase `cookie` header expected by `bbs-api.miyoushe.com`.
    pub fn to_bbs_cookie_header(&self) -> Result<String, MysError> {
        if !self.is_bbs_ready() {
            return Err(MysError::InvalidConfig(
                "缺少 stuid / stoken / mid，无法构造 BBS Cookie 头".to_string(),
            ));
        }
        Ok(format!(
            "stuid={};stoken={};mid={};",
            self.stuid.trim(),
            self.stoken.trim(),
            self.mid.trim()
        ))
    }

    /// Format optional webview cookie header when `cookie_token_v2` or `ltoken_v2` is present.
    pub fn to_web_cookie_header(&self) -> Option<String> {
        let mut parts = Vec::new();
        if !self.stuid.trim().is_empty() {
            parts.push(format!("account_id_v2={}", self.stuid.trim()));
        }
        if let Some(ref mid) = self.account_mid_v2 {
            if !mid.trim().is_empty() {
                parts.push(format!("account_mid_v2={}", mid.trim()));
            }
        }
        if let Some(ref ct) = self.cookie_token_v2 {
            if !ct.trim().is_empty() {
                parts.push(format!("cookie_token_v2={}", ct.trim()));
            }
        }
        if let Some(ref lt) = self.ltoken_v2 {
            if !lt.trim().is_empty() {
                parts.push(format!("ltoken_v2={}", lt.trim()));
            }
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join("; ") + ";")
        }
    }

    /// Parse a semicolon-separated cookie string into [`MysCredentials`].
    pub fn parse_cookie_string(raw: &str) -> Self {
        let mut creds = Self::default();
        for segment in raw.split(';') {
            let trimmed = segment.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Some((key, value)) = trimmed.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            match key {
                "stuid" | "ltuid" | "account_id" | "account_id_v2" | "ltuid_v2" => {
                    if key == "stuid" || creds.stuid.is_empty() {
                        creds.stuid = value.to_string();
                    }
                }
                "stoken" | "stoken_v2" => {
                    if key == "stoken" || creds.stoken.is_empty() {
                        creds.stoken = value.to_string();
                    }
                }
                "mid" => creds.mid = value.to_string(),
                "account_mid_v2" => {
                    creds.account_mid_v2 = Some(value.to_string());
                    if creds.mid.is_empty() {
                        creds.mid = value.to_string();
                    }
                }
                "cookie_token_v2" => creds.cookie_token_v2 = Some(value.to_string()),
                "ltoken_v2" => creds.ltoken_v2 = Some(value.to_string()),
                _ => {}
            }
        }
        creds
    }

    /// Human-readable summary that never exposes secret token values.
    pub fn redacted_summary(&self) -> String {
        format!(
            "bbs_ready={}, stuid={}, stoken={}, mid={}, has_cookie_token_v2={}, has_ltoken_v2={}",
            self.is_bbs_ready(),
            mask_secret(&self.stuid),
            mask_secret(&self.stoken),
            mask_secret(&self.mid),
            self.cookie_token_v2.as_deref().is_some_and(|s| !s.is_empty()),
            self.ltoken_v2.as_deref().is_some_and(|s| !s.is_empty()),
        )
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct ProtectedEnvelope {
    format: String,
    payload: String,
}

const DPAPI_FORMAT: &str = "dpapi-v1";

#[cfg(windows)]
mod dpapi {
    use super::MysError;
    use std::ptr;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    pub fn protect(plain: &[u8]) -> Result<Vec<u8>, MysError> {
        let mut input = CRYPT_INTEGER_BLOB {
            cbData: plain.len() as u32,
            pbData: plain.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &mut input,
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return Err(MysError::Crypto("DPAPI CryptProtectData 失败".to_string()));
        }
        let slice = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) };
        let bytes = slice.to_vec();
        unsafe {
            LocalFree(output.pbData as _);
        }
        Ok(bytes)
    }

    pub fn unprotect(cipher: &[u8]) -> Result<Vec<u8>, MysError> {
        let mut input = CRYPT_INTEGER_BLOB {
            cbData: cipher.len() as u32,
            pbData: cipher.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &mut input,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return Err(MysError::Crypto("DPAPI CryptUnprotectData 失败".to_string()));
        }
        let slice = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) };
        let bytes = slice.to_vec();
        unsafe {
            LocalFree(output.pbData as _);
        }
        Ok(bytes)
    }
}

/// Encrypt and atomically save any JSON-serializable value to `path` using Windows DPAPI.
pub fn save_json_protected<T: Serialize>(path: &Path, value: &T) -> Result<(), MysError> {
    #[cfg(windows)]
    {
        use base64::engine::general_purpose::STANDARD;
        use base64::Engine;

        let json = serde_json::to_vec(value).map_err(|e| MysError::Json(e.to_string()))?;
        let encrypted = dpapi::protect(&json)?;
        let env = ProtectedEnvelope {
            format: DPAPI_FORMAT.to_string(),
            payload: STANDARD.encode(encrypted),
        };
        let out = serde_json::to_vec_pretty(&env).map_err(|e| MysError::Json(e.to_string()))?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| MysError::Io(e.to_string()))?;
        }
        let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
        fs::write(&tmp, &out).map_err(|e| MysError::Io(e.to_string()))?;
        if let Err(e) = fs::rename(&tmp, path) {
            if path.exists() {
                let _ = fs::remove_file(path);
                fs::rename(&tmp, path).map_err(|e2| {
                    let _ = fs::remove_file(&tmp);
                    MysError::Io(e2.to_string())
                })?;
            } else {
                let _ = fs::remove_file(&tmp);
                return Err(MysError::Io(e.to_string()));
            }
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (path, value);
        Err(MysError::Crypto("当前平台不支持 Windows DPAPI".to_string()))
    }
}

/// Load and decrypt any JSON-deserializable value previously written by [`save_json_protected`].
/// Returns `Ok(None)` if `path` does not exist.
pub fn load_json_protected<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, MysError> {
    if !path.exists() {
        return Ok(None);
    }
    #[cfg(windows)]
    {
        use base64::engine::general_purpose::STANDARD;
        use base64::Engine;

        let raw = fs::read_to_string(path).map_err(|e| MysError::Io(e.to_string()))?;
        let env: ProtectedEnvelope =
            serde_json::from_str(&raw).map_err(|e| MysError::Json(e.to_string()))?;
        if env.format != DPAPI_FORMAT {
            return Err(MysError::Crypto(format!(
                "不支持的凭证封装格式: {}",
                env.format
            )));
        }
        let cipher = STANDARD
            .decode(env.payload.trim())
            .map_err(|e| MysError::Crypto(format!("Base64 解码失败: {e}")))?;
        let plain = dpapi::unprotect(&cipher)?;
        let value: T =
            serde_json::from_slice(&plain).map_err(|e| MysError::Json(e.to_string()))?;
        Ok(Some(value))
    }
    #[cfg(not(windows))]
    {
        Err(MysError::Crypto("当前平台不支持 Windows DPAPI".to_string()))
    }
}

/// Encrypt and atomically save credentials to `path` using Windows DPAPI.
pub fn save_credentials_protected(path: &Path, creds: &MysCredentials) -> Result<(), MysError> {
    save_json_protected(path, creds)
}

/// Load and decrypt credentials previously written by [`save_credentials_protected`].
/// Returns `Ok(None)` if `path` does not exist.
pub fn load_credentials_protected(path: &Path) -> Result<Option<MysCredentials>, MysError> {
    load_json_protected(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cookie_string_and_formats_bbs_header() {
        let raw = "account_id_v2=10000001; stoken=v2_dummy_stoken; account_mid_v2=dummy_mid; cookie_token_v2=dummy_ct;";
        let creds = MysCredentials::parse_cookie_string(raw);
        assert!(creds.is_bbs_ready());
        assert_eq!(
            creds.to_bbs_cookie_header().expect("header"),
            "stuid=10000001;stoken=v2_dummy_stoken;mid=dummy_mid;"
        );
        assert_eq!(creds.cookie_token_v2.as_deref(), Some("dummy_ct"));
    }

    #[test]
    fn redacts_secrets_in_debug_and_summary() {
        let creds = MysCredentials {
            stuid: "123456789".to_string(),
            stoken: "super_secret_stoken_value".to_string(),
            mid: "secret_mid_val".to_string(),
            cookie_token_v2: Some("secret_cookie_tok".to_string()),
            ltoken_v2: None,
            account_mid_v2: None,
        };
        let dbg = format!("{creds:?}");
        let summary = creds.redacted_summary();
        for secret in [
            "123456789",
            "super_secret_stoken_value",
            "secret_mid_val",
            "secret_cookie_tok",
        ] {
            assert!(!dbg.contains(secret), "debug leaked secret: {secret}");
            assert!(!summary.contains(secret), "summary leaked secret: {secret}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_roundtrip_saves_and_loads_credentials() {
        let dir = std::env::temp_dir().join(format!("spindle-mys-dpapi-{}", uuid::Uuid::new_v4()));
        let path = dir.join("creds.dat");
        let original = MysCredentials {
            stuid: "99990001".to_string(),
            stoken: "v2_dummy_dpapi_token".to_string(),
            mid: "dummy_mid_001".to_string(),
            cookie_token_v2: Some("dummy_ct_001".to_string()),
            ltoken_v2: Some("dummy_lt_001".to_string()),
            account_mid_v2: Some("dummy_mid_001".to_string()),
        };

        assert!(load_credentials_protected(&path).expect("missing ok").is_none());
        save_credentials_protected(&path, &original).expect("save ok");
        let disk_text = fs::read_to_string(&path).expect("read raw");
        assert!(!disk_text.contains("v2_dummy_dpapi_token"));

        let loaded = load_credentials_protected(&path)
            .expect("load ok")
            .expect("some creds");
        assert_eq!(loaded, original);

        let mut updated = original.clone();
        updated.stoken = "v2_dummy_dpapi_token_updated".to_string();
        save_credentials_protected(&path, &updated).expect("overwrite ok");
        let reloaded = load_credentials_protected(&path)
            .expect("reload ok")
            .expect("some updated creds");
        assert_eq!(reloaded, updated);

        let _ = fs::remove_dir_all(&dir);
    }
}
