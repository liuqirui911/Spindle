use crate::background::{cache_root, now_ms};
use crate::models::{
    MiyousheNewsFeed, MysAccountDetail, MysAutoLoginEvent, MysQrPollResponse, MysQrStartResponse,
    MysRoleSummary, MysSavedAccountItem, MysWidgetSummary, MysWorkspaceState,
};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use spindle_bridge_mys::auth::{
    load_credentials_protected, load_json_protected, save_json_protected,
};
use spindle_bridge_mys::config::load_or_create_device_id;
use spindle_bridge_mys::{
    render_qr_svg, MysClient, MysConfig, MysCredentials, MysError, PassportQrStatus,
};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

const STORE_VERSION: u32 = 1;
static AUTO_QR_GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredMysAccount {
    id: String,
    uid: String,
    #[serde(default)]
    account_name: String,
    credentials: MysCredentials,
    #[serde(default)]
    cached_roles: Vec<MysRoleSummary>,
    #[serde(default)]
    added_at_ms: u64,
    #[serde(default)]
    last_used_at_ms: u64,
    #[serde(default)]
    game_adl_b64: Option<String>,
    #[serde(default)]
    game_adl_entries: Option<BTreeMap<String, String>>,
    #[serde(default)]
    game_adl_sha256: Option<String>,
    #[serde(default)]
    game_adl_bound_at_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MysAccountStore {
    version: u32,
    active_id: Option<String>,
    accounts: Vec<StoredMysAccount>,
}

impl Default for MysAccountStore {
    fn default() -> Self {
        Self {
            version: STORE_VERSION,
            active_id: None,
            accounts: Vec::new(),
        }
    }
}

fn disk_cache_path() -> PathBuf {
    cache_root().join("miyoushe_news.json")
}

fn launcher_config_dir() -> Result<PathBuf, String> {
    let base = dirs::config_dir().ok_or_else(|| "无法定位系统配置目录".to_string())?;
    Ok(base.join("SpindleLauncher"))
}

fn accounts_store_path() -> Result<PathBuf, String> {
    Ok(launcher_config_dir()?.join("mys_accounts.dat"))
}

fn legacy_credentials_path() -> Result<PathBuf, String> {
    Ok(launcher_config_dir()?.join("mys_credentials.dat"))
}

fn device_id_path() -> Result<PathBuf, String> {
    Ok(launcher_config_dir()?.join("mys_device_id.txt"))
}

pub fn mask_uid(uid: &str) -> String {
    let trimmed = uid.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 3 {
        return "***".to_string();
    }
    let tail: String = chars[chars.len() - 3..].iter().collect();
    format!("***{tail}")
}

/// Produce a deterministic opaque account identifier without exposing the raw UID.
pub fn account_id_for_uid(uid: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(uid.trim().as_bytes());
    let digest = hex::encode(hasher.finalize());
    format!("acc_{}", &digest[..16])
}

fn has_web_tokens(creds: &MysCredentials) -> bool {
    creds
        .cookie_token_v2
        .as_deref()
        .is_some_and(|s| !s.is_empty())
        && creds.ltoken_v2.as_deref().is_some_and(|s| !s.is_empty())
}

fn display_label_for(acc: &StoredMysAccount) -> String {
    if !acc.account_name.trim().is_empty() {
        return acc.account_name.trim().to_string();
    }
    if let Some(first_role) = acc.cached_roles.first() {
        if !first_role.nickname.trim().is_empty() {
            return first_role.nickname.trim().to_string();
        }
    }
    format!("米游社账号 {}", mask_uid(&acc.uid))
}

fn role_hint_for(acc: &StoredMysAccount) -> Option<String> {
    let first = acc.cached_roles.first()?;
    if first.region_name.trim().is_empty() {
        Some(format!("Lv.{} · {}", first.level, first.game_uid_masked))
    } else {
        Some(format!(
            "{} Lv.{} · {}",
            first.region_name, first.level, first.game_uid_masked
        ))
    }
}

fn upsert_account(
    store: &mut MysAccountStore,
    creds: MysCredentials,
    account_name: String,
    timestamp_ms: u64,
) -> String {
    let uid = creds.stuid.trim().to_string();
    let id = if uid.is_empty() {
        account_id_for_uid(&creds.mid)
    } else {
        account_id_for_uid(&uid)
    };
    let clean_name = account_name.trim().to_string();

    if let Some(existing) = store
        .accounts
        .iter_mut()
        .find(|a| a.id == id || (!uid.is_empty() && a.uid == uid))
    {
        existing.credentials = creds;
        if !clean_name.is_empty() {
            existing.account_name = clean_name;
        }
        existing.last_used_at_ms = timestamp_ms;
        let existing_id = existing.id.clone();
        store.active_id = Some(existing_id.clone());
        return existing_id;
    }

    store.accounts.push(StoredMysAccount {
        id: id.clone(),
        uid,
        account_name: clean_name,
        credentials: creds,
        cached_roles: Vec::new(),
        added_at_ms: timestamp_ms,
        last_used_at_ms: timestamp_ms,
        game_adl_b64: None,
        game_adl_entries: None,
        game_adl_sha256: None,
        game_adl_bound_at_ms: None,
    });
    store.active_id = Some(id.clone());
    id
}

fn switch_active_account(
    store: &mut MysAccountStore,
    account_id: &str,
    timestamp_ms: u64,
) -> Result<(), String> {
    let Some(acc) = store.accounts.iter_mut().find(|a| a.id == account_id) else {
        return Err("未找到指定的米游社账号".to_string());
    };
    acc.last_used_at_ms = timestamp_ms;
    store.active_id = Some(account_id.to_string());
    Ok(())
}

fn remove_account_from_store(store: &mut MysAccountStore, account_id: &str) -> bool {
    let before = store.accounts.len();
    store.accounts.retain(|a| a.id != account_id);
    let removed = store.accounts.len() < before;
    if removed && store.active_id.as_deref() == Some(account_id) {
        store.active_id = store.accounts.first().map(|a| a.id.clone());
    }
    removed
}

fn ensure_valid_active_id(store: &mut MysAccountStore) {
    if let Some(ref active) = store.active_id {
        if store.accounts.iter().any(|a| a.id == *active) {
            return;
        }
    }
    store.active_id = store.accounts.first().map(|a| a.id.clone());
}

fn load_store() -> (MysAccountStore, Option<String>) {
    let Ok(store_path) = accounts_store_path() else {
        return (
            MysAccountStore::default(),
            Some("无法定位系统配置目录".to_string()),
        );
    };

    if store_path.exists() {
        return match load_json_protected::<MysAccountStore>(&store_path) {
            Ok(Some(mut store)) => {
                ensure_valid_active_id(&mut store);
                (store, None)
            }
            Ok(None) => (MysAccountStore::default(), None),
            Err(e) => (
                MysAccountStore::default(),
                Some(format!("读取本地加密账号列表失败：{e}")),
            ),
        };
    }

    // Automatic one-time migration from legacy single-account file.
    if let Ok(legacy_path) = legacy_credentials_path() {
        if legacy_path.exists() {
            match load_credentials_protected(&legacy_path) {
                Ok(Some(creds)) if creds.is_bbs_ready() => {
                    let mut store = MysAccountStore::default();
                    upsert_account(&mut store, creds, String::new(), now_ms());
                    if save_store(&store).is_ok() {
                        let _ = fs::remove_file(&legacy_path);
                    }
                    return (store, None);
                }
                Ok(_) => {
                    let _ = fs::remove_file(&legacy_path);
                }
                Err(e) => {
                    return (
                        MysAccountStore::default(),
                        Some(format!("迁移旧版米游社登录态失败：{e}")),
                    );
                }
            }
        }
    }

    (MysAccountStore::default(), None)
}

fn save_store(store: &MysAccountStore) -> Result<(), String> {
    let path = accounts_store_path()?;
    save_json_protected(&path, store).map_err(|e| e.to_string())
}

fn build_mys_client(creds: Option<MysCredentials>) -> Result<MysClient, String> {
    let mut cfg = MysConfig::default();
    if let Ok(path) = device_id_path() {
        if let Ok(id) = load_or_create_device_id(&path) {
            cfg.device.device_id = id;
        }
    }
    MysClient::with_credentials(cfg, creds).map_err(|e| e.to_string())
}

fn stored_adl_entries(acc: &StoredMysAccount) -> Option<BTreeMap<String, Vec<u8>>> {
    let map = acc.game_adl_entries.as_ref()?;
    let mut decoded = BTreeMap::new();
    for (name, b64) in map {
        let bytes = STANDARD.decode(b64.trim()).ok()?;
        decoded.insert(name.clone(), bytes);
    }
    if crate::game_auth::is_logged_in_adl_snapshot(&decoded) {
        Some(decoded)
    } else {
        None
    }
}

fn encode_adl_entries(entries: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(k, v)| (k.clone(), STANDARD.encode(v)))
        .collect()
}

