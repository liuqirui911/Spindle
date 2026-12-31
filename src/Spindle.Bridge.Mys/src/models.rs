use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Standard Miyoushe API response envelope.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiEnvelope<T> {
    pub retcode: i64,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub data: Option<T>,
}

/// Official Miyoushe news entry (kept field-compatible with `Spindle.Launcher`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MiyousheNewsItem {
    pub post_id: String,
    pub subject: String,
    pub created_at: i64,
    pub date_label: String,
    pub url: String,
    pub cover: Option<String>,
    pub category: String,
}

/// Aggregated Genshin official news feed (活动 / 公告 / 资讯).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MiyousheNewsFeed {
    pub activity: Vec<MiyousheNewsItem>,
    pub announce: Vec<MiyousheNewsItem>,
    pub info: Vec<MiyousheNewsItem>,
    pub fetched_at_ms: u64,
    pub source_url: String,
    pub from_cache: bool,
}

/// Result of `/apihub/sapi/querySignInStatus`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignInStatus {
    pub is_signed: bool,
    pub total_sign_day: Option<i64>,
    pub raw: Value,
}

/// Result of `/apihub/app/api/signIn`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignInResult {
    pub points: i64,
    pub raw: Value,
}

/// Summary parsed from `/user/api/getUserFullInfo`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserFullInfo {
    pub uid: String,
    pub nickname: String,
    pub avatar_url: Option<String>,
    pub introduce: String,
    pub level: Option<i64>,
    pub raw: Value,
}

/// Game role entry returned by `/binding/api/getUserGameRolesByStoken`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameRole {
    #[serde(default, alias = "game_biz")]
    pub game_biz: String,
    #[serde(default)]
    pub region: String,
    #[serde(default, alias = "game_uid")]
    pub game_uid: String,
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub level: i64,
    #[serde(default, alias = "is_chosen")]
    pub is_chosen: bool,
    #[serde(default, alias = "region_name")]
    pub region_name: String,
    #[serde(default, alias = "is_official")]
    pub is_official: bool,
}

/// Expedition status inside `/game_record/app/genshin/aapi/widget/v2`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenshinWidgetExpedition {
    #[serde(default, alias = "avatar_side_icon")]
    pub avatar_side_icon: String,
    #[serde(default)]
    pub status: String,
    #[serde(default, alias = "remained_time")]
    pub remained_time: String,
}

/// Daily note / widget snapshot returned by `/game_record/app/genshin/aapi/widget/v2`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenshinWidgetData {
    pub current_resin: i64,
    pub max_resin: i64,
    pub resin_recovery_time: String,
    pub finished_task_num: i64,
    pub total_task_num: i64,
    pub is_extra_task_reward_received: bool,
    pub current_home_coin: i64,
    pub max_home_coin: i64,
    pub current_expedition_num: i64,
    pub max_expedition_num: i64,
    pub expeditions: Vec<GenshinWidgetExpedition>,
    pub raw: Value,
}

/// Wrapper for `/apihub/sapi/getUserMissionsState`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissionState {
    pub raw: Value,
}
