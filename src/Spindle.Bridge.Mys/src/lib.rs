//! MIT-licensed Miyoushe (Hyperion 2.121.0) protocol bridge for Spindle.
//!
//! Decoupled from the AGPL v3.0 `Spindle.Runtime`. Provides:
//! - DS_V1, server-accepted single-MD5 DS_V2, Porte Account SDK DS, and `int[32]` salt decoding.
//! - Canonical query sorting (`ParamsSortInterceptor` parity) and automatic `dsType` handling.
//! - Redacted `MysCredentials` parsing with optional Windows DPAPI persistence.
//! - Official Genshin Impact news feed (`活动` / `公告` / `资讯`) with memory + disk caching.
//! - Typed BBS / Genshin API helpers backed by `MysClient`.

pub mod auth;
pub mod bbs;
pub mod client;
pub mod config;
pub mod ds;
pub mod error;
pub mod gacha;
pub mod game_login;
pub mod models;
pub mod news;
pub mod passport;
pub mod rsa_crypto;

pub use auth::MysCredentials;
pub use client::MysClient;
pub use config::{DeviceProfile, MysConfig, SaltSet};
pub use ds::DsType;
pub use error::MysError;
pub use gacha::{
    extract_gacha_url_from_cache_bytes, normalize_uigf_gacha_type, parse_gacha_url, GachaLogItem,
    GachaUrlConfig, GameAuthKey, GENSHIN_GACHA_FETCH_POOLS, GENSHIN_GACHA_POOLS,
};
pub use game_login::{parse_game_qr_url, GameQrConfirmResult, GameQrTarget};
pub use models::{MiyousheNewsFeed, MiyousheNewsItem};
pub use passport::{
    render_qr_svg, AigisChallenge, CookieTokenInfo, LoginOutcome, LoginSession, PassportQrStatus,
    PassportQrTicket, QrLoginStatus, QrLoginTicket, RiskVerifyChallenge, SendCaptchaOutcome,
    SendCaptchaResult,
};
