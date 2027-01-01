use crate::models::{
    LaunchFinishedEvent, LaunchProgressEvent, LaunchResultAdapter, LaunchResultMod,
    LaunchResultSummary, LauncherPrefs, LogFileEntry, MappingVersionInfo, ModRecord, PreflightItem,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::Local;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};
use windows_sys::Win32::Foundation::{GetLastError, ERROR_CANCELLED};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const ERROR_ELEVATION_REQUIRED_CODE: i32 = 740;
static GAME_WATCHER_ACTIVE: AtomicBool = AtomicBool::new(false);

struct GameWatcherGuard;

impl Drop for GameWatcherGuard {
    fn drop(&mut self) {
        GAME_WATCHER_ACTIVE.store(false, Ordering::Release);
    }
}

fn spawn_game_exit_watcher(app: AppHandle, expected_pid: Option<u32>, restore_when_minimized: bool) {
    if GAME_WATCHER_ACTIVE
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }

    thread::spawn(move || {
        let _guard = GameWatcherGuard;

        // Phase 1: wait up to 15s for YuanShen.exe to appear in the process list.
        let appear_deadline = Instant::now() + Duration::from_secs(15);
        let mut tracked_pid = expected_pid;
        let mut appeared = false;
        loop {
            let pids = crate::discovery::find_running_yuanshen();
            if let Some(pid) = tracked_pid {
                if pids.contains(&pid) {
                    appeared = true;
                    break;
                }
            }
            if let Some(&first_pid) = pids.first() {
                tracked_pid = Some(first_pid);
                appeared = true;
                break;
            }
            if Instant::now() >= appear_deadline {
                break;
            }
            thread::sleep(Duration::from_millis(500));
        }

        if !appeared {
            return;
        }

        // Phase 2: poll until the tracked game process exits.
        loop {
            thread::sleep(Duration::from_millis(1000));
            let pids = crate::discovery::find_running_yuanshen();
            let still_running = match tracked_pid {
                Some(pid) => pids.contains(&pid),
                None => !pids.is_empty(),
            };
            if !still_running {
                break;
            }
        }

        let _ = app.emit("spindle://game-exited", ());
        crate::agent::notify_game_exited(app.clone());

        if restore_when_minimized && crate::prefs::load_prefs().minimize_on_launch {
            if let Some(window) = app.get_webview_window("main") {
                if window.is_minimized().unwrap_or(false) {
                    let _ = window.unminimize();
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
        }
    });
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn spawn_game_elevated(game_exe: &Path, game_dir: &Path, extra_args: &str) -> Result<(), String> {
    let verb = to_wide_null("runas");
    let file = to_wide_null(&game_exe.to_string_lossy());
    let dir = to_wide_null(&game_dir.to_string_lossy());
    let trimmed_args = extra_args.trim();
    let params = if trimmed_args.is_empty() {
        None
    } else {
        Some(to_wide_null(trimmed_args))
    };

    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.lpVerb = verb.as_ptr();
    sei.lpFile = file.as_ptr();
    sei.lpParameters = params
        .as_ref()
        .map(|p| p.as_ptr())
        .unwrap_or(std::ptr::null());
    sei.lpDirectory = dir.as_ptr();
    sei.nShow = SW_SHOWNORMAL;

    let ok = unsafe { ShellExecuteExW(&mut sei) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        if err == ERROR_CANCELLED {
            return Err("已取消管理员授权".to_string());
        }
        return Err(format!("提权启动游戏失败（错误码 {err}）"));
    }
    Ok(())
}
const MAX_LOG_BYTES: u64 = 512 * 1024;
const MAX_IMAGE_BYTES: u64 = 15 * 1024 * 1024;

pub fn run_preflight(
    runtime_root: Option<&Path>,
    game_exe: Option<&Path>,
    running_pids: &[u32],
    mappings: &[MappingVersionInfo],
    mods: &[ModRecord],
) -> Vec<PreflightItem> {
    let mut items = Vec::new();

    match runtime_root {
        Some(root) if root.join("bin").join("SpindleInjector.exe").is_file() => {
            items.push(PreflightItem {
                id: "runtime_root".to_string(),
                label: "Runtime 根目录".to_string(),
                status: "ok".to_string(),
                detail: "已定位可执行组件目录".to_string(),
                path: Some(root.to_string_lossy().to_string()),
            });
            for (id, label, rel) in [
                ("injector", "SpindleInjector.exe", r"bin\SpindleInjector.exe"),
                ("runtime_dll", "SpindleRuntime.dll", r"bin\SpindleRuntime.dll"),
                (
                    "adapter",
                    "SpindleAdapter.Genshin.dll",
                    r"adapters\genshin\SpindleAdapter.Genshin.dll",
                ),
            ] {
                let p = root.join(rel);
                let ok = p.is_file();
                items.push(PreflightItem {
                    id: id.to_string(),
                    label: label.to_string(),
                    status: if ok { "ok" } else { "error" }.to_string(),
                    detail: if ok { "已就绪" } else { "文件缺失" }.to_string(),
                    path: Some(p.to_string_lossy().to_string()),
                });
            }
        }
        other => {
            items.push(PreflightItem {
                id: "runtime_root".to_string(),
                label: "Runtime 组件".to_string(),
                status: "error".to_string(),
                detail: "尚未下载 Runtime 到启动器同级 runtime 目录，请点击「下载 Runtime」".to_string(),
                path: other.map(|p| p.to_string_lossy().to_string()),
            });
        }
    }

    if let Some(m) = crate::discovery::select_active_mapping(mappings, game_exe) {
        items.push(PreflightItem {
            id: "mapping_core".to_string(),
            label: format!("特征映射 ({} · {})", m.version, m.module),
            status: "ok".to_string(),
            detail: format!("{} 个目标 · {} 个 prologue", m.target_count, m.prologue_count),
            path: Some(m.core_json_path.clone()),
        });
        items.push(PreflightItem {
            id: "mapping_map".to_string(),
            label: format!("符号索引 ({})", m.version),
            status: if m.map_exists { "ok" } else { "warn" }.to_string(),
            detail: if m.map_exists {
                format!("{:.1} MB{}", m.map_size_bytes as f64 / (1024.0 * 1024.0), if m.sidecar_exists { " · 含校验和" } else { " · 缺旁路校验和" })
            } else {
                "缺失 spindle.map（仅影响符号查询）".to_string()
            },
            path: Some(m.map_path.clone()),
        });
    } else {
        items.push(PreflightItem {
            id: "mapping_core".to_string(),
            label: "特征映射 (core.json)".to_string(),
            status: "error".to_string(),
            detail: "未在 mappings\\genshin\\<version>\\ 或 mappings\\genshin-os\\<version>\\ 下找到 core.json".to_string(),
            path: None,
        });
    }

    let missing_dlls = mods.iter().filter(|m| !m.dll_exists).count();
    items.push(PreflightItem {
        id: "mods".to_string(),
        label: "随包 Mod".to_string(),
        status: if mods.is_empty() {
            "warn"
        } else if missing_dlls > 0 {
            "error"
        } else {
            "ok"
        }
        .to_string(),
        detail: if mods.is_empty() {
            "未检测到任何 Mod 清单".to_string()
        } else if missing_dlls > 0 {
            format!("共 {} 个 Mod，{} 个 DLL 缺失", mods.len(), missing_dlls)
        } else {
            format!("{} 个 Mod 清单与 DLL 完整", mods.len())
        },
        path: runtime_root.map(|r| r.join("mods").to_string_lossy().to_string()),
    });

    let game_label = game_exe
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "YuanShen.exe / GenshinImpact.exe".to_string());
    match game_exe {
        Some(exe) if exe.is_file() => {
            items.push(PreflightItem {
                id: "game_exe".to_string(),
                label: format!("目标游戏 ({game_label})"),
                status: "ok".to_string(),
                detail: "已定位".to_string(),
                path: Some(exe.to_string_lossy().to_string()),
            });
        }
        other => {
            items.push(PreflightItem {
                id: "game_exe".to_string(),
                label: "目标游戏 (YuanShen.exe / GenshinImpact.exe)".to_string(),
                status: "error".to_string(),
                detail: "未找到 YuanShen.exe 或 GenshinImpact.exe，请手动选择游戏文件".to_string(),
                path: other.map(|p| p.to_string_lossy().to_string()),
            });
        }
    }

    if !running_pids.is_empty() {
        let joined = running_pids
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        items.push(PreflightItem {
            id: "game_running".to_string(),
            label: "进程占用检查".to_string(),
            status: "warn".to_string(),
            detail: format!("游戏正在运行（PID: {joined}），注入前请先关闭"),
            path: None,
        });
    } else {
        items.push(PreflightItem {
            id: "game_running".to_string(),
            label: "进程占用检查".to_string(),
            status: "ok".to_string(),
            detail: "未检测到运行中的游戏进程".to_string(),
            path: None,
        });
    }

    items
}

fn resolve_out_dir_read(legacy_runtime_root: Option<&Path>) -> Option<PathBuf> {
    if let Ok(app_out) = crate::prefs::runtime_out_dir() {
        if app_out.join("launch.result.json").is_file()
            || app_out.join("launch.request.json").is_file()
        {
            return Some(app_out);
        }
    }
    if let Some(rt) = legacy_runtime_root {
        let legacy = rt.join("out");
        if legacy.join("launch.result.json").is_file()
            || legacy.join("launch.request.json").is_file()
        {
            return Some(legacy);
        }
    }
    crate::prefs::runtime_out_dir().ok()
}

pub fn read_last_result(legacy_runtime_root: Option<&Path>) -> Option<LaunchResultSummary> {
    let path = resolve_out_dir_read(legacy_runtime_root)?.join("launch.result.json");
    let raw = fs::read_to_string(&path).ok()?;
    let val = serde_json::from_str::<serde_json::Value>(&raw).ok()?;
    let adapter = val.get("adapter").and_then(|a| {
        if a.is_null() {
            return None;
        }
        Some(LaunchResultAdapter {
            id: a.get("id")?.as_str()?.to_string(),
            version: a.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            game_version: a
                .get("gameVersion")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        })
    });
    let mods = val
        .get("mods")
        .and_then(|m| m.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    Some(LaunchResultMod {
                        id: item.get("id")?.as_str()?.to_string(),
                        version: item
                            .get("version")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        order: item.get("order").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                        dll: item
                            .get("dll")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        has_client: item
                            .get("hasClient")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    Some(LaunchResultSummary {
        ok: val.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
        status: val
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        stage: val
            .get("stage")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        status_code: val.get("statusCode").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
        runtime_status_code: val
            .get("runtimeStatusCode")
            .and_then(|v| v.as_i64())
            .map(|v| v as i32),
        message: val
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        pid: val.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        game_version: val
            .get("gameVersion")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        loaded_mods: val.get("loadedMods").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
        resumed: val.get("resumed").and_then(|v| v.as_bool()).unwrap_or(false),
        target_terminated: val
            .get("targetTerminated")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        result_timestamp_ms: val.get("resultTimestampMs").and_then(|v| v.as_u64()),
        adapter,
        mods,
        raw_json: raw,
    })
}

pub fn read_last_request_raw(legacy_runtime_root: Option<&Path>) -> Option<String> {
    fs::read_to_string(resolve_out_dir_read(legacy_runtime_root)?.join("launch.request.json")).ok()
}

fn resolve_logs_dir_read(legacy_runtime_root: Option<&Path>) -> Option<PathBuf> {
    if let Ok(app_logs) = crate::prefs::runtime_logs_dir() {
        if app_logs.is_dir() && fs::read_dir(&app_logs).ok().and_then(|mut i| i.next()).is_some() {
            return Some(app_logs);
        }
    }
    if let Some(rt) = legacy_runtime_root {
        let legacy = rt.join("logs");
        if legacy.is_dir() {
            return Some(legacy);
        }
    }
    crate::prefs::runtime_logs_dir().ok()
}

pub fn read_recent_log_lines(legacy_runtime_root: Option<&Path>, count: usize) -> Vec<String> {
    let Some(logs_dir) = resolve_logs_dir_read(legacy_runtime_root) else {
        return Vec::new();
    };
    let path = logs_dir.join("spindle-loader.log");
    let Ok(text) = read_tail_utf8(&path, 64 * 1024) else {
        return Vec::new();
    };
    let lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    if lines.len() <= count {
        lines
    } else {
        lines[lines.len() - count..].to_vec()
    }
}

fn read_tail_utf8(path: &Path, max_bytes: u64) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("打开文件失败: {e}"))?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    if len > max_bytes {
        file.seek(SeekFrom::Start(len - max_bytes))
            .map_err(|e| e.to_string())?;
    }
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&buf).into_owned();
    if len > max_bytes {
        if let Some(pos) = text.find('\n') {
            return Ok(text[pos + 1..].to_string());
        }
    }
    Ok(text)
}

pub fn list_log_files(legacy_runtime_root: Option<&Path>) -> Vec<LogFileEntry> {
    let Some(logs_dir) = resolve_logs_dir_read(legacy_runtime_root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut collect = |dir: &Path, is_archive: bool| {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let modified_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let name = entry.file_name().to_string_lossy().to_string();
            out.push(LogFileEntry {
                name: if is_archive {
                    format!("archive/{name}")
                } else {
                    name
                },
                path: p.to_string_lossy().to_string(),
                size_bytes: meta.len(),
                modified_ms,
                is_archive,
            });
        }
    };
    collect(&logs_dir, false);
    collect(&logs_dir.join("archive"), true);
    out.sort_by(|a, b| a.is_archive.cmp(&b.is_archive).then_with(|| b.modified_ms.cmp(&a.modified_ms)));
    out
}

pub fn read_log_file_content(
    legacy_runtime_root: Option<&Path>,
    path_str: &str,
) -> Result<String, String> {
    let target = fs::canonicalize(Path::new(path_str))
        .map_err(|_| "日志文件不存在".to_string())?;
    let mut allowed = Vec::new();
    if let Ok(app_logs) = crate::prefs::runtime_logs_dir() {
        if let Ok(canon) = fs::canonicalize(&app_logs) {
            allowed.push(canon);
        }
    }
    if let Some(rt) = legacy_runtime_root {
        if let Ok(canon) = fs::canonicalize(rt.join("logs")) {
            allowed.push(canon);
        }
    }
    if !allowed.iter().any(|dir| target.starts_with(dir)) {
        return Err("只允许读取启动器 logs 目录内的文件".to_string());
    }
    read_tail_utf8(&target, MAX_LOG_BYTES)
}

fn split_args(raw: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for ch in raw.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ' ' | '\t' if !in_quotes => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

fn make_compact_error(result: Option<&LaunchResultSummary>, exit_code: i32) -> String {
    let Some(res) = result else {
        return format!("注入器异常退出（退出码 {exit_code}）");
    };
    if res.ok {
        return "启动完成".to_string();
    }
    let stage = res.stage.as_str();
    let msg_lower = res.message.to_ascii_lowercase();
    if stage == "elevation" || msg_lower.contains("elevation request failed") {
        if msg_lower.contains("1223") || msg_lower.contains("cancel") {
            return "已取消管理员授权，点击重试以继续".to_string();
        }
        return "管理员提权失败，点击重试".to_string();
    }
    if stage == "locate_runtime" {
        return "缺少 SpindleRuntime.dll".to_string();
    }
    if stage == "remote_load_library" {
        return "远程加载 SpindleRuntime.dll 失败".to_string();
    }
    if stage == "remote_initialize" {
        let code = res.runtime_status_code.unwrap_or(res.status_code);
        return match code {
            10 => "游戏版本或符号索引校验不匹配".to_string(),
            11 => "特征映射扫描失败（请检查游戏版本）".to_string(),
            12 => "函数入口字节校验不一致".to_string(),
            15 => "Runtime 初始化超时".to_string(),
            16 | 17 => "Mod 清单或依赖加载失败".to_string(),
            c if c != 0 => format!("Runtime 初始化失败（错误码 {c}）"),
            _ => "Runtime 初始化失败".to_string(),
        };
    }
    if stage == "create_process" || stage == "elevation_required" {
        return "启动游戏进程失败".to_string();
    }
    if !res.message.is_empty() {
        return res.message.clone();
    }
    format!("注入失败（退出码 {exit_code}）")
}

pub fn start_launch_job(
    app: AppHandle,
    runtime_root: PathBuf,
    game_exe: PathBuf,
    game_version: String,
    prefs: LauncherPrefs,
    inject: bool,
) -> Result<(), String> {
    if !game_exe.is_file() {
        return Err("未找到 YuanShen.exe 或 GenshinImpact.exe，请先指定正确路径".to_string());
    }
    let module = crate::discovery::game_module_name(&game_exe);
    let game_dir = game_exe
        .parent()
        .ok_or_else(|| "无法解析游戏目录".to_string())?
        .to_path_buf();
    let is_os_client = module.eq_ignore_ascii_case("GenshinImpact.exe");
    // The Miyoushe login snapshot targets the CN official ADL store. OS uses
    // HoYoVerse login and Bilibili uses the channel SDK, so leave those alone.
    let is_bili = !is_os_client
        && spindle_game_server::detect_scheme(&game_dir) == spindle_game_server::ServerScheme::Bili;
    if !is_os_client && !is_bili {
        let _ = crate::miyoushe::apply_active_game_login_before_launch()?;
    }
    let args = split_args(&prefs.extra_args);

    if !inject {
        let child_pid = match Command::new(&game_exe)
            .args(&args)
            .current_dir(&game_dir)
            .spawn()
        {
            Ok(child) => Some(child.id()),
            Err(e) if e.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED_CODE) => {
                spawn_game_elevated(&game_exe, &game_dir, &prefs.extra_args)?;
                None
            }
            Err(e) => return Err(format!("启动游戏失败: {e}")),
        };
        spawn_game_exit_watcher(app.clone(), child_pid, prefs.minimize_on_launch);
        let _ = app.emit(
            "spindle://launch-finished",
            LaunchFinishedEvent {
                mode: "pure".to_string(),
                ok: true,
                exit_code: 0,
                compact_message: "已启动游戏".to_string(),
                result: None,
            },
        );
        return Ok(());
    }

    let injector = runtime_root.join("bin").join("SpindleInjector.exe");
    if !injector.is_file() {
        return Err("未找到 bin\\SpindleInjector.exe".to_string());
    }

    let config_dir = crate::prefs::runtime_config_dir()?;
    let logs_dir = crate::prefs::runtime_logs_dir()?;
    let out_dir = crate::prefs::runtime_out_dir()?;
    fs::create_dir_all(&config_dir).map_err(|e| format!("创建 AppData 配置目录失败: {e}"))?;
    fs::create_dir_all(&logs_dir).map_err(|e| format!("创建 logs 目录失败: {e}"))?;
    fs::create_dir_all(&out_dir).map_err(|e| format!("创建 out 目录失败: {e}"))?;

    // One-time smooth migration of legacy configs from <runtime_root>\config into AppData.
    let legacy_loader_cfg = runtime_root.join("config").join("loader_ui.txt");
    let app_loader_cfg = config_dir.join("loader_ui.txt");
    if !app_loader_cfg.is_file() && legacy_loader_cfg.is_file() {
        let _ = fs::copy(&legacy_loader_cfg, &app_loader_cfg);
    }

    let loader_log = logs_dir.join("spindle-loader.log");
    if loader_log.is_file() {
        let archive_dir = logs_dir.join("archive");
        if fs::create_dir_all(&archive_dir).is_ok() {
            let stamp = Local::now().format("%Y%m%d-%H%M%S-%3f");
            let _ = fs::rename(&loader_log, archive_dir.join(format!("spindle-loader.{stamp}.log")));
        }
    }

    let request_path = out_dir.join("launch.request.json");
    let result_path = out_dir.join("launch.result.json");
    let progress_path = out_dir.join("launch.progress.json");
    let exit_code_path = out_dir.join("injector.exit.txt");
    let _ = fs::remove_file(&result_path);
    let _ = fs::remove_file(&progress_path);
    let _ = fs::remove_file(&exit_code_path);

    let request = serde_json::json!({
        "schemaVersion": 1,
        "targetExe": game_exe.to_string_lossy(),
        "arguments": args,
        "workingDirectory": game_dir.to_string_lossy(),
        "runtimeDir": runtime_root.join("bin").to_string_lossy(),
        "adapterDir": runtime_root.join("adapters").join("genshin").to_string_lossy(),
        "adapterModule": "SpindleAdapter.Genshin.dll",
        "modsDir": runtime_root.join("mods").to_string_lossy(),
        "configDir": config_dir.to_string_lossy(),
        "logDir": logs_dir.to_string_lossy(),
        "mappingDir": runtime_root.join("mappings").to_string_lossy(),
        "resultPath": result_path.to_string_lossy(),
        "gameId": "genshin",
        "gameVersion": game_version,
        "timeoutMs": prefs.timeout_ms.clamp(5000, 120_000),
    });
    let req_text = serde_json::to_string_pretty(&request).map_err(|e| e.to_string())?;
    fs::write(&request_path, format!("{req_text}\n"))
        .map_err(|e| format!("写入 launch.request.json 失败: {e}"))?;

    let mut child = Command::new(&injector)
        .arg("--request")
        .arg(&request_path)
        .arg("--progress")
        .arg(&progress_path)
        .current_dir(&runtime_root)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("启动 SpindleInjector.exe 失败: {e}"))?;

    let minimize_on_launch = prefs.minimize_on_launch;
    thread::spawn(move || {
        let mut last_key = (0i32, String::new(), String::new());
        loop {
            if let Ok(text) = fs::read_to_string(&progress_path) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                    let event = LaunchProgressEvent {
                        state: val
                            .get("state")
                            .and_then(|v| v.as_str())
                            .unwrap_or("running")
                            .to_string(),
                        stage: val
                            .get("stage")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        index: val.get("index").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                        total: val.get("total").and_then(|v| v.as_i64()).unwrap_or(8) as i32,
                        percent: val.get("percent").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                        message: val
                            .get("message")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        timestamp_ms: val.get("timestampMs").and_then(|v| v.as_u64()).unwrap_or(0),
                    };
                    let key = (event.index, event.state.clone(), event.message.clone());
                    if key != last_key {
                        last_key = key;
                        let _ = app.emit("spindle://launch-progress", event);
                    }
                }
            }
            match child.try_wait() {
                Ok(Some(status)) => {
                    let code = status.code().unwrap_or(1);
                    let _ = fs::write(&exit_code_path, format!("{code}\r\n"));
                    let result = read_last_result(Some(&runtime_root));
                    let ok = code == 0 && result.as_ref().map(|r| r.ok).unwrap_or(false);
                    if ok {
                        let expected_pid = result.as_ref().map(|r| r.pid).filter(|&p| p != 0);
                        spawn_game_exit_watcher(app.clone(), expected_pid, minimize_on_launch);
                    }
                    let compact_message = if ok {
                        "注入完成，游戏正在启动".to_string()
                    } else {
                        make_compact_error(result.as_ref(), code)
                    };
                    let _ = app.emit(
                        "spindle://launch-finished",
                        LaunchFinishedEvent {
                            mode: "inject".to_string(),
                            ok,
                            exit_code: code,
                            compact_message,
                            result,
                        },
                    );
                    break;
                }
                Ok(None) => thread::sleep(Duration::from_millis(25)),
                Err(err) => {
                    let _ = app.emit(
                        "spindle://launch-finished",
                        LaunchFinishedEvent {
                            mode: "inject".to_string(),
                            ok: false,
                            exit_code: -1,
                            compact_message: format!("等待注入器进程失败: {err}"),
                            result: None,
                        },
                    );
                    break;
                }
            }
        }
    });

    Ok(())
}

