mod agent;
mod background;
mod config_io;
mod discovery;
mod downloader;
mod gacha;
mod game_auth;
mod game_scan;
mod launcher;
mod miyoushe;
mod mod_market;
mod models;
mod prefs;
mod runtime_manager;
mod server_switch;
mod updater;

use crate::models::{
    AppUpdateProgressEvent, BackgroundCacheStats, BingBackgroundState, DownloadProgressEvent,
    DownloadRequest, GachaImportResult, GachaRecordsPage, GachaSyncResult, GachaWorkspaceState,
    GameScanResult, HoyoverseBackgroundItem, HoyoverseCatalog, LauncherPrefs, LocalMediaItem,
    LogFileEntry, MapVerifyResult, MiyousheNewsFeed, ModMarketCatalog, ModMarketInstallResult,
    MysQrPollResponse, MysQrStartResponse, MysWorkspaceState, RuntimeDownloadProgressEvent,
    RuntimeInstallResult, SophonBuildInfo, UpdateCheckResult, WorkspaceSnapshot,
};

pub fn run_cli_game_scan(out_path: &str) -> i32 {
    game_scan::run_cli_scan_to_file(out_path)
}
use std::collections::BTreeMap;
use std::path::PathBuf;
use spindle_game_server::{ServerProgress, ServerState, SwitchPreview, SwitchResult};
use tauri::{AppHandle, Manager};

fn build_snapshot(p: LauncherPrefs) -> WorkspaceSnapshot {
    let (runtime_root, runtime_root_source) = discovery::resolve_runtime_root(&p);
    let managed_runtime_dir = discovery::managed_runtime_dir();
    let app_config_dir = prefs::app_config_dir().ok();
    let runtime_config_dir = prefs::runtime_config_dir().ok();
    let logs_dir = prefs::runtime_logs_dir().ok();
    let runtime_meta = runtime_root
        .as_deref()
        .and_then(runtime_manager::read_installed_meta);
    let (game_exe, game_exe_source) = discovery::find_game_exe(&p);
    let game_running_pids = discovery::find_running_yuanshen();

    let (mut mappings, mods) = if let Some(ref root) = runtime_root {
        let cfg_root = runtime_config_dir
            .clone()
            .unwrap_or_else(|| root.join("config"));
        (
            discovery::discover_mappings(root),
            config_io::scan_mods(root, &cfg_root),
        )
    } else {
        (Vec::new(), Vec::new())
    };
    let last_result = launcher::read_last_result(runtime_root.as_deref());
    let last_request_raw = launcher::read_last_request_raw(runtime_root.as_deref());
    let recent_log_lines = launcher::read_recent_log_lines(runtime_root.as_deref(), 40);

    // Put the mapping for the currently selected executable first so UI
    // consumers that pick the first core_exists entry see CN or OS correctly.
    if let Some(module) = game_exe
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string())
    {
        mappings.sort_by_key(|m| if m.module.eq_ignore_ascii_case(&module) { 0u8 } else { 1u8 });
    }
    let active_mapping_version = discovery::select_active_mapping(&mappings, game_exe.as_deref())
        .map(|m| m.version.clone());
    let loader_ui = config_io::read_loader_ui_config(
        runtime_config_dir.as_deref(),
        runtime_root.as_deref(),
    );
    let preflight = launcher::run_preflight(
        runtime_root.as_deref(),
        game_exe.as_deref(),
        &game_running_pids,
        &mappings,
        &mods,
    );

    let server_state = game_exe
        .as_ref()
        .and_then(|p| p.parent())
        .filter(|dir| dir.is_dir())
        .map(spindle_game_server::detect_game_server);

    WorkspaceSnapshot {
        runtime_root: runtime_root.map(|r| r.to_string_lossy().to_string()),
        runtime_root_source,
        managed_runtime_dir: managed_runtime_dir.map(|r| r.to_string_lossy().to_string()),
        app_config_dir: app_config_dir.map(|r| r.to_string_lossy().to_string()),
        logs_dir: logs_dir.map(|r| r.to_string_lossy().to_string()),
        runtime_meta,
        game_exe: game_exe.map(|g| g.to_string_lossy().to_string()),
        game_exe_source,
        game_running_pids,
        active_mapping_version,
        mappings,
        mods,
        loader_ui,
        preflight,
        last_result,
        last_request_raw,
        recent_log_lines,
        prefs: p,
        server_state,
    }
}