fn build_saved_items(store: &MysAccountStore, current_fp: Option<&str>) -> Vec<MysSavedAccountItem> {
    store
        .accounts
        .iter()
        .map(|acc| {
            let has_game_login = stored_adl_entries(acc).is_some();
            let matches = has_game_login
                && current_fp.is_some()
                && acc.game_adl_sha256.as_deref() == current_fp;
            MysSavedAccountItem {
                id: acc.id.clone(),
                uid_masked: mask_uid(&acc.uid),
                account_name: acc.account_name.clone(),
                display_label: display_label_for(acc),
                role_hint: role_hint_for(acc),
                has_web_tokens: has_web_tokens(&acc.credentials),
                has_game_login,
                game_login_matches_current: matches,
                is_active: store.active_id.as_deref() == Some(acc.id.as_str()),
                added_at_ms: acc.added_at_ms,
            }
        })
        .collect()
}

fn build_cached_detail(acc: &StoredMysAccount, current_fp: Option<&str>) -> MysAccountDetail {
    let has_game_login = stored_adl_entries(acc).is_some();
    let matches =
        has_game_login && current_fp.is_some() && acc.game_adl_sha256.as_deref() == current_fp;
    MysAccountDetail {
        id: acc.id.clone(),
        uid_masked: mask_uid(&acc.uid),
        account_name: display_label_for(acc),
        has_web_tokens: has_web_tokens(&acc.credentials),
        has_game_login,
        game_login_matches_current: matches,
        game_login_bound_at_ms: acc.game_adl_bound_at_ms,
        is_signed_today: None,
        roles: acc.cached_roles.clone(),
        widget: None,
        warning: None,
        refreshed_at_ms: None,
    }
}

