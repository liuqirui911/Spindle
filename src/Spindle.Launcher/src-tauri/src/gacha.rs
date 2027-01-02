use crate::background::now_ms;
use crate::discovery;
use crate::models::{
    GachaFiveStarItem, GachaImportResult, GachaOverallStats, GachaPoolStats, GachaProfileSummary,
    GachaRecordRow, GachaRecordsPage, GachaSyncProgressEvent, GachaSyncResult, GachaWorkspaceState,
};
use crate::prefs;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use spindle_bridge_mys::{
    extract_gacha_url_from_cache_bytes, normalize_uigf_gacha_type, parse_gacha_url, GachaLogItem,
    GachaUrlConfig, MysClient, MysConfig, GENSHIN_GACHA_FETCH_POOLS, GENSHIN_GACHA_POOLS,
};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

const STORE_VERSION: u32 = 1;
const PRIMOGEMS_PER_PULL: u64 = 160;
const STANDARD_FIVE_STAR_NAMES: &[&str] = &[
    "琴",
    "迪卢克",
    "七七",
    "莫娜",
    "刻晴",
    "提纳里",
    "迪希雅",
    "梦见月瑞希",
    "Jean",
    "Diluc",
    "Qiqi",
    "Mona",
    "Keqing",
    "Tighnari",
    "Dehya",
    "Yumemizuki Mizuki",
];

static SYNC_RUNNING: AtomicBool = AtomicBool::new(false);
static SYNC_CANCEL: AtomicBool = AtomicBool::new(false);

struct SyncGuard;

