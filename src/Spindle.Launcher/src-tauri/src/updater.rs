use crate::discovery;
use crate::models::{AppUpdateProgressEvent, UpdateCheckResult};
use crate::prefs;
use crate::runtime_manager::{self, DEFAULT_RELEASES_REPO};
use futures_util::StreamExt;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use zip::ZipArchive;

const LAUNCHER_LATEST_URL: &str = "https://github.com/Spindle-Genshin/Spindle/releases/latest";
const UNINSTALL_REG_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Spindle";

struct UpdaterController {
    active: bool,
    cancel: Arc<AtomicBool>,
    latest: Option<AppUpdateProgressEvent>,
}

impl Default for UpdaterController {
    fn default() -> Self {
        Self {
            active: false,
            cancel: Arc::new(AtomicBool::new(false)),
            latest: None,
        }
    }
}

fn controller() -> &'static Mutex<UpdaterController> {
    static INSTANCE: OnceLock<Mutex<UpdaterController>> = OnceLock::new();
    INSTANCE.get_or_init(|| Mutex::new(UpdaterController::default()))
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

fn emit_progress(app: &AppHandle, event: AppUpdateProgressEvent) {
    if let Ok(mut guard) = controller().lock() {
        guard.latest = Some(event.clone());
    }
    let _ = app.emit("spindle://app-update-progress", event);
}

pub fn cancel_update() -> bool {
    if let Ok(guard) = controller().lock() {
        if guard.active {
            guard.cancel.store(true, AtomicOrdering::SeqCst);
            return true;
        }
    }
    false
}

pub fn current_progress() -> Option<AppUpdateProgressEvent> {
    controller()
        .lock()
        .ok()
        .and_then(|guard| guard.latest.clone())
}

fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    let ua = format!("SpindleLauncher/{}", env!("CARGO_PKG_VERSION"));
    reqwest::Client::builder()
        .user_agent(ua)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))
}

fn update_cache_dir() -> Result<PathBuf, String> {
    let base = dirs::cache_dir().ok_or_else(|| "无法定位系统缓存目录".to_string())?;
    let dir = base.join("SpindleLauncher").join("UpdateCache");
    fs::create_dir_all(&dir).map_err(|e| format!("创建更新缓存目录失败: {e}"))?;
    Ok(dir)
}

fn update_staging_root() -> Result<PathBuf, String> {
    let base = dirs::cache_dir().ok_or_else(|| "无法定位系统缓存目录".to_string())?;
    let dir = base.join("SpindleLauncher").join("UpdateStaging");
    fs::create_dir_all(&dir).map_err(|e| format!("创建更新暂存目录失败: {e}"))?;
    Ok(dir)
}

/// Strip `launcher-`, `runtime-`, and leading `v`/`V` prefixes from a tag or version string.
pub fn normalize_version_str(raw: &str) -> String {
    let mut s = raw.trim();
    for prefix in ["launcher-", "launcher/", "runtime-", "runtime/"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
            break;
        }
        if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
            s = &s[prefix.len()..];
            break;
        }
    }
    if let Some(rest) = s.strip_prefix('v').or_else(|| s.strip_prefix('V')) {
        s = rest;
    }
    s.trim().to_string()
}

fn parse_version_parts(raw: &str) -> (Vec<u64>, Option<String>) {
    let norm = normalize_version_str(raw);
    let core_and_pre = norm.split('+').next().unwrap_or(&norm);
    let (core, pre) = match core_and_pre.split_once('-') {
        Some((c, p)) => (c, (!p.trim().is_empty()).then(|| p.trim().to_string())),
        None => (core_and_pre, None),
    };
    let nums: Vec<u64> = core
        .split('.')
        .map(|seg| seg.trim().parse::<u64>().unwrap_or(0))
        .collect();
    (nums, pre)
}

/// Compare two version strings or release tags (`0.1.9 < 0.1.10`, `0.2.0-rc1 < 0.2.0`).
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let (na, pa) = parse_version_parts(a);
    let (nb, pb) = parse_version_parts(b);
    let max_len = na.len().max(nb.len());
    for i in 0..max_len {
        let va = na.get(i).copied().unwrap_or(0);
        let vb = nb.get(i).copied().unwrap_or(0);
        match va.cmp(&vb) {
            Ordering::Equal => continue,
            non_eq => return non_eq,
        }
    }
    match (pa, pb) {
        (None, None) => Ordering::Equal,
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (Some(sa), Some(sb)) => sa.cmp(&sb),
    }
}

