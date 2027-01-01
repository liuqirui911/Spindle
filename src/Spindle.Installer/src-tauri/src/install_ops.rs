use crate::models::{
    InstallProgressEvent, InstallRequest, InstallResult, StageItem, UninstallRequest,
    UninstallResult,
};
use crate::payload;
use crate::windows_shell;
use std::fs::{self, File};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use zip::ZipArchive;

struct InstallerController {
    active: bool,
    cancel: Arc<AtomicBool>,
}

impl Default for InstallerController {
    fn default() -> Self {
        Self {
            active: false,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
}

fn controller() -> &'static Mutex<InstallerController> {
    static INSTANCE: OnceLock<Mutex<InstallerController>> = OnceLock::new();
    INSTANCE.get_or_init(|| Mutex::new(InstallerController::default()))
}

struct ActiveGuard;

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = controller().lock() {
            guard.active = false;
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn cancel_current() -> bool {
    if let Ok(guard) = controller().lock() {
        if guard.active {
            guard.cancel.store(true, Ordering::SeqCst);
            return true;
        }
    }
    false
}

fn emit_log(app: &AppHandle, line: impl Into<String>) {
    let _ = app.emit("spindle://installer-log", line.into());
}

fn emit_progress(app: &AppHandle, event: InstallProgressEvent) {
    let _ = app.emit("spindle://installer-progress", event);
}

fn make_stages() -> Vec<StageItem> {
    vec![
        StageItem {
            id: "verify".to_string(),
            status: "pending".to_string(),
            detail: String::new(),
        },
        StageItem {
            id: "extract".to_string(),
            status: "pending".to_string(),
            detail: String::new(),
        },
        StageItem {
            id: "finalize".to_string(),
            status: "pending".to_string(),
            detail: String::new(),
        },
    ]
}

fn set_stage(stages: &mut [StageItem], id: &str, status: &str, detail: impl Into<String>) {
    if let Some(item) = stages.iter_mut().find(|s| s.id == id) {
        item.status = status.to_string();
        item.detail = detail.into();
    }
}

pub fn sanitize_zip_rel_path(name: &str) -> Result<Option<PathBuf>, String> {
    let norm = name.replace('\\', "/");
    let trimmed = norm.trim_start_matches("./");
    if trimmed.is_empty() || trimmed.ends_with('/') {
        return Ok(None);
    }
    if trimmed.contains(':') || trimmed.starts_with('/') {
        return Err(format!("压缩包包含非法绝对路径: {name}"));
    }
    let mut out = PathBuf::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.is_empty() || s == "." || s == ".." {
                    return Err(format!("压缩包包含非法路径段: {name}"));
                }
                out.push(seg);
            }
            _ => return Err(format!("压缩包包含禁止路径成分: {name}")),
        }
    }
    if out.as_os_str().is_empty() {
        return Ok(None);
    }
    Ok(Some(out))
}

fn detect_single_top_prefix(paths: &[PathBuf]) -> Option<std::ffi::OsString> {
    let mut single_top: Option<std::ffi::OsString> = None;
    for p in paths {
        let mut comps = p.components();
        let Some(Component::Normal(first)) = comps.next() else {
            return None;
        };
        if comps.next().is_none() {
            return None;
        }
        match &single_top {
            None => single_top = Some(first.to_os_string()),
            Some(prev) if prev == first => {}
            Some(_) => return None,
        }
    }
    single_top
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("创建目录失败 {}: {e}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|e| format!("读取目录失败 {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            fs::copy(&from, &to).map_err(|e| format!("复制文件失败 {}: {e}", from.display()))?;
        }
    }
    Ok(())
}

fn dir_size_bytes(path: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                total = total.saturating_add(dir_size_bytes(&p));
            } else if let Ok(meta) = entry.metadata() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