pub fn open_in_explorer(target_path: &str, select: bool) -> Result<(), String> {
    let p = Path::new(target_path);
    if !p.exists() {
        return Err(format!("路径不存在: {target_path}"));
    }
    let mut cmd = Command::new("explorer.exe");
    if select && p.is_file() {
        cmd.arg(format!("/select,{}", p.display()));
    } else {
        let dir = if p.is_file() {
            p.parent().unwrap_or(p)
        } else {
            p
        };
        cmd.arg(dir);
    }
    cmd.spawn()
        .map_err(|e| format!("打开资源管理器失败: {e}"))?;
    Ok(())
}

pub fn open_external_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err("仅允许打开 http/https 链接".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("链接格式非法".to_string());
    }
    Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", trimmed])
        .spawn()
        .map_err(|e| format!("打开外部链接失败: {e}"))?;
    Ok(())
}

pub fn read_image_data_url(path_str: &str) -> Result<String, String> {
    let p = Path::new(path_str);
    if !p.is_file() {
        return Err("图片文件不存在".to_string());
    }
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => return Err("仅支持 PNG / JPG / WebP 图片".to_string()),
    };
    let meta = fs::metadata(p).map_err(|e| e.to_string())?;
    if meta.len() > MAX_IMAGE_BYTES {
        return Err("图片大小不能超过 15 MB".to_string());
    }
    let bytes = fs::read(p).map_err(|e| format!("读取图片失败: {e}"))?;
    let encoded = STANDARD.encode(&bytes);
    Ok(format!("data:{mime};base64,{encoded}"))
}
