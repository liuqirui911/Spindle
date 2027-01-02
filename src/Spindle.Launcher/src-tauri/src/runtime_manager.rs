use crate::discovery;
use crate::models::{
    LauncherPrefs, RuntimeDownloadProgressEvent, RuntimeInstallResult, RuntimeInstalledMeta,
    WorkspaceSnapshot,
};
use futures_util::StreamExt;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use zip::ZipArchive;

pub const DEFAULT_RELEASES_REPO: &str = "Spindle-Genshin/Spindle";
pub const DEFAULT_RELEASES_LIST_URL: &str = "https://github.com/Spindle-Genshin/Spindle/releases";
const META_FILE_NAME: &str = "runtime-meta.json";

struct RuntimeController {
    active: bool,
    cancel: Arc<AtomicBool>,
    latest: Option<RuntimeDownloadProgressEvent>,
}

impl Default for RuntimeController {
    fn default() -> Self {
        Self {
            active: false,
            cancel: Arc::new(AtomicBool::new(false)),
            latest: None,
        }
    }
}

fn controller() -> &'static Mutex<RuntimeController> {
    static INSTANCE: OnceLock<Mutex<RuntimeController>> = OnceLock::new();
    INSTANCE.get_or_init(|| Mutex::new(RuntimeController::default()))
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

fn emit_progress(app: &AppHandle, event: RuntimeDownloadProgressEvent) {
    if let Ok(mut guard) = controller().lock() {
        guard.latest = Some(event.clone());
    }
    let _ = app.emit("spindle://runtime-download-progress", event);
}

pub fn cancel_download() -> bool {
    if let Ok(guard) = controller().lock() {
        if guard.active {
            guard.cancel.store(true, Ordering::SeqCst);
            return true;
        }
    }
    false
}

pub fn current_progress() -> Option<RuntimeDownloadProgressEvent> {
    controller()
        .lock()
        .ok()
        .and_then(|guard| guard.latest.clone())
}

pub fn read_installed_meta(runtime_root: &Path) -> Option<RuntimeInstalledMeta> {
    let text = fs::read_to_string(runtime_root.join(META_FILE_NAME)).ok()?;
    serde_json::from_str::<RuntimeInstalledMeta>(&text).ok()
}

fn cache_dir() -> Result<PathBuf, String> {
    let base = dirs::cache_dir().ok_or_else(|| "无法定位系统缓存目录".to_string())?;
    let dir = base.join("SpindleLauncher").join("RuntimeDownload");
    fs::create_dir_all(&dir).map_err(|e| format!("创建 Runtime 下载缓存目录失败: {e}"))?;
    Ok(dir)
}

fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("SpindleLauncher/0.1.1")
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))
}

#[derive(Debug, Clone)]
struct ResolvedAsset {
    release_tag: String,
    asset_name: String,
    download_url: String,
    sha256: Option<String>,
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
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

fn is_launcher_tag(tag: &str) -> bool {
    let lower = tag.trim().to_ascii_lowercase();
    lower.starts_with("launcher-") || lower.starts_with("launcher/")
}

fn is_runtime_tag(tag: &str) -> bool {
    let lower = tag.trim().to_ascii_lowercase();
    lower.starts_with("runtime-") || lower.starts_with("runtime/")
}

fn score_asset_name(name: &str) -> Option<i32> {
    let lower = name.to_ascii_lowercase();
    if !lower.ends_with(".zip") {
        return None;
    }
    if lower.contains("offline-full") || lower.contains("launcher") {
        return None;
    }
    if lower.starts_with("spindle-runtime") {
        return Some(100);
    }
    if lower.starts_with("spindle-genshin") {
        return Some(90);
    }
    if lower.contains("runtime") {
        return Some(70);
    }
    if lower.contains("spindle") {
        return Some(50);
    }
    None
}

fn parse_release_tags_from_html(html: &str) -> Vec<String> {
    let marker_lower = format!("/{}/releases/tag/", DEFAULT_RELEASES_REPO.to_ascii_lowercase());
    let needle = "href=\"";
    let mut rest = html;
    let mut seen = HashSet::new();
    let mut runtime_tags = Vec::new();
    let mut legacy_tags = Vec::new();

    while let Some(pos) = rest.find(needle) {
        let after = &rest[pos + needle.len()..];
        let Some(end) = after.find('"') else {
            break;
        };
        let raw_href = &after[..end];
        rest = &after[end + 1..];

        let href_lower = raw_href.to_ascii_lowercase();
        let Some(idx) = href_lower.find(&marker_lower) else {
            continue;
        };
        let tail = &raw_href[idx + marker_lower.len()..];
        let tag = tail.split(['?', '#', '/']).next().unwrap_or("").trim();
        if tag.is_empty() || is_launcher_tag(tag) {
            continue;
        }
        let key = tag.to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }
        if is_runtime_tag(tag) {
            runtime_tags.push(tag.to_string());
        } else {
            legacy_tags.push(tag.to_string());
        }
    }