async fn refresh_account_detail(
    acc: &mut StoredMysAccount,
    current_fp: Option<&str>,
) -> (MysAccountDetail, bool) {
    let mut detail = build_cached_detail(acc, current_fp);
    let client = match build_mys_client(Some(acc.credentials.clone())) {
        Ok(c) => c,
        Err(e) => {
            detail.warning = Some(e);
            return (detail, false);
        }
    };

    let (sign_res, roles_res, widget_res) = futures_util::join!(
        client.query_sign_in_status(2),
        client.get_user_game_roles_by_stoken(Some("hk4e_cn")),
        client.get_genshin_widget_v2(),
    );

    let mut warnings: Vec<String> = Vec::new();
    let mut roles_changed = false;

    match sign_res {
        Ok(st) => detail.is_signed_today = Some(st.is_signed),
        Err(MysError::AuthExpired(_)) => {
            warnings.push("登录态已失效，请重新扫码更新该账号".to_string());
        }
        Err(e) => warnings.push(format!("签到状态获取失败：{e}")),
    }

    match roles_res {
        Ok(roles) => {
            let mapped: Vec<MysRoleSummary> = roles
                .into_iter()
                .map(|r| MysRoleSummary {
                    region: r.region,
                    region_name: r.region_name,
                    nickname: r.nickname,
                    level: r.level,
                    game_uid_masked: mask_uid(&r.game_uid),
                })
                .collect();
            roles_changed = true;
            acc.cached_roles = mapped.clone();
            detail.roles = mapped;
            detail.account_name = display_label_for(acc);
        }
        Err(MysError::AuthExpired(_)) => {
            if !warnings.iter().any(|w| w.contains("登录态已失效")) {
                warnings.push("登录态已失效，请重新扫码更新该账号".to_string());
            }
        }
        Err(e) => warnings.push(format!("角色信息获取失败：{e}")),
    }

    match widget_res {
        Ok(w) => {
            detail.widget = Some(MysWidgetSummary {
                current_resin: w.current_resin,
                max_resin: w.max_resin,
                resin_recovery_time: w.resin_recovery_time,
                finished_task_num: w.finished_task_num,
                total_task_num: w.total_task_num,
                is_extra_task_reward_received: w.is_extra_task_reward_received,
                current_home_coin: w.current_home_coin,
                max_home_coin: w.max_home_coin,
                current_expedition_num: w.current_expedition_num,
                max_expedition_num: w.max_expedition_num,
            });
        }
        Err(MysError::AuthExpired(_)) => {
            if !warnings.iter().any(|w| w.contains("登录态已失效")) {
                warnings.push("登录态已失效，请重新扫码更新该账号".to_string());
            }
        }
        Err(e) => warnings.push(format!("实时便笺获取失败：{e}")),
    }

    if !warnings.is_empty() {
        detail.warning = Some(warnings.join("；"));
    }
    detail.refreshed_at_ms = Some(now_ms());
    (detail, roles_changed)
}

