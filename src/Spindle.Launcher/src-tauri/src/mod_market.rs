use crate::config_io;
use crate::discovery;
use crate::models::{
    LauncherPrefs, ModMarketCatalog, ModMarketFileEntry, ModMarketInstallResult, ModMarketItem,
    ModMarketProgressEvent, ModRecord, WorkspaceSnapshot,
};
use futures_util::StreamExt;
use percent_encoding::{utf8_percent_encode, AsciiSet, CONTROLS};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

pub const DEFAULT_REPO_URL: &str = "https://github.com/Spindle-Genshin/Spindle-Mods";
pub const DEFAULT_INDEX_URL: &str =
    "https://raw.githubusercontent.com/Spindle-Genshin/Spindle-Mods/master/index.json";
const INDEX_CACHE_TTL_MS: u64 = 5 * 60 * 1000;
const PATH_ENCODE_SET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'#')
    .add(b'%')
    .add(b'?')
    .add(b'"')
    .add(b'<')
    .add(b'>')
    .add(b'`');

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawMarketFile {
    path: String,
    size: u64,
    sha256: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawMarketMod {
    id: String,
    version: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    directory: String,
    entry: String,
    #[serde(default)]
    dependencies: BTreeMap<String, String>,
    manifest: String,
    #[serde(default)]
    ui: Option<String>,
    #[serde(default)]
    file_count: usize,
    #[serde(default)]
    total_size: u64,
    #[serde(default)]
    files: Vec<RawMarketFile>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawMarketIndex {
    schema_version: u32,
    #[serde(default)]
    generated_at: String,
    #[serde(default)]
    mods: Vec<RawMarketMod>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedIndexMeta {
    index_url: String,
    fetched_at_ms: u64,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn resolve_index_url(prefs: &LauncherPrefs) -> String {
    prefs
        .mod_market_index_url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty() && (u.starts_with("https://") || u.starts_with("http://")))
        .map(str::to_string)
        .unwrap_or_else(|| DEFAULT_INDEX_URL.to_string())
}

pub fn derive_base_url(index_url: &str) -> Result<String, String> {
    let without_query = index_url.split('?').next().unwrap_or(index_url);
    let idx = without_query
        .rfind('/')
        .ok_or_else(|| format!("无效的索引 URL：{index_url}"))?;
    Ok(format!("{}/", &without_query[..idx]))
}

pub fn derive_repo_url(index_url: &str) -> String {
    if let Some(rest) = index_url
        .strip_prefix("https://raw.githubusercontent.com/")
        .or_else(|| index_url.strip_prefix("http://raw.githubusercontent.com/"))
    {
        let mut parts = rest.split('/');
        if let (Some(owner), Some(repo)) = (parts.next(), parts.next()) {
            if !owner.is_empty() && !repo.is_empty() {
                return format!("https://github.com/{owner}/{repo}");
            }
        }
    }
    DEFAULT_REPO_URL.to_string()
}

pub fn extract_safe_dir_name(directory: &str) -> Result<String, String> {
    let normalized = directory.trim().replace('\\', "/");
    let rest = normalized
        .strip_prefix("mods/")
        .ok_or_else(|| format!("模组目录必须位于 mods/ 下：{directory}"))?;
    if rest.is_empty()
        || rest.contains('/')
        || rest == "."
        || rest == ".."
        || !rest
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        || !rest.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
    {
        return Err(format!("模组目录名非法：{directory}"));
    }
    Ok(rest.to_string())
}

pub fn validate_file_rel_path(file_path: &str, mod_directory: &str) -> Result<PathBuf, String> {
    let norm_file = file_path.trim().replace('\\', "/");
    let norm_dir = mod_directory.trim().trim_end_matches('/').replace('\\', "/");
    let prefix = format!("{norm_dir}/");
    let rel = norm_file
        .strip_prefix(&prefix)
        .ok_or_else(|| format!("文件路径超出模组目录范围：{file_path}"))?;
    if rel.is_empty() || rel.contains("//") || rel.contains(':') {
        return Err(format!("文件路径非法：{file_path}"));
    }
    let mut out = PathBuf::new();
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.is_empty() || s == "." || s == ".." {
                    return Err(format!("文件路径包含非法段：{file_path}"));
                }
                out.push(seg);
            }
            _ => return Err(format!("文件路径包含禁止成分：{file_path}")),
        }
    }
    if out.as_os_str().is_empty() {
        return Err(format!("文件路径为空：{file_path}"));
    }
    Ok(out)
}