#[tauri::command]
fn load_workspace() -> WorkspaceSnapshot {
    let p = prefs::load_prefs();
    build_snapshot(p)
}

#[tauri::command]
fn update_prefs(mut new_prefs: LauncherPrefs) -> Result<WorkspaceSnapshot, String> {
    let prev = prefs::load_prefs();
    new_prefs.language = config_io::normalize_language_setting(&new_prefs.language);
    prefs::save_prefs(&new_prefs)?;
    if new_prefs.language != prev.language {
        if let Ok(cfg_root) = prefs::runtime_config_dir() {
            let cfg_path = cfg_root.join("loader_ui.txt");
            let mut updates = BTreeMap::new();
            updates.insert("language".to_string(), new_prefs.language.clone());
            let _ = config_io::write_kv_file_atomic(&cfg_path, &updates);
        }
    }
    Ok(build_snapshot(new_prefs))
}

#[tauri::command]
fn save_mod_config(
    mod_id: String,
    values: BTreeMap<String, String>,
) -> Result<WorkspaceSnapshot, String> {
    let p = prefs::load_prefs();
    let (Some(root), _) = discovery::resolve_runtime_root(&p) else {
        return Err("未找到 Runtime 根目录".to_string());
    };
    let cfg_root = prefs::runtime_config_dir()?;
    let mods = config_io::scan_mods(&root, &cfg_root);
    let record = mods
        .into_iter()
        .find(|m| m.id == mod_id)
        .ok_or_else(|| format!("未找到 Mod：{mod_id}"))?;
    let schema = record
        .ui_schema
        .ok_or_else(|| format!("Mod {mod_id} 未声明 spindle.ui.json"))?;
    if !config_io::is_safe_config_file(&schema.config_file) {
        return Err("配置文件名非法".to_string());
    }
    let cfg_path = cfg_root
        .join("mods")
        .join(&record.id)
        .join(&schema.config_file);
    config_io::write_kv_file_atomic(&cfg_path, &values)?;
    Ok(build_snapshot(p))
}

#[tauri::command]
fn reset_mod_config(mod_id: String) -> Result<WorkspaceSnapshot, String> {
    let p = prefs::load_prefs();
    let (Some(root), _) = discovery::resolve_runtime_root(&p) else {
        return Err("未找到 Runtime 根目录".to_string());
    };
    let cfg_root = prefs::runtime_config_dir()?;
    let mods = config_io::scan_mods(&root, &cfg_root);
    let record = mods
        .into_iter()
        .find(|m| m.id == mod_id)
        .ok_or_else(|| format!("未找到 Mod：{mod_id}"))?;
    let schema = record
        .ui_schema
        .ok_or_else(|| format!("Mod {mod_id} 未声明 spindle.ui.json"))?;
    if !config_io::is_safe_config_file(&schema.config_file) {
        return Err("配置文件名非法".to_string());
    }
    let defaults = config_io::default_values_for_schema(&schema);
    let cfg_path = cfg_root
        .join("mods")
        .join(&record.id)
        .join(&schema.config_file);
    config_io::write_kv_file_atomic(&cfg_path, &defaults)?;
    Ok(build_snapshot(p))
}

#[tauri::command]
fn save_loader_config(
    toggle: String,
    scale: i32,
    hide_uid: bool,
    language: Option<String>,
) -> Result<WorkspaceSnapshot, String> {
    let mut p = prefs::load_prefs();
    let cfg_root = prefs::runtime_config_dir()?;
    let cfg_path = cfg_root.join("loader_ui.txt");
    let mut updates = BTreeMap::new();
    updates.insert("toggle".to_string(), toggle.trim().to_string());
    updates.insert("scale".to_string(), scale.clamp(65, 100).to_string());
    updates.insert(
        "hide_uid".to_string(),
        if hide_uid { "1" } else { "0" }.to_string(),
    );
    if let Some(lang) = language {
        let norm = config_io::normalize_language_setting(&lang);
        updates.insert("language".to_string(), norm.clone());
        p.language = norm;
        let _ = prefs::save_prefs(&p);
    }
    config_io::write_kv_file_atomic(&cfg_path, &updates)?;
    Ok(build_snapshot(p))
}

