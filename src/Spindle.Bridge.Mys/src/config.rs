use crate::error::MysError;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use uuid::Uuid;

pub const APP_VERSION: &str = "2.121.0";
pub const CLIENT_TYPE: &str = "2";
pub const VERIFY_KEY_PROD: &str = "bll8iq97cem8";
pub const VERIFY_KEY_TEST: &str = "bjqfpuepfvuo";
pub const DEFAULT_CHANNEL: &str = "miyousheluodi";

pub const BBS_API_BASE: &str = "https://bbs-api.miyoushe.com";
pub const BBS_STATIC_BASE: &str = "https://bbs-api-static.miyoushe.com";
pub const PASSPORT_API_BASE: &str = "https://passport-api.mihoyo.com";
pub const TAKUMI_API_BASE: &str = "https://api-takumi.mihoyo.com";
pub const TAKUMI_RECORD_API_BASE: &str = "https://api-takumi-record.mihoyo.com";
pub const HK4E_SDK_BASE: &str = "https://hk4e-sdk.mihoyo.com";
pub const GACHA_API_CN_BASE: &str = "https://public-operation-hk4e.mihoyo.com";
pub const GACHA_API_OS_BASE: &str = "https://public-operation-hk4e-sg.hoyoverse.com";
pub const PASSPORT_SDK_VERSION: &str = "2.44.0";
pub const PASSPORT_GAME_BIZ: &str = "bbs_cn";
pub const QR_LOGIN_APP_ID: &str = "4";
pub const REFERER_APP: &str = "https://app.mihoyo.com";
pub const USER_AGENT_APP: &str = "okhttp/4.12.0";
pub const USER_AGENT_WEB: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

// Miyoushe 2.121.0 decoded salts (public client constants).
pub const SALT_HTTP_V1: &str = "7844220d13c4e77bdbe154d95147d8d6";
pub const SALT_JS_DS1: &str = "d07ea534b4de60624e6fdeaab893c2f6";
pub const SALT_HTTP_V2: &str = "t0qEgfub6cvueAPgR5m9aQWWVciEer7v";
pub const SALT_JS_V2: &str = "xV8v4Qu54lUKrEYFZkJhB8cuOh9Asafs";
pub const SALT_ACCOUNT_PROD: &str = "JwYDpKvLj6MrMqqYU6jTKF17KNO2PXoS";
pub const SALT_ACCOUNT_DEV: &str = "IZPgfb0dRPtBeLuFkdDznSZ6f4wWt6y2";

/// Paths where `DSHeaderInterceptor` automatically upgrades signing to `DS_V2`.
pub const DEFAULT_V2_PATHS: &[&str] = &[
    "/apihub/app/api/signIn",
    "/game_record/app/genshin/aapi/widget/v2",
    "/game_record/app/hkrpg/aapi/widget",
];

/// Configurable salt set for Miyoushe DS signing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaltSet {
    pub http_v1: String,
    pub js_ds1: String,
    pub http_v2: String,
    pub js_v2: String,
    pub account_prod: String,
    pub account_dev: String,
}

impl Default for SaltSet {
    fn default() -> Self {
        Self {
            http_v1: SALT_HTTP_V1.to_string(),
            js_ds1: SALT_JS_DS1.to_string(),
            http_v2: SALT_HTTP_V2.to_string(),
            js_v2: SALT_JS_V2.to_string(),
            account_prod: SALT_ACCOUNT_PROD.to_string(),
            account_dev: SALT_ACCOUNT_DEV.to_string(),
        }
    }
}

/// Device metadata sent via `x-rpc-*` headers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceProfile {
    pub device_id: String,
    pub device_fp: String,
    pub device_model: String,
    pub device_name: String,
    pub sys_version: String,
    pub channel: String,
    pub h265_supported: bool,
}

impl Default for DeviceProfile {
    fn default() -> Self {
        Self {
            device_id: Uuid::new_v4().to_string(),
            device_fp: String::new(),
            device_model: "Pixel 7".to_string(),
            device_name: "Pixel 7".to_string(),
            sys_version: "14".to_string(),
            channel: DEFAULT_CHANNEL.to_string(),
            h265_supported: true,
        }
    }
}

/// Load a persisted per-installation UUIDv4 device ID, creating and storing one if absent.
pub fn load_or_create_device_id(path: &Path) -> Result<String, MysError> {
    if let Ok(existing) = fs::read_to_string(path) {
        let trimmed = existing.trim();
        if !trimmed.is_empty() && Uuid::parse_str(trimmed).is_ok() {
            return Ok(trimmed.to_string());
        }
    }
    let id = Uuid::new_v4().to_string();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| MysError::Io(e.to_string()))?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, id.as_bytes()).map_err(|e| MysError::Io(e.to_string()))?;
    fs::rename(&tmp, path).map_err(|e| MysError::Io(e.to_string()))?;
    Ok(id)
}

/// Client configuration for `MysClient`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MysConfig {
    pub app_version: String,
    pub client_type: String,
    pub verify_key: String,
    pub salts: SaltSet,
    pub v2_paths: Vec<String>,
    pub device: DeviceProfile,
    pub bbs_base_url: String,
    pub static_base_url: String,
    pub passport_base_url: String,
    pub takumi_base_url: String,
    pub takumi_record_base_url: String,
    pub hk4e_sdk_base_url: String,
    pub gacha_cn_base_url: String,
    pub gacha_os_base_url: String,
    pub passport_game_biz: String,
    pub passport_sdk_version: String,
    pub lifecycle_id: String,
    pub timeout_secs: u64,
}

impl Default for MysConfig {
    fn default() -> Self {
        Self {
            app_version: APP_VERSION.to_string(),
            client_type: CLIENT_TYPE.to_string(),
            verify_key: VERIFY_KEY_PROD.to_string(),
            salts: SaltSet::default(),
            v2_paths: DEFAULT_V2_PATHS.iter().map(|s| (*s).to_string()).collect(),
            device: DeviceProfile::default(),
            bbs_base_url: BBS_API_BASE.to_string(),
            static_base_url: BBS_STATIC_BASE.to_string(),
            passport_base_url: PASSPORT_API_BASE.to_string(),
            takumi_base_url: TAKUMI_API_BASE.to_string(),
            takumi_record_base_url: TAKUMI_RECORD_API_BASE.to_string(),
            hk4e_sdk_base_url: HK4E_SDK_BASE.to_string(),
            gacha_cn_base_url: GACHA_API_CN_BASE.to_string(),
            gacha_os_base_url: GACHA_API_OS_BASE.to_string(),
            passport_game_biz: PASSPORT_GAME_BIZ.to_string(),
            passport_sdk_version: PASSPORT_SDK_VERSION.to_string(),
            lifecycle_id: String::new(),
            timeout_secs: 15,
        }
    }
}