async fn materialize_workspace(
    store: &mut MysAccountStore,
    refresh_active: bool,
    store_warning: Option<String>,
) -> MysWorkspaceState {
    ensure_valid_active_id(store);
    let current_fp = crate::game_auth::current_game_adl_fingerprint();
    let active_detail = if let Some(active_id) = store.active_id.clone() {
        if let Some(acc) = store.accounts.iter_mut().find(|a| a.id == active_id) {
            if refresh_active {
                let (detail, changed) = refresh_account_detail(acc, current_fp.as_deref()).await;
                if changed {
                    let _ = save_store(store);
                }
                Some(detail)
            } else {
                Some(build_cached_detail(acc, current_fp.as_deref()))
            }
        } else {
            None
        }
    } else {
        None
    };

    MysWorkspaceState {
        active_account_id: store.active_id.clone(),
        accounts: build_saved_items(store, current_fp.as_deref()),
        active_detail,
        current_game_login_present: current_fp.is_some(),
        store_warning,
    }
}

pub(crate) fn load_client_for_account(account_id: Option<&str>) -> Result<(MysClient, String), String> {
    let (store, _) = load_store();
    let target_id = account_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(store.active_id.as_deref())
        .ok_or_else(|| "尚未添加米游社账号，请先前往「米游社」页面扫码登录".to_string())?;
    let acc = store
        .accounts
        .iter()
        .find(|a| a.id == target_id)
        .ok_or_else(|| "未找到指定的米游社账号".to_string())?;
    if !acc.credentials.is_bbs_ready() {
        return Err("当前米游社账号登录态不完整，请重新扫码".to_string());
    }
    let label = display_label_for(acc);
    let client = build_mys_client(Some(acc.credentials.clone()))?;
    Ok((client, label))
}

pub async fn fetch_news_feed(force_refresh: bool) -> Result<MiyousheNewsFeed, String> {
    spindle_bridge_mys::news::fetch_news_feed(Some(&disk_cache_path()), force_refresh)
        .await
        .map_err(|e| e.to_string())
}

pub async fn get_workspace_state(refresh_active: bool) -> Result<MysWorkspaceState, String> {
    let (mut store, warn) = load_store();
    Ok(materialize_workspace(&mut store, refresh_active, warn).await)
}

pub async fn switch_account(
    account_id: &str,
    refresh_live: bool,
) -> Result<MysWorkspaceState, String> {
    let (mut store, warn) = load_store();
    switch_active_account(&mut store, account_id, now_ms())?;
    save_store(&store)?;
    Ok(materialize_workspace(&mut store, refresh_live, warn).await)
}

