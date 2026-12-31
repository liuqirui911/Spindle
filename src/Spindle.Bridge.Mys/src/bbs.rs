use crate::client::MysClient;
use crate::ds::DsType;
use crate::error::MysError;
use crate::models::{
    GameRole, GenshinWidgetData, GenshinWidgetExpedition, MissionState, SignInResult, SignInStatus,
    UserFullInfo,
};
use serde_json::Value;

impl MysClient {
    /// Check daily BBS sign-in status for the given game (`gids = 2` for Genshin Impact).
    pub async fn query_sign_in_status(&self, gids: u32) -> Result<SignInStatus, MysError> {
        let gids_str = gids.to_string();
        let raw = self
            .get_bbs_raw(
                "/apihub/sapi/querySignInStatus",
                &[("gids", &gids_str)],
                DsType::Auto,
                None,
            )
            .await?;
        let is_signed = raw
            .get("is_signed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let total_sign_day = raw.get("total_sign_day").and_then(Value::as_i64);
        Ok(SignInStatus {
            is_signed,
            total_sign_day,
            raw,
        })
    }

    /// Perform daily BBS sign-in for the given game (`DS_V2` selected automatically by path whitelist).
    pub async fn sign_in(&self, gids: u32) -> Result<SignInResult, MysError> {
        let body = format!(r#"{{"gids":"{gids}"}}"#);
        let raw = self
            .post_bbs_raw("/apihub/app/api/signIn", &[], Some(&body), DsType::Auto, None)
            .await?;
        let points = raw.get("points").and_then(Value::as_i64).unwrap_or(0);
        Ok(SignInResult { points, raw })
    }

    /// Fetch full profile information for a Miyoushe user UID.
    pub async fn get_user_full_info(&self, uid: &str) -> Result<UserFullInfo, MysError> {
        let raw = self
            .get_bbs_raw(
                "/user/api/getUserFullInfo",
                &[("uid", uid)],
                DsType::Auto,
                None,
            )
            .await?;
        let info = raw.get("user_info").unwrap_or(&raw);
        let parsed_uid = match info.get("uid") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => uid.to_string(),
        };
        let nickname = info
            .get("nickname")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let avatar_url = info
            .get("avatar_url")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let introduce = info
            .get("introduce")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let level = info
            .pointer("/level_exp/level")
            .or_else(|| info.get("level"))
            .and_then(Value::as_i64);
        Ok(UserFullInfo {
            uid: parsed_uid,
            nickname,
            avatar_url,
            introduce,
            level,
            raw,
        })
    }

    /// Fetch BBS daily mission state for the authenticated user.
    pub async fn get_user_missions_state(&self) -> Result<MissionState, MysError> {
        let raw = self
            .get_bbs_raw("/apihub/sapi/getUserMissionsState", &[], DsType::Auto, None)
            .await?;
        Ok(MissionState { raw })
    }

    /// List bound game roles using the active `stoken` cookie.
    pub async fn get_user_game_roles_by_stoken(
        &self,
        game_biz: Option<&str>,
    ) -> Result<Vec<GameRole>, MysError> {
        let query: Vec<(&str, &str)> = match game_biz {
            Some(biz) if !biz.trim().is_empty() => vec![("game_biz", biz.trim())],
            _ => Vec::new(),
        };
        let raw = self
            .get_signed_raw(
                &self.config().takumi_base_url,
                "/binding/api/getUserGameRolesByStoken",
                &query,
                DsType::Auto,
                None,
            )
            .await?;
        let list = raw
            .get("list")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new()));
        serde_json::from_value(list).map_err(|e| MysError::Json(e.to_string()))
    }

    /// Fetch Genshin Impact widget v2 snapshot (resin, daily tasks, home coin, expeditions).
    ///
    /// Automatically signed with single-MD5 `DS_V2` via `DEFAULT_V2_PATHS`.
    pub async fn get_genshin_widget_v2(&self) -> Result<GenshinWidgetData, MysError> {
        let raw = self
            .get_signed_raw(
                &self.config().takumi_record_base_url,
                "/game_record/app/genshin/aapi/widget/v2",
                &[],
                DsType::Auto,
                None,
            )
            .await?;
        let expeditions: Vec<GenshinWidgetExpedition> = raw
            .get("expeditions")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(|e| MysError::Json(e.to_string()))?
            .unwrap_or_default();
        let recovery = match raw.get("resin_recovery_time") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => "0".to_string(),
        };
        Ok(GenshinWidgetData {
            current_resin: raw.get("current_resin").and_then(Value::as_i64).unwrap_or(0),
            max_resin: raw.get("max_resin").and_then(Value::as_i64).unwrap_or(200),
            resin_recovery_time: recovery,
            finished_task_num: raw
                .get("finished_task_num")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            total_task_num: raw
                .get("total_task_num")
                .and_then(Value::as_i64)
                .unwrap_or(4),
            is_extra_task_reward_received: raw
                .get("is_extra_task_reward_received")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            current_home_coin: raw
                .get("current_home_coin")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            max_home_coin: raw
                .get("max_home_coin")
                .and_then(Value::as_i64)
                .unwrap_or(2400),
            current_expedition_num: raw
                .get("current_expedition_num")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            max_expedition_num: raw
                .get("max_expedition_num")
                .and_then(Value::as_i64)
                .unwrap_or(5),
            expeditions,
            raw,
        })
    }

    /// Fetch game record summary cards for a Miyoushe user UID.
    pub async fn get_game_record_card(&self, uid: &str) -> Result<Value, MysError> {
        self.get_signed_raw(
            &self.config().takumi_record_base_url,
            "/game_record/card/api/getGameRecordCard",
            &[("uid", uid)],
            DsType::Auto,
            None,
        )
        .await
    }
}