    runtime_tags.extend(legacy_tags);
    runtime_tags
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

fn parse_expanded_assets_html(tag: &str, html: &str) -> Option<(ResolvedAsset, Option<String>)> {
    let mut best: Option<(i32, ResolvedAsset)> = None;
    let mut sha_sidecars: Vec<(String, String)> = Vec::new();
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
        let clean_path = full_url.split('?').next().unwrap_or(&full_url);
        let Some(file_name) = clean_path.rsplit('/').next() else {
            continue;
        };
        if file_name.to_ascii_lowercase().ends_with(".zip.sha256") {
            sha_sidecars.push((file_name.to_string(), full_url));
            continue;
        }
        let Some(score) = score_asset_name(file_name) else {
            continue;
        };
        let candidate = ResolvedAsset {
            release_tag: tag.to_string(),
            asset_name: file_name.to_string(),
            download_url: full_url,
            sha256: None,
        };
        if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
            best = Some((score, candidate));
        }
    }

    let chosen = best?.1;
    let wanted_sidecar = format!("{}.sha256", chosen.asset_name);
    let sidecar_url = sha_sidecars
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(&wanted_sidecar))
        .map(|(_, url)| url.clone());
    Some((chosen, sidecar_url))
}

fn best_asset_in_release(release: &GhRelease) -> Option<(ResolvedAsset, Option<String>)> {
    let mut best: Option<(i32, ResolvedAsset)> = None;
    for a in &release.assets {
        let Some(score) = score_asset_name(&a.name) else {
            continue;
        };
        let digest = a.digest.as_deref().and_then(parse_sha256_text);
        let candidate = ResolvedAsset {
            release_tag: release.tag_name.clone(),
            asset_name: a.name.clone(),
            download_url: a.browser_download_url.clone(),
            sha256: digest,
        };
        if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
            best = Some((score, candidate));
        }
    }
    let chosen = best?.1;
    let sidecar_name = format!("{}.sha256", chosen.asset_name);
    let sidecar_url = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(&sidecar_name))
        .map(|a| a.browser_download_url.clone());
    Some((chosen, sidecar_url))
}

fn select_runtime_asset_from_releases(
    releases: &[GhRelease],
) -> Option<(ResolvedAsset, Option<String>)> {
    for tier in 0..4 {
        for r in releases {
            if r.draft || is_launcher_tag(&r.tag_name) {
                continue;
            }
            let matches_tier = match tier {
                0 => !r.prerelease && is_runtime_tag(&r.tag_name),
                1 => !r.prerelease && !is_runtime_tag(&r.tag_name),
                2 => r.prerelease && is_runtime_tag(&r.tag_name),
                _ => r.prerelease && !is_runtime_tag(&r.tag_name),
            };
            if !matches_tier {
                continue;
            }
            if let Some(found) = best_asset_in_release(r) {
                return Some(found);
            }
        }
    }
    None
}