impl Drop for SyncGuard {
    fn drop(&mut self) {
        SYNC_RUNNING.store(false, AtomicOrdering::Release);
        SYNC_CANCEL.store(false, AtomicOrdering::Release);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredGachaProfile {
    uid: String,
    #[serde(default)]
    region: String,
    #[serde(default)]
    nickname: String,
    #[serde(default)]
    lang: String,
    #[serde(default)]
    updated_at_ms: u64,
    #[serde(default)]
    completed_pools: HashSet<String>,
    #[serde(default)]
    records: Vec<GachaLogItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct GachaStore {
    version: u32,
    active_uid: Option<String>,
    profiles: BTreeMap<String, StoredGachaProfile>,
}

impl Default for GachaStore {
    fn default() -> Self {
        Self {
            version: STORE_VERSION,
            active_uid: None,
            profiles: BTreeMap::new(),
        }
    }
}

fn store_path() -> Result<PathBuf, String> {
    let base = dirs::config_dir().ok_or_else(|| "无法定位系统配置目录".to_string())?;
    Ok(base.join("SpindleLauncher").join("gacha_records.json"))
}

fn load_store() -> (GachaStore, Option<String>) {
    let Ok(path) = store_path() else {
        return (
            GachaStore::default(),
            Some("无法定位抽卡记录存储目录".to_string()),
        );
    };
    if !path.exists() {
        return (GachaStore::default(), None);
    }
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            return (
                GachaStore::default(),
                Some(format!("读取本地抽卡记录失败：{e}")),
            );
        }
    };
    match serde_json::from_str::<GachaStore>(&text) {
        Ok(mut store) => {
            ensure_active_uid(&mut store);
            (store, None)
        }
        Err(e) => (
            GachaStore::default(),
            Some(format!("解析本地抽卡记录失败：{e}")),
        ),
    }
}

fn save_store(store: &GachaStore) -> Result<(), String> {
    let path = store_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建存储目录失败：{e}"))?;
    }
    let json = serde_json::to_string_pretty(store).map_err(|e| format!("序列化失败：{e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json.as_bytes()).map_err(|e| format!("写入临时文件失败：{e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("替换存档文件失败：{e}"))?;
    Ok(())
}

fn ensure_active_uid(store: &mut GachaStore) {
    if let Some(ref uid) = store.active_uid {
        if store.profiles.contains_key(uid) {
            return;
        }
    }
    store.active_uid = store.profiles.keys().next().cloned();
}

fn cmp_record_id(a: &str, b: &str) -> Ordering {
    match (a.trim().parse::<u128>(), b.trim().parse::<u128>()) {
        (Ok(na), Ok(nb)) => na.cmp(&nb),
        _ => a.cmp(b),
    }
}

fn merge_records(existing: &mut Vec<GachaLogItem>, incoming: Vec<GachaLogItem>) -> usize {
    let mut seen: HashSet<String> = existing.iter().map(|r| r.id.clone()).collect();
    let mut added = 0usize;
    for mut item in incoming {
        let id = item.id.trim().to_string();
        if id.is_empty() || seen.contains(&id) {
            continue;
        }
        item.id = id.clone();
        if item.uigf_gacha_type.trim().is_empty() {
            item.uigf_gacha_type = normalize_uigf_gacha_type(&item.gacha_type);
        }
        seen.insert(id);
        existing.push(item);
        added += 1;
    }
    existing.sort_by(|a, b| cmp_record_id(&a.id, &b.id));
    added
}

fn pool_limits(pool_type: &str) -> (usize, usize) {
    match pool_type {
        "302" => (80, 63),
        "100" => (20, 20),
        _ => (90, 74),
    }
}

fn is_standard_five_star(name: &str) -> bool {
    let trimmed = name.trim();
    STANDARD_FIVE_STAR_NAMES
        .iter()
        .any(|s| s.eq_ignore_ascii_case(trimmed))
}

struct ComputedProfileAnalytics {
    overall: GachaOverallStats,
    pools: Vec<GachaPoolStats>,
    row_meta: HashMap<String, (Option<usize>, Option<String>)>,
}

fn compute_profile_analytics(records: &[GachaLogItem]) -> ComputedProfileAnalytics {
    let mut grouped: HashMap<String, Vec<&GachaLogItem>> = HashMap::new();
    let mut overall_5 = 0usize;
    let mut overall_4 = 0usize;
    let mut first_time: Option<String> = None;
    let mut last_time: Option<String> = None;

    for r in records {
        let bucket = normalize_uigf_gacha_type(if !r.uigf_gacha_type.trim().is_empty() {
            &r.uigf_gacha_type
        } else {
            &r.gacha_type
        });
        grouped.entry(bucket).or_default().push(r);
        match r.rank_type.trim() {
            "5" => overall_5 += 1,
            "4" => overall_4 += 1,
            _ => {}
        }
        if !r.time.trim().is_empty() {
            if first_time.as_deref().is_none_or(|cur| r.time.as_str() < cur) {
                first_time = Some(r.time.clone());
            }
            if last_time.as_deref().is_none_or(|cur| r.time.as_str() > cur) {
                last_time = Some(r.time.clone());
            }
        }
    }

    let mut pools = Vec::with_capacity(GENSHIN_GACHA_POOLS.len());
    let mut row_meta: HashMap<String, (Option<usize>, Option<String>)> = HashMap::new();

    for &(pool_type, pool_name) in GENSHIN_GACHA_POOLS {
        let mut list = grouped.remove(pool_type).unwrap_or_default();
        list.sort_by(|a, b| cmp_record_id(&a.id, &b.id));

        let (hard_pity, soft_pity) = pool_limits(pool_type);
        let mut pity_5 = 0usize;
        let mut pity_4 = 0usize;
        let mut count_5 = 0usize;
        let mut count_4 = 0usize;
        let mut count_3 = 0usize;
        let mut sum_pity_5 = 0usize;
        let mut guaranteed_next = false;
        let mut win_5050 = 0usize;
        let mut lose_5050 = 0usize;
        let mut up_pity_acc = 0usize;
        let mut up_pity_sum = 0usize;
        let mut up_count = 0usize;
        let mut five_stars = Vec::new();

        for item in &list {
            pity_5 += 1;
            pity_4 += 1;
            match item.rank_type.trim() {
                "5" => {
                    let pull_pity = pity_5;
                    pity_5 = 0;
                    count_5 += 1;
                    sum_pity_5 += pull_pity;

                    let tag = if pool_type == "301" {
                        up_pity_acc += pull_pity;
                        if is_standard_five_star(&item.name) {
                            guaranteed_next = true;
                            lose_5050 += 1;
                            "lost".to_string()
                        } else if guaranteed_next {
                            guaranteed_next = false;
                            up_pity_sum += up_pity_acc;
                            up_pity_acc = 0;
                            up_count += 1;
                            "guaranteed".to_string()
                        } else {
                            win_5050 += 1;
                            up_pity_sum += up_pity_acc;
                            up_pity_acc = 0;
                            up_count += 1;
                            "up".to_string()
                        }
                    } else {
                        String::new()
                    };

                    row_meta.insert(
                        item.id.clone(),
                        (Some(pull_pity), (!tag.is_empty()).then_some(tag.clone())),
                    );
                    five_stars.push(GachaFiveStarItem {
                        id: item.id.clone(),
                        time: item.time.clone(),
                        name: item.name.clone(),
                        item_type: item.item_type.clone(),
                        gacha_type: item.gacha_type.clone(),
                        pity: pull_pity,
                        tag,
                    });
                }
                "4" => {
                    let pull_pity = pity_4;
                    pity_4 = 0;
                    count_4 += 1;
                    row_meta.insert(item.id.clone(), (Some(pull_pity), None));
                }
                _ => {
                    count_3 += 1;
                }
            }
        }

        five_stars.reverse();
        let total = list.len();
        let rate_5 = if total > 0 {
            (count_5 as f64 / total as f64) * 100.0
        } else {
            0.0
        };
        let rate_4 = if total > 0 {
            (count_4 as f64 / total as f64) * 100.0
        } else {
            0.0
        };
        let avg_pity_5 = (count_5 > 0).then(|| sum_pity_5 as f64 / count_5 as f64);
        let avg_up_pity_5 = (pool_type == "301" && up_count > 0)
            .then(|| up_pity_sum as f64 / up_count as f64);
        let decisions = win_5050 + lose_5050;
        let win_5050_rate =
            (pool_type == "301" && decisions > 0).then(|| (win_5050 as f64 / decisions as f64) * 100.0);

        pools.push(GachaPoolStats {
            pool_type: pool_type.to_string(),
            pool_name: pool_name.to_string(),
            hard_pity,
            soft_pity,
            total,
            primogems: (total as u64) * PRIMOGEMS_PER_PULL,
            current_pity_5: pity_5,
            current_pity_4: pity_4,
            count_5,
            count_4,
            count_3,
            rate_5,
            rate_4,
            avg_pity_5,
            avg_up_pity_5,
            win_5050_count: win_5050,
            lose_5050_count: lose_5050,
            win_5050_rate,
            five_stars,
        });
    }

    ComputedProfileAnalytics {
        overall: GachaOverallStats {
            total_pulls: records.len(),
            total_primogems: (records.len() as u64) * PRIMOGEMS_PER_PULL,
            total_five_stars: overall_5,
            total_four_stars: overall_4,
            first_time,
            last_time,
        },
        pools,
        row_meta,
    }
}

fn find_webcache_data2_path() -> Option<PathBuf> {
    let p = prefs::load_prefs();
    let (game_exe, _) = discovery::find_game_exe(&p);
    let game_dir = game_exe?.parent()?.to_path_buf();

    let mut version_dirs: Vec<(Vec<u64>, PathBuf)> = Vec::new();
    for data_name in ["YuanShen_Data", "GenshinImpact_Data"] {
        let root = game_dir.join(data_name).join("webCaches");
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let ver_name = entry.file_name().to_string_lossy().to_string();
            let parsed: Vec<u64> = ver_name
                .split('.')
                .filter_map(|seg| seg.parse::<u64>().ok())
                .collect();
            if parsed.is_empty() {
                continue;
            }
            version_dirs.push((parsed, path));
        }
    }
    version_dirs.sort_by(|a, b| b.0.cmp(&a.0));

    for (_, dir) in version_dirs {
        let p1 = dir.join("Cache").join("Cache_Data").join("data_2");
        if p1.is_file() {
            return Some(p1);
        }
        let p2 = dir.join("Cache").join("data_2");
        if p2.is_file() {
            return Some(p2);
        }
    }
    None
}

fn read_gacha_url_from_cache() -> Result<String, String> {
    let path = find_webcache_data2_path()
        .ok_or_else(|| "未检测到原神 webCaches/Cache_Data/data_2 缓存文件，请先确认游戏路径或打开过游戏内祈愿历史记录".to_string())?;
    let mut file = File::open(&path).map_err(|e| format!("打开游戏缓存文件失败：{e}"))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|e| format!("读取游戏缓存文件失败：{e}"))?;
    extract_gacha_url_from_cache_bytes(&bytes).ok_or_else(|| {
        "缓存中未找到抽卡记录链接。请先在游戏内打开「祈愿 → 历史记录」并翻一页后再点「从缓存同步」".to_string()
    })
}