fn registry_install_location() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        use winreg::RegKey;
        for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            let rk = RegKey::predef(root);
            if let Ok(key) = rk.open_subkey(UNINSTALL_REG_PATH) {
                if let Ok(loc) = key.get_value::<String, _>("InstallLocation") {
                    let trimmed = loc.trim();
                    if !trimmed.is_empty() {
                        return Some(PathBuf::from(trimmed));
                    }
                }
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        None
    }
}

fn paths_eq_ci(a: &Path, b: &Path) -> bool {
    let sa = a.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase();
    let sb = b.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase();
    sa == sb
}

pub fn detect_install_mode_for_exe(exe_path: &Path) -> &'static str {
    let lower = exe_path.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
    let stem = exe_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if lower.contains("\\target\\debug\\") || stem == "spindle-launcher" {
        return "dev";
    }
    if let Some(dir) = exe_path.parent() {
        if dir.join("SpindleUninstall.exe").is_file() {
            return "installer";
        }
        let dir_lower = dir.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
        if dir_lower.contains("\\program files\\") || dir_lower.contains("\\program files (x86)\\") {
            return "installer";
        }
        if let Some(reg_dir) = registry_install_location() {
            if paths_eq_ci(dir, &reg_dir) {
                return "installer";
            }
        }
    }
    "portable"
}

pub fn detect_install_mode() -> &'static str {
    match std::env::current_exe() {
        Ok(exe) => detect_install_mode_for_exe(&exe),
        Err(_) => "portable",
    }
}

#[derive(Debug, Clone)]
struct LauncherReleaseAsset {
    tag: String,
    version: String,
    release_url: String,
    asset_name: String,
    download_url: String,
    sha256: Option<String>,
    published_at: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

fn parse_sha256_text(text: &str) -> Option<String> {
    for token in text.split_whitespace() {
        let candidate = token.trim().trim_start_matches("sha256:");
        if candidate.len() == 64 && candidate.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(candidate.to_ascii_lowercase());
        }
    }
    None
}

fn is_setup_exe_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("spindle-setup") && lower.ends_with(".exe")
}

fn is_launcher_zip_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("spindle-launcher") && lower.ends_with(".zip")
}

fn pick_preferred_asset<'a>(
    install_mode: &str,
    setup: Option<&'a (String, String, Option<String>)>,
    zip: Option<&'a (String, String, Option<String>)>,
) -> Option<&'a (String, String, Option<String>)> {
    match install_mode {
        "installer" | "dev" => setup.or(zip),
        _ => zip.or(setup),
    }
}

fn parse_launcher_expanded_assets_html(
    tag: &str,
    html: &str,
    install_mode: &str,
) -> Option<(LauncherReleaseAsset, Option<String>)> {
    let mut setup: Option<(String, String, Option<String>)> = None;
    let mut zip: Option<(String, String, Option<String>)> = None;
    let mut sidecars: Vec<(String, String)> = Vec::new();
    let needle = "href=\"";
    let mut rest = html;

    while let Some(pos) = rest.find(needle) {
        let after = &rest[pos + needle.len()..];
        let Some(end) = after.find('"') else {
            break;
        };
        let raw_href = &after[..end];
        rest = &after[end + 1..];

        if !raw_href.contains("/releases/download/") {
            continue;
        }
        let full_url = if raw_href.starts_with("http://") || raw_href.starts_with("https://") {
            raw_href.to_string()
        } else if raw_href.starts_with('/') {
            format!("https://github.com{raw_href}")
        } else {
            continue;
        };
        let clean = full_url.split('?').next().unwrap_or(&full_url);
        let Some(file_name) = clean.rsplit('/').next() else {
            continue;
        };
        let lower = file_name.to_ascii_lowercase();
        if lower.ends_with(".sha256") {
            sidecars.push((file_name.to_string(), full_url));
            continue;
        }
        if is_setup_exe_name(file_name) {
            setup = Some((file_name.to_string(), full_url, None));
        } else if is_launcher_zip_name(file_name) {
            zip = Some((file_name.to_string(), full_url, None));
        }
    }

    let chosen = pick_preferred_asset(install_mode, setup.as_ref(), zip.as_ref())?;
    let wanted_sidecar = format!("{}.sha256", chosen.0);
    let sidecar_url = sidecars
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(&wanted_sidecar))
        .map(|(_, u)| u.clone());

    Some((
        LauncherReleaseAsset {
            tag: tag.to_string(),
            version: normalize_version_str(tag),
            release_url: format!("https://github.com/{DEFAULT_RELEASES_REPO}/releases/tag/{tag}"),
            asset_name: chosen.0.clone(),
            download_url: chosen.1.clone(),
            sha256: chosen.2.clone(),
            published_at: None,
            notes: None,
        },
        sidecar_url,
    ))
}