pub async fn remove_account(account_id: &str) -> Result<MysWorkspaceState, String> {
    let (mut store, warn) = load_store();
    if !remove_account_from_store(&mut store, account_id) {
        return Err("未找到要移除的米游社账号".to_string());
    }
    save_store(&store)?;
    Ok(materialize_workspace(&mut store, false, warn).await)
}

pub async fn create_qr_login() -> Result<MysQrStartResponse, String> {
    let client = build_mys_client(None)?;
    let qr = client
        .create_passport_qr_login()
        .await
        .map_err(|e| e.to_string())?;
    let svg = render_qr_svg(&qr.url, 220).map_err(|e| e.to_string())?;
    let data_url = format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg.as_bytes()));
    Ok(MysQrStartResponse {
        ticket: qr.ticket,
        qr_svg_data_url: data_url,
        expires_in_secs: 120,
    })
}

pub async fn poll_qr_login(ticket: &str) -> Result<MysQrPollResponse, String> {
    let client = build_mys_client(None)?;
    match client
        .query_passport_qr_login(ticket)
        .await
        .map_err(|e| e.to_string())?
    {
        PassportQrStatus::Created => Ok(MysQrPollResponse {
            status: "created".to_string(),
            workspace: None,
            added_account_id: None,
        }),
        PassportQrStatus::Scanned => Ok(MysQrPollResponse {
            status: "scanned".to_string(),
            workspace: None,
            added_account_id: None,
        }),
        PassportQrStatus::Expired => Ok(MysQrPollResponse {
            status: "expired".to_string(),
            workspace: None,
            added_account_id: None,
        }),
        PassportQrStatus::Confirmed(session) => {
            let account_name = session.account_name.clone();
            let mut creds = session.to_credentials();
            // Best-effort web token exchange; core BBS features work directly with stoken.
            let _ = client.complete_web_tokens(&mut creds).await;
            let (mut store, _) = load_store();
            let added_id = upsert_account(&mut store, creds, account_name, now_ms());
            save_store(&store)?;
            let workspace = materialize_workspace(&mut store, true, None).await;
            Ok(MysQrPollResponse {
                status: "confirmed".to_string(),
                workspace: Some(workspace),
                added_account_id: Some(added_id),
            })
        }
    }
}

pub async fn daily_sign_in(account_id: Option<&str>) -> Result<String, String> {
    let (store, _) = load_store();
    let target_id = account_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(store.active_id.as_deref())
        .ok_or_else(|| "尚未添加米游社账号".to_string())?;
    let acc = store
        .accounts
        .iter()
        .find(|a| a.id == target_id)
        .ok_or_else(|| "未找到指定的米游社账号".to_string())?;
    if !acc.credentials.is_bbs_ready() {
        return Err("该账号登录态不完整，请重新扫码".to_string());
    }
    let client = build_mys_client(Some(acc.credentials.clone()))?;
    match client.sign_in(2).await {
        Ok(res) => Ok(format!("签到成功，获得 {} 米游币", res.points)),
        Err(MysError::AlreadySignedIn(_)) => Ok("今日已完成签到".to_string()),
        Err(e) => Err(e.to_string()),
    }
}

pub async fn bind_current_game_login(
    account_id: Option<&str>,
) -> Result<MysWorkspaceState, String> {
    let entries = crate::game_auth::read_current_game_adl_snapshot()?.ok_or_else(|| {
        "未检测到有效的原神已登录状态（当前为空/已登出占位值），请先在游戏内成功登录该账号后再绑定"
            .to_string()
    })?;
    let fp = crate::game_auth::adl_snapshot_fingerprint(&entries);
    let encoded = encode_adl_entries(&entries);

    let (mut store, warn) = load_store();
    let target_id = account_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(store.active_id.as_deref())
        .ok_or_else(|| "尚未添加米游社账号".to_string())?
        .to_string();
    let acc = store
        .accounts
        .iter_mut()
        .find(|a| a.id == target_id)
        .ok_or_else(|| "未找到指定的米游社账号".to_string())?;
    acc.game_adl_b64 = None;
    acc.game_adl_entries = Some(encoded);
    acc.game_adl_sha256 = Some(fp);
    acc.game_adl_bound_at_ms = Some(now_ms());
    save_store(&store)?;
    Ok(materialize_workspace(&mut store, false, warn).await)
}