fn build_workspace_from_store(
    store: &mut GachaStore,
    uid_override: Option<&str>,
    storage_warning: Option<String>,
) -> GachaWorkspaceState {
    if let Some(u) = uid_override.map(str::trim).filter(|s| !s.is_empty()) {
        if store.profiles.contains_key(u) {
            store.active_uid = Some(u.to_string());
        }
    }
    ensure_active_uid(store);

    let cache_path = find_webcache_data2_path();
    let profiles: Vec<GachaProfileSummary> = store
        .profiles
        .values()
        .map(|p| GachaProfileSummary {
            uid: p.uid.clone(),
            region: p.region.clone(),
            nickname: p.nickname.clone(),
            total_pulls: p.records.len(),
            updated_at_ms: p.updated_at_ms,
            is_active: store.active_uid.as_deref() == Some(p.uid.as_str()),
        })
        .collect();

    let (overall, pools) = if let Some(ref active_uid) = store.active_uid {
        if let Some(profile) = store.profiles.get(active_uid) {
            let computed = compute_profile_analytics(&profile.records);
            (computed.overall, computed.pools)
        } else {
            let empty = compute_profile_analytics(&[]);
            (empty.overall, empty.pools)
        }
    } else {
        let empty = compute_profile_analytics(&[]);
        (empty.overall, empty.pools)
    };

    GachaWorkspaceState {
        active_uid: store.active_uid.clone(),
        profiles,
        overall,
        pools,
        has_game_cache: cache_path.is_some(),
        cache_path_hint: cache_path.map(|p| p.to_string_lossy().to_string()),
        storage_warning,
    }
}

pub fn get_workspace(uid_override: Option<&str>) -> GachaWorkspaceState {
    let (mut store, warn) = load_store();
    build_workspace_from_store(&mut store, uid_override, warn)
}

pub fn switch_profile(uid: &str) -> Result<GachaWorkspaceState, String> {
    let trimmed = uid.trim();
    let (mut store, warn) = load_store();
    if !store.profiles.contains_key(trimmed) {
        return Err("未找到指定 UID 的本地抽卡档案".to_string());
    }
    store.active_uid = Some(trimmed.to_string());
    save_store(&store)?;
    Ok(build_workspace_from_store(&mut store, Some(trimmed), warn))
}

pub fn delete_profile(uid: &str) -> Result<GachaWorkspaceState, String> {
    let trimmed = uid.trim();
    let (mut store, warn) = load_store();
    if store.profiles.remove(trimmed).is_none() {
        return Err("未找到要删除的本地抽卡档案".to_string());
    }
    ensure_active_uid(&mut store);
    save_store(&store)?;
    Ok(build_workspace_from_store(&mut store, None, warn))
}

pub fn cancel_sync() -> bool {
    if SYNC_RUNNING.load(AtomicOrdering::Acquire) {
        SYNC_CANCEL.store(true, AtomicOrdering::Release);
        true
    } else {
        false
    }
}

fn emit_progress(
    app: &AppHandle,
    active: bool,
    phase: &str,
    pool_type: &str,
    pool_name: &str,
    page: u32,
    fetched_in_pool: usize,
    total_fetched: usize,
    message: impl Into<String>,
) {
    let _ = app.emit(
        "spindle://gacha-progress",
        GachaSyncProgressEvent {
            active,
            phase: phase.to_string(),
            pool_type: pool_type.to_string(),
            pool_name: pool_name.to_string(),
            page,
            fetched_in_pool,
            total_fetched,
            message: message.into(),
        },
    );
}

#[derive(Debug, Default)]
struct PoolFetchOutcome {
    records: Vec<GachaLogItem>,
    detected_uid: Option<String>,
    detected_region: Option<String>,
    completed: bool,
    cancelled: bool,
}

async fn fetch_pool_pages<F, P>(
    client: &MysClient,
    cfg: &GachaUrlConfig,
    pool_type: &str,
    pool_name: &str,
    full_refresh: bool,
    pool_previously_completed: bool,
    known_ids: &HashSet<String>,
    page_delay: Duration,
    mut on_progress: P,
    mut is_cancelled: F,
    total_before: usize,
) -> Result<PoolFetchOutcome, (String, PoolFetchOutcome)>
where
    F: FnMut() -> bool,
    P: FnMut(u32, usize, usize, String),
{
    let mut page = 1u32;
    let mut end_id = "0".to_string();
    let mut out = PoolFetchOutcome::default();
    let mut local_known = known_ids.clone();
    let allow_early_stop = !full_refresh && pool_previously_completed;

    loop {
        if is_cancelled() {
            out.cancelled = true;
            return Ok(out);
        }
        on_progress(
            page,
            out.records.len(),
            total_before + out.records.len(),
            format!(
                "正在拉取「{pool_name}」第 {page} 页（累计 {} 条）",
                total_before + out.records.len()
            ),
        );

        let (items, page_region) = client
            .fetch_gacha_log_page(cfg, pool_type, page, 20, &end_id)
            .await
            .map_err(|e| (e.to_string(), PoolFetchOutcome {
                records: out.records.clone(),
                detected_uid: out.detected_uid.clone(),
                detected_region: out.detected_region.clone(),
                completed: false,
                cancelled: false,
            }))?;

        if out.detected_region.is_none() {
            out.detected_region = page_region;
        }
        if items.is_empty() {
            out.completed = true;
            return Ok(out);
        }

        if out.detected_uid.is_none() {
            if let Some(uid) = items
                .iter()
                .map(|i| i.uid.trim())
                .find(|u| !u.is_empty())
            {
                out.detected_uid = Some(uid.to_string());
            }
        }

        let mut hit_existing = false;
        let last_id = items
            .last()
            .map(|i| i.id.trim().to_string())
            .unwrap_or_default();
        for item in &items {
            if allow_early_stop && local_known.contains(&item.id) {
                hit_existing = true;
                break;
            }
            if local_known.insert(item.id.clone()) || !allow_early_stop {
                out.records.push(item.clone());
            }
        }

        if hit_existing {
            // Reached a previously completed pool checkpoint.
            out.completed = true;
            return Ok(out);
        }
        if last_id.is_empty() || last_id == end_id {
            // Defensive guard against repeating cursor loops.
            out.completed = true;
            return Ok(out);
        }
        end_id = last_id;
        page += 1;
        if !page_delay.is_zero() {
            tokio::time::sleep(page_delay).await;
        }
    }
}