async fn fetch_sha256_sidecar(client: &reqwest::Client, sidecar_url: &str) -> Option<String> {
    let resp = client.get(sidecar_url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let text = resp.text().await.ok()?;
    parse_sha256_text(&text)
}

async fn resolve_asset_for_tag(
    client: &reqwest::Client,
    tag: &str,
) -> Option<ResolvedAsset> {
    let assets_url =
        format!("https://github.com/{DEFAULT_RELEASES_REPO}/releases/expanded_assets/{tag}");
    let assets_resp = client.get(&assets_url).send().await.ok()?;
    if !assets_resp.status().is_success() {
        return None;
    }
    let html = assets_resp.text().await.ok()?;
    let (mut asset, sidecar_url) = parse_expanded_assets_html(tag, &html)?;
    let fallback_sidecar = format!("{}.sha256", asset.download_url);
    let url = sidecar_url.as_deref().unwrap_or(&fallback_sidecar);
    asset.sha256 = fetch_sha256_sidecar(client, url).await;
    Some(asset)
}

async fn resolve_asset(
    client: &reqwest::Client,
    custom_url: Option<&str>,
) -> Result<ResolvedAsset, String> {
    if let Some(raw) = custom_url.map(str::trim).filter(|s| !s.is_empty()) {
        if !(raw.starts_with("https://") || raw.starts_with("http://")) {
            return Err("自定义 Runtime 下载地址必须为 http:// 或 https:// 链接".to_string());
        }
        let clean = raw.split('?').next().unwrap_or(raw);
        let name = clean
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("Spindle-Runtime.zip")
            .to_string();
        return Ok(ResolvedAsset {
            release_tag: "custom".to_string(),
            asset_name: name,
            download_url: raw.to_string(),
            sha256: None,
        });
    }

    // Strategy 1: scrape /releases HTML for runtime-* releases (avoids GitHub REST API 403 rate limits).
    if let Ok(resp) = client.get(DEFAULT_RELEASES_LIST_URL).send().await {
        if resp.status().is_success() {
            if let Ok(html) = resp.text().await {
                for tag in parse_release_tags_from_html(&html).into_iter().take(8) {
                    if let Some(asset) = resolve_asset_for_tag(client, &tag).await {
                        return Ok(asset);
                    }
                }
            }
        }
    }

    // Strategy 2: GitHub Releases REST API fallback (scan recent releases for runtime-* assets).
    let api_url =
        format!("https://api.github.com/repos/{DEFAULT_RELEASES_REPO}/releases?per_page=20");
    let resp = client
        .get(&api_url)
        .send()
        .await
        .map_err(|e| format!("查询官方 Runtime 发布信息失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "尚未从官方 GitHub Releases（runtime-v*）找到可用的 Runtime 包（HTTP {}）。你可以在设置中填写自定义 Runtime .zip 地址。",
            resp.status()
        ));
    }
    let releases: Vec<GhRelease> = resp
        .json()
        .await
        .map_err(|e| format!("解析 Runtime 发布信息失败: {e}"))?;
    let Some((mut chosen, sidecar_url)) = select_runtime_asset_from_releases(&releases) else {
        return Err(
            "尚未从官方 GitHub Releases 找到可用的 runtime-v* Runtime .zip 安装包。你可以在设置中填写自定义 Runtime .zip 地址。"
                .to_string(),
        );
    };
    if chosen.sha256.is_none() {
        if let Some(url) = sidecar_url.as_deref() {
            chosen.sha256 = fetch_sha256_sidecar(client, url).await;
        }
    }
    Ok(chosen)
}

fn sanitize_zip_rel_path(name: &str) -> Result<Option<PathBuf>, String> {
    let norm = name.replace('\\', "/");
    let trimmed = norm.trim_start_matches("./");
    if trimmed.is_empty() || trimmed.ends_with('/') {
        return Ok(None);
    }
    if trimmed.contains(':') || trimmed.starts_with('/') {
        return Err(format!("Runtime 压缩包包含非法绝对路径: {name}"));
    }
    let mut out = PathBuf::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.is_empty() || s == "." || s == ".." {
                    return Err(format!("Runtime 压缩包包含非法路径段: {name}"));
                }
                out.push(seg);
            }
            _ => return Err(format!("Runtime 压缩包包含禁止路径成分: {name}")),
        }
    }
    if out.as_os_str().is_empty() {
        return Ok(None);
    }
    Ok(Some(out))
}

fn detect_single_top_prefix(paths: &[PathBuf]) -> Option<std::ffi::OsString> {
    let mut has_root_bin = false;
    let mut single_top: Option<std::ffi::OsString> = None;
    for p in paths {
        let mut comps = p.components();
        let Some(Component::Normal(first)) = comps.next() else {
            return None;
        };
        if first.eq_ignore_ascii_case("bin")
            || first.eq_ignore_ascii_case("adapters")
            || first.eq_ignore_ascii_case("mappings")
            || first.eq_ignore_ascii_case("mods")
        {
            has_root_bin = true;
            break;
        }
        match &single_top {
            None => single_top = Some(first.to_os_string()),
            Some(prev) if prev == first => {}
            Some(_) => return None,
        }
    }
    if has_root_bin {
        None
    } else {
        single_top
    }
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
            fs::copy(&from, &to)
                .map_err(|e| format!("复制文件失败 {}: {e}", from.display()))?;
        }
    }
    Ok(())
}