pub async fn unbind_game_login(account_id: Option<&str>) -> Result<MysWorkspaceState, String> {
    let (mut store, warn) = load_store();
    let target_id = account_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(store.active_id.as_deref())
        .ok_or_else(|| "尚未添加米游社账号".to_string())?
        .to_string();
    let acc = store
        .accounts
        .iter_mut()
        .find(|a| a.id == target_id)
        .ok_or_else(|| "未找到指定的米游社账号".to_string())?;
    acc.game_adl_b64 = None;
    acc.game_adl_entries = None;
    acc.game_adl_sha256 = None;
    acc.game_adl_bound_at_ms = None;
    save_store(&store)?;
    Ok(materialize_workspace(&mut store, false, warn).await)
}

pub async fn apply_account_game_login(
    account_id: Option<&str>,
) -> Result<MysWorkspaceState, String> {
    let (mut store, warn) = load_store();
    let target_id = account_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(store.active_id.as_deref())
        .ok_or_else(|| "尚未添加米游社账号".to_string())?
        .to_string();
    let entries = store
        .accounts
        .iter()
        .find(|a| a.id == target_id)
        .and_then(stored_adl_entries)
        .ok_or_else(|| "该账号尚未绑定有效的游戏登录态快照".to_string())?;
    crate::game_auth::write_game_adl_snapshot(&entries)?;
    switch_active_account(&mut store, &target_id, now_ms())?;
    save_store(&store)?;
    Ok(materialize_workspace(&mut store, false, warn).await)
}

/// Apply the active Miyoushe account's bound multi-key game login snapshot right before launching.
/// Returns `Ok(Some(label))` when switched, `Ok(None)` when already matching or unbound.
pub fn apply_active_game_login_before_launch() -> Result<Option<String>, String> {
    let (store, _) = load_store();
    let Some(active_id) = store.active_id.as_deref() else {
        return Ok(None);
    };
    let Some(acc) = store.accounts.iter().find(|a| a.id == active_id) else {
        return Ok(None);
    };
    let Some(entries) = stored_adl_entries(acc) else {
        return Ok(None);
    };
    let current_fp = crate::game_auth::current_game_adl_fingerprint();
    if current_fp.is_some() && acc.game_adl_sha256.as_deref() == current_fp.as_deref() {
        return Ok(None);
    }
    crate::game_auth::write_game_adl_snapshot(&entries)?;
    Ok(Some(display_label_for(acc)))
}

pub async fn confirm_game_qr_for_account(
    account_id: Option<&str>,
    qr_url: &str,
) -> Result<String, String> {
    let (store, _) = load_store();
    let target_id = account_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(store.active_id.as_deref())
        .ok_or_else(|| "尚未添加米游社账号".to_string())?;
    let acc = store
        .accounts
        .iter()
        .find(|a| a.id == target_id)
        .ok_or_else(|| "未找到指定的米游社账号".to_string())?;
    if !acc.credentials.is_bbs_ready() {
        return Err("该账号登录态不完整，请重新扫码".to_string());
    }
    let label = display_label_for(acc);
    let client = build_mys_client(Some(acc.credentials.clone()))?;
    let res = client
        .confirm_game_qr_url(qr_url)
        .await
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "已使用「{label}」确认游戏扫码登录（{} · {}...）",
        res.kind, res.ticket_prefix
    ))
}

pub async fn scan_screen_and_confirm_game_qr(
    account_id: Option<&str>,
    timeout_secs: u64,
) -> Result<String, String> {
    let qr_url = crate::game_auth::watch_screen_for_game_qr(timeout_secs).await?;
    confirm_game_qr_for_account(account_id, &qr_url).await
}