pub async fn sync_gacha(
    app: AppHandle,
    source: &str,
    account_id: Option<&str>,
    raw_url: Option<&str>,
    full_refresh: bool,
) -> Result<GachaSyncResult, String> {
    if SYNC_RUNNING.swap(true, AtomicOrdering::AcqRel) {
        return Err("已有抽卡记录同步任务正在进行，请等待完成或先取消".to_string());
    }
    SYNC_CANCEL.store(false, AtomicOrdering::Release);
    let _guard = SyncGuard;

    let (client, cfg, hint_uid, hint_region, hint_nickname): (
        MysClient,
        GachaUrlConfig,
        Option<String>,
        String,
        String,
    ) = match source.trim() {
        "miyoushe" => {
            emit_progress(
                &app,
                true,
                "auth",
                "",
                "",
                0,
                0,
                0,
                "正在通过米游社账号获取角色信息与 authkey…",
            );
            let (mys_client, _label) = crate::miyoushe::load_client_for_account(account_id)?;
            let roles = mys_client
                .get_user_game_roles_by_stoken(Some("hk4e_cn"))
                .await
                .map_err(|e| format!("获取绑定角色失败：{e}"))?;
            let role = roles
                .iter()
                .find(|r| r.is_chosen)
                .or_else(|| roles.first())
                .ok_or_else(|| "当前米游社账号下未找到国服原神角色".to_string())?;
            let auth_key = mys_client
                .gen_auth_key(&role.game_uid, &role.region, &role.game_biz, "webview_gacha")
                .await
                .map_err(|e| {
                    format!(
                        "米游社直连获取 authkey 失败：{e}（可改用「从缓存同步」或「粘贴链接」）"
                    )
                })?;
            let gacha_cfg =
                mys_client.gacha_config_from_auth_key(&auth_key, &role.region, &role.game_biz);
            (
                mys_client,
                gacha_cfg,
                Some(role.game_uid.clone()),
                role.region.clone(),
                role.nickname.clone(),
            )
        }
        "cache" => {
            emit_progress(
                &app,
                true,
                "cache",
                "",
                "",
                0,
                0,
                0,
                "正在读取原神本地 webCaches 缓存…",
            );
            let url = read_gacha_url_from_cache()?;
            let gacha_cfg = parse_gacha_url(&url).map_err(|e| e.to_string())?;
            let client = MysClient::new(MysConfig::default()).map_err(|e| e.to_string())?;
            let reg = gacha_cfg.region.clone().unwrap_or_default();
            (client, gacha_cfg, None, reg, String::new())
        }
        "url" => {
            let input = raw_url
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "请先粘贴抽卡记录链接".to_string())?;
            let gacha_cfg = parse_gacha_url(input).map_err(|e| e.to_string())?;
            let client = MysClient::new(MysConfig::default()).map_err(|e| e.to_string())?;
            let reg = gacha_cfg.region.clone().unwrap_or_default();
            (client, gacha_cfg, None, reg, String::new())
        }
        other => return Err(format!("不支持的同步来源：{other}")),
    };

    let (mut store, _) = load_store();
    let existing_ids_for = |st: &GachaStore, uid: &str| -> HashSet<String> {
        st.profiles
            .get(uid)
            .map(|p| p.records.iter().map(|r| r.id.clone()).collect())
            .unwrap_or_default()
    };
    let completed_pools_for = |st: &GachaStore, uid: &str| -> HashSet<String> {
        st.profiles
            .get(uid)
            .map(|p| p.completed_pools.clone())
            .unwrap_or_default()
    };
    let mut known_ids = hint_uid
        .as_deref()
        .map(|u| existing_ids_for(&store, u))
        .unwrap_or_default();
    let mut prior_completed = hint_uid
        .as_deref()
        .map(|u| completed_pools_for(&store, u))
        .unwrap_or_default();

    let mut fetched_records: Vec<GachaLogItem> = Vec::new();
    let mut newly_completed_pools: HashSet<String> = HashSet::new();
    let mut detected_uid = hint_uid.clone();
    let mut detected_region = hint_region;
    let mut cancelled = false;
    let mut fetch_error: Option<String> = None;

    for &(pool_type, pool_name) in GENSHIN_GACHA_FETCH_POOLS {
        if SYNC_CANCEL.load(AtomicOrdering::Acquire) {
            cancelled = true;
            break;
        }
        let pool_previously_completed = prior_completed.contains(pool_type);
        let total_before = fetched_records.len();

        let result = fetch_pool_pages(
            &client,
            &cfg,
            pool_type,
            pool_name,
            full_refresh,
            pool_previously_completed,
            &known_ids,
            Duration::from_millis(350),
            |page, fetched_in_pool, total_fetched, msg| {
                emit_progress(
                    &app,
                    true,
                    "fetching",
                    pool_type,
                    pool_name,
                    page,
                    fetched_in_pool,
                    total_fetched,
                    msg,
                );
            },
            || SYNC_CANCEL.load(AtomicOrdering::Acquire),
            total_before,
        )
        .await;

        match result {
            Ok(out) => {
                if detected_region.is_empty() {
                    if let Some(reg) = out.detected_region {
                        detected_region = reg;
                    }
                }
                if detected_uid.is_none() {
                    if let Some(uid) = out.detected_uid {
                        known_ids = existing_ids_for(&store, &uid);
                        prior_completed = completed_pools_for(&store, &uid);
                        detected_uid = Some(uid);
                    }
                }
                fetched_records.extend(out.records);
                if out.completed {
                    newly_completed_pools.insert(pool_type.to_string());
                }
                if out.cancelled {
                    cancelled = true;
                    break;
                }
            }
            Err((err_msg, partial)) => {
                if detected_region.is_empty() {
                    if let Some(reg) = partial.detected_region {
                        detected_region = reg;
                    }
                }
                if detected_uid.is_none() {
                    if let Some(uid) = partial.detected_uid {
                        detected_uid = Some(uid);
                    }
                }
                fetched_records.extend(partial.records);
                emit_progress(
                    &app,
                    false,
                    "error",
                    pool_type,
                    pool_name,
                    0,
                    0,
                    fetched_records.len(),
                    &err_msg,
                );
                fetch_error = Some(err_msg);
                break;
            }
        }
    }

    let final_uid = detected_uid.unwrap_or_else(|| {
        store
            .active_uid
            .clone()
            .unwrap_or_else(|| "unknown".to_string())
    });

    if let Some(err_msg) = fetch_error {
        // Persist whatever records were already fetched before failing so partial progress is not lost.
        if final_uid != "unknown" && !fetched_records.is_empty() {
            let profile = store
                .profiles
                .entry(final_uid.clone())
                .or_insert_with(|| StoredGachaProfile {
                    uid: final_uid.clone(),
                    region: detected_region.clone(),
                    nickname: hint_nickname.clone(),
                    lang: cfg.lang.clone(),
                    updated_at_ms: now_ms(),
                    completed_pools: HashSet::new(),
                    records: Vec::new(),
                });
            if !detected_region.is_empty() {
                profile.region = detected_region;
            }
            if !hint_nickname.is_empty() {
                profile.nickname = hint_nickname;
            }
            if !cfg.lang.is_empty() {
                profile.lang = cfg.lang;
            }
            let added = merge_records(&mut profile.records, fetched_records);
            profile.completed_pools.extend(newly_completed_pools);
            profile.updated_at_ms = now_ms();
            store.active_uid = Some(final_uid.clone());
            let _ = save_store(&store);
            return Err(format!("{err_msg}（已先保存本次拉取的新增 {added} 条记录）"));
        }
        return Err(err_msg);
    }

    if final_uid == "unknown" && fetched_records.is_empty() {
        let msg = if cancelled {
            "已取消同步".to_string()
        } else {
            "未获取到任何祈愿记录（可能近 1 年内无抽卡记录）".to_string()
        };
        emit_progress(&app, false, if cancelled { "cancelled" } else { "done" }, "", "", 0, 0, 0, &msg);
        let ws = build_workspace_from_store(&mut store, None, None);
        return Ok(GachaSyncResult {
            uid: String::new(),
            added_count: 0,
            total_count: 0,
            cancelled,
            workspace: ws,
        });
    }

    let profile = store
        .profiles
        .entry(final_uid.clone())
        .or_insert_with(|| StoredGachaProfile {
            uid: final_uid.clone(),
            region: detected_region.clone(),
            nickname: hint_nickname.clone(),
            lang: cfg.lang.clone(),
            updated_at_ms: now_ms(),
            completed_pools: HashSet::new(),
            records: Vec::new(),
        });
    if !detected_region.is_empty() {
        profile.region = detected_region;
    }
    if !hint_nickname.is_empty() {
        profile.nickname = hint_nickname;
    }
    if !cfg.lang.is_empty() {
        profile.lang = cfg.lang;
    }
    let added_count = merge_records(&mut profile.records, fetched_records);
    profile.completed_pools.extend(newly_completed_pools);
    profile.updated_at_ms = now_ms();
    let total_count = profile.records.len();
    store.active_uid = Some(final_uid.clone());
    save_store(&store)?;

    let summary_msg = if cancelled {
        format!("已取消，已保存新增 {added_count} 条（共 {total_count} 条）")
    } else {
        format!("同步完成，新增 {added_count} 条（共 {total_count} 条）")
    };
    emit_progress(
        &app,
        false,
        if cancelled { "cancelled" } else { "done" },
        "",
        "",
        0,
        0,
        total_count,
        &summary_msg,
    );

    let workspace = build_workspace_from_store(&mut store, Some(&final_uid), None);
    Ok(GachaSyncResult {
        uid: final_uid,
        added_count,
        total_count,
        cancelled,
        workspace,
    })
}

