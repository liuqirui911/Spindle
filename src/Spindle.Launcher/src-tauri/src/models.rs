use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn default_true() -> bool {
    true
}

fn default_wallpaper_id() -> String {
    "default".to_string()
}

fn default_curtain_opacity() -> String {
    "standard".to_string()
}

fn default_timeout_ms() -> u32 {
    30_000
}

fn default_background_source() -> String {
    "builtin".to_string()
}

fn default_bing_mode() -> String {
    "official".to_string()
}

fn default_bing_locale() -> String {
    "zh-CN".to_string()
}

fn default_slideshow_interval_sec() -> u32 {
    30
}

fn default_hoyoverse_region() -> String {
    "cn".to_string()
}

fn default_hoyoverse_language() -> String {
    "zh-cn".to_string()
}

fn default_download_lang() -> String {
    "zh-cn".to_string()
}

fn default_download_concurrency() -> usize {
    64
}

fn default_language() -> String {
    "auto".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherPrefs {
    #[serde(default)]
    pub runtime_dir: Option<String>,
    #[serde(default)]
    pub game_exe: Option<String>,
    #[serde(default = "default_true")]
    pub inject_enabled: bool,
    #[serde(default = "default_wallpaper_id")]
    pub wallpaper_id: String,
    #[serde(default)]
    pub custom_wallpaper_path: Option<String>,
    #[serde(default)]
    pub rail_expanded: bool,
    #[serde(default = "default_curtain_opacity")]
    pub curtain_opacity: String,
    #[serde(default)]
    pub minimize_on_launch: bool,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u32,
    #[serde(default)]
    pub extra_args: String,
    #[serde(default = "default_background_source")]
    pub background_source: String,
    #[serde(default = "default_true")]
    pub allow_video_background: bool,
    #[serde(default)]
    pub is_bing_background_enabled: bool,
    #[serde(default = "default_bing_mode")]
    pub bing_mode: String,
    #[serde(default = "default_bing_locale")]
    pub bing_locale: String,
    #[serde(default)]
    pub background_slideshow_folder: Option<String>,
    #[serde(default = "default_slideshow_interval_sec")]
    pub slideshow_interval_sec: u32,
    #[serde(default = "default_hoyoverse_region")]
    pub hoyoverse_region: String,
    #[serde(default = "default_hoyoverse_language")]
    pub hoyoverse_language: String,
    #[serde(default)]
    pub custom_background_api_url: Option<String>,
    #[serde(default)]
    pub hoyoverse_selected_id: Option<String>,
    #[serde(default)]
    pub background_json_hash: Option<String>,
    #[serde(default)]
    pub download_dir: Option<String>,
    #[serde(default = "default_download_lang")]
    pub download_lang: String,
    #[serde(default = "default_download_concurrency")]
    pub download_concurrency: usize,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default)]
    pub mod_market_index_url: Option<String>,
    #[serde(default)]
    pub runtime_download_url: Option<String>,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
}