pub fn extract_launcher_zip(zip_path: &Path, install_dir: &Path) -> Result<(), String> {
    let file = File::open(zip_path).map_err(|e| format!("打开离线安装包失败: {e}"))?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| format!("无效的离线 ZIP 安装包: {e}"))?;

    let mut raw_paths = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| format!("读取 ZIP 条目失败: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        if let Some(rel) = sanitize_zip_rel_path(entry.name())? {
            raw_paths.push(rel);
        }
    }
    if raw_paths.is_empty() {
        return Err("离线安装包为空".to_string());
    }
    let strip_prefix = detect_single_top_prefix(&raw_paths);
    let staging = install_dir.join(format!(".spindle-staging-{}", now_ms()));
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    fs::create_dir_all(&staging).map_err(|e| format!("创建暂存目录失败: {e}"))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("读取 ZIP 条目失败: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let Some(mut rel) = sanitize_zip_rel_path(entry.name())? else {
            continue;
        };
        if let Some(ref prefix) = strip_prefix {
            if let Ok(stripped) = rel.strip_prefix(prefix) {
                rel = stripped.to_path_buf();
            }
        }
        if rel.as_os_str().is_empty() {
            continue;
        }
        let target = staging.join(&rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("创建目录失败 {}: {e}", parent.display()))?;
        }
        let mut out = File::create(&target)
            .map_err(|e| format!("创建文件失败 {}: {e}", target.display()))?;
        std::io::copy(&mut entry, &mut out)
            .map_err(|e| format!("写入文件失败 {}: {e}", target.display()))?;
    }

    if !staging.join("Spindle.exe").is_file() {
        let _ = fs::remove_dir_all(&staging);
        return Err("离线安装包缺少 Spindle.exe".to_string());
    }

    fs::create_dir_all(install_dir)
        .map_err(|e| format!("创建安装目录失败 {}: {e}", install_dir.display()))?;

    // Copy staged files into install_dir without wiping runtime\ or user files.
    let copy_res = copy_dir_recursive(&staging, install_dir);
    let _ = fs::remove_dir_all(&staging);
    copy_res
}