pub fn query_records(
    uid: Option<&str>,
    pool_type: Option<&str>,
    rank_type: Option<&str>,
    search: Option<&str>,
    page: usize,
    page_size: usize,
) -> GachaRecordsPage {
    let (mut store, _) = load_store();
    if let Some(u) = uid.map(str::trim).filter(|s| !s.is_empty()) {
        if store.profiles.contains_key(u) {
            store.active_uid = Some(u.to_string());
        }
    }
    ensure_active_uid(&mut store);

    let Some(active_uid) = store.active_uid.as_deref() else {
        return GachaRecordsPage {
            total: 0,
            page: 1,
            page_size: page_size.clamp(1, 200),
            items: Vec::new(),
        };
    };
    let Some(profile) = store.profiles.get(active_uid) else {
        return GachaRecordsPage {
            total: 0,
            page: 1,
            page_size: page_size.clamp(1, 200),
            items: Vec::new(),
        };
    };

    let computed = compute_profile_analytics(&profile.records);
    let pool_filter = pool_type
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");
    let rank_filter = rank_type
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");
    let search_lower = search
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let mut filtered: Vec<&GachaLogItem> = profile
        .records
        .iter()
        .filter(|item| {
            let norm = normalize_uigf_gacha_type(if !item.uigf_gacha_type.trim().is_empty() {
                &item.uigf_gacha_type
            } else {
                &item.gacha_type
            });
            if let Some(pf) = pool_filter {
                if norm != pf {
                    return false;
                }
            }
            if let Some(rf) = rank_filter {
                if item.rank_type.trim() != rf {
                    return false;
                }
            }
            if let Some(ref q) = search_lower {
                if !item.name.to_ascii_lowercase().contains(q)
                    && !item.item_type.to_ascii_lowercase().contains(q)
                {
                    return false;
                }
            }
            true
        })
        .collect();

    // Newest first
    filtered.sort_by(|a, b| cmp_record_id(&b.id, &a.id));

    let clamped_size = page_size.clamp(1, 200);
    let total = filtered.len();
    let max_page = (total + clamped_size - 1).max(1) / clamped_size;
    let clamped_page = page.max(1).min(max_page.max(1));
    let start = (clamped_page - 1) * clamped_size;
    let slice = filtered
        .into_iter()
        .skip(start)
        .take(clamped_size)
        .map(|item| {
            let norm = normalize_uigf_gacha_type(if !item.uigf_gacha_type.trim().is_empty() {
                &item.uigf_gacha_type
            } else {
                &item.gacha_type
            });
            let (pity, tag) = computed
                .row_meta
                .get(&item.id)
                .cloned()
                .unwrap_or((None, None));
            GachaRecordRow {
                id: item.id.clone(),
                time: item.time.clone(),
                name: item.name.clone(),
                item_type: item.item_type.clone(),
                rank_type: item.rank_type.clone(),
                gacha_type: item.gacha_type.clone(),
                uigf_gacha_type: norm,
                pity,
                tag,
            }
        })
        .collect();

    GachaRecordsPage {
        total,
        page: clamped_page,
        page_size: clamped_size,
        items: slice,
    }
}