fn select_asset_from_gh_release(
    release: &GhRelease,
    install_mode: &str,
) -> Option<(LauncherReleaseAsset, Option<String>)> {
    let mut setup: Option<(String, String, Option<String>)> = None;
    let mut zip: Option<(String, String, Option<String>)> = None;
    for a in &release.assets {
        let digest = a.digest.as_deref().and_then(parse_sha256_text);
        if is_setup_exe_name(&a.name) {
            setup = Some((a.name.clone(), a.browser_download_url.clone(), digest));
        } else if is_launcher_zip_name(&a.name) {
            zip = Some((a.name.clone(), a.browser_download_url.clone(), digest));
        }
    }
    let chosen = pick_preferred_asset(install_mode, setup.as_ref(), zip.as_ref())?;
    let wanted_sidecar = format!("{}.sha256", chosen.0);
    let sidecar_url = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(&wanted_sidecar))
        .map(|a| a.browser_download_url.clone());
    let release_url = if release.html_url.trim().is_empty() {
        format!(
            "https://github.com/{DEFAULT_RELEASES_REPO}/releases/tag/{}",
            release.tag_name
        )
    } else {
        release.html_url.clone()
    };
    Some((
        LauncherReleaseAsset {
            tag: release.tag_name.clone(),
            version: normalize_version_str(&release.tag_name),
            release_url,
            asset_name: chosen.0.clone(),
            download_url: chosen.1.clone(),
            sha256: chosen.2.clone(),
            published_at: release.published_at.clone(),
            notes: release.body.clone(),
        },
        sidecar_url,
    ))
}

async fn fetch_sha256_sidecar(client: &reqwest::Client, url: &str) -> Option<String> {
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let text = resp.text().await.ok()?;
    parse_sha256_text(&text)
}

fn parse_tag_from_release_url(url: &str) -> Option<String> {
    let marker = "/releases/tag/";
    let idx = url.find(marker)?;
    let tail = &url[idx + marker.len()..];
    let tag = tail.split(['?', '#', '/']).next()?.trim();
    (!tag.is_empty()).then(|| tag.to_string())
}