#[tauri::command]
async fn launch_game(app: AppHandle, inject_override: Option<bool>) -> Result<(), String> {
    let p = prefs::load_prefs();
    let inject = inject_override.unwrap_or(p.inject_enabled);
    let (game_exe, _) = discovery::find_game_exe(&p);
    let game_exe = game_exe
        .ok_or_else(|| "未找到 YuanShen.exe 或 GenshinImpact.exe，请先指定游戏路径".to_string())?;
    let running = discovery::find_running_yuanshen();
    if !running.is_empty() {
        let pids = running
            .iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!("游戏已在运行（PID: {pids}），请先关闭游戏"));
    }

    let (runtime_root, _) = discovery::resolve_runtime_root(&p);
    let root = if inject {
        runtime_root.ok_or_else(|| "未找到 Runtime 根目录".to_string())?
    } else {
        runtime_root.unwrap_or_else(|| PathBuf::from("."))
    };
    let game_version = if inject {
        let mappings = discovery::discover_mappings(&root);
        discovery::select_active_mapping(&mappings, Some(&game_exe))
            .map(|m| m.version.clone())
            .unwrap_or_else(|| "7.3.0".to_string())
    } else {
        "7.3.0".to_string()
    };

    let should_minimize = p.minimize_on_launch;
    let app_for_job = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        launcher::start_launch_job(app_for_job, root, game_exe, game_version, p, inject)
    })
    .await
    .map_err(|e| format!("启动任务失败: {e}"))??;
    if should_minimize && !inject {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.minimize();
        }
    }
    Ok(())
}

#[tauri::command]
async fn verify_map_hash(version: String) -> Result<MapVerifyResult, String> {
    let p = prefs::load_prefs();
    let (Some(root), _) = discovery::resolve_runtime_root(&p) else {
        return Err("未找到 Runtime 根目录".to_string());
    };
    let module = discovery::find_game_exe(&p)
        .0
        .map(|exe| discovery::game_module_name(&exe));
    tauri::async_runtime::spawn_blocking(move || {
        discovery::verify_map_sha256(&root, &version, module.as_deref())
    })
    .await
    .map_err(|e| format!("校验任务失败: {e}"))?
}

#[tauri::command]
fn list_log_files() -> Result<Vec<LogFileEntry>, String> {
    let p = prefs::load_prefs();
    let (runtime_root, _) = discovery::resolve_runtime_root(&p);
    Ok(launcher::list_log_files(runtime_root.as_deref()))
}

#[tauri::command]
fn read_log_file(path: String) -> Result<String, String> {
    let p = prefs::load_prefs();
    let (runtime_root, _) = discovery::resolve_runtime_root(&p);
    launcher::read_log_file_content(runtime_root.as_deref(), &path)
}

#[tauri::command]
fn open_in_explorer(path: String, select: bool) -> Result<(), String> {
    launcher::open_in_explorer(&path, select)
}

#[tauri::command]
fn read_image_data_url(path: String) -> Result<String, String> {
    launcher::read_image_data_url(&path)
}

#[tauri::command]
fn get_bing_state() -> BingBackgroundState {
    background::bing::get_cached_state()
}

#[tauri::command]
async fn fetch_bing_next(
    date: Option<String>,
    force_network: Option<bool>,
) -> Result<BingBackgroundState, String> {
    let p = prefs::load_prefs();
    background::bing::fetch_next_and_prefetch(&p, date, force_network.unwrap_or(false)).await
}

