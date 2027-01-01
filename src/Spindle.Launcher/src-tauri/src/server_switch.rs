use crate::models::LauncherPrefs;
use spindle_game_server::{
    detect_game_server, preview_switch, switch_server, ServerProgress, ServerScheme, ServerState,
    SwitchOptions, SwitchPreview, SwitchResult,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::{AppHandle, Emitter};

struct Controller {
    active: bool,
    cancel: Arc<AtomicBool>,
    latest: Option<ServerProgress>,
}

impl Default for Controller {
    fn default() -> Self {
        Self {
            active: false,
            cancel: Arc::new(AtomicBool::new(false)),
            latest: None,
        }
    }
}

fn controller() -> &'static Mutex<Controller> {
    static INSTANCE: OnceLock<Mutex<Controller>> = OnceLock::new();
    INSTANCE.get_or_init(|| Mutex::new(Controller::default()))
}

struct ActiveGuard;

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = controller().lock() {
            guard.active = false;
        }
    }
}

pub fn cancel_switch() -> bool {
    if let Ok(guard) = controller().lock() {
        if guard.active {
            guard.cancel.store(true, Ordering::SeqCst);
            return true;
        }
    }
    false
}

pub fn current_progress() -> Option<ServerProgress> {
    controller()
        .lock()
        .ok()
        .and_then(|guard| guard.latest.clone())
}

pub fn resolve_game_dir(
    prefs: &LauncherPrefs,
    game_dir: Option<String>,
) -> Result<PathBuf, String> {
    if let Some(raw) = game_dir {
        let trimmed = raw.trim().trim_matches('"');
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            let dir = if path.is_file() {
                path.parent()
                    .map(|p| p.to_path_buf())
                    .ok_or_else(|| "无效游戏路径".to_string())?
            } else {
                path
            };
            if !dir.is_dir() {
                return Err(format!("游戏目录不存在：{}", dir.display()));
            }
            return Ok(std::fs::canonicalize(&dir).unwrap_or(dir));
        }
    }
    let (exe, _) = crate::discovery::find_game_exe(prefs);
    let exe = exe.ok_or_else(|| {
        "未找到游戏路径，请先在设置中选择 YuanShen.exe 或 GenshinImpact.exe".to_string()
    })?;
    let dir = exe
        .parent()
        .map(|p| p.to_path_buf())
        .ok_or_else(|| "无法解析游戏目录".to_string())?;
    if exe.is_file() {
        return Ok(std::fs::canonicalize(&dir).unwrap_or(dir));
    }
    if dir.is_dir() {
        return Ok(std::fs::canonicalize(&dir).unwrap_or(dir));
    }
    Err(format!("游戏目录不存在：{}", dir.display()))
}

pub fn state(game_dir: Option<String>) -> Result<ServerState, String> {
    let prefs = crate::prefs::load_prefs();
    let dir = resolve_game_dir(&prefs, game_dir)?;
    Ok(detect_game_server(&dir))
}

pub fn preview(game_dir: Option<String>, target: String) -> Result<SwitchPreview, String> {
    let prefs = crate::prefs::load_prefs();
    let dir = resolve_game_dir(&prefs, game_dir)?;
    let scheme = ServerScheme::parse(&target)?;
    preview_switch(&dir, scheme, &SwitchOptions::default())
}

pub async fn switch(
    app: AppHandle,
    game_dir: Option<String>,
    target: String,
) -> Result<SwitchResult, String> {
    let prefs = crate::prefs::load_prefs();
    let dir = resolve_game_dir(&prefs, game_dir)?;
    let scheme = ServerScheme::parse(&target)?;

    let running = crate::discovery::find_running_yuanshen();
    if !running.is_empty() {
        return Err(format!(
            "游戏正在运行（PID {}），请先关闭游戏再切换服务器",
            running
                .iter()
                .map(|p| p.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    let cancel = {
        let mut guard = controller()
            .lock()
            .map_err(|_| "换服控制器锁已损坏".to_string())?;
        if guard.active {
            return Err("已有换服任务正在进行".to_string());
        }
        guard.active = true;
        guard.latest = None;
        Arc::clone(&guard.cancel)
    };
    cancel.store(false, Ordering::SeqCst);
    let _active_guard = ActiveGuard;

    let app_for_job = app.clone();
    let dir_for_job = dir.clone();
    let cancel_for_job = Arc::clone(&cancel);
    let result = tauri::async_runtime::spawn_blocking(move || {
        switch_server(
            &dir_for_job,
            scheme,
            &SwitchOptions::default(),
            &cancel_for_job,
            |event| {
                if let Ok(mut guard) = controller().lock() {
                    guard.latest = Some(event.clone());
                }
                let _ = app_for_job.emit("spindle://server-progress", event);
            },
        )
    })
    .await
    .map_err(|e| format!("换服任务异常：{e}"))??;

    if let Some(new_exe) = result.state.game_exe.as_deref() {
        let mut updated = crate::prefs::load_prefs();
        if updated.game_exe.as_deref() != Some(new_exe) {
            updated.game_exe = Some(new_exe.to_string());
            if let Err(e) = crate::prefs::save_prefs(&updated) {
                eprintln!("[server_switch] failed to save prefs: {e}");
            }
        }
    }
    Ok(result)
}