async fn resolve_latest_launcher_asset(
    client: &reqwest::Client,
    install_mode: &str,
) -> Result<LauncherReleaseAsset, String> {
    // Strategy 1: follow /releases/latest redirect + expanded_assets HTML (avoids REST API rate limits).
    if let Ok(resp) = client.get(LAUNCHER_LATEST_URL).send().await {
        if resp.status().is_success() {
            let final_url = resp.url().to_string();
            if let Some(tag) = parse_tag_from_release_url(&final_url) {
                if tag.to_ascii_lowercase().starts_with("launcher-") {
                    let expanded_url = format!(
                        "https://github.com/{DEFAULT_RELEASES_REPO}/releases/expanded_assets/{tag}"
                    );
                    if let Ok(exp_resp) = client.get(&expanded_url).send().await {
                        if exp_resp.status().is_success() {
                            if let Ok(html) = exp_resp.text().await {
                                if let Some((mut asset, sidecar_url)) =
                                    parse_launcher_expanded_assets_html(&tag, &html, install_mode)
                                {
                                    let fallback_sidecar = format!("{}.sha256", asset.download_url);
                                    let url = sidecar_url.as_deref().unwrap_or(&fallback_sidecar);
                                    asset.sha256 = fetch_sha256_sidecar(client, url).await;
                                    return Ok(asset);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Strategy 2: GitHub Releases REST API fallback.
    let api_url =
        format!("https://api.github.com/repos/{DEFAULT_RELEASES_REPO}/releases/latest");
    let resp = client
        .get(&api_url)
        .send()
        .await
        .map_err(|e| format!("检查启动器更新失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "检查启动器更新失败（HTTP {}），请稍后再试",
            resp.status()
        ));
    }
    let release: GhRelease = resp
        .json()
        .await
        .map_err(|e| format!("解析启动器发布信息失败: {e}"))?;
    if release.draft || release.prerelease {
        return Err("最新启动器发布仍为草稿或预发布状态".to_string());
    }
    if !release.tag_name.to_ascii_lowercase().starts_with("launcher-") {
        return Err(format!(
            "最新 Release 标签不是启动器版本: {}",
            release.tag_name
        ));
    }
    let Some((mut chosen, sidecar_url)) = select_asset_from_gh_release(&release, install_mode)
    else {
        return Err("最新启动器 Release 中未找到适配的安装包资产".to_string());
    };
    if chosen.sha256.is_none() {
        if let Some(url) = sidecar_url.as_deref() {
            chosen.sha256 = fetch_sha256_sidecar(client, url).await;
        }
    }
    Ok(chosen)
}

pub async fn check_updates() -> Result<UpdateCheckResult, String> {
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let install_mode = detect_install_mode().to_string();
    let client = build_http_client(20)?;

    let p = prefs::load_prefs();
    let (runtime_root, _) = discovery::resolve_runtime_root(&p);
    let runtime_current_tag = runtime_root
        .as_deref()
        .and_then(runtime_manager::read_installed_meta)
        .map(|m| m.release_tag);
    let runtime_installed = runtime_root.is_some();

    let (launcher_res, runtime_res) = tokio::join!(
        resolve_latest_launcher_asset(&client, &install_mode),
        runtime_manager::check_latest_runtime_tag()
    );

    let mut warnings = Vec::new();
    let (
        launcher_latest_tag,
        launcher_latest_version,
        launcher_release_url,
        launcher_asset_name,
        launcher_download_url,
        launcher_sha256,
        launcher_published_at,
        launcher_notes,
        launcher_update_available,
    ) = match launcher_res {
        Ok(asset) => {
            let has_update =
                compare_versions(&asset.version, &current_version) == Ordering::Greater;
            (
                Some(asset.tag),
                Some(asset.version),
                Some(asset.release_url),
                Some(asset.asset_name),
                Some(asset.download_url),
                asset.sha256,
                asset.published_at,
                asset.notes,
                has_update,
            )
        }
        Err(e) => {
            warnings.push(e);
            (None, None, None, None, None, None, None, None, false)
        }
    };

    let (runtime_latest_tag, runtime_update_available) = match runtime_res {
        Ok(Some(latest)) => {
            let has_update = match runtime_current_tag.as_deref() {
                Some(cur) => compare_versions(&latest, cur) == Ordering::Greater,
                None => false,
            };
            (Some(latest), has_update)
        }
        Ok(None) => (None, false),
        Err(e) => {
            warnings.push(e);
            (None, false)
        }
    };

    if warnings.len() == 2 {
        return Err(warnings.join("；"));
    }

    Ok(UpdateCheckResult {
        checked_at_ms: now_ms(),
        current_version,
        install_mode,
        launcher_update_available,
        launcher_latest_tag,
        launcher_latest_version,
        launcher_release_url,
        launcher_asset_name,
        launcher_download_url,
        launcher_sha256,
        launcher_published_at,
        launcher_notes,
        runtime_installed,
        runtime_current_tag,
        runtime_latest_tag,
        runtime_update_available,
        warning: (!warnings.is_empty()).then(|| warnings.join("；")),
    })
}

fn sanitize_zip_rel_path(name: &str) -> Result<Option<PathBuf>, String> {
    let norm = name.replace('\\', "/");
    let trimmed = norm.trim_start_matches("./");
    if trimmed.is_empty() || trimmed.ends_with('/') {
        return Ok(None);
    }
    if trimmed.contains(':') || trimmed.starts_with('/') {
        return Err(format!("更新压缩包包含非法绝对路径: {name}"));
    }
    let mut out = PathBuf::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.is_empty() || s == "." || s == ".." {
                    return Err(format!("更新压缩包包含非法路径段: {name}"));
                }
                out.push(seg);
            }
            _ => return Err(format!("更新压缩包包含禁止路径成分: {name}")),
        }
    }
    if out.as_os_str().is_empty() {
        return Ok(None);
    }
    Ok(Some(out))
}

fn detect_single_top_prefix(paths: &[PathBuf]) -> Option<OsString> {
    let mut single_top: Option<OsString> = None;
    for p in paths {
        let mut comps = p.components();
        let Some(first) = comps.next() else {
            continue;
        };
        if comps.next().is_none() {
            return None;
        }
        let seg = first.as_os_str().to_os_string();
        match &single_top {
            None => single_top = Some(seg),
            Some(prev) if prev.eq_ignore_ascii_case(&seg) => {}
            Some(_) => return None,
        }
    }
    single_top
}

fn extract_portable_zip_to_staging(zip_path: &Path, staging_dir: &Path) -> Result<PathBuf, String> {
    if staging_dir.exists() {
        let _ = fs::remove_dir_all(staging_dir);
    }
    fs::create_dir_all(staging_dir).map_err(|e| format!("创建更新暂存目录失败: {e}"))?;

    let file = File::open(zip_path).map_err(|e| format!("打开更新压缩包失败: {e}"))?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("解析更新压缩包失败: {e}"))?;

    let mut valid_entries: Vec<(usize, PathBuf)> = Vec::new();
    let mut raw_paths: Vec<PathBuf> = Vec::new();
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| format!("读取压缩包条目失败: {e}"))?;
        if let Some(rel) = sanitize_zip_rel_path(entry.name())? {
            raw_paths.push(rel.clone());
            valid_entries.push((i, rel));
        }
    }
    let strip_prefix = detect_single_top_prefix(&raw_paths);

    for (idx, rel) in valid_entries {
        let final_rel = match strip_prefix {
            Some(ref top) => rel.strip_prefix(top).map(PathBuf::from).unwrap_or(rel),
            None => rel,
        };
        if final_rel.as_os_str().is_empty() {
            continue;
        }
        let dst = staging_dir.join(&final_rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建解压目录失败: {e}"))?;
        }
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| format!("读取压缩包条目失败: {e}"))?;
        let mut out = File::create(&dst).map_err(|e| format!("写入更新文件失败: {e}"))?;
        std::io::copy(&mut entry, &mut out).map_err(|e| format!("解压更新文件失败: {e}"))?;
    }

    let exe = staging_dir.join("Spindle.exe");
    if !exe.is_file() {
        return Err("更新压缩包中缺少 Spindle.exe，已中止更新".to_string());
    }
    Ok(exe)
}