#[tauri::command]
async fn fetch_hoyoverse_backgrounds(
    force_refresh: Option<bool>,
) -> Result<HoyoverseCatalog, String> {
    let mut p = prefs::load_prefs();
    let (catalog, should_save_prefs) =
        background::hoyoverse::fetch_catalog(&mut p, force_refresh.unwrap_or(false)).await?;
    if should_save_prefs {
        prefs::save_prefs(&p)?;
    }
    Ok(catalog)
}

#[tauri::command]
async fn prepare_hoyoverse_background(id: String) -> Result<HoyoverseBackgroundItem, String> {
    let mut p = prefs::load_prefs();
    let (catalog, _should_save_prefs) =
        background::hoyoverse::fetch_catalog(&mut p, false).await?;
    let item = catalog
        .items
        .into_iter()
        .find(|i| i.id == id)
        .ok_or_else(|| format!("未找到背景项: {id}"))?;
    let updated =
        background::hoyoverse::ensure_item_media(&item, p.allow_video_background).await?;
    p.hoyoverse_selected_id = Some(id);
    prefs::save_prefs(&p)?;
    Ok(updated)
}

#[tauri::command]
fn scan_local_slideshow(folder: String) -> Result<Vec<LocalMediaItem>, String> {
    let p = prefs::load_prefs();
    background::scan_slideshow_folder(std::path::Path::new(&folder), p.allow_video_background)
}

#[tauri::command]
fn get_bg_cache_stats() -> BackgroundCacheStats {
    background::get_background_cache_stats()
}

#[tauri::command]
fn clear_bg_cache() -> Result<BackgroundCacheStats, String> {
    background::clear_background_cache()
}

#[tauri::command]
async fn fetch_sophon_build(target_dir: Option<String>) -> Result<SophonBuildInfo, String> {
    downloader::fetch_build_info(target_dir.as_deref()).await
}

#[tauri::command]
async fn start_game_download(
    app: AppHandle,
    request: DownloadRequest,
) -> Result<DownloadProgressEvent, String> {
    let target_dir = request.target_dir.clone();
    let mode = request.mode.clone();
    let evt = downloader::start_download_job(app, request).await?;
    if mode != "verify" {
        for name in ["YuanShen.exe", "GenshinImpact.exe"] {
            let exe_candidate = PathBuf::from(&target_dir).join(name);
            if exe_candidate.is_file() {
                let mut p = prefs::load_prefs();
                if p.game_exe.as_deref().unwrap_or("").trim().is_empty() {
                    p.game_exe = Some(exe_candidate.to_string_lossy().to_string());
                    let _ = prefs::save_prefs(&p);
                }
                break;
            }
        }
    }
    Ok(evt)
}

#[tauri::command]
fn cancel_game_download() -> bool {
    downloader::request_cancel()
}

#[tauri::command]
fn get_download_progress() -> Option<DownloadProgressEvent> {
    downloader::get_current_progress()
}

#[tauri::command]
async fn fetch_miyoushe_news(force_refresh: Option<bool>) -> Result<MiyousheNewsFeed, String> {
    miyoushe::fetch_news_feed(force_refresh.unwrap_or(false)).await
}

#[tauri::command]
async fn mys_get_state(refresh_active: Option<bool>) -> Result<MysWorkspaceState, String> {
    miyoushe::get_workspace_state(refresh_active.unwrap_or(false)).await
}

#[tauri::command]
async fn mys_switch_account(
    account_id: String,
    refresh_live: Option<bool>,
) -> Result<MysWorkspaceState, String> {
    miyoushe::switch_account(&account_id, refresh_live.unwrap_or(true)).await
}

#[tauri::command]
async fn mys_remove_account(account_id: String) -> Result<MysWorkspaceState, String> {
    miyoushe::remove_account(&account_id).await
}

#[tauri::command]
async fn mys_create_qr_login() -> Result<MysQrStartResponse, String> {
    miyoushe::create_qr_login().await
}

#[tauri::command]
async fn mys_poll_qr_login(ticket: String) -> Result<MysQrPollResponse, String> {
    miyoushe::poll_qr_login(&ticket).await
}

#[tauri::command]
async fn mys_daily_sign_in(account_id: Option<String>) -> Result<String, String> {
    miyoushe::daily_sign_in(account_id.as_deref()).await
}