fn encode_url_path(rel_posix: &str) -> String {
    rel_posix
        .split('/')
        .map(|seg| utf8_percent_encode(seg, PATH_ENCODE_SET).to_string())
        .collect::<Vec<_>>()
        .join("/")
}

fn file_sha256_and_size(path: &Path) -> Result<(String, u64), String> {
    let mut f = File::open(path).map_err(|e| format!("打开文件失败 {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("读取文件失败 {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    Ok((hex::encode(hasher.finalize()), total))
}

fn cache_dir() -> Result<PathBuf, String> {
    let base = dirs::cache_dir().ok_or_else(|| "无法定位系统缓存目录".to_string())?;
    let dir = base.join("SpindleLauncher").join("ModMarket");
    fs::create_dir_all(&dir).map_err(|e| format!("创建模组市场缓存目录失败: {e}"))?;
    Ok(dir)
}

fn read_cached_index(index_url: &str) -> Option<(String, u64)> {
    let dir = cache_dir().ok()?;
    let meta_text = fs::read_to_string(dir.join("meta.json")).ok()?;
    let meta = serde_json::from_str::<CachedIndexMeta>(&meta_text).ok()?;
    if meta.index_url != index_url {
        return None;
    }
    let raw = fs::read_to_string(dir.join("index.json")).ok()?;
    Some((raw, meta.fetched_at_ms))
}

fn write_cached_index(index_url: &str, raw: &str, fetched_at_ms: u64) {
    let Ok(dir) = cache_dir() else {
        return;
    };
    let meta = CachedIndexMeta {
        index_url: index_url.to_string(),
        fetched_at_ms,
    };
    let _ = fs::write(dir.join("index.json"), raw.as_bytes());
    if let Ok(meta_json) = serde_json::to_string_pretty(&meta) {
        let _ = fs::write(dir.join("meta.json"), meta_json.as_bytes());
    }
}

fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("SpindleLauncher/0.1.0")
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))
}