fn ps_single_quote(raw: &str) -> String {
    raw.replace('\'', "''")
}

#[cfg(windows)]
fn launch_installer_exe(installer_path: &Path, install_dir: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let op: Vec<u16> = std::ffi::OsStr::new("open")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let file: Vec<u16> = installer_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let params_str = format!("--install-dir \"{}\"", install_dir.to_string_lossy());
    let params: Vec<u16> = std::ffi::OsStr::new(&params_str)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let rc = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (rc as isize) <= 32 {
        return Err(format!("无法启动安装器（ShellExecuteW 返回 {}）", rc as isize));
    }
    Ok(())
}

#[cfg(not(windows))]
fn launch_installer_exe(_installer_path: &Path, _install_dir: &Path) -> Result<(), String> {
    Err("仅支持在 Windows 上运行安装器更新".to_string())
}

fn spawn_portable_self_update_script(
    staging_dir: &Path,
    target_dir: &Path,
    target_exe: &Path,
) -> Result<(), String> {
    let pid = std::process::id();
    let script_path = std::env::temp_dir().join(format!("spindle-self-update-{pid}.ps1"));
    let src_q = ps_single_quote(&staging_dir.to_string_lossy());
    let dst_q = ps_single_quote(&target_dir.to_string_lossy());
    let exe_q = ps_single_quote(&target_exe.to_string_lossy());
    let self_q = ps_single_quote(&script_path.to_string_lossy());

    let script = format!(
        r#"$ErrorActionPreference = 'SilentlyContinue'
$oldPid = {pid}
$src = '{src_q}'
$dst = '{dst_q}'
$exe = '{exe_q}'
$selfScript = '{self_q}'
for ($i = 0; $i -lt 50; $i++) {{
    if (-not (Get-Process -Id $oldPid -ErrorAction SilentlyContinue)) {{ break }}
    Start-Sleep -Milliseconds 500
}}
Get-ChildItem -LiteralPath $src -Force | ForEach-Object {{
    if ($_.Name -ieq 'runtime') {{ return }}
    Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $dst $_.Name) -Recurse -Force
}}
if (Test-Path -LiteralPath $exe) {{
    Start-Process -FilePath $exe -WorkingDirectory $dst
}}
Remove-Item -LiteralPath $src -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item -LiteralPath $selfScript -Force -ErrorAction SilentlyContinue
"#
    );
    fs::write(&script_path, script.as_bytes())
        .map_err(|e| format!("写入便携版更新脚本失败: {e}"))?;

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-WindowStyle",
                "Hidden",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&script_path)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("启动便携版更新脚本失败: {e}"))?;
    }
    Ok(())
}