fn value_as_string(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn parse_uigf_item(raw: &Value, fallback_uid: &str, fallback_lang: &str) -> Option<GachaLogItem> {
    let id = value_as_string(raw.get("id")).trim().to_string();
    if id.is_empty() {
        return None;
    }
    let gacha_type = value_as_string(raw.get("gacha_type"));
    let uigf_raw = value_as_string(raw.get("uigf_gacha_type"));
    let uigf_gacha_type = if !uigf_raw.trim().is_empty() {
        normalize_uigf_gacha_type(&uigf_raw)
    } else {
        normalize_uigf_gacha_type(&gacha_type)
    };
    let uid = {
        let u = value_as_string(raw.get("uid"));
        if u.trim().is_empty() {
            fallback_uid.to_string()
        } else {
            u
        }
    };
    let lang = {
        let l = value_as_string(raw.get("lang"));
        if l.trim().is_empty() {
            fallback_lang.to_string()
        } else {
            l
        }
    };
    Some(GachaLogItem {
        uid,
        gacha_type,
        item_id: value_as_string(raw.get("item_id")),
        count: {
            let c = value_as_string(raw.get("count"));
            if c.is_empty() { "1".to_string() } else { c }
        },
        time: value_as_string(raw.get("time")),
        name: value_as_string(raw.get("name")),
        lang,
        item_type: value_as_string(raw.get("item_type")),
        rank_type: value_as_string(raw.get("rank_type")),
        id,
        uigf_gacha_type,
    })
}

fn import_uigf_into_store(store: &mut GachaStore, json_text: &str) -> Result<(Vec<String>, usize), String> {
    let root: Value =
        serde_json::from_str(json_text).map_err(|e| format!("解析 UIGF JSON 失败：{e}"))?;
    let mut imported_uids: Vec<String> = Vec::new();
    let mut total_added = 0usize;

    if let Some(hk4e_arr) = root.get("hk4e").and_then(Value::as_array) {
        // UIGF v4.x format
        for entry in hk4e_arr {
            let uid = value_as_string(entry.get("uid")).trim().to_string();
            if uid.is_empty() {
                continue;
            }
            let lang = value_as_string(entry.get("lang"));
            let fallback_lang = if lang.is_empty() { "zh-cn" } else { &lang };
            let list = entry
                .get("list")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| parse_uigf_item(v, &uid, fallback_lang))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if list.is_empty() {
                continue;
            }
            let profile = store
                .profiles
                .entry(uid.clone())
                .or_insert_with(|| StoredGachaProfile {
                    uid: uid.clone(),
                    region: String::new(),
                    nickname: String::new(),
                    lang: fallback_lang.to_string(),
                    updated_at_ms: now_ms(),
                    completed_pools: HashSet::new(),
                    records: Vec::new(),
                });
            let added = merge_records(&mut profile.records, list);
            profile.updated_at_ms = now_ms();
            total_added += added;
            if !imported_uids.contains(&uid) {
                imported_uids.push(uid);
            }
        }
    } else if let Some(list_arr) = root.get("list").and_then(Value::as_array) {
        // Legacy UIGF v2.x / v3.x format
        let info_uid = value_as_string(root.pointer("/info/uid"));
        let info_lang = value_as_string(root.pointer("/info/lang"));
        let fallback_lang = if info_lang.is_empty() { "zh-cn" } else { &info_lang };
        let mut by_uid: BTreeMap<String, Vec<GachaLogItem>> = BTreeMap::new();
        for raw in list_arr {
            if let Some(item) = parse_uigf_item(raw, &info_uid, fallback_lang) {
                let uid = item.uid.trim().to_string();
                if !uid.is_empty() {
                    by_uid.entry(uid).or_default().push(item);
                }
            }
        }
        for (uid, list) in by_uid {
            let profile = store
                .profiles
                .entry(uid.clone())
                .or_insert_with(|| StoredGachaProfile {
                    uid: uid.clone(),
                    region: String::new(),
                    nickname: String::new(),
                    lang: fallback_lang.to_string(),
                    updated_at_ms: now_ms(),
                    completed_pools: HashSet::new(),
                    records: Vec::new(),
                });
            let added = merge_records(&mut profile.records, list);
            profile.updated_at_ms = now_ms();
            total_added += added;
            if !imported_uids.contains(&uid) {
                imported_uids.push(uid);
            }
        }
    } else {
        return Err("无法识别的 UIGF JSON 结构（缺少 hk4e 或 list 数组）".to_string());
    }

    if imported_uids.is_empty() {
        return Err("文件中未包含可导入的原神祈愿记录".to_string());
    }
    if let Some(first) = imported_uids.first() {
        store.active_uid = Some(first.clone());
    }
    Ok((imported_uids, total_added))
}