pub async fn run_install(
    app: &AppHandle,
    req: InstallRequest,
    external_payload: Option<PathBuf>,
) -> Result<InstallResult, String> {
    let install_dir = PathBuf::from(req.install_dir.trim());
    if install_dir.as_os_str().is_empty() {
        return Err("请选择有效的安装目录".to_string());
    }

    let cancel = {
        let mut guard = controller()
            .lock()
            .map_err(|_| "安装控制器锁已损坏".to_string())?;
        if guard.active {
            return Err("已有安装任务正在进行".to_string());
        }
        guard.active = true;
        Arc::clone(&guard.cancel)
    };
    cancel.store(false, Ordering::SeqCst);
    let _guard = ActiveGuard;

    let mut stages = make_stages();
    let result = async {
        // Stage 1: Verify offline payload & running processes
        set_stage(&mut stages, "verify", "active", "正在校验离线包");
        emit_progress(
            app,
            InstallProgressEvent {
                phase: "verifying".to_string(),
                stage_id: "verify".to_string(),
                message: "正在校验内置离线安装包…".to_string(),
                percent: 12.0,
                indeterminate: true,
                stages: stages.clone(),
                timestamp_ms: now_ms(),
            },
        );

        if windows_shell::is_process_running("Spindle.exe") {
            return Err("检测到 Spindle.exe 正在运行，请先退出后再安装或更新。".to_string());
        }

        let (zip_path, cleanup_temp, version) = if let Some(ext) = external_payload {
            if !ext.is_file() {
                return Err(format!("找不到指定的离线包：{}", ext.display()));
            }
            emit_log(app, format!("使用指定离线包：{}", ext.display()));
            (ext, false, env!("CARGO_PKG_VERSION").to_string())
        } else {
            let self_exe =
                std::env::current_exe().map_err(|e| format!("无法定位当前安装程序路径: {e}"))?;
            let (temp_zip, meta) = tauri::async_runtime::spawn_blocking(move || {
                payload::extract_embedded_payload_to_temp(&self_exe)
            })
            .await
            .map_err(|e| format!("校验任务异常: {e}"))??;
            let ver = if meta.version.is_empty() {
                env!("CARGO_PKG_VERSION").to_string()
            } else {
                meta.version
            };
            emit_log(app, format!("内置离线包 SHA-256 校验通过（v{ver}）。"));
            (temp_zip, true, ver)
        };

        if cancel.load(Ordering::SeqCst) {
            if cleanup_temp {
                let _ = fs::remove_file(&zip_path);
            }
            return Err("已取消安装".to_string());
        }
        set_stage(&mut stages, "verify", "done", format!("v{version}"));

        // Stage 2: Extract Launcher into install_dir
        set_stage(&mut stages, "extract", "active", "正在写入文件");
        emit_progress(
            app,
            InstallProgressEvent {
                phase: "extracting".to_string(),
                stage_id: "extract".to_string(),
                message: "正在解压并部署 Spindle.exe…".to_string(),
                percent: 58.0,
                indeterminate: true,
                stages: stages.clone(),
                timestamp_ms: now_ms(),
            },
        );

        let dir_clone = install_dir.clone();
        let zip_clone = zip_path.clone();
        let extract_res = tauri::async_runtime::spawn_blocking(move || {
            let res = extract_launcher_zip(&zip_clone, &dir_clone);
            if res.is_ok() {
                // Pre-create empty runtime\mods so unelevated Spindle.exe can download Runtime
                // and install mods later without repeated UAC prompts.
                let rt_dir = dir_clone.join("runtime");
                let _ = fs::create_dir_all(rt_dir.join("mods"));
                let _ = windows_shell::grant_users_modify_acl(&rt_dir);
            }
            res
        })
        .await
        .map_err(|e| format!("解压任务异常: {e}"))?;

        if cleanup_temp {
            let _ = fs::remove_file(&zip_path);
        }
        extract_res?;
        emit_log(app, format!("已部署到：{}", install_dir.display()));
        set_stage(&mut stages, "extract", "done", "已部署");

        // Stage 3: Shortcuts, bare uninstaller, and registry entry
        set_stage(&mut stages, "finalize", "active", "正在创建快捷方式与卸载项");
        emit_progress(
            app,
            InstallProgressEvent {
                phase: "registering".to_string(),
                stage_id: "finalize".to_string(),
                message: "正在完成系统集成…".to_string(),
                percent: 90.0,
                indeterminate: true,
                stages: stages.clone(),
                timestamp_ms: now_ms(),
            },
        );

        let launcher_exe = install_dir.join("Spindle.exe");
        let mut shortcuts_created = false;
        if req.create_shortcuts {
            if let Some(lnk) = windows_shell::desktop_shortcut_path() {
                windows_shell::create_shortcut(&lnk, &launcher_exe, &install_dir, "Spindle")?;
            }
            if let Some(lnk) = windows_shell::start_menu_shortcut_path() {
                windows_shell::create_shortcut(&lnk, &launcher_exe, &install_dir, "Spindle")?;
            }
            emit_log(app, "已创建桌面与开始菜单快捷方式。");
            shortcuts_created = true;
        }

        let mut uninstall_registered = false;
        if req.register_uninstall {
            let uninstaller_dst = install_dir.join(windows_shell::UNINSTALLER_EXE_NAME);
            if let Ok(self_exe) = std::env::current_exe() {
                if !self_exe.eq(&uninstaller_dst) {
                    let _ = payload::write_bare_uninstaller(&self_exe, &uninstaller_dst);
                }
            }
            let size_kb = (dir_size_bytes(&install_dir) / 1024).min(u32::MAX as u64) as u32;
            windows_shell::register_uninstall_entry(
                &install_dir,
                &version,
                &uninstaller_dst,
                &launcher_exe,
                size_kb,
            )?;
            emit_log(app, "已注册到 Windows「已安装的应用」。");
            uninstall_registered = true;
        }
        set_stage(&mut stages, "finalize", "done", "完成");

        emit_progress(
            app,
            InstallProgressEvent {
                phase: "done".to_string(),
                stage_id: "finalize".to_string(),
                message: "安装完成".to_string(),
                percent: 100.0,
                indeterminate: false,
                stages: stages.clone(),
                timestamp_ms: now_ms(),
            },
        );

        Ok(InstallResult {
            install_dir: install_dir.to_string_lossy().to_string(),
            launcher_exe: launcher_exe.to_string_lossy().to_string(),
            version,
            app_data_dir: windows_shell::launcher_app_data_dir()
                .to_string_lossy()
                .to_string(),
            shortcuts_created,
            uninstall_registered,
        })
    }
    .await;

    if let Err(ref err) = result {
        let phase = if cancel.load(Ordering::SeqCst) {
            "cancelled"
        } else {
            "error"
        };
        if let Some(active) = stages.iter_mut().find(|s| s.status == "active") {
            active.status = "error".to_string();
            active.detail = err.clone();
        }
        emit_log(app, format!("错误：{err}"));
        emit_progress(
            app,
            InstallProgressEvent {
                phase: phase.to_string(),
                stage_id: "error".to_string(),
                message: err.clone(),
                percent: 0.0,
                indeterminate: false,
                stages,
                timestamp_ms: now_ms(),
            },
        );
    }

    result
}