pub async fn download_and_apply_launcher_update(
    app: AppHandle,
    download_url: Option<String>,
    asset_name: Option<String>,
    expected_sha256: Option<String>,
    release_tag: Option<String>,
) -> Result<String, String> {
    let cancel_flag = {
        let mut guard = controller()
            .lock()
            .map_err(|_| "更新控制器状态异常".to_string())?;
        if guard.active {
            return Err("已有启动器更新任务正在进行".to_string());
        }
        guard.active = true;
        guard.cancel = Arc::new(AtomicBool::new(false));
        guard.cancel.clone()
    };
    let _guard = ActiveGuard;

    let install_mode = detect_install_mode();
    let client = build_http_client(300)?;

    emit_progress(
        &app,
        AppUpdateProgressEvent {
            active: true,
            phase: "resolving".to_string(),
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 0.0,
            message: "正在解析最新启动器安装包…".to_string(),
        },
    );

    let (resolved_tag, resolved_name, resolved_url, resolved_sha) =
        if let (Some(url), Some(name)) = (
            download_url.filter(|s| !s.trim().is_empty()),
            asset_name.filter(|s| !s.trim().is_empty()),
        ) {
            (
                release_tag.unwrap_or_else(|| "latest".to_string()),
                name,
                url,
                expected_sha256.and_then(|s| parse_sha256_text(&s)),
            )
        } else {
            let asset = resolve_latest_launcher_asset(&client, install_mode).await?;
            (asset.tag, asset.asset_name, asset.download_url, asset.sha256)
        };

    let cache_dir = update_cache_dir()?;
    let part_path = cache_dir.join(format!("{resolved_name}.part"));
    let final_path = cache_dir.join(&resolved_name);
    let _ = fs::remove_file(&part_path);

    let resp = client
        .get(&resolved_url)
        .send()
        .await
        .map_err(|e| format!("下载启动器更新失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("下载启动器更新失败（HTTP {}）", resp.status()));
    }
    let total_bytes = resp.content_length().unwrap_or(0);

    let mut out = File::create(&part_path).map_err(|e| format!("创建临时更新文件失败: {e}"))?;
    let mut hasher = Sha256::new();
    let mut downloaded_bytes = 0u64;
    let mut last_emit = 0u64;
    let mut stream = resp.bytes_stream();

    while let Some(chunk) = stream.next().await {
        if cancel_flag.load(AtomicOrdering::SeqCst) {
            drop(out);
            let _ = fs::remove_file(&part_path);
            emit_progress(
                &app,
                AppUpdateProgressEvent {
                    active: false,
                    phase: "cancelled".to_string(),
                    downloaded_bytes,
                    total_bytes,
                    percent: 0.0,
                    message: "已取消更新下载".to_string(),
                },
            );
            return Err("已取消更新下载".to_string());
        }
        let bytes = chunk.map_err(|e| {
            let _ = fs::remove_file(&part_path);
            format!("读取更新数据流失败: {e}")
        })?;
        out.write_all(&bytes).map_err(|e| {
            let _ = fs::remove_file(&part_path);
            format!("写入更新文件失败: {e}")
        })?;
        hasher.update(&bytes);
        downloaded_bytes += bytes.len() as u64;

        let now = now_ms();
        if now.saturating_sub(last_emit) >= 120 || (total_bytes > 0 && downloaded_bytes >= total_bytes) {
            last_emit = now;
            let percent = if total_bytes > 0 {
                (downloaded_bytes as f64 / total_bytes as f64) * 100.0
            } else {
                0.0
            };
            emit_progress(
                &app,
                AppUpdateProgressEvent {
                    active: true,
                    phase: "downloading".to_string(),
                    downloaded_bytes,
                    total_bytes,
                    percent,
                    message: format!("正在下载 {resolved_name}…"),
                },
            );
        }
    }
    out.flush().map_err(|e| format!("刷新更新文件失败: {e}"))?;
    drop(out);

    emit_progress(
        &app,
        AppUpdateProgressEvent {
            active: true,
            phase: "verifying".to_string(),
            downloaded_bytes,
            total_bytes,
            percent: 100.0,
            message: "正在校验安装包 SHA-256…".to_string(),
        },
    );

    let actual_sha = hex::encode(hasher.finalize());
    if let Some(expected) = resolved_sha {
        if !actual_sha.eq_ignore_ascii_case(&expected) {
            let _ = fs::remove_file(&part_path);
            return Err(format!(
                "安装包 SHA-256 校验失败：期望 {expected}，实际 {actual_sha}"
            ));
        }
    }
    if final_path.exists() {
        let _ = fs::remove_file(&final_path);
    }
    fs::rename(&part_path, &final_path).map_err(|e| format!("保存更新包失败: {e}"))?;

    if install_mode == "dev" {
        let msg = format!(
            "开发模式下已下载并校验更新包：{}（不会自动覆盖 target\\debug）",
            final_path.to_string_lossy()
        );
        emit_progress(
            &app,
            AppUpdateProgressEvent {
                active: false,
                phase: "done".to_string(),
                downloaded_bytes,
                total_bytes,
                percent: 100.0,
                message: msg.clone(),
            },
        );
        return Ok(msg);
    }

    let current_exe =
        std::env::current_exe().map_err(|e| format!("获取当前启动器路径失败: {e}"))?;
    let current_dir = current_exe
        .parent()
        .ok_or_else(|| "无法定位当前启动器目录".to_string())?
        .to_path_buf();

    if is_setup_exe_name(&resolved_name) {
        emit_progress(
            &app,
            AppUpdateProgressEvent {
                active: true,
                phase: "launching".to_string(),
                downloaded_bytes,
                total_bytes,
                percent: 100.0,
                message: "正在启动安装器以完成原地升级…".to_string(),
            },
        );
        launch_installer_exe(&final_path, &current_dir)?;
    } else if is_launcher_zip_name(&resolved_name) {
        emit_progress(
            &app,
            AppUpdateProgressEvent {
                active: true,
                phase: "staging".to_string(),
                downloaded_bytes,
                total_bytes,
                percent: 100.0,
                message: "正在解压便携更新包…".to_string(),
            },
        );
        let staging_dir = update_staging_root()?.join(normalize_version_str(&resolved_tag));
        extract_portable_zip_to_staging(&final_path, &staging_dir)?;
        emit_progress(
            &app,
            AppUpdateProgressEvent {
                active: true,
                phase: "launching".to_string(),
                downloaded_bytes,
                total_bytes,
                percent: 100.0,
                message: "即将退出并应用更新…".to_string(),
            },
        );
        spawn_portable_self_update_script(&staging_dir, &current_dir, &current_exe)?;
    } else {
        return Err(format!("不支持的更新包类型: {resolved_name}"));
    }

    let app_clone = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(400)).await;
        app_clone.exit(0);
    });

    Ok(format!("正在应用启动器更新 {resolved_tag}…"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn make_temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("{prefix}_{}_{}", now_ms(), std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn compares_versions_and_tags_correctly() {
        assert_eq!(compare_versions("launcher-v0.1.2", "0.1.1"), Ordering::Greater);
        assert_eq!(compare_versions("0.1.10", "0.1.9"), Ordering::Greater);
        assert_eq!(compare_versions("0.2.0", "0.2.0-rc1"), Ordering::Greater);
        assert_eq!(compare_versions("runtime-v0.1.1", "0.1.1"), Ordering::Equal);
        assert_eq!(compare_versions("v0.1.0", "0.1.1"), Ordering::Less);
    }

    #[test]
    fn parses_launcher_expanded_assets_by_install_mode() {
        let html = r#"
            <a href="/Spindle-Genshin/Spindle/releases/download/launcher-v0.1.2/Spindle-Setup-v0.1.2-win64.exe">setup</a>
            <a href="/Spindle-Genshin/Spindle/releases/download/launcher-v0.1.2/Spindle-Setup-v0.1.2-win64.exe.sha256">setup-sha</a>
            <a href="/Spindle-Genshin/Spindle/releases/download/launcher-v0.1.2/Spindle-Launcher-v0.1.2-win64.zip">zip</a>
            <a href="/Spindle-Genshin/Spindle/releases/download/launcher-v0.1.2/Spindle-Launcher-v0.1.2-win64.zip.sha256">zip-sha</a>
        "#;

        let (inst_asset, inst_sha) =
            parse_launcher_expanded_assets_html("launcher-v0.1.2", html, "installer").unwrap();
        assert_eq!(inst_asset.asset_name, "Spindle-Setup-v0.1.2-win64.exe");
        assert_eq!(inst_asset.version, "0.1.2");
        assert!(inst_sha.unwrap().ends_with("Spindle-Setup-v0.1.2-win64.exe.sha256"));

        let (port_asset, port_sha) =
            parse_launcher_expanded_assets_html("launcher-v0.1.2", html, "portable").unwrap();
        assert_eq!(port_asset.asset_name, "Spindle-Launcher-v0.1.2-win64.zip");
        assert!(port_sha.unwrap().ends_with("Spindle-Launcher-v0.1.2-win64.zip.sha256"));
    }

    #[test]
    fn detects_install_modes() {
        let root = make_temp_dir("spindle_upd_mode");
        let dev_exe = root.join("target").join("debug").join("spindle-launcher.exe");
        assert_eq!(detect_install_mode_for_exe(&dev_exe), "dev");

        let inst_dir = root.join("inst");
        fs::create_dir_all(&inst_dir).unwrap();
        fs::write(inst_dir.join("SpindleUninstall.exe"), b"u").unwrap();
        assert_eq!(detect_install_mode_for_exe(&inst_dir.join("Spindle.exe")), "installer");

        let port_dir = root.join("port");
        fs::create_dir_all(&port_dir).unwrap();
        assert_eq!(detect_install_mode_for_exe(&port_dir.join("Spindle.exe")), "portable");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn extracts_portable_zip_strips_prefix_and_rejects_zip_slip() {
        let root = make_temp_dir("spindle_upd_zip");
        let good_zip = root.join("good.zip");
        {
            let f = File::create(&good_zip).unwrap();
            let mut zw = ZipWriter::new(f);
            let opts = SimpleFileOptions::default();
            zw.start_file("Spindle-Launcher-v0.1.2-win64/Spindle.exe", opts).unwrap();
            zw.write_all(b"NEW-EXE").unwrap();
            zw.start_file("Spindle-Launcher-v0.1.2-win64/LICENSE", opts).unwrap();
            zw.write_all(b"MIT").unwrap();
            zw.finish().unwrap();
        }
        let staging = root.join("staging");
        let exe = extract_portable_zip_to_staging(&good_zip, &staging).unwrap();
        assert_eq!(exe, staging.join("Spindle.exe"));
        assert_eq!(fs::read(&exe).unwrap(), b"NEW-EXE");
        assert!(staging.join("LICENSE").is_file());

        let evil_zip = root.join("evil.zip");
        {
            let f = File::create(&evil_zip).unwrap();
            let mut zw = ZipWriter::new(f);
            zw.start_file("../evil.exe", SimpleFileOptions::default()).unwrap();
            zw.write_all(b"BAD").unwrap();
            zw.finish().unwrap();
        }
        assert!(extract_portable_zip_to_staging(&evil_zip, &root.join("s2")).is_err());

        let missing_exe = root.join("missing.zip");
        {
            let f = File::create(&missing_exe).unwrap();
            let mut zw = ZipWriter::new(f);
            zw.start_file("LICENSE", SimpleFileOptions::default()).unwrap();
            zw.write_all(b"MIT").unwrap();
            zw.finish().unwrap();
        }
        assert!(extract_portable_zip_to_staging(&missing_exe, &root.join("s3")).is_err());

        let _ = fs::remove_dir_all(&root);
    }
}
