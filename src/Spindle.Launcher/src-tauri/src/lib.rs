mod background;
mod config_io;
mod discovery;
mod launcher;
mod models;
mod prefs;

use crate::models::{
    BackgroundCacheStats, BingBackgroundState, HoyoverseBackgroundItem, HoyoverseCatalog,
    LauncherPrefs, LocalMediaItem, LogFileEntry, MapVerifyResult, WorkspaceSnapshot,
};
use std::collections::BTreeMap;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

fn build_snapshot(p: LauncherPrefs) -> WorkspaceSnapshot {
    let (runtime_root, runtime_root_source) = discovery::resolve_runtime_root(&p);
    let (game_exe, game_exe_source) = discovery::find_game_exe(&p);
    let game_running_pids = discovery::find_running_yuanshen();

    let (mappings, mods, last_result, last_request_raw, recent_log_lines) =
        if let Some(ref root) = runtime_root {
            (
                discovery::discover_mappings(root),
                config_io::scan_mods(root),
                launcher::read_last_result(root),
                launcher::read_last_request_raw(root),
                launcher::read_recent_log_lines(root, 40),
            )
        } else {
            (Vec::new(), Vec::new(), None, None, Vec::new())
        };

    let active_mapping_version = mappings
        .iter()
        .find(|m| m.core_exists)
        .map(|m| m.version.clone());
    let loader_ui = config_io::read_loader_ui_config(runtime_root.as_deref());
    let preflight = launcher::run_preflight(
        runtime_root.as_deref(),
        game_exe.as_deref(),
        &game_running_pids,
        &mappings,
        &mods,
    );

    WorkspaceSnapshot {
        runtime_root: runtime_root.map(|r| r.to_string_lossy().to_string()),
        runtime_root_source,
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
    }
}

#[tauri::command]
fn load_workspace() -> WorkspaceSnapshot {
    let p = prefs::load_prefs();
    build_snapshot(p)
}

#[tauri::command]
fn update_prefs(new_prefs: LauncherPrefs) -> Result<WorkspaceSnapshot, String> {
    prefs::save_prefs(&new_prefs)?;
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
    let mods = config_io::scan_mods(&root);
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
    let cfg_path = root
        .join("config")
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
    let mods = config_io::scan_mods(&root);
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
    let cfg_path = root
        .join("config")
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
) -> Result<WorkspaceSnapshot, String> {
    let p = prefs::load_prefs();
    let (Some(root), _) = discovery::resolve_runtime_root(&p) else {
        return Err("未找到 Runtime 根目录".to_string());
    };
    let cfg_path = root.join("config").join("loader_ui.txt");
    let mut updates = BTreeMap::new();
    updates.insert("toggle".to_string(), toggle.trim().to_string());
    updates.insert("scale".to_string(), scale.clamp(65, 100).to_string());
    updates.insert(
        "hide_uid".to_string(),
        if hide_uid { "1" } else { "0" }.to_string(),
    );
    config_io::write_kv_file_atomic(&cfg_path, &updates)?;
    Ok(build_snapshot(p))
}

#[tauri::command]
fn launch_game(app: AppHandle, inject_override: Option<bool>) -> Result<(), String> {
    let p = prefs::load_prefs();
    let inject = inject_override.unwrap_or(p.inject_enabled);
    let (game_exe, _) = discovery::find_game_exe(&p);
    let game_exe = game_exe.ok_or_else(|| "未找到 YuanShen.exe，请先指定游戏路径".to_string())?;
    let running = discovery::find_running_yuanshen();
    if !running.is_empty() {
        let pids = running
            .iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!("YuanShen.exe 已在运行（PID: {pids}），请先关闭游戏"));
    }

    let (runtime_root, _) = discovery::resolve_runtime_root(&p);
    let root = if inject {
        runtime_root.ok_or_else(|| "未找到 Runtime 根目录".to_string())?
    } else {
        runtime_root.unwrap_or_else(|| PathBuf::from("."))
    };
    let game_version = if inject {
        discovery::discover_mappings(&root)
            .into_iter()
            .find(|m| m.core_exists)
            .map(|m| m.version)
            .unwrap_or_else(|| "7.3.0".to_string())
    } else {
        "7.3.0".to_string()
    };

    let should_minimize = p.minimize_on_launch;
    launcher::start_launch_job(app.clone(), root, game_exe, game_version, p, inject)?;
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
    tauri::async_runtime::spawn_blocking(move || discovery::verify_map_sha256(&root, &version))
        .await
        .map_err(|e| format!("校验任务失败: {e}"))?
}

#[tauri::command]
fn list_log_files() -> Result<Vec<LogFileEntry>, String> {
    let p = prefs::load_prefs();
    let (Some(root), _) = discovery::resolve_runtime_root(&p) else {
        return Ok(Vec::new());
    };
    Ok(launcher::list_log_files(&root))
}

#[tauri::command]
fn read_log_file(path: String) -> Result<String, String> {
    let p = prefs::load_prefs();
    let (Some(root), _) = discovery::resolve_runtime_root(&p) else {
        return Err("未找到 Runtime 根目录".to_string());
    };
    launcher::read_log_file_content(&root, &path)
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running Spindle Launcher");
}