fn build_catalog_from_raw(
    raw: &str,
    index_url: &str,
    fetched_at_ms: u64,
    from_cache: bool,
    runtime_root: Option<&Path>,
    local_mods: &[ModRecord],
) -> Result<ModMarketCatalog, String> {
    let parsed: RawMarketIndex =
        serde_json::from_str(raw).map_err(|e| format!("解析模组市场 index.json 失败: {e}"))?;
    if parsed.schema_version != 1 {
        return Err(format!(
            "不支持的模组市场索引版本：schemaVersion={}",
            parsed.schema_version
        ));
    }

    let mut mods = Vec::with_capacity(parsed.mods.len());
    for m in parsed.mods {
        let dir_name = extract_safe_dir_name(&m.directory)?;
        let mut files = Vec::with_capacity(m.files.len());
        let mut sum_size = 0u64;
        for f in &m.files {
            validate_file_rel_path(&f.path, &m.directory)?;
            sum_size = sum_size.saturating_add(f.size);
            files.push(ModMarketFileEntry {
                path: f.path.clone(),
                size: f.size,
                sha256: f.sha256.to_ascii_lowercase(),
            });
        }

        let local_match = local_mods
            .iter()
            .find(|lm| lm.id.eq_ignore_ascii_case(&m.id))
            .or_else(|| {
                local_mods
                    .iter()
                    .find(|lm| lm.dir_name.eq_ignore_ascii_case(&dir_name))
            });

        let (installed, installed_version, installed_dir, local_files_verified, update_available) =
            if let Some(lm) = local_match {
                let target_dir = PathBuf::from(&lm.mod_dir);
                let all_match = verify_local_dir_matches_files(&target_dir, &m.directory, &files);
                let version_diff = lm.version != m.version;
                (
                    true,
                    Some(lm.version.clone()),
                    Some(lm.mod_dir.clone()),
                    all_match,
                    version_diff || !all_match,
                )
            } else if let Some(root) = runtime_root {
                let fallback_dir = root.join("mods").join(&dir_name);
                if fallback_dir.is_dir() && fallback_dir.join("spindle.mod.json").is_file() {
                    let all_match =
                        verify_local_dir_matches_files(&fallback_dir, &m.directory, &files);
                    (
                        true,
                        None,
                        Some(fallback_dir.to_string_lossy().to_string()),
                        all_match,
                        !all_match,
                    )
                } else {
                    (false, None, None, false, false)
                }
            } else {
                (false, None, None, false, false)
            };

        let title = if m.title.trim().is_empty() {
            dir_name.clone()
        } else {
            m.title
        };

        mods.push(ModMarketItem {
            id: m.id,
            version: m.version,
            title,
            description: m.description,
            directory: m.directory,
            dir_name,
            entry: m.entry,
            dependencies: m.dependencies,
            manifest: m.manifest,
            ui: m.ui,
            file_count: if m.file_count > 0 {
                m.file_count
            } else {
                files.len()
            },
            total_size: if m.total_size > 0 {
                m.total_size
            } else {
                sum_size
            },
            files,
            installed,
            installed_version,
            installed_dir,
            update_available,
            local_files_verified,
        });
    }

    Ok(ModMarketCatalog {
        schema_version: parsed.schema_version,
        generated_at: parsed.generated_at,
        repo_url: derive_repo_url(index_url),
        index_url: index_url.to_string(),
        fetched_at_ms,
        from_cache,
        mods,
    })
}

fn verify_local_dir_matches_files(
    local_dir: &Path,
    mod_directory: &str,
    files: &[ModMarketFileEntry],
) -> bool {
    if files.is_empty() || !local_dir.is_dir() {
        return false;
    }
    for entry in files {
        let Ok(rel) = validate_file_rel_path(&entry.path, mod_directory) else {
            return false;
        };
        let full = local_dir.join(rel);
        let Ok(meta) = fs::metadata(&full) else {
            return false;
        };
        if !meta.is_file() || meta.len() != entry.size {
            return false;
        }
        let Ok((hash, _)) = file_sha256_and_size(&full) else {
            return false;
        };
        if !hash.eq_ignore_ascii_case(&entry.sha256) {
            return false;
        }
    }
    true
}

pub async fn fetch_catalog(
    prefs: &LauncherPrefs,
    force_refresh: bool,
) -> Result<ModMarketCatalog, String> {
    let index_url = resolve_index_url(prefs);
    let (runtime_root, _) = discovery::resolve_runtime_root(prefs);
    let config_root = crate::prefs::runtime_config_dir().ok();
    let local_mods = match (runtime_root.as_deref(), config_root.as_deref()) {
        (Some(rt), Some(cfg)) => config_io::scan_mods(rt, cfg),
        _ => Vec::new(),
    };

    let now = now_ms();
    if !force_refresh {
        if let Some((cached_raw, cached_at)) = read_cached_index(&index_url) {
            if now.saturating_sub(cached_at) < INDEX_CACHE_TTL_MS {
                if let Ok(cat) = build_catalog_from_raw(
                    &cached_raw,
                    &index_url,
                    cached_at,
                    true,
                    runtime_root.as_deref(),
                    &local_mods,
                ) {
                    return Ok(cat);
                }
            }
        }
    }

    let client = build_http_client(25)?;
    match client.get(&index_url).send().await {
        Ok(resp) if resp.status().is_success() => {
            let text = resp
                .text()
                .await
                .map_err(|e| format!("读取模组市场索引响应失败: {e}"))?;
            let cat = build_catalog_from_raw(
                &text,
                &index_url,
                now,
                false,
                runtime_root.as_deref(),
                &local_mods,
            )?;
            write_cached_index(&index_url, &text, now);
            Ok(cat)
        }
        Ok(resp) => {
            let status = resp.status();
            if let Some((cached_raw, cached_at)) = read_cached_index(&index_url) {
                if let Ok(cat) = build_catalog_from_raw(
                    &cached_raw,
                    &index_url,
                    cached_at,
                    true,
                    runtime_root.as_deref(),
                    &local_mods,
                ) {
                    return Ok(cat);
                }
            }
            Err(format!("获取模组市场索引失败：HTTP {status}"))
        }
        Err(err) => {
            if let Some((cached_raw, cached_at)) = read_cached_index(&index_url) {
                if let Ok(cat) = build_catalog_from_raw(
                    &cached_raw,
                    &index_url,
                    cached_at,
                    true,
                    runtime_root.as_deref(),
                    &local_mods,
                ) {
                    return Ok(cat);
                }
            }
            Err(format!("连接模组市场失败（{index_url}）：{err}"))
        }
    }
}