fn extract_runtime_zip(
    zip_path: &Path,
    staging_dir: &Path,
    existing_runtime: Option<&Path>,
) -> Result<Vec<String>, String> {
    let file = File::open(zip_path).map_err(|e| format!("打开 Runtime 压缩包失败: {e}"))?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| format!("无效的 Runtime ZIP 压缩包: {e}"))?;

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
        return Err("Runtime 压缩包为空".to_string());
    }

    let strip_prefix = detect_single_top_prefix(&raw_paths);
    let mut extracted_mod_dirs = HashSet::new();

    if staging_dir.exists() {
        let _ = fs::remove_dir_all(staging_dir);
    }
    fs::create_dir_all(staging_dir).map_err(|e| format!("创建 Runtime 暂存目录失败: {e}"))?;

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
        // Skip bundled runtime configs/logs/out — launcher manages them under AppData.
        let mut comps = rel.components();
        if let Some(Component::Normal(top)) = comps.next() {
            if top.eq_ignore_ascii_case("config")
                || top.eq_ignore_ascii_case("logs")
                || top.eq_ignore_ascii_case("out")
                || top.eq_ignore_ascii_case("reports")
            {
                continue;
            }
            if top.eq_ignore_ascii_case("mods") {
                if let Some(Component::Normal(mod_dir)) = comps.next() {
                    extracted_mod_dirs.insert(mod_dir.to_string_lossy().to_ascii_lowercase());
                }
            }
        }

        let target = staging_dir.join(&rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("创建解压目录失败 {}: {e}", parent.display()))?;
        }
        let mut out = File::create(&target)
            .map_err(|e| format!("创建解压文件失败 {}: {e}", target.display()))?;
        std::io::copy(&mut entry, &mut out)
            .map_err(|e| format!("解压写入失败 {}: {e}", target.display()))?;
    }

    // Validate required runtime binaries.
    for required in [
        r"bin\SpindleInjector.exe",
        r"bin\SpindleRuntime.dll",
        r"adapters\genshin\SpindleAdapter.Genshin.dll",
    ] {
        let p = staging_dir.join(required);
        if !p.is_file() {
            return Err(format!("Runtime 压缩包缺少必要文件：{required}"));
        }
    }

    // Release archives ship zero mods; always ensure an empty mods\ directory exists.
    let new_mods = staging_dir.join("mods");
    fs::create_dir_all(&new_mods)
        .map_err(|e| format!("创建 mods 目录失败 {}: {e}", new_mods.display()))?;

    // Preserve user-installed extra mods (e.g., from Mod Market) not included in the zip.
    let mut preserved = Vec::new();
    if let Some(old_rt) = existing_runtime {
        let old_mods = old_rt.join("mods");
        if old_mods.is_dir() {
            if let Ok(entries) = fs::read_dir(&old_mods) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if !p.is_dir() {
                        continue;
                    }
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.starts_with('.') {
                        continue;
                    }
                    if extracted_mod_dirs.contains(&name.to_ascii_lowercase()) {
                        continue;
                    }
                    let dst = new_mods.join(&name);
                    if !dst.exists() {
                        copy_dir_recursive(&p, &dst)?;
                        preserved.push(name);
                    }
                }
            }
        }
    }
    preserved.sort();
    Ok(preserved)
}

fn swap_runtime_dir(staging_dir: &Path, target_dir: &Path) -> Result<(), String> {
    let parent = target_dir
        .parent()
        .ok_or_else(|| "无法定位 Runtime 父目录".to_string())?;
    let stamp = format!("{}-{}", std::process::id(), now_ms());
    let backup_dir = parent.join(format!(".runtime-backup-{stamp}"));
    let had_existing = target_dir.exists();

    if had_existing {
        fs::rename(target_dir, &backup_dir)
            .map_err(|e| format!("备份旧 Runtime 目录失败（可能被进程占用）: {e}"))?;
    }
    if let Err(e) = fs::rename(staging_dir, target_dir) {
        if had_existing {
            let _ = fs::rename(&backup_dir, target_dir);
        }
        return Err(format!("替换 Runtime 目录失败: {e}"));
    }
    if had_existing {
        let _ = fs::remove_dir_all(&backup_dir);
    }
    Ok(())
}