#[tauri::command]
async fn mys_bind_game_login(account_id: Option<String>) -> Result<MysWorkspaceState, String> {
    miyoushe::bind_current_game_login(account_id.as_deref()).await
}

#[tauri::command]
async fn mys_unbind_game_login(account_id: Option<String>) -> Result<MysWorkspaceState, String> {
    miyoushe::unbind_game_login(account_id.as_deref()).await
}

#[tauri::command]
async fn mys_apply_game_login(account_id: Option<String>) -> Result<MysWorkspaceState, String> {
    miyoushe::apply_account_game_login(account_id.as_deref()).await
}

#[tauri::command]
async fn mys_scan_screen_game_qr(
    account_id: Option<String>,
    timeout_secs: Option<u64>,
) -> Result<String, String> {
    miyoushe::scan_screen_and_confirm_game_qr(account_id.as_deref(), timeout_secs.unwrap_or(12))
        .await
}

#[tauri::command]
async fn mys_confirm_game_qr_url(
    account_id: Option<String>,
    qr_url: String,
) -> Result<String, String> {
    miyoushe::confirm_game_qr_for_account(account_id.as_deref(), &qr_url).await
}

#[tauri::command]
fn mys_start_auto_game_qr_login(
    app: AppHandle,
    account_id: Option<String>,
    timeout_secs: Option<u64>,
) -> Result<String, String> {
    miyoushe::start_auto_game_qr_login(app, account_id.as_deref(), timeout_secs.unwrap_or(90))
}

#[tauri::command]
fn gacha_get_state(uid: Option<String>) -> GachaWorkspaceState {
    gacha::get_workspace(uid.as_deref())
}

#[tauri::command]
fn gacha_switch_profile(uid: String) -> Result<GachaWorkspaceState, String> {
    gacha::switch_profile(&uid)
}

#[tauri::command]
fn gacha_delete_profile(uid: String) -> Result<GachaWorkspaceState, String> {
    gacha::delete_profile(&uid)
}

#[tauri::command]
async fn gacha_sync(
    app: AppHandle,
    source: String,
    account_id: Option<String>,
    raw_url: Option<String>,
    full_refresh: Option<bool>,
) -> Result<GachaSyncResult, String> {
    gacha::sync_gacha(
        app,
        &source,
        account_id.as_deref(),
        raw_url.as_deref(),
        full_refresh.unwrap_or(false),
    )
    .await
}

#[tauri::command]
fn gacha_cancel_sync() -> bool {
    gacha::cancel_sync()
}

#[tauri::command]
fn gacha_query_records(
    uid: Option<String>,
    pool_type: Option<String>,
    rank_type: Option<String>,
    search: Option<String>,
    page: Option<usize>,
    page_size: Option<usize>,
) -> GachaRecordsPage {
    gacha::query_records(
        uid.as_deref(),
        pool_type.as_deref(),
        rank_type.as_deref(),
        search.as_deref(),
        page.unwrap_or(1),
        page_size.unwrap_or(50),
    )
}

#[tauri::command]
fn gacha_import_uigf(path: String) -> Result<GachaImportResult, String> {
    gacha::import_uigf_file(&path)
}

#[tauri::command]
fn gacha_export_uigf(uid: Option<String>, path: String) -> Result<String, String> {
    gacha::export_uigf_file(uid.as_deref(), &path)
}

#[tauri::command]
fn agent_get_config() -> Result<spindle_agent::AgentConfigView, String> {
    agent::get_config()
}

#[tauri::command]
fn agent_save_config(
    input: spindle_agent::AgentConfigSaveInput,
) -> Result<spindle_agent::AgentConfigView, String> {
    agent::save_config(input)
}

#[tauri::command]
async fn agent_test_provider(
    input: spindle_agent::ProviderSaveInput,
) -> Result<spindle_agent::ProviderTestResult, String> {
    agent::test_provider_connection(input).await
}

#[tauri::command]
fn agent_list_sessions() -> Result<Vec<spindle_agent::SessionSummary>, String> {
    agent::list_agent_sessions()
}