fn emit_progress(app: &AppHandle, event: ModMarketProgressEvent) {
    let _ = app.emit("spindle://mod-market-progress", event);
}

pub async fn install_mod(
    app: &AppHandle,
    prefs: &LauncherPrefs,
    mod_id: &str,
) -> Result<ModMarketInstallResult, String> {
    let running = discovery::find_running_yuanshen();
    if !running.is_empty() {
        return Err("游戏正在运行（请先关闭 YuanShen.exe / GenshinImpact.exe），再安装或更新模组".to_string());
    }
    let (Some(runtime_root), _) = discovery::resolve_runtime_root(prefs) else {
        return Err("未找到 Runtime 根目录，无法安装模组".to_string());
    };

    let mut catalog = fetch_catalog(prefs, false).await?;
    let mut target_opt = catalog
        .mods
        .iter()
        .find(|m| m.id.eq_ignore_ascii_case(mod_id))
        .cloned();
    if target_opt.is_none() {
        catalog = fetch_catalog(prefs, true).await?;
        target_opt = catalog
            .mods
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(mod_id))
            .cloned();
    }
    let item = target_opt.ok_or_else(|| format!("模组市场中未找到模组：{mod_id}"))?;
    let base_url = derive_base_url(&catalog.index_url)?;

    let mods_root = runtime_root.join("mods");
    fs::create_dir_all(&mods_root).map_err(|e| format!("创建 mods 目录失败: {e}"))?;

    let target_dir = mods_root.join(&item.dir_name);
    let stamp = format!("{}-{}", std::process::id(), now_ms());
    let staging_dir = mods_root.join(format!(".staging-{}-{stamp}", item.dir_name));
    if staging_dir.exists() {
        let _ = fs::remove_dir_all(&staging_dir);
    }
    fs::create_dir_all(&staging_dir).map_err(|e| format!("创建临时暂存目录失败: {e}"))?;

    let bytes_total: u64 = item.files.iter().map(|f| f.size).sum();
    let file_count = item.files.len();
    let mut bytes_downloaded: u64 = 0;
    let mut reused_files: usize = 0;
    let client = build_http_client(300)?;

    let download_result: Result<(), String> = async {
        for (idx, file) in item.files.iter().enumerate() {
            let rel = validate_file_rel_path(&file.path, &item.directory)?;
            let staged_path = staging_dir.join(&rel);
            if let Some(parent) = staged_path.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("创建子目录失败: {e}"))?;
            }

            let file_label = rel.to_string_lossy().replace('\\', "/");
            let existing_path = target_dir.join(&rel);
            let can_reuse = if let Ok(meta) = fs::metadata(&existing_path) {
                meta.is_file()
                    && meta.len() == file.size
                    && file_sha256_and_size(&existing_path)
                        .map(|(h, _)| h.eq_ignore_ascii_case(&file.sha256))
                        .unwrap_or(false)
            } else {
                false
            };

            if can_reuse {
                fs::copy(&existing_path, &staged_path)
                    .map_err(|e| format!("复用本地文件失败 {file_label}: {e}"))?;
                reused_files += 1;
                bytes_downloaded = bytes_downloaded.saturating_add(file.size);
                emit_progress(
                    app,
                    ModMarketProgressEvent {
                        mod_id: item.id.clone(),
                        phase: "verifying".to_string(),
                        file_index: idx + 1,
                        file_count,
                        current_file: file_label,
                        bytes_downloaded,
                        bytes_total,
                        message: format!("已复用校验一致的文件 ({}/{file_count})", idx + 1),
                    },
                );
                continue;
            }

            let url = format!("{base_url}{}", encode_url_path(&file.path));
            emit_progress(
                app,
                ModMarketProgressEvent {
                    mod_id: item.id.clone(),
                    phase: "downloading".to_string(),
                    file_index: idx + 1,
                    file_count,
                    current_file: file_label.clone(),
                    bytes_downloaded,
                    bytes_total,
                    message: format!("正在下载 {file_label} ({}/{file_count})", idx + 1),
                },
            );

            let resp = client
                .get(&url)
                .send()
                .await
                .map_err(|e| format!("下载 {file_label} 失败: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("下载 {file_label} 失败：HTTP {}", resp.status()));
            }

            let mut out =
                File::create(&staged_path).map_err(|e| format!("创建文件 {file_label} 失败: {e}"))?;
            let mut hasher = Sha256::new();
            let mut written_this_file = 0u64;
            let mut stream = resp.bytes_stream();
            let mut last_emit = Instant::now();

            while let Some(chunk_res) = stream.next().await {
                let chunk = chunk_res.map_err(|e| format!("读取下载流 {file_label} 失败: {e}"))?;
                out.write_all(&chunk)
                    .map_err(|e| format!("写入 {file_label} 失败: {e}"))?;
                hasher.update(&chunk);
                let len = chunk.len() as u64;
                written_this_file = written_this_file.saturating_add(len);
                bytes_downloaded = bytes_downloaded.saturating_add(len);

                if last_emit.elapsed() >= Duration::from_millis(120) {
                    last_emit = Instant::now();
                    emit_progress(
                        app,
                        ModMarketProgressEvent {
                            mod_id: item.id.clone(),
                            phase: "downloading".to_string(),
                            file_index: idx + 1,
                            file_count,
                            current_file: file_label.clone(),
                            bytes_downloaded,
                            bytes_total,
                            message: format!("正在下载 {file_label} ({}/{file_count})", idx + 1),
                        },
                    );
                }
            }
            out.flush()
                .map_err(|e| format!("刷新文件 {file_label} 失败: {e}"))?;

            if written_this_file != file.size {
                return Err(format!(
                    "{file_label} 大小不匹配：期望 {} B，实际 {} B",
                    file.size, written_this_file
                ));
            }
            let actual_hash = hex::encode(hasher.finalize());
            if !actual_hash.eq_ignore_ascii_case(&file.sha256) {
                return Err(format!(
                    "{file_label} SHA-256 校验失败：期望 {}，实际 {}",
                    file.sha256, actual_hash
                ));
            }
        }
        Ok(())
    }
    .await;

    if let Err(err) = download_result {
        let _ = fs::remove_dir_all(&staging_dir);
        emit_progress(
            app,
            ModMarketProgressEvent {
                mod_id: item.id.clone(),
                phase: "error".to_string(),
                file_index: 0,
                file_count,
                current_file: String::new(),
                bytes_downloaded,
                bytes_total,
                message: err.clone(),
            },
        );
        return Err(err);
    }

    emit_progress(
        app,
        ModMarketProgressEvent {
            mod_id: item.id.clone(),
            phase: "installing".to_string(),
            file_index: file_count,
            file_count,
            current_file: item.dir_name.clone(),
            bytes_downloaded: bytes_total,
            bytes_total,
            message: format!("正在安装 {}…", item.title),
        },
    );

    if let Err(err) =
        swap_staging_into_target(&staging_dir, &target_dir, &mods_root, &item.dir_name, &stamp)
    {
        let _ = fs::remove_dir_all(&staging_dir);
        emit_progress(
            app,
            ModMarketProgressEvent {
                mod_id: item.id.clone(),
                phase: "error".to_string(),
                file_index: file_count,
                file_count,
                current_file: String::new(),
                bytes_downloaded: bytes_total,
                bytes_total,
                message: err.clone(),
            },
        );
        return Err(err);
    }

    emit_progress(
        app,
        ModMarketProgressEvent {
            mod_id: item.id.clone(),
            phase: "done".to_string(),
            file_index: file_count,
            file_count,
            current_file: item.dir_name.clone(),
            bytes_downloaded: bytes_total,
            bytes_total,
            message: format!("已安装 {} v{}", item.title, item.version),
        },
    );

    let workspace = crate::build_snapshot(prefs.clone());
    Ok(ModMarketInstallResult {
        mod_id: item.id,
        dir_name: item.dir_name,
        version: item.version,
        installed_files: file_count,
        reused_files,
        total_bytes: bytes_total,
        workspace,
    })
}

