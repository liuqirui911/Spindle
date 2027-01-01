mod install_ops;
mod models;
mod payload;
mod win_backdrop;
mod windows_shell;

use crate::models::{
    EnvCheck, InstallRequest, InstallResult, InstallerInitState, UninstallRequest, UninstallResult,
};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, WebviewWindow};

struct CliOptions {
    uninstall: bool,
    quiet: bool,
    install_dir_override: Option<String>,
    payload_override: Option<PathBuf>,
}

fn parse_cli_options() -> CliOptions {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut uninstall = false;
    let mut quiet = false;
    let mut install_dir_override = None;
    let mut payload_override = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--uninstall" => uninstall = true,
            "--quiet" | "/S" => quiet = true,
            "--install-dir" if i + 1 < args.len() => {
                install_dir_override = Some(args[i + 1].clone());
                i += 1;
            }
            "--payload" if i + 1 < args.len() => {
                payload_override = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    CliOptions {
        uninstall,
        quiet,
        install_dir_override,
        payload_override,
    }
}

struct RuntimeState {
    mica_applied: Mutex<bool>,
    payload_override: Option<PathBuf>,
}

fn build_env_check(probe_dir: &PathBuf) -> EnvCheck {
    let webview2_version = win_backdrop::detect_webview2_version();
    let webview2_ok = webview2_version.is_some();
    EnvCheck {
        os_name: win_backdrop::os_display_name(),
        os_arch: std::env::consts::ARCH.to_string(),
        is_windows_11: win_backdrop::is_windows_11(),
        webview2_version,
        webview2_ok,
        mica_supported: win_backdrop::windows_build_number() >= 22621,
        free_space_bytes: win_backdrop::query_free_space_bytes(probe_dir),
        launcher_running: windows_shell::is_process_running("Spindle.exe"),
    }
}

#[tauri::command]
fn installer_init(app: AppHandle) -> InstallerInitState {
    let cli = parse_cli_options();
    let existing = windows_shell::read_installed_location();
    let default_dir = cli
        .install_dir_override
        .map(PathBuf::from)
        .or_else(|| existing.as_ref().map(|(p, _)| p.clone()))
        .unwrap_or_else(windows_shell::default_install_dir);

    let embedded = std::env::current_exe()
        .ok()
        .and_then(|p| payload::inspect_embedded_payload(&p));
    let has_payload = embedded.is_some()
        || app
            .state::<RuntimeState>()
            .payload_override
            .as_ref()
            .map(|p| p.is_file())
            .unwrap_or(false);

    let mica_applied = app
        .state::<RuntimeState>()
        .mica_applied
        .lock()
        .map(|g| *g)
        .unwrap_or(false);

    InstallerInitState {
        installer_version: env!("CARGO_PKG_VERSION").to_string(),
        payload_version: embedded.map(|m| m.version),
        has_payload,
        mode: if cli.uninstall {
            "uninstall".to_string()
        } else {
            "install".to_string()
        },
        default_install_dir: default_dir.to_string_lossy().to_string(),
        existing_install_dir: existing.as_ref().map(|(p, _)| p.to_string_lossy().to_string()),
        existing_launcher_version: existing.and_then(|(_, v)| v),
        app_data_dir: windows_shell::launcher_app_data_dir()
            .to_string_lossy()
            .to_string(),
        prefers_dark: win_backdrop::system_prefers_dark(),
        mica_applied,
        env: build_env_check(&default_dir),
    }
}

#[tauri::command]
async fn installer_pick_dir(app: AppHandle, initial: Option<String>) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let mut dialog = app.dialog().file();
    if let Some(dir) = initial.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        dialog = dialog.set_directory(dir);
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    dialog.pick_folder(move |folder| {
        let path = folder.and_then(|f| f.into_path().ok()).map(|p| {
            let s = p.to_string_lossy().to_string();
            if p.file_name()
                .map(|n| n.eq_ignore_ascii_case("Spindle"))
                .unwrap_or(false)
            {
                s
            } else {
                p.join("Spindle").to_string_lossy().to_string()
            }
        });
        let _ = tx.send(path);
    });
    rx.await.ok().flatten()
}

#[tauri::command]
async fn installer_start(app: AppHandle, req: InstallRequest) -> Result<InstallResult, String> {
    let ext = app.state::<RuntimeState>().payload_override.clone();
    install_ops::run_install(&app, req, ext).await
}

#[tauri::command]
fn installer_cancel() -> bool {
    install_ops::cancel_current()
}

#[tauri::command]
async fn installer_uninstall(
    app: AppHandle,
    req: UninstallRequest,
) -> Result<UninstallResult, String> {
    tauri::async_runtime::spawn_blocking(move || install_ops::run_uninstall(Some(&app), req))
        .await
        .map_err(|e| format!("卸载任务异常: {e}"))?
}

#[tauri::command]
fn installer_launch_app(exe_path: String) -> Result<(), String> {
    let p = PathBuf::from(&exe_path);
    if !p.is_file() {
        return Err(format!("找不到启动器程序：{}", p.display()));
    }
    let mut cmd = Command::new(&p);
    if let Some(parent) = p.parent() {
        cmd.current_dir(parent);
    }
    cmd.spawn()
        .map_err(|e| format!("启动 Spindle 失败: {e}"))?;
    Ok(())
}

#[tauri::command]
fn window_minimize(window: WebviewWindow) {
    let _ = window.minimize();
}

#[tauri::command]
fn window_close(window: WebviewWindow) {
    let _ = window.close();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cli = parse_cli_options();
    if cli.uninstall && cli.quiet {
        let target = cli
            .install_dir_override
            .map(PathBuf::from)
            .or_else(|| windows_shell::read_installed_location().map(|(p, _)| p))
            .unwrap_or_else(windows_shell::default_install_dir);
        let res = install_ops::run_uninstall(
            None,
            UninstallRequest {
                install_dir: target.to_string_lossy().to_string(),
                remove_app_data: false,
            },
        );
        std::process::exit(if res.is_ok() { 0 } else { 1 });
    }

    let payload_override = cli.payload_override;
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(RuntimeState {
            mica_applied: Mutex::new(false),
            payload_override,
        })
        .setup(|app| {
            if let Some(win) = app.get_webview_window("main") {
                let applied = win_backdrop::apply_window_backdrop(&win, None);
                if let Ok(mut guard) = app.state::<RuntimeState>().mica_applied.lock() {
                    *guard = applied;
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            installer_init,
            installer_pick_dir,
            installer_start,
            installer_cancel,
            installer_uninstall,
            installer_launch_app,
            window_minimize,
            window_close,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Spindle Setup");
}