#[tauri::command]
fn agent_get_session(session_id: String) -> Result<spindle_agent::AgentSession, String> {
    agent::get_agent_session(&session_id)
}

#[tauri::command]
fn agent_create_session(
    title: Option<String>,
    reasoning_effort: Option<spindle_agent::ReasoningEffort>,
) -> Result<spindle_agent::AgentSession, String> {
    agent::create_agent_session(title.as_deref(), reasoning_effort)
}

#[tauri::command]
fn agent_rename_session(
    session_id: String,
    title: String,
) -> Result<spindle_agent::AgentSession, String> {
    agent::rename_agent_session(&session_id, &title)
}

#[tauri::command]
fn agent_set_reasoning_effort(
    session_id: String,
    effort: spindle_agent::ReasoningEffort,
) -> Result<spindle_agent::AgentSession, String> {
    agent::set_agent_reasoning_effort(&session_id, effort)
}

#[tauri::command]
fn agent_delete_session(session_id: String) -> Result<bool, String> {
    agent::remove_agent_session(&session_id)
}

#[tauri::command]
async fn agent_send_message(
    app: AppHandle,
    session_id: String,
    run_id: String,
    message: String,
    provider_id: Option<String>,
    reasoning_effort: Option<spindle_agent::ReasoningEffort>,
) -> Result<spindle_agent::StoredMessage, String> {
    agent::send_message(app, session_id, run_id, message, provider_id, reasoning_effort).await
}

#[tauri::command]
fn agent_cancel_run(run_id: String) -> Result<bool, String> {
    agent::cancel_run(&run_id)
}

#[tauri::command]
fn agent_respond_approval(
    approval_id: String,
    approved: bool,
    remember_for_session: bool,
) -> Result<bool, String> {
    agent::respond_approval(&approval_id, approved, remember_for_session)
}

#[tauri::command]
fn agent_list_automations() -> Result<Vec<spindle_agent::AutomationRule>, String> {
    agent::list_automations()
}

#[tauri::command]
fn agent_save_automation(
    rule: spindle_agent::AutomationRule,
) -> Result<spindle_agent::AutomationRule, String> {
    agent::save_automation(rule)
}

#[tauri::command]
async fn agent_run_automation_now(
    app: AppHandle,
    rule_id: String,
) -> Result<spindle_agent::AutomationLogEntry, String> {
    agent::run_automation_now(app, &rule_id).await
}

#[tauri::command]
fn agent_get_automation_logs() -> Result<Vec<spindle_agent::AutomationLogEntry>, String> {
    agent::get_automation_logs()
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    launcher::open_external_url(&url)
}

#[tauri::command]
async fn mod_market_fetch(force_refresh: Option<bool>) -> Result<ModMarketCatalog, String> {
    let p = prefs::load_prefs();
    mod_market::fetch_catalog(&p, force_refresh.unwrap_or(false)).await
}

#[tauri::command]
async fn mod_market_install(
    app: AppHandle,
    mod_id: String,
) -> Result<ModMarketInstallResult, String> {
    let p = prefs::load_prefs();
    mod_market::install_mod(&app, &p, &mod_id).await
}

#[tauri::command]
fn mod_market_uninstall(mod_id: String) -> Result<WorkspaceSnapshot, String> {
    let p = prefs::load_prefs();
    mod_market::uninstall_mod(&p, &mod_id)
}

#[tauri::command]
fn game_server_state(game_dir: Option<String>) -> Result<ServerState, String> {
    server_switch::state(game_dir)
}

#[tauri::command]
async fn game_server_preview(
    game_dir: Option<String>,
    target: String,
) -> Result<SwitchPreview, String> {
    tauri::async_runtime::spawn_blocking(move || server_switch::preview(game_dir, target))
        .await
        .map_err(|e| format!("换服预览任务失败：{e}"))?
}

#[tauri::command]
async fn game_server_switch(
    app: AppHandle,
    game_dir: Option<String>,
    target: String,
) -> Result<SwitchResult, String> {
    server_switch::switch(app, game_dir, target).await
}