fn swap_staging_into_target(
    staging_dir: &Path,
    target_dir: &Path,
    mods_root: &Path,
    dir_name: &str,
    stamp: &str,
) -> Result<(), String> {
    let backup_dir = mods_root.join(format!(".backup-{dir_name}-{stamp}"));
    let had_existing = target_dir.exists();
    if had_existing {
        fs::rename(target_dir, &backup_dir)
            .map_err(|e| format!("备份旧模组目录失败（可能被其他进程占用）: {e}"))?;
    }
    if let Err(e) = fs::rename(staging_dir, target_dir) {
        if had_existing {
            let _ = fs::rename(&backup_dir, target_dir);
        }
        return Err(format!("替换模组目录失败: {e}"));
    }
    if had_existing {
        let _ = fs::remove_dir_all(&backup_dir);
    }
    Ok(())
}

pub fn uninstall_mod(prefs: &LauncherPrefs, mod_id: &str) -> Result<WorkspaceSnapshot, String> {
    let running = discovery::find_running_yuanshen();
    if !running.is_empty() {
        return Err("游戏正在运行（请先关闭 YuanShen.exe / GenshinImpact.exe），再卸载模组".to_string());
    }
    let (Some(runtime_root), _) = discovery::resolve_runtime_root(prefs) else {
        return Err("未找到 Runtime 根目录".to_string());
    };
    let config_root = crate::prefs::runtime_config_dir()?;
    let local_mods = config_io::scan_mods(&runtime_root, &config_root);
    let target = local_mods
        .into_iter()
        .find(|m| m.id.eq_ignore_ascii_case(mod_id))
        .ok_or_else(|| format!("未找到已安装的模组：{mod_id}"))?;

    let mods_root = runtime_root
        .join("mods")
        .canonicalize()
        .map_err(|e| format!("解析 mods 目录失败: {e}"))?;
    let mod_dir = PathBuf::from(&target.mod_dir)
        .canonicalize()
        .map_err(|e| format!("解析模组目录失败: {e}"))?;
    if mod_dir.parent() != Some(mods_root.as_path()) {
        return Err("目标模组目录不在 Runtime mods 目录内，已拒绝删除".to_string());
    }

    fs::remove_dir_all(&mod_dir).map_err(|e| format!("卸载模组失败: {e}"))?;
    Ok(crate::build_snapshot(prefs.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("{prefix}_{}", now_ms()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn validates_paths_and_urls() {
        assert_eq!(
            derive_base_url(DEFAULT_INDEX_URL).unwrap(),
            "https://raw.githubusercontent.com/Spindle-Genshin/Spindle-Mods/master/"
        );
        assert_eq!(derive_repo_url(DEFAULT_INDEX_URL), DEFAULT_REPO_URL);
        assert_eq!(
            extract_safe_dir_name("mods/fps_unlock").unwrap(),
            "fps_unlock"
        );
        assert!(extract_safe_dir_name("mods/../evil").is_err());
        assert!(extract_safe_dir_name("other/fps_unlock").is_err());
        assert!(extract_safe_dir_name("mods/a/b").is_err());

        let rel =
            validate_file_rel_path("mods/fsr_bridge/AMD/ffx.dll", "mods/fsr_bridge").unwrap();
        assert_eq!(rel, PathBuf::from("AMD").join("ffx.dll"));
        assert!(validate_file_rel_path("mods/fsr_bridge/../other.dll", "mods/fsr_bridge").is_err());
        assert!(validate_file_rel_path("mods/other/file.dll", "mods/fsr_bridge").is_err());
    }

    #[test]
    fn parses_index_and_detects_installed_vs_update() {
        let root = make_temp_dir("spindle_market_parse");
        let mod_dir = root.join("mods").join("demo");
        fs::create_dir_all(&mod_dir).unwrap();
        let dll_bytes = b"demo-dll-v1";
        let manifest_bytes = br#"{"schemaVersion":1,"id":"spindle.demo","version":"0.1.0","entry":"demo.dll","dependencies":{"spindle":">=0.1.0"}}"#;
        fs::write(mod_dir.join("demo.dll"), dll_bytes).unwrap();
        fs::write(mod_dir.join("spindle.mod.json"), manifest_bytes).unwrap();

        let dll_hash = hex::encode(Sha256::digest(dll_bytes));
        let manifest_hash = hex::encode(Sha256::digest(manifest_bytes));

        let index_json = format!(
            r#"{{
  "schemaVersion": 1,
  "generatedAt": "2027-01-01T00:00:00Z",
  "mods": [
    {{
      "id": "spindle.demo",
      "version": "0.1.0",
      "title": "Demo Mod",
      "description": "Test",
      "directory": "mods/demo",
      "entry": "demo.dll",
      "dependencies": {{"spindle": ">=0.1.0"}},
      "manifest": "mods/demo/spindle.mod.json",
      "ui": null,
      "fileCount": 2,
      "totalSize": {},
      "files": [
        {{"path": "mods/demo/demo.dll", "size": {}, "sha256": "{dll_hash}"}},
        {{"path": "mods/demo/spindle.mod.json", "size": {}, "sha256": "{manifest_hash}"}}
      ]
    }}
  ]
}}"#,
            dll_bytes.len() + manifest_bytes.len(),
            dll_bytes.len(),
            manifest_bytes.len()
        );

        let local_mods = config_io::scan_mods(&root, &root.join("config"));
        let cat = build_catalog_from_raw(
            &index_json,
            DEFAULT_INDEX_URL,
            1234,
            false,
            Some(&root),
            &local_mods,
        )
        .unwrap();
        assert_eq!(cat.mods.len(), 1);
        assert!(cat.mods[0].installed);
        assert!(cat.mods[0].local_files_verified);
        assert!(!cat.mods[0].update_available);

        fs::write(mod_dir.join("demo.dll"), b"stale-bytes").unwrap();
        let cat2 = build_catalog_from_raw(
            &index_json,
            DEFAULT_INDEX_URL,
            1234,
            false,
            Some(&root),
            &local_mods,
        )
        .unwrap();
        assert!(cat2.mods[0].installed);
        assert!(!cat2.mods[0].local_files_verified);
        assert!(cat2.mods[0].update_available);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn atomic_swap_replaces_existing_mod_directory() {
        let root = make_temp_dir("spindle_market_swap");
        let mods_root = root.join("mods");
        let target = mods_root.join("demo");
        let staging = mods_root.join(".staging-demo-1");
        fs::create_dir_all(&target).unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::write(target.join("old.txt"), b"old").unwrap();
        fs::write(staging.join("new.txt"), b"new").unwrap();

        swap_staging_into_target(&staging, &target, &mods_root, "demo", "1").unwrap();
        assert!(!target.join("old.txt").exists());
        assert_eq!(fs::read_to_string(target.join("new.txt")).unwrap(), "new");
        assert!(!staging.exists());

        let _ = fs::remove_dir_all(&root);
    }
}