pub async fn download_and_install(
    app: &AppHandle,
    prefs: &LauncherPrefs,
    custom_url: Option<String>,
) -> Result<RuntimeInstallResult, String> {
    let running = discovery::find_running_yuanshen();
    if !running.is_empty() {
        return Err("游戏正在运行（请先关闭 YuanShen.exe / GenshinImpact.exe），再下载或更新 Runtime".to_string());
    }
    let target_dir = discovery::managed_runtime_dir()
        .ok_or_else(|| "无法定位启动器所在目录".to_string())?;
    let parent_dir = target_dir
        .parent()
        .ok_or_else(|| "无法定位启动器父目录".to_string())?
        .to_path_buf();

    let cancel = {
        let mut guard = controller()
            .lock()
            .map_err(|_| "Runtime 下载控制器锁已损坏".to_string())?;
        if guard.active {
            return Err("已有 Runtime 下载任务正在进行".to_string());
        }
        guard.active = true;
        guard.latest = None;
        Arc::clone(&guard.cancel)
    };
    cancel.store(false, Ordering::SeqCst);
    let _guard = ActiveGuard;

    let effective_url = custom_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            prefs
                .runtime_download_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        });

    let client = build_http_client(600)?;
    emit_progress(
        app,
        RuntimeDownloadProgressEvent {
            phase: "resolving".to_string(),
            message: "正在查询最新 Runtime 发布信息…".to_string(),
            bytes_downloaded: 0,
            bytes_total: 0,
            percent: 0.0,
            timestamp_ms: now_ms(),
        },
    );

    let asset = match resolve_asset(&client, effective_url.as_deref()).await {
        Ok(a) => a,
        Err(err) => {
            emit_progress(
                app,
                RuntimeDownloadProgressEvent {
                    phase: "error".to_string(),
                    message: err.clone(),
                    bytes_downloaded: 0,
                    bytes_total: 0,
                    percent: 0.0,
                    timestamp_ms: now_ms(),
                },
            );
            return Err(err);
        }
    };

    let cache = cache_dir()?;
    let part_path = cache.join(format!("{}.part", asset.asset_name));
    let zip_path = cache.join(&asset.asset_name);
    let _ = fs::remove_file(&part_path);

    let download_res: Result<String, String> = async {
        let resp = client
            .get(&asset.download_url)
            .send()
            .await
            .map_err(|e| format!("下载 Runtime 失败: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("下载 Runtime 失败：HTTP {}", resp.status()));
        }
        let total = resp.content_length().unwrap_or(0);
        let mut out = File::create(&part_path)
            .map_err(|e| format!("创建临时下载文件失败: {e}"))?;
        let mut hasher = Sha256::new();
        let mut downloaded = 0u64;
        let mut stream = resp.bytes_stream();
        let mut last_emit = Instant::now();

        emit_progress(
            app,
            RuntimeDownloadProgressEvent {
                phase: "downloading".to_string(),
                message: format!("正在下载 {}…", asset.asset_name),
                bytes_downloaded: 0,
                bytes_total: total,
                percent: 0.0,
                timestamp_ms: now_ms(),
            },
        );

        while let Some(chunk_res) = stream.next().await {
            if cancel.load(Ordering::SeqCst) {
                return Err("已取消 Runtime 下载".to_string());
            }
            let chunk = chunk_res.map_err(|e| format!("读取下载流失败: {e}"))?;
            out.write_all(&chunk)
                .map_err(|e| format!("写入下载文件失败: {e}"))?;
            hasher.update(&chunk);
            downloaded = downloaded.saturating_add(chunk.len() as u64);

            if last_emit.elapsed() >= Duration::from_millis(120) {
                last_emit = Instant::now();
                let pct = if total > 0 {
                    (downloaded as f64 / total as f64 * 100.0).min(99.0)
                } else {
                    0.0
                };
                emit_progress(
                    app,
                    RuntimeDownloadProgressEvent {
                        phase: "downloading".to_string(),
                        message: format!("正在下载 {}…", asset.asset_name),
                        bytes_downloaded: downloaded,
                        bytes_total: total,
                        percent: pct,
                        timestamp_ms: now_ms(),
                    },
                );
            }
        }
        out.flush().map_err(|e| format!("刷新下载文件失败: {e}"))?;
        let actual_sha = hex::encode(hasher.finalize());
        if let Some(ref expected) = asset.sha256 {
            if !actual_sha.eq_ignore_ascii_case(expected) {
                return Err(format!(
                    "Runtime 压缩包 SHA-256 校验失败：期望 {expected}，实际 {actual_sha}"
                ));
            }
        }
        if zip_path.exists() {
            let _ = fs::remove_file(&zip_path);
        }
        fs::rename(&part_path, &zip_path)
            .map_err(|e| format!("保存 Runtime 压缩包失败: {e}"))?;
        Ok(actual_sha)
    }
    .await;

    let actual_sha = match download_res {
        Ok(sha) => sha,
        Err(err) => {
            let _ = fs::remove_file(&part_path);
            let phase = if cancel.load(Ordering::SeqCst) {
                "cancelled"
            } else {
                "error"
            };
            emit_progress(
                app,
                RuntimeDownloadProgressEvent {
                    phase: phase.to_string(),
                    message: err.clone(),
                    bytes_downloaded: 0,
                    bytes_total: 0,
                    percent: 0.0,
                    timestamp_ms: now_ms(),
                },
            );
            return Err(err);
        }
    };

    emit_progress(
        app,
        RuntimeDownloadProgressEvent {
            phase: "extracting".to_string(),
            message: "正在解压并安装 Runtime 到启动器同级目录…".to_string(),
            bytes_downloaded: 0,
            bytes_total: 0,
            percent: 96.0,
            timestamp_ms: now_ms(),
        },
    );

    let stamp = format!("{}-{}", std::process::id(), now_ms());
    let staging_dir = parent_dir.join(format!(".runtime-staging-{stamp}"));
    let existing = if target_dir.is_dir() {
        Some(target_dir.clone())
    } else {
        None
    };
    let zip_clone = zip_path.clone();
    let staging_clone = staging_dir.clone();
    let target_clone = target_dir.clone();
    let meta = RuntimeInstalledMeta {
        release_tag: asset.release_tag.clone(),
        asset_name: asset.asset_name.clone(),
        asset_sha256: Some(actual_sha),
        installed_at_ms: now_ms(),
        source_url: asset.download_url.clone(),
    };
    let meta_clone = meta.clone();

    let install_res = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<String>, String> {
        let preserved = extract_runtime_zip(
            &zip_clone,
            &staging_clone,
            existing.as_deref(),
        )?;
        let meta_json =
            serde_json::to_string_pretty(&meta_clone).map_err(|e| e.to_string())?;
        fs::write(staging_clone.join(META_FILE_NAME), format!("{meta_json}\n"))
            .map_err(|e| format!("写入 Runtime 元信息失败: {e}"))?;
        swap_runtime_dir(&staging_clone, &target_clone)?;
        Ok(preserved)
    })
    .await
    .map_err(|e| format!("Runtime 解压任务异常: {e}"))
    .and_then(|r| r);

    let preserved_extra_mods = match install_res {
        Ok(list) => list,
        Err(err) => {
            let _ = fs::remove_dir_all(&staging_dir);
            emit_progress(
                app,
                RuntimeDownloadProgressEvent {
                    phase: "error".to_string(),
                    message: err.clone(),
                    bytes_downloaded: 0,
                    bytes_total: 0,
                    percent: 0.0,
                    timestamp_ms: now_ms(),
                },
            );
            return Err(err);
        }
    };

    emit_progress(
        app,
        RuntimeDownloadProgressEvent {
            phase: "done".to_string(),
            message: format!("Runtime {} 已安装", meta.release_tag),
            bytes_downloaded: 0,
            bytes_total: 0,
            percent: 100.0,
            timestamp_ms: now_ms(),
        },
    );

    let workspace: WorkspaceSnapshot = crate::build_snapshot(prefs.clone());
    Ok(RuntimeInstallResult {
        runtime_dir: target_dir.to_string_lossy().to_string(),
        meta,
        preserved_extra_mods,
        workspace,
    })
}