fn export_uigf_v4_json(profile: &StoredGachaProfile) -> Result<String, String> {
    let lang = if profile.lang.trim().is_empty() {
        "zh-cn"
    } else {
        profile.lang.trim()
    };
    let tz = if profile.region.starts_with("os_usa") {
        -5
    } else if profile.region.starts_with("os_euro") {
        1
    } else {
        8
    };
    let list: Vec<Value> = profile
        .records
        .iter()
        .map(|r| {
            json!({
                "uigf_gacha_type": normalize_uigf_gacha_type(if !r.uigf_gacha_type.trim().is_empty() { &r.uigf_gacha_type } else { &r.gacha_type }),
                "gacha_type": r.gacha_type,
                "item_id": r.item_id,
                "count": if r.count.is_empty() { "1" } else { &r.count },
                "time": r.time,
                "name": r.name,
                "item_type": r.item_type,
                "rank_type": r.rank_type,
                "id": r.id,
            })
        })
        .collect();
    let doc = json!({
        "info": {
            "export_timestamp": now_ms() / 1000,
            "export_app": "SpindleLauncher",
            "export_app_version": env!("CARGO_PKG_VERSION"),
            "version": "v4.0"
        },
        "hk4e": [
            {
                "uid": profile.uid,
                "timezone": tz,
                "lang": lang,
                "list": list
            }
        ]
    });
    serde_json::to_string_pretty(&doc).map_err(|e| format!("序列化 UIGF JSON 失败：{e}"))
}

pub fn import_uigf_file(path: &str) -> Result<GachaImportResult, String> {
    let content = fs::read_to_string(Path::new(path.trim()))
        .map_err(|e| format!("读取导入文件失败：{e}"))?;
    let (mut store, _) = load_store();
    let (imported_uids, added_count) = import_uigf_into_store(&mut store, &content)?;
    save_store(&store)?;
    let total_count = store
        .active_uid
        .as_deref()
        .and_then(|u| store.profiles.get(u))
        .map(|p| p.records.len())
        .unwrap_or(0);
    let workspace = build_workspace_from_store(&mut store, None, None);
    Ok(GachaImportResult {
        imported_uids,
        added_count,
        total_count,
        workspace,
    })
}