impl Default for LauncherPrefs {
    fn default() -> Self {
        Self {
            runtime_dir: None,
            game_exe: None,
            inject_enabled: true,
            wallpaper_id: default_wallpaper_id(),
            custom_wallpaper_path: None,
            rail_expanded: false,
            curtain_opacity: default_curtain_opacity(),
            minimize_on_launch: false,
            timeout_ms: default_timeout_ms(),
            extra_args: String::new(),
            background_source: default_background_source(),
            allow_video_background: true,
            is_bing_background_enabled: false,
            bing_mode: default_bing_mode(),
            bing_locale: default_bing_locale(),
            background_slideshow_folder: None,
            slideshow_interval_sec: default_slideshow_interval_sec(),
            hoyoverse_region: default_hoyoverse_region(),
            hoyoverse_language: default_hoyoverse_language(),
            custom_background_api_url: None,
            hoyoverse_selected_id: None,
            background_json_hash: None,
            download_dir: None,
            download_lang: default_download_lang(),
            download_concurrency: default_download_concurrency(),
            language: default_language(),
            mod_market_index_url: None,
            runtime_download_url: None,
            auto_check_updates: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModUiField {
    pub key: String,
    pub label: String,
    #[serde(rename = "type")]
    pub field_type: String,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub step: Option<f64>,
    pub default: serde_json::Value,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(default)]
    pub hold_mode: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModUiFieldLocaleOverride {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModUiLocaleOverride {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub fields: BTreeMap<String, ModUiFieldLocaleOverride>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModUiSchema {
    pub schema_version: u32,
    #[serde(default)]
    pub order: i32,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub config_file: String,
    #[serde(default)]
    pub scroll: Option<bool>,
    #[serde(default)]
    pub fields: Vec<ModUiField>,
    #[serde(default)]
    pub i18n: BTreeMap<String, ModUiLocaleOverride>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModRecord {
    pub dir_name: String,
    pub id: String,
    pub version: String,
    pub entry: String,
    pub mod_dir: String,
    pub dll_path: String,
    pub dll_exists: bool,
    pub dll_size_bytes: u64,
    pub dependencies: BTreeMap<String, String>,
    pub ui_schema: Option<ModUiSchema>,
    pub config_path: Option<String>,
    pub config_exists: bool,
    pub config_values: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModMarketFileEntry {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModMarketItem {
    pub id: String,
    pub version: String,
    pub title: String,
    pub description: String,
    pub directory: String,
    pub dir_name: String,
    pub entry: String,
    pub dependencies: BTreeMap<String, String>,
    pub manifest: String,
    pub ui: Option<String>,
    pub file_count: usize,
    pub total_size: u64,
    pub files: Vec<ModMarketFileEntry>,
    pub installed: bool,
    pub installed_version: Option<String>,
    pub installed_dir: Option<String>,
    pub update_available: bool,
    pub local_files_verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModMarketCatalog {
    pub schema_version: u32,
    pub generated_at: String,
    pub repo_url: String,
    pub index_url: String,
    pub fetched_at_ms: u64,
    pub from_cache: bool,
    pub mods: Vec<ModMarketItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModMarketProgressEvent {
    pub mod_id: String,
    pub phase: String,
    pub file_index: usize,
    pub file_count: usize,
    pub current_file: String,
    pub bytes_downloaded: u64,
    pub bytes_total: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModMarketInstallResult {
    pub mod_id: String,
    pub dir_name: String,
    pub version: String,
    pub installed_files: usize,
    pub reused_files: usize,
    pub total_bytes: u64,
    pub workspace: WorkspaceSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderUiConfig {
    pub config_path: Option<String>,
    pub config_exists: bool,
    pub toggle: String,
    pub scale: i32,
    pub hide_uid: bool,
    #[serde(default = "default_language")]
    pub language: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MappingVersionInfo {
    pub version: String,
    pub module: String,
    pub core_json_path: String,
    pub core_exists: bool,
    pub target_count: usize,
    pub prologue_count: usize,
    pub map_path: String,
    pub map_exists: bool,
    pub map_size_bytes: u64,
    pub sidecar_exists: bool,
    pub sidecar_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapVerifyResult {
    pub version: String,
    pub ok: bool,
    pub actual_hash: String,
    pub expected_hash: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreflightItem {
    pub id: String,
    pub label: String,
    pub status: String,
    pub detail: String,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchProgressEvent {
    pub state: String,
    pub stage: String,
    pub index: i32,
    pub total: i32,
    pub percent: i32,
    pub message: String,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchResultMod {
    pub id: String,
    pub version: String,
    pub order: i32,
    pub dll: String,
    pub has_client: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchResultAdapter {
    pub id: String,
    pub version: String,
    pub game_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchResultSummary {
    pub ok: bool,
    pub status: String,
    pub stage: String,
    pub status_code: i32,
    pub runtime_status_code: Option<i32>,
    pub message: String,
    pub pid: u32,
    pub game_version: String,
    pub loaded_mods: usize,
    pub resumed: bool,
    pub target_terminated: bool,
    pub result_timestamp_ms: Option<u64>,
    pub adapter: Option<LaunchResultAdapter>,
    pub mods: Vec<LaunchResultMod>,
    pub raw_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchFinishedEvent {
    pub mode: String,
    pub ok: bool,
    pub exit_code: i32,
    pub compact_message: String,
    pub result: Option<LaunchResultSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeInstalledMeta {
    pub release_tag: String,
    pub asset_name: String,
    pub asset_sha256: Option<String>,
    pub installed_at_ms: u64,
    pub source_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeDownloadProgressEvent {
    pub phase: String,
    pub message: String,
    pub bytes_downloaded: u64,
    pub bytes_total: u64,
    pub percent: f64,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeInstallResult {
    pub runtime_dir: String,
    pub meta: RuntimeInstalledMeta,
    pub preserved_extra_mods: Vec<String>,
    pub workspace: WorkspaceSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSnapshot {
    pub runtime_root: Option<String>,
    pub runtime_root_source: String,
    pub managed_runtime_dir: Option<String>,
    pub app_config_dir: Option<String>,
    pub logs_dir: Option<String>,
    pub runtime_meta: Option<RuntimeInstalledMeta>,
    pub game_exe: Option<String>,
    pub game_exe_source: String,
    pub game_running_pids: Vec<u32>,
    pub active_mapping_version: Option<String>,
    pub mappings: Vec<MappingVersionInfo>,
    pub mods: Vec<ModRecord>,
    pub loader_ui: LoaderUiConfig,
    pub preflight: Vec<PreflightItem>,
    pub last_result: Option<LaunchResultSummary>,
    pub last_request_raw: Option<String>,
    pub recent_log_lines: Vec<String>,
    pub prefs: LauncherPrefs,
    pub server_state: Option<spindle_game_server::ServerState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogFileEntry {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub modified_ms: u64,
    pub is_archive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BingMeta {
    pub startdate: String,
    pub title: String,
    pub copyright: String,
    pub url: String,
    pub source: String,
    pub fetched_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BingBackgroundState {
    pub current_path: Option<String>,
    pub current_meta: Option<BingMeta>,
    pub has_next_cached: bool,
    pub cache_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HoyoverseBackgroundItem {
    pub id: String,
    pub bg_type: String,
    pub image_url: String,
    pub video_url: Option<String>,
    pub theme_url: Option<String>,
    pub cached_image_path: Option<String>,
    pub cached_video_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HoyoverseCatalog {
    pub region: String,
    pub api_url: String,
    pub json_hash: String,
    pub hash_changed: bool,
    pub items: Vec<HoyoverseBackgroundItem>,
    pub selected_id: Option<String>,
    pub cache_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalMediaItem {
    pub path: String,
    pub name: String,
    pub media_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundCacheStats {
    pub cache_root: String,
    pub bing_bytes: u64,
    pub hoyoverse_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SophonManifestSummary {
    pub matching_field: String,
    pub category_name: String,
    pub manifest_id: String,
    pub manifest_checksum: String,
    pub file_count: u64,
    pub chunk_count: u64,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SophonBuildInfo {
    pub build_id: String,
    pub tag: String,
    pub local_version: Option<String>,
    pub manifests: Vec<SophonManifestSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRequest {
    pub target_dir: String,
    pub mode: String,
    pub lang: String,
    pub concurrency: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgressEvent {
    pub active: bool,
    pub phase: String,
    pub mode: String,
    pub target_dir: String,
    pub version: Option<String>,
    pub downloaded_bytes: u64,
    pub total_download_bytes: u64,
    pub verified_bytes: u64,
    pub total_uncompressed_bytes: u64,
    pub files_done: usize,
    pub files_total: usize,
    pub files_skipped: usize,
    pub files_mismatched: usize,
    pub chunks_done: usize,
    pub chunks_total: usize,
    pub speed_bytes_per_sec: f64,
    pub current_item: String,
    pub message: String,
    pub error: Option<String>,
    pub timestamp_ms: u64,
}

pub use spindle_bridge_mys::models::MiyousheNewsFeed;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MysRoleSummary {
    pub region: String,
    pub region_name: String,
    pub nickname: String,
    pub level: i64,
    pub game_uid_masked: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MysWidgetSummary {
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MysSavedAccountItem {
    pub id: String,
    pub uid_masked: String,
    pub account_name: String,
    pub display_label: String,
    pub role_hint: Option<String>,
    pub has_web_tokens: bool,
    pub has_game_login: bool,
    pub game_login_matches_current: bool,
    pub is_active: bool,
    pub added_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MysAccountDetail {
    pub id: String,
    pub uid_masked: String,
    pub account_name: String,
    pub has_web_tokens: bool,
    pub has_game_login: bool,
    pub game_login_matches_current: bool,
    pub game_login_bound_at_ms: Option<u64>,
    pub is_signed_today: Option<bool>,
    pub roles: Vec<MysRoleSummary>,
    pub widget: Option<MysWidgetSummary>,
    pub warning: Option<String>,
    pub refreshed_at_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MysWorkspaceState {
    pub active_account_id: Option<String>,
    pub accounts: Vec<MysSavedAccountItem>,
    pub active_detail: Option<MysAccountDetail>,
    pub current_game_login_present: bool,
    pub store_warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MysQrStartResponse {
    pub ticket: String,
    pub qr_svg_data_url: String,
    pub expires_in_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MysQrPollResponse {
    pub status: String,
    pub workspace: Option<MysWorkspaceState>,
    pub added_account_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MysAutoLoginEvent {
    pub account_id: String,
    pub phase: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameScanCandidate {
    pub path: String,
    pub has_game_data: bool,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameScanResult {
    pub candidates: Vec<GameScanCandidate>,
    pub method: String,
    pub elapsed_ms: u64,
    pub drives_mft: Vec<String>,
    pub drives_fallback: Vec<String>,
    pub uac_cancelled: bool,
    pub elevated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GachaProfileSummary {
    pub uid: String,
    pub region: String,
    pub nickname: String,
    pub total_pulls: usize,
    pub updated_at_ms: u64,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GachaFiveStarItem {
    pub id: String,
    pub time: String,
    pub name: String,
    pub item_type: String,
    pub gacha_type: String,
    pub pity: usize,
    pub tag: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GachaPoolStats {
    pub pool_type: String,
    pub pool_name: String,
    pub hard_pity: usize,
    pub soft_pity: usize,
    pub total: usize,
    pub primogems: u64,
    pub current_pity_5: usize,
    pub current_pity_4: usize,
    pub count_5: usize,
    pub count_4: usize,
    pub count_3: usize,
    pub rate_5: f64,
    pub rate_4: f64,
    pub avg_pity_5: Option<f64>,
    pub avg_up_pity_5: Option<f64>,
    pub win_5050_count: usize,
    pub lose_5050_count: usize,
    pub win_5050_rate: Option<f64>,
    pub five_stars: Vec<GachaFiveStarItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GachaOverallStats {
    pub total_pulls: usize,
    pub total_primogems: u64,
    pub total_five_stars: usize,
    pub total_four_stars: usize,
    pub first_time: Option<String>,
    pub last_time: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GachaWorkspaceState {
    pub active_uid: Option<String>,
    pub profiles: Vec<GachaProfileSummary>,
    pub overall: GachaOverallStats,
    pub pools: Vec<GachaPoolStats>,
    pub has_game_cache: bool,
    pub cache_path_hint: Option<String>,
    pub storage_warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GachaRecordRow {
    pub id: String,
    pub time: String,
    pub name: String,
    pub item_type: String,
    pub rank_type: String,
    pub gacha_type: String,
    pub uigf_gacha_type: String,
    pub pity: Option<usize>,
    pub tag: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GachaRecordsPage {
    pub total: usize,
    pub page: usize,
    pub page_size: usize,
    pub items: Vec<GachaRecordRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GachaSyncProgressEvent {
    pub active: bool,
    pub phase: String,
    pub pool_type: String,
    pub pool_name: String,
    pub page: u32,
    pub fetched_in_pool: usize,
    pub total_fetched: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GachaSyncResult {
    pub uid: String,
    pub added_count: usize,
    pub total_count: usize,
    pub cancelled: bool,
    pub workspace: GachaWorkspaceState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GachaImportResult {
    pub imported_uids: Vec<String>,
    pub added_count: usize,
    pub total_count: usize,
    pub workspace: GachaWorkspaceState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub checked_at_ms: u64,
    pub current_version: String,
    pub install_mode: String,
    pub launcher_update_available: bool,
    pub launcher_latest_tag: Option<String>,
    pub launcher_latest_version: Option<String>,
    pub launcher_release_url: Option<String>,
    pub launcher_asset_name: Option<String>,
    pub launcher_download_url: Option<String>,
    pub launcher_sha256: Option<String>,
    pub launcher_published_at: Option<String>,
    pub launcher_notes: Option<String>,
    pub runtime_installed: bool,
    pub runtime_current_tag: Option<String>,
    pub runtime_latest_tag: Option<String>,
    pub runtime_update_available: bool,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateProgressEvent {
    pub active: bool,
    pub phase: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub message: String,
}