fn auto_login_log_path() -> Result<PathBuf, String> {
    Ok(launcher_config_dir()?.join("mys_auto_login.log"))
}

fn append_auto_login_log(phase: &str, message: &str) {
    const MAX_LOG_BYTES: u64 = 64 * 1024;
    let Ok(path) = auto_login_log_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let truncate = fs::metadata(&path)
        .map(|m| m.len() > MAX_LOG_BYTES)
        .unwrap_or(false);
    let mut opts = OpenOptions::new();
    opts.create(true).write(true);
    if truncate {
        opts.truncate(true);
    } else {
        opts.append(true);
    }
    if let Ok(mut file) = opts.open(&path) {
        let clean = message.replace('\r', " ").replace('\n', " ");
        let _ = writeln!(file, "[{}] phase={phase} {clean}", now_ms());
    }
}

fn emit_auto_login(app: &AppHandle, account_id: &str, phase: &str, message: impl Into<String>) {
    let msg = message.into();
    append_auto_login_log(phase, &msg);
    let _ = app.emit(
        "spindle://mys-auto-login",
        MysAutoLoginEvent {
            account_id: account_id.to_string(),
            phase: phase.to_string(),
            message: msg,
        },
    );
}

/// Start a background watcher that waits for Genshin's in-game QR code, confirms login via the
/// account's saved `stoken`, and automatically captures the resulting `MIHOYOSDK_ADL_*` snapshot.
pub fn start_auto_game_qr_login(
    app: AppHandle,
    account_id: Option<&str>,
    timeout_secs: u64,
) -> Result<String, String> {
    let (store, _) = load_store();
    let target_id = account_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(store.active_id.as_deref())
        .ok_or_else(|| "尚未添加米游社账号".to_string())?
        .to_string();
    let acc = store
        .accounts
        .iter()
        .find(|a| a.id == target_id)
        .ok_or_else(|| "未找到指定的米游社账号".to_string())?;
    if !acc.credentials.is_bbs_ready() {
        return Err("该账号登录态不完整，请重新扫码".to_string());
    }
    let label = display_label_for(acc);
    let label_task = label.clone();
    let my_gen = AUTO_QR_GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    let watch_secs = timeout_secs.clamp(15, 180);

    tauri::async_runtime::spawn(async move {
        emit_auto_login(
            &app,
            &target_id,
            "watching",
            format!("正在监听游戏二维码，进入登录页请切到二维码（最长 {watch_secs}s）"),
        );

        let qr_deadline = Instant::now() + Duration::from_secs(watch_secs);
        let qr_url = loop {
            if AUTO_QR_GENERATION.load(Ordering::Acquire) != my_gen {
                return;
            }
            if Instant::now() >= qr_deadline {
                emit_auto_login(
                    &app,
                    &target_id,
                    "timeout",
                    "未在限定时间内检测到游戏二维码；进入游戏后切到二维码界面可点「识别屏幕二维码登录游戏」",
                );
                return;
            }
            match tauri::async_runtime::spawn_blocking(crate::game_auth::capture_and_find_game_qr_once)
                .await
            {
                Ok(Ok(Some(url))) => break url,
                _ => tokio::time::sleep(Duration::from_millis(700)).await,
            }
        };

        if AUTO_QR_GENERATION.load(Ordering::Acquire) != my_gen {
            return;
        }
        let pre_fp = crate::game_auth::current_game_adl_fingerprint();
        match confirm_game_qr_for_account(Some(&target_id), &qr_url).await {
            Ok(msg) => emit_auto_login(&app, &target_id, "qr_confirmed", msg),
            Err(err) => {
                emit_auto_login(&app, &target_id, "error", format!("自动确认二维码失败：{err}"));
                return;
            }
        }

        // Wait up to 45s for Genshin NativeSDK to persist a new logged-in `MIHOYOSDK_ADL_*` snapshot.
        let bind_deadline = Instant::now() + Duration::from_secs(45);
        while Instant::now() < bind_deadline {
            if AUTO_QR_GENERATION.load(Ordering::Acquire) != my_gen {
                return;
            }
            if let Ok(Some(entries)) = crate::game_auth::read_current_game_adl_snapshot() {
                let fp = crate::game_auth::adl_snapshot_fingerprint(&entries);
                if pre_fp.as_deref() == Some(fp.as_str()) {
                    tokio::time::sleep(Duration::from_millis(1000)).await;
                    continue;
                }
                let encoded = encode_adl_entries(&entries);
                let (mut s, _) = load_store();
                if let Some(a) = s.accounts.iter_mut().find(|a| a.id == target_id) {
                    a.game_adl_b64 = None;
                    a.game_adl_entries = Some(encoded);
                    a.game_adl_sha256 = Some(fp);
                    a.game_adl_bound_at_ms = Some(now_ms());
                    if save_store(&s).is_ok() {
                        emit_auto_login(
                            &app,
                            &target_id,
                            "bound",
                            format!("已自动绑定「{label_task}」的游戏登录态，下次启动将免扫码直登"),
                        );
                        return;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(1000)).await;
        }
        if AUTO_QR_GENERATION.load(Ordering::Acquire) == my_gen {
            emit_auto_login(
                &app,
                &target_id,
                "timeout",
                "已确认二维码登录，但在 45 秒内未检测到新的游戏登录态快照；进入游戏后可点击「绑定当前登录态」",
            );
        }
    });

    Ok(format!("已启动自动扫码登录监听（{label}）"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_creds(uid: &str, token: &str) -> MysCredentials {
        MysCredentials {
            stuid: uid.to_string(),
            stoken: token.to_string(),
            mid: format!("mid_{uid}"),
            cookie_token_v2: None,
            ltoken_v2: None,
            account_mid_v2: None,
        }
    }

    #[test]
    fn mask_uid_hides_prefix_and_never_returns_full_uid() {
        assert_eq!(mask_uid("100234558"), "***558");
        assert_eq!(mask_uid("123"), "***");
        assert_eq!(mask_uid(""), "***");
        assert!(!mask_uid("100234558").contains("100234"));
    }

    #[test]
    fn account_id_is_deterministic_and_opaque() {
        let id1 = account_id_for_uid("100234558");
        let id2 = account_id_for_uid("100234558");
        let id3 = account_id_for_uid("200999888");
        assert_eq!(id1, id2);
        assert_ne!(id1, id3);
        assert!(id1.starts_with("acc_"));
        assert!(!id1.contains("100234558"));
    }

    #[test]
    fn multi_account_store_upsert_switch_and_remove() {
        let mut store = MysAccountStore::default();
        let id_a = upsert_account(&mut store, dummy_creds("10001", "st_1"), "大号".to_string(), 10);
        let id_b = upsert_account(&mut store, dummy_creds("10002", "st_2"), "小号".to_string(), 20);
        assert_eq!(store.accounts.len(), 2);
        assert_eq!(store.active_id.as_deref(), Some(id_b.as_str()));

        // Updating an existing UID deduplicates and preserves/updates credentials.
        let id_a2 = upsert_account(&mut store, dummy_creds("10001", "st_1_new"), "".to_string(), 30);
        assert_eq!(id_a2, id_a);
        assert_eq!(store.accounts.len(), 2);
        assert_eq!(store.active_id.as_deref(), Some(id_a.as_str()));
        assert_eq!(store.accounts[0].account_name, "大号");
        assert_eq!(store.accounts[0].credentials.stoken, "st_1_new");

        // Switch active account to B, then remove B -> falls back to A.
        switch_active_account(&mut store, &id_b, 40).expect("switch ok");
        assert_eq!(store.active_id.as_deref(), Some(id_b.as_str()));
        assert!(remove_account_from_store(&mut store, &id_b));
        assert_eq!(store.accounts.len(), 1);
        assert_eq!(store.active_id.as_deref(), Some(id_a.as_str()));

        // Removing the last account clears active_id.
        assert!(remove_account_from_store(&mut store, &id_a));
        assert!(store.accounts.is_empty());
        assert!(store.active_id.is_none());
    }
}