#[tauri::command]
fn game_server_cancel() -> bool {
    server_switch::cancel_switch()
}

#[tauri::command]
fn game_server_progress() -> Option<ServerProgress> {
    server_switch::current_progress()
}

#[tauri::command]
async fn runtime_download(
    app: AppHandle,
    custom_url: Option<String>,
) -> Result<RuntimeInstallResult, String> {
    let p = prefs::load_prefs();
    runtime_manager::download_and_install(&app, &p, custom_url).await
}

#[tauri::command]
fn runtime_cancel_download() -> bool {
    runtime_manager::cancel_download()
}

#[tauri::command]
fn runtime_download_progress() -> Option<RuntimeDownloadProgressEvent> {
    runtime_manager::current_progress()
}

#[tauri::command]
async fn updater_check() -> Result<UpdateCheckResult, String> {
    updater::check_updates().await
}

#[tauri::command]
async fn updater_apply_launcher(
    app: AppHandle,
    download_url: Option<String>,
    asset_name: Option<String>,
    expected_sha256: Option<String>,
    release_tag: Option<String>,
) -> Result<String, String> {
    updater::download_and_apply_launcher_update(
        app,
        download_url,
        asset_name,
        expected_sha256,
        release_tag,
    )
    .await
}

#[tauri::command]
fn updater_cancel() -> bool {
    updater::cancel_update()
}

#[tauri::command]
fn updater_progress() -> Option<AppUpdateProgressEvent> {
    updater::current_progress()
}

#[tauri::command]
async fn scan_game_exe(allow_elevate: Option<bool>) -> Result<GameScanResult, String> {
    let allow = allow_elevate.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || game_scan::scan_with_optional_elevation(allow))
        .await
        .map_err(|e| format!("扫描任务失败: {e}"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            agent::start_background_scheduler(app.handle().clone());
            Ok(())
        })
        .register_uri_scheme_protocol("spindle-media", |_ctx, request| {
            background::handle_media_protocol(request)
        })
        .invoke_handler(tauri::generate_handler![
            load_workspace,
            update_prefs,
            save_mod_config,
            reset_mod_config,
            save_loader_config,
            launch_game,
            verify_map_hash,
            list_log_files,
            read_log_file,
            open_in_explorer,
            read_image_data_url,
            get_bing_state,
            fetch_bing_next,
            fetch_hoyoverse_backgrounds,
            prepare_hoyoverse_background,
            scan_local_slideshow,
            get_bg_cache_stats,
            clear_bg_cache,
            fetch_sophon_build,
            start_game_download,
            cancel_game_download,
            get_download_progress,
            fetch_miyoushe_news,
            mys_get_state,
            mys_switch_account,
            mys_remove_account,
            mys_create_qr_login,
            mys_poll_qr_login,
            mys_daily_sign_in,
            mys_bind_game_login,
            mys_unbind_game_login,
            mys_apply_game_login,
            mys_scan_screen_game_qr,
            mys_confirm_game_qr_url,
            mys_start_auto_game_qr_login,
            gacha_get_state,
            gacha_switch_profile,
            gacha_delete_profile,
            gacha_sync,
            gacha_cancel_sync,
            gacha_query_records,
            gacha_import_uigf,
            gacha_export_uigf,
            agent_get_config,
            agent_save_config,
            agent_test_provider,
            agent_list_sessions,
            agent_get_session,
            agent_create_session,
            agent_rename_session,
            agent_set_reasoning_effort,
            agent_delete_session,
            agent_send_message,
            agent_cancel_run,
            agent_respond_approval,
            agent_list_automations,
            agent_save_automation,
            agent_run_automation_now,
            agent_get_automation_logs,
            open_external_url,
            mod_market_fetch,
            mod_market_install,
            mod_market_uninstall,
            scan_game_exe,
            game_server_state,
            game_server_preview,
            game_server_switch,
            game_server_cancel,
            game_server_progress,
            runtime_download,
            runtime_cancel_download,
            runtime_download_progress,
            updater_check,
            updater_apply_launcher,
            updater_cancel,
            updater_progress,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Spindle Launcher");
}