pub fn export_uigf_file(uid: Option<&str>, path: &str) -> Result<String, String> {
    let (mut store, _) = load_store();
    ensure_active_uid(&mut store);
    let target_uid = uid
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(store.active_uid.as_deref())
        .ok_or_else(|| "当前没有可导出的祈愿记录档案".to_string())?
        .to_string();
    let profile = store
        .profiles
        .get(&target_uid)
        .ok_or_else(|| "未找到指定 UID 的祈愿记录档案".to_string())?;
    let json = export_uigf_v4_json(profile)?;
    let target_path = Path::new(path.trim());
    if let Some(parent) = target_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(target_path, json.as_bytes()).map_err(|e| format!("写入导出文件失败：{e}"))?;
    Ok(format!(
        "已导出 UID {target_uid} 的 {} 条祈愿记录（UIGF v4.0）",
        profile.records.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_item(id: &str, gacha_type: &str, rank: &str, name: &str, time: &str) -> GachaLogItem {
        GachaLogItem {
            uid: "10000001".to_string(),
            gacha_type: gacha_type.to_string(),
            item_id: String::new(),
            count: "1".to_string(),
            time: time.to_string(),
            name: name.to_string(),
            lang: "zh-cn".to_string(),
            item_type: if gacha_type == "302" { "武器" } else { "角色" }.to_string(),
            rank_type: rank.to_string(),
            id: id.to_string(),
            uigf_gacha_type: normalize_uigf_gacha_type(gacha_type),
        }
    }

    #[test]
    fn computes_pity_and_5050_across_merged_301_400_and_weapon_pools() {
        let records = vec![
            mk_item("1", "301", "3", "冷刃", "2026-10-01 10:00:00"),
            mk_item("2", "400", "4", "班尼特", "2026-10-01 10:01:00"),
            mk_item("3", "400", "5", "七七", "2026-10-01 10:02:00"), // pity 3, lost
            mk_item("4", "301", "3", "飞天御剑", "2026-10-01 10:03:00"),
            mk_item("5", "301", "5", "芙宁娜", "2026-10-01 10:04:00"), // pity 2, guaranteed
            mk_item("6", "301", "5", "玛薇卡", "2026-10-01 10:05:00"), // pity 1, up
            mk_item("7", "301", "3", "弹弓", "2026-10-01 10:06:00"),   // trailing pity 1
            mk_item("8", "302", "3", "黑缨枪", "2026-10-02 10:00:00"),
            mk_item("9", "302", "5", "静水流涌之辉", "2026-10-02 10:01:00"), // pity 2
        ];

        let analytics = compute_profile_analytics(&records);
        assert_eq!(analytics.overall.total_pulls, 9);
        assert_eq!(analytics.overall.total_primogems, 9 * 160);
        assert_eq!(analytics.overall.total_five_stars, 4);

        let p301 = analytics
            .pools
            .iter()
            .find(|p| p.pool_type == "301")
            .unwrap();
        assert_eq!(p301.total, 7);
        assert_eq!(p301.current_pity_5, 1);
        assert_eq!(p301.current_pity_4, 5);
        assert_eq!(p301.count_5, 3);
        assert_eq!(p301.win_5050_count, 1);
        assert_eq!(p301.lose_5050_count, 1);
        assert!((p301.win_5050_rate.unwrap() - 50.0).abs() < 1e-6);
        assert!((p301.avg_pity_5.unwrap() - 2.0).abs() < 1e-6);
        assert!((p301.avg_up_pity_5.unwrap() - 3.0).abs() < 1e-6);
        assert_eq!(p301.five_stars[0].name, "玛薇卡");
        assert_eq!(p301.five_stars[0].tag, "up");
        assert_eq!(p301.five_stars[1].tag, "guaranteed");
        assert_eq!(p301.five_stars[2].tag, "lost");

        let p302 = analytics
            .pools
            .iter()
            .find(|p| p.pool_type == "302")
            .unwrap();
        assert_eq!(p302.total, 2);
        assert_eq!(p302.hard_pity, 80);
        assert_eq!(p302.current_pity_5, 0);
        assert_eq!(p302.five_stars[0].pity, 2);
    }

    #[test]
    fn merges_and_deduplicates_records_preserving_history() {
        let mut existing = vec![mk_item("2", "301", "3", "B", "2026-10-01 10:01:00")];
        let incoming = vec![
            mk_item("2", "301", "3", "B", "2026-10-01 10:01:00"),
            mk_item("1", "301", "3", "A", "2026-10-01 10:00:00"),
            mk_item("10", "301", "5", "C", "2026-10-01 10:02:00"),
        ];
        let added = merge_records(&mut existing, incoming);
        assert_eq!(added, 2);
        assert_eq!(
            existing.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["1", "2", "10"]
        );
    }

    #[test]
    fn roundtrips_uigf_v4_and_imports_legacy_uigf_v3() {
        let profile = StoredGachaProfile {
            uid: "100234558".to_string(),
            region: "cn_gf01".to_string(),
            nickname: "空".to_string(),
            lang: "zh-cn".to_string(),
            updated_at_ms: 1,
            completed_pools: HashSet::new(),
            records: vec![mk_item("101", "400", "5", "芙宁娜", "2026-12-01 12:00:00")],
        };
        let exported = export_uigf_v4_json(&profile).expect("export v4");
        let mut st = GachaStore::default();
        let (uids, added) = import_uigf_into_store(&mut st, &exported).expect("import v4");
        assert_eq!(uids, vec!["100234558"]);
        assert_eq!(added, 1);
        assert_eq!(st.profiles["100234558"].records[0].uigf_gacha_type, "301");

        let v3 = r#"{
            "info": { "uid": "100999888", "lang": "zh-cn", "uigf_version": "v3.0" },
            "list": [
                { "gacha_type": "301", "time": "2026-09-01 00:00:00", "name": "刻晴", "item_type": "角色", "rank_type": "5", "id": "5001" }
            ]
        }"#;
        let (uids3, added3) = import_uigf_into_store(&mut st, v3).expect("import v3");
        assert_eq!(uids3, vec!["100999888"]);
        assert_eq!(added3, 1);
        assert_eq!(st.profiles["100999888"].records[0].name, "刻晴");
    }

    async fn spawn_mock_gacha_server(
        responses: Vec<String>,
    ) -> (String, tokio::task::JoinHandle<Vec<String>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handle = tokio::spawn(async move {
            let mut req_lines = Vec::new();
            for body in responses {
                let (mut socket, _) = listener.accept().await.expect("accept");
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                loop {
                    let n = socket.read(&mut tmp).await.expect("read");
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let head = String::from_utf8_lossy(&buf);
                req_lines.push(head.lines().next().unwrap_or("").to_string());
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                socket.write_all(resp.as_bytes()).await.expect("write");
                let _ = socket.shutdown().await;
            }
            req_lines
        });
        (format!("http://{addr}"), handle)
    }

    #[tokio::test]
    async fn fetch_pool_pages_does_not_truncate_short_pages_and_respects_completed_checkpoint() {
        let page1 = json!({
            "retcode": 0,
            "message": "OK",
            "data": {
                "region": "cn_gf01",
                "list": [
                    { "uid": "1001", "gacha_type": "301", "time": "2026-10-03 10:00:00", "name": "C", "item_type": "角色", "rank_type": "3", "id": "300" },
                    { "uid": "1001", "gacha_type": "301", "time": "2026-10-02 10:00:00", "name": "B", "item_type": "角色", "rank_type": "5", "id": "200" }
                ]
            }
        })
        .to_string();
        let page2 = json!({
            "retcode": 0,
            "message": "OK",
            "data": {
                "region": "cn_gf01",
                "list": [
                    { "uid": "1001", "gacha_type": "301", "time": "2026-10-01 10:00:00", "name": "丝柯克", "item_type": "角色", "rank_type": "5", "id": "100" }
                ]
            }
        })
        .to_string();
        let page3 = json!({
            "retcode": 0,
            "message": "OK",
            "data": { "region": "cn_gf01", "list": [] }
        })
        .to_string();

        // Case 1: incomplete previous pool must NOT early-stop when hitting known id "200",
        // and must NOT stop early when page size < 20.
        let (base1, h1) =
            spawn_mock_gacha_server(vec![page1.clone(), page2.clone(), page3.clone()]).await;
        let client = MysClient::new(MysConfig::default()).expect("client");
        let cfg1 = GachaUrlConfig {
            api_base: base1,
            authkey: "k".to_string(),
            authkey_ver: "1".to_string(),
            sign_type: "2".to_string(),
            auth_appid: "webview_gacha".to_string(),
            lang: "zh-cn".to_string(),
            game_biz: "hk4e_cn".to_string(),
            region: Some("cn_gf01".to_string()),
        };
        let known: HashSet<String> = ["200".to_string()].into_iter().collect();
        let out1 = fetch_pool_pages(
            &client,
            &cfg1,
            "301",
            "角色活动祈愿",
            false,
            false,
            &known,
            Duration::ZERO,
            |_, _, _, _| {},
            || false,
            0,
        )
        .await
        .expect("incomplete pool fetch");
        assert!(out1.completed);
        assert_eq!(out1.records.len(), 3);
        assert!(out1.records.iter().any(|r| r.name == "丝柯克"));
        let reqs1 = h1.await.expect("reqs1");
        assert_eq!(reqs1.len(), 3);
        assert!(reqs1[1].contains("end_id=200"));
        assert!(reqs1[2].contains("end_id=100"));

        // Case 2: previously completed pool SHOULD early-stop cleanly at known id "200".
        let (base2, h2) = spawn_mock_gacha_server(vec![page1]).await;
        let cfg2 = GachaUrlConfig {
            api_base: base2,
            ..cfg1
        };
        let out2 = fetch_pool_pages(
            &client,
            &cfg2,
            "301",
            "角色活动祈愿",
            false,
            true,
            &known,
            Duration::ZERO,
            |_, _, _, _| {},
            || false,
            0,
        )
        .await
        .expect("completed pool fetch");
        assert!(out2.completed);
        assert_eq!(out2.records.len(), 1);
        assert_eq!(out2.records[0].id, "300");
        assert_eq!(h2.await.expect("reqs2").len(), 1);
    }
}