pub fn run_uninstall(
    app: Option<&AppHandle>,
    req: UninstallRequest,
) -> Result<UninstallResult, String> {
    if windows_shell::is_process_running("Spindle.exe") {
        return Err("检测到 Spindle.exe 正在运行，请先退出启动器后再卸载。".to_string());
    }
    let install_dir = PathBuf::from(req.install_dir.trim());
    if !install_dir.exists() {
        windows_shell::remove_shortcuts();
        windows_shell::unregister_uninstall_entry();
        return Ok(UninstallResult {
            install_dir: install_dir.to_string_lossy().to_string(),
            removed_app_data: false,
            deferred_self_cleanup: false,
        });
    }

    if let Some(a) = app {
        emit_log(a, "正在移除快捷方式与卸载注册表项…");
    }
    windows_shell::remove_shortcuts();
    windows_shell::unregister_uninstall_entry();

    let mut removed_app_data = false;
    if req.remove_app_data {
        let app_data = windows_shell::launcher_app_data_dir();
        if app_data.exists() {
            fs::remove_dir_all(&app_data)
                .map_err(|e| format!("删除用户配置目录失败 {}: {e}", app_data.display()))?;
            if let Some(a) = app {
                emit_log(a, format!("已删除用户数据：{}", app_data.display()));
            }
            removed_app_data = true;
        }
    }

    let running_from_install = std::env::current_exe()
        .ok()
        .map(|exe| exe.starts_with(&install_dir))
        .unwrap_or(false);

    if running_from_install {
        windows_shell::schedule_self_cleanup_dir(&install_dir)?;
    } else {
        fs::remove_dir_all(&install_dir)
            .map_err(|e| format!("删除安装目录失败 {}: {e}", install_dir.display()))?;
    }

    Ok(UninstallResult {
        install_dir: install_dir.to_string_lossy().to_string(),
        removed_app_data,
        deferred_self_cleanup: running_from_install,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn make_temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("{prefix}_{}", now_ms()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rejects_zip_slip_entries() {
        assert!(sanitize_zip_rel_path("../evil.exe").is_err());
        assert!(sanitize_zip_rel_path("a/../../evil.exe").is_err());
        assert!(sanitize_zip_rel_path("C:/Windows/evil.exe").is_err());
        assert!(sanitize_zip_rel_path("Spindle.exe").unwrap().is_some());
    }

    #[test]
    fn extracts_launcher_preserving_existing_runtime_directory() {
        let root = make_temp_dir("spindle_offline_setup");
        let install_dir = root.join("Spindle");
        let existing_rt = install_dir.join("runtime").join("bin");
        fs::create_dir_all(&existing_rt).unwrap();
        fs::write(existing_rt.join("SpindleRuntime.dll"), b"keep-me").unwrap();

        let lzip = root.join("launcher.zip");
        {
            let f = File::create(&lzip).unwrap();
            let mut zw = ZipWriter::new(f);
            let opts = SimpleFileOptions::default();
            zw.start_file("Spindle-Launcher-v0.1.0-win64/Spindle.exe", opts)
                .unwrap();
            zw.write_all(b"launcher-bin").unwrap();
            zw.start_file("Spindle-Launcher-v0.1.0-win64/LICENSE", opts)
                .unwrap();
            zw.write_all(b"MIT").unwrap();
            zw.finish().unwrap();
        }

        extract_launcher_zip(&lzip, &install_dir).unwrap();
        assert!(install_dir.join("Spindle.exe").is_file());
        assert!(install_dir.join("LICENSE").is_file());
        assert_eq!(
            fs::read(existing_rt.join("SpindleRuntime.dll")).unwrap(),
            b"keep-me"
        );

        let _ = fs::remove_dir_all(&root);
    }
}