/// Resolve the latest available `runtime-*` release tag without downloading the archive.
pub async fn check_latest_runtime_tag() -> Result<Option<String>, String> {
    let client = build_http_client(20)?;
    let asset = resolve_asset(&client, None).await?;
    let tag = asset.release_tag.trim().to_string();
    Ok((!tag.is_empty()).then_some(tag))
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn make_temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("{prefix}_{}", now_ms()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn scores_assets_and_parses_expanded_html() {
        assert!(score_asset_name("Spindle-Offline-Full-Genshin-7.3.0.zip").is_none());
        assert!(score_asset_name("Spindle-Launcher-v0.1.0-win64.zip").is_none());
        assert_eq!(score_asset_name("Spindle-Runtime-0.1.0.zip"), Some(100));
        assert_eq!(score_asset_name("Spindle-Genshin-7.3.0.zip"), Some(90));

        let html = r#"
            <a href="/Spindle-Genshin/Spindle/releases/download/v0.1.0/Spindle-Launcher-v0.1.0-win64.zip">launcher</a>
            <a href="/Spindle-Genshin/Spindle/releases/download/v0.1.0/Spindle-Offline-Full-Genshin-7.3.0.zip">offline</a>
            <a href="/Spindle-Genshin/Spindle/releases/download/v0.1.0/Spindle-Genshin-7.3.0.zip">rt</a>
            <a href="/Spindle-Genshin/Spindle/releases/download/v0.1.0/Spindle-Genshin-7.3.0.zip.sha256">sha</a>
        "#;
        let (asset, sidecar) = parse_expanded_assets_html("v0.1.0", html).expect("asset");
        assert_eq!(asset.release_tag, "v0.1.0");
        assert_eq!(asset.asset_name, "Spindle-Genshin-7.3.0.zip");
        assert_eq!(
            sidecar.as_deref(),
            Some("https://github.com/Spindle-Genshin/Spindle/releases/download/v0.1.0/Spindle-Genshin-7.3.0.zip.sha256")
        );
    }

    #[test]
    fn parses_release_tags_skipping_launcher_and_prioritizing_runtime() {
        let html = r#"
            <a href="/Spindle-Genshin/Spindle/releases/tag/launcher-v0.2.0">launcher</a>
            <a href="/Spindle-Genshin/Spindle/releases/tag/v0.1.0">legacy</a>
            <a href="/Spindle-Genshin/Spindle/releases/tag/runtime-v0.1.1">rt1</a>
            <a href="/Spindle-Genshin/Spindle/releases/tag/runtime-v0.1.1">rt1-dup</a>
            <a href="/Spindle-Genshin/Spindle/releases/tag/runtime-v0.1.0">rt0</a>
            <a href="/other/repo/releases/tag/runtime-v9.9.9">other</a>
        "#;
        let tags = parse_release_tags_from_html(html);
        assert_eq!(
            tags,
            vec![
                "runtime-v0.1.1".to_string(),
                "runtime-v0.1.0".to_string(),
                "v0.1.0".to_string(),
            ]
        );
    }

    #[test]
    fn skips_launcher_and_draft_releases_when_selecting_runtime_asset() {
        let releases = vec![
            GhRelease {
                tag_name: "runtime-v0.2.0".to_string(),
                draft: true,
                prerelease: false,
                assets: vec![GhAsset {
                    name: "Spindle-Runtime-v0.2.0.zip".to_string(),
                    browser_download_url: "https://example.com/rt-0.2.0.zip".to_string(),
                    digest: None,
                }],
            },
            GhRelease {
                tag_name: "launcher-v0.2.0".to_string(),
                draft: false,
                prerelease: false,
                assets: vec![GhAsset {
                    name: "Spindle-Launcher-v0.2.0-win64.zip".to_string(),
                    browser_download_url: "https://example.com/launcher-0.2.0.zip".to_string(),
                    digest: None,
                }],
            },
            GhRelease {
                tag_name: "v0.1.0".to_string(),
                draft: false,
                prerelease: false,
                assets: vec![GhAsset {
                    name: "Spindle-Genshin-7.3.0.zip".to_string(),
                    browser_download_url: "https://example.com/legacy-rt.zip".to_string(),
                    digest: None,
                }],
            },
            GhRelease {
                tag_name: "runtime-v0.1.0".to_string(),
                draft: false,
                prerelease: false,
                assets: vec![
                    GhAsset {
                        name: "Spindle-Runtime-v0.1.0.zip".to_string(),
                        browser_download_url: "https://example.com/rt-0.1.0.zip".to_string(),
                        digest: None,
                    },
                    GhAsset {
                        name: "Spindle-Runtime-v0.1.0.zip.sha256".to_string(),
                        browser_download_url: "https://example.com/rt-0.1.0.zip.sha256".to_string(),
                        digest: None,
                    },
                ],
            },
        ];

        let (asset, sidecar) =
            select_runtime_asset_from_releases(&releases).expect("runtime release");
        assert_eq!(asset.release_tag, "runtime-v0.1.0");
        assert_eq!(asset.asset_name, "Spindle-Runtime-v0.1.0.zip");
        assert_eq!(
            sidecar.as_deref(),
            Some("https://example.com/rt-0.1.0.zip.sha256")
        );
    }

    #[test]
    fn rejects_zip_slip_paths() {
        assert!(sanitize_zip_rel_path("../evil.dll").is_err());
        assert!(sanitize_zip_rel_path("bin/../../evil.dll").is_err());
        assert!(sanitize_zip_rel_path("C:/Windows/evil.dll").is_err());
        assert!(sanitize_zip_rel_path("bin/SpindleRuntime.dll")
            .unwrap()
            .is_some());
    }

    #[test]
    fn extracts_single_prefix_zip_skips_config_and_preserves_extra_mods() {
        let root = make_temp_dir("spindle_rt_extract");
        let zip_path = root.join("rt.zip");
        let old_rt = root.join("runtime");
        let staging = root.join(".staging");

        fs::create_dir_all(old_rt.join("mods").join("fsr_bridge")).unwrap();
        fs::write(
            old_rt.join("mods").join("fsr_bridge").join("fsr_bridge.dll"),
            b"extra-mod",
        )
        .unwrap();

        {
            let f = File::create(&zip_path).unwrap();
            let mut zw = ZipWriter::new(f);
            let opts = SimpleFileOptions::default();
            for (name, bytes) in [
                ("Spindle-Genshin-7.3.0/bin/SpindleInjector.exe", b"inj".as_slice()),
                ("Spindle-Genshin-7.3.0/bin/SpindleRuntime.dll", b"rt".as_slice()),
                (
                    "Spindle-Genshin-7.3.0/adapters/genshin/SpindleAdapter.Genshin.dll",
                    b"adp".as_slice(),
                ),
                ("Spindle-Genshin-7.3.0/mods/fps_unlock/fps_unlock.dll", b"fps".as_slice()),
                ("Spindle-Genshin-7.3.0/config/loader_ui.txt", b"should-skip".as_slice()),
            ] {
                zw.start_file(name, opts).unwrap();
                zw.write_all(bytes).unwrap();
            }
            zw.finish().unwrap();
        }

        let preserved = extract_runtime_zip(&zip_path, &staging, Some(&old_rt)).unwrap();
        assert_eq!(preserved, vec!["fsr_bridge".to_string()]);
        assert!(staging.join("bin").join("SpindleInjector.exe").is_file());
        assert!(staging.join("mods").join("fps_unlock").join("fps_unlock.dll").is_file());
        assert!(staging.join("mods").join("fsr_bridge").join("fsr_bridge.dll").is_file());
        assert!(!staging.join("config").exists());

        swap_runtime_dir(&staging, &old_rt).unwrap();
        assert!(old_rt.join("bin").join("SpindleInjector.exe").is_file());
        assert!(old_rt.join("mods").join("fsr_bridge").join("fsr_bridge.dll").is_file());
        assert!(!staging.exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn extracts_modless_runtime_zip_and_preserves_all_user_mods() {
        let root = make_temp_dir("spindle_rt_modless");
        let zip_path = root.join("rt-modless.zip");
        let old_rt = root.join("runtime");
        let staging = root.join(".staging");

        for (mod_name, dll_name) in [
            ("fps_unlock", "fps_unlock.dll"),
            ("fsr_bridge", "fsr_bridge.dll"),
        ] {
            fs::create_dir_all(old_rt.join("mods").join(mod_name)).unwrap();
            fs::write(
                old_rt.join("mods").join(mod_name).join(dll_name),
                b"user-mod",
            )
            .unwrap();
        }

        {
            let f = File::create(&zip_path).unwrap();
            let mut zw = ZipWriter::new(f);
            let opts = SimpleFileOptions::default();
            for (name, bytes) in [
                ("Spindle-Runtime-v0.1.0/bin/SpindleInjector.exe", b"inj".as_slice()),
                ("Spindle-Runtime-v0.1.0/bin/SpindleRuntime.dll", b"rt".as_slice()),
                (
                    "Spindle-Runtime-v0.1.0/adapters/genshin/SpindleAdapter.Genshin.dll",
                    b"adp".as_slice(),
                ),
            ] {
                zw.start_file(name, opts).unwrap();
                zw.write_all(bytes).unwrap();
            }
            zw.finish().unwrap();
        }

        let preserved = extract_runtime_zip(&zip_path, &staging, Some(&old_rt)).unwrap();
        assert_eq!(
            preserved,
            vec!["fps_unlock".to_string(), "fsr_bridge".to_string()]
        );
        assert!(staging.join("mods").is_dir());
        assert!(staging.join("mods").join("fps_unlock").join("fps_unlock.dll").is_file());
        assert!(staging.join("mods").join("fsr_bridge").join("fsr_bridge.dll").is_file());

        let fresh_staging = root.join(".staging-fresh");
        let preserved_fresh = extract_runtime_zip(&zip_path, &fresh_staging, None).unwrap();
        assert!(preserved_fresh.is_empty());
        assert!(fresh_staging.join("mods").is_dir());

        let _ = fs::remove_dir_all(&root);
    }
}
