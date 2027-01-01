use crate::config::render_target_config;
use crate::detect::inspect_server;
use crate::model::{now_ms, ServerProgress, SwitchOptions, SwitchResult};
use crate::net::{HttpClient, SdkPackage};
use crate::plan::{join_checked, safe_relative_path, ChunkPlan, FilePlan};
use crate::scheme::ServerScheme;
use crate::sdk::{extract_sdk_zip, target_sdk_rel_paths, validate_sdk_tree};
use crate::transaction::{self, Transaction};
use crate::workflow::prepare_switch;
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const CHUNK_HTTP_LIMIT: u64 = 256 * 1024 * 1024;
const CHUNK_DECOMPRESSED_LIMIT: u64 = 512 * 1024 * 1024;
const DOWNLOAD_THREADS: usize = 16;

fn chunk_cache_path(cache_dir: &Path, cache_key: &str) -> PathBuf {
    cache_dir.join("chunks").join(cache_key)
}

fn file_md5(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("打开文件校验失败：{e}"))?;
    let mut ctx = md5::Context::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("读取文件校验失败：{e}"))?;
        if n == 0 {
            break;
        }
        ctx.consume(&buf[..n]);
    }
    Ok(format!("{:x}", ctx.compute()))
}

fn cached_chunk_valid(path: &Path, job: &crate::plan::ChunkJob) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    if job.uncompressed_size > 0 && meta.len() != job.uncompressed_size {
        return false;
    }
    if job.md5.is_empty() {
        return true;
    }
    file_md5(path).is_ok_and(|actual| actual.eq_ignore_ascii_case(&job.md5))
}

fn download_chunk_to_cache(
    client: &HttpClient,
    job: &crate::plan::ChunkJob,
    cache_dir: &Path,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let dest = chunk_cache_path(cache_dir, &job.cache_key);
    if cached_chunk_valid(&dest, job) {
        return Ok(());
    }
    let raw = client.get_bytes(&job.url, CHUNK_HTTP_LIMIT, Some(cancel))?;
    let payload = if job.compressed {
        let decoder = zstd::stream::read::Decoder::new(Cursor::new(&raw))
            .map_err(|e| format!("Zstd 解码器初始化失败：{e}"))?;
        let mut limited = decoder.take(CHUNK_DECOMPRESSED_LIMIT + 1);
        let mut out = Vec::new();
        limited
            .read_to_end(&mut out)
            .map_err(|e| format!("Zstd 解压分块失败：{e}"))?;
        if out.len() as u64 > CHUNK_DECOMPRESSED_LIMIT {
            return Err("分块解压后超过大小上限".to_string());
        }
        out
    } else {
        raw
    };
    if job.uncompressed_size > 0 && payload.len() as u64 != job.uncompressed_size {
        return Err(format!(
            "分块解压长度不符：期望 {}，实际 {}",
            job.uncompressed_size,
            payload.len()
        ));
    }
    if !job.md5.is_empty() {
        let actual = format!("{:x}", md5::compute(&payload));
        if !actual.eq_ignore_ascii_case(&job.md5) {
            return Err(format!("分块 MD5 不符：期望 {}，实际 {actual}", job.md5));
        }
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建分块缓存目录失败：{e}"))?;
    }
    let tmp = dest.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, &payload).map_err(|e| format!("写入分块缓存失败：{e}"))?;
    if dest.exists() {
        let _ = fs::remove_file(&dest);
    }
    fs::rename(&tmp, &dest).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("保存分块缓存失败：{e}")
    })
}

fn download_chunks<F>(
    client: &HttpClient,
    jobs: Vec<crate::plan::ChunkJob>,
    cache_dir: &Path,
    cancel: &AtomicBool,
    progress: &F,
) -> Result<u64, String>
where
    F: Fn(ServerProgress) + Send + Sync,
{
    let mut pending = Vec::new();
    for job in jobs {
        if !cached_chunk_valid(&chunk_cache_path(cache_dir, &job.cache_key), &job) {
            pending.push(job);
        }
    }
    if pending.is_empty() {
        return Ok(0);
    }
    let total_bytes: u64 = pending.iter().map(|j| j.compressed_size).sum();
    let total_units = pending.len();
    let downloaded = Arc::new(AtomicU64::new(0));
    let completed = Arc::new(AtomicUsize::new(0));
    let aborted = Arc::new(AtomicBool::new(false));
    let first_error = Arc::new(Mutex::new(None::<String>));
    let current_item = Arc::new(Mutex::new(String::new()));
    let last_emit = Arc::new(Mutex::new(Instant::now() - Duration::from_secs(1)));
    let queue = Arc::new(Mutex::new(VecDeque::from(pending)));

    let emit_progress = |force: bool, phase: &str, message: &str| {
        let now = Instant::now();
        let should_emit = {
            if let Ok(mut last) = last_emit.lock() {
                if force || now.duration_since(*last) >= Duration::from_millis(120) {
                    *last = now;
                    true
                } else {
                    false
                }
            } else {
                false
            }
        };
        if !should_emit {
            return;
        }
        let got = downloaded.load(Ordering::Relaxed);
        let percent = if total_bytes > 0 {
            (got as f64 / total_bytes as f64 * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };
        let event = ServerProgress {
            phase: phase.to_string(),
            message: message.to_string(),
            current_item: current_item.lock().map(|g| g.clone()).unwrap_or_default(),
            downloaded_bytes: got,
            total_download_bytes: total_bytes,
            completed_units: completed.load(Ordering::Relaxed),
            total_units,
            percent,
            timestamp_ms: now_ms(),
        };
        progress(event);
    };

    emit_progress(true, "downloading", "正在下载资源分块…");
    let worker_count = pending_len(&queue).min(DOWNLOAD_THREADS).max(1);
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for _ in 0..worker_count {
            let client = client.clone();
            let cache_dir = cache_dir.to_path_buf();
            let queue = Arc::clone(&queue);
            let abort = Arc::clone(&aborted);
            let first_error = Arc::clone(&first_error);
            let downloaded = Arc::clone(&downloaded);
            let completed = Arc::clone(&completed);
            let current_item = Arc::clone(&current_item);
            handles.push(scope.spawn(move || loop {
                if abort.load(Ordering::Relaxed) || cancel.load(Ordering::Relaxed) {
                    break;
                }
                let job = {
                    let mut guard = match queue.lock() {
                        Ok(g) => g,
                        Err(_) => {
                            if let Ok(mut slot) = first_error.lock() {
                                if slot.is_none() {
                                    *slot = Some("分块队列锁已损坏".to_string());
                                }
                            }
                            abort.store(true, Ordering::SeqCst);
                            break;
                        }
                    };
                    guard.pop_front()
                };
                let Some(job) = job else {
                    break;
                };
                if let Ok(mut cur) = current_item.lock() {
                    *cur = job.chunk_id.clone();
                }
                let mut last_err = String::new();
                let mut ok = false;
                for attempt in 1..=4 {
                    if abort.load(Ordering::Relaxed) || cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    match download_chunk_to_cache(&client, &job, &cache_dir, cancel) {
                        Ok(()) => {
                            ok = true;
                            break;
                        }
                        Err(e) => {
                            last_err = e;
                            if attempt < 4 {
                                thread::sleep(Duration::from_millis(250 * attempt as u64));
                            }
                        }
                    }
                }
                if ok {
                    downloaded.fetch_add(job.compressed_size, Ordering::Relaxed);
                    completed.fetch_add(1, Ordering::Relaxed);
                } else if !cancel.load(Ordering::Relaxed) {
                    if let Ok(mut slot) = first_error.lock() {
                        if slot.is_none() {
                            *slot = Some(format!("分块 {} 下载失败：{}", job.chunk_id, last_err));
                        }
                    }
                    abort.store(true, Ordering::SeqCst);
                    break;
                }
            }));
        }
        while handles.iter().any(|h| !h.is_finished()) {
            thread::sleep(Duration::from_millis(150));
            emit_progress(false, "downloading", "正在下载资源分块…");
        }
        for handle in handles {
            let _ = handle.join();
        }
    });

    let got = downloaded.load(Ordering::Relaxed);
    let forced = ServerProgress {
        phase: "downloading".to_string(),
        message: "资源分块下载完成".to_string(),
        current_item: String::new(),
        downloaded_bytes: got,
        total_download_bytes: total_bytes,
        completed_units: total_units,
        total_units,
        percent: 100.0,
        timestamp_ms: now_ms(),
    };
    progress(forced);

    if cancel.load(Ordering::Relaxed) {
        return Err("已取消切换".to_string());
    }
    if let Some(err) = first_error.lock().ok().and_then(|g| g.clone()) {
        return Err(err);
    }
    if aborted.load(Ordering::Relaxed) {
        return Err("分块下载被中止".to_string());
    }
    Ok(got)
}

fn pending_len(queue: &Arc<Mutex<VecDeque<crate::plan::ChunkJob>>>) -> usize {
    queue.lock().map(|g| g.len()).unwrap_or(0)
}

fn acquire_sdk_zip<F>(
    client: &HttpClient,
    pkg: &SdkPackage,
    cache_dir: &Path,
    cancel: &AtomicBool,
    progress: &F,
) -> Result<(PathBuf, u64), String>
where
    F: Fn(ServerProgress),
{
    let dir = cache_dir.join("sdk");
    fs::create_dir_all(&dir).map_err(|e| format!("创建渠道包缓存目录失败：{e}"))?;
    let dest = dir.join(format!("{}.zip", pkg.md5));
    if dest.is_file() {
        let meta_ok = fs::metadata(&dest)
            .map(|m| m.len() == pkg.size)
            .unwrap_or(false);
        if meta_ok && file_md5(&dest).is_ok_and(|h| h.eq_ignore_ascii_case(&pkg.md5)) {
            return Ok((dest, 0));
        }
        let _ = fs::remove_file(&dest);
    }
    let mut got = 0u64;
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    client.download_file(&pkg.url, &dest, 256 * 1024 * 1024, Some(cancel), |n| {
        got += n;
        let now = Instant::now();
        if now.duration_since(last_emit) >= Duration::from_millis(120) {
            last_emit = now;
            progress(ServerProgress {
                phase: "downloading_sdk".to_string(),
                message: "正在下载 B 服渠道包…".to_string(),
                current_item: "channel_sdk.zip".to_string(),
                downloaded_bytes: got.min(pkg.size),
                total_download_bytes: pkg.size,
                completed_units: 0,
                total_units: 1,
                percent: (got.min(pkg.size) as f64 / pkg.size.max(1) as f64 * 100.0)
                    .clamp(0.0, 100.0),
                timestamp_ms: now_ms(),
            });
        }
    })?;
    let meta = fs::metadata(&dest).map_err(|e| format!("渠道包下载后不可读：{e}"))?;
    if meta.len() != pkg.size {
        return Err(format!(
            "渠道包大小不符：期望 {}，实际 {}",
            pkg.size,
            meta.len()
        ));
    }
    let actual = file_md5(&dest)?;
    if !actual.eq_ignore_ascii_case(&pkg.md5) {
        let _ = fs::remove_file(&dest);
        return Err(format!(
            "渠道包 MD5 校验失败：期望 {}，实际 {actual}",
            pkg.md5
        ));
    }
    progress(ServerProgress {
        phase: "downloading_sdk".to_string(),
        message: "B 服渠道包下载完成".to_string(),
        current_item: String::new(),
        downloaded_bytes: pkg.size,
        total_download_bytes: pkg.size,
        completed_units: 1,
        total_units: 1,
        percent: 100.0,
        timestamp_ms: now_ms(),
    });
    Ok((dest, pkg.size))
}

fn stage_file(
    plan: &FilePlan,
    game_dir: &Path,
    work_dir: &Path,
    cache_dir: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    let rel = safe_relative_path(&plan.target_rel)?;
    let stage_path = work_dir.join("stage").join(&rel);
    if let Some(parent) = stage_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建暂存子目录失败：{e}"))?;
    }
    let mut steps: Vec<(u64, &ChunkPlan)> =
        plan.chunks.iter().map(|c| (chunk_offset(c), c)).collect();
    steps.sort_by_key(|(offset, _)| *offset);
    let mut out = OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&stage_path)
        .map_err(|e| format!("创建暂存文件 {} 失败：{e}", plan.target_rel))?;
    out.set_len(plan.target_size)
        .map_err(|e| format!("预分配暂存文件 {} 失败：{e}", plan.target_rel))?;
    let mut source_files: HashMap<String, File> = HashMap::new();
    let mut buf = Vec::new();
    for (target_offset, chunk) in steps {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消切换".to_string());
        }
        buf.clear();
        match chunk {
            ChunkPlan::Reuse {
                source_rel,
                source_offset,
                size,
                md5,
                ..
            } => {
                let source_path = join_checked(game_dir, source_rel)?;
                if !source_files.contains_key(source_rel) {
                    let file = File::open(&source_path)
                        .map_err(|e| format!("打开源文件 {} 失败：{e}", source_path.display()))?;
                    source_files.insert(source_rel.clone(), file);
                }
                let file = source_files.get_mut(source_rel).unwrap();
                file.seek(SeekFrom::Start(*source_offset))
                    .map_err(|e| format!("定位源文件分块失败：{e}"))?;
                buf.resize(*size as usize, 0);
                file.read_exact(&mut buf)
                    .map_err(|e| format!("读取源文件分块 {} 失败：{e}", source_rel))?;
                if !md5.is_empty() {
                    let actual = format!("{:x}", md5::compute(&buf));
                    if !actual.eq_ignore_ascii_case(md5) {
                        return Err(format!(
                            "源文件分块校验失败：{}（请用官方启动器校验客户端）",
                            source_rel
                        ));
                    }
                }
            }
            ChunkPlan::Cached {
                cache_key,
                size,
                md5,
                ..
            } => {
                let cache_path = chunk_cache_path(cache_dir, cache_key);
                let bytes = fs::read(&cache_path)
                    .map_err(|e| format!("读取分块缓存 {} 失败：{e}", cache_path.display()))?;
                if bytes.len() as u64 != *size {
                    return Err("分块缓存长度不符，请重试或清理缓存".to_string());
                }
                if !md5.is_empty() {
                    let actual = format!("{:x}", md5::compute(&bytes));
                    if !actual.eq_ignore_ascii_case(md5) {
                        return Err("分块缓存 MD5 不符，请重试或清理缓存".to_string());
                    }
                }
                buf = bytes;
            }
        }
        out.seek(SeekFrom::Start(target_offset))
            .map_err(|e| format!("定位暂存文件 {} 失败：{e}", plan.target_rel))?;
        out.write_all(&buf)
            .map_err(|e| format!("写入暂存文件 {} 失败：{e}", plan.target_rel))?;
    }
    out.set_len(plan.target_size)
        .map_err(|e| format!("调整暂存文件大小失败：{e}"))?;
    out.flush().map_err(|e| format!("刷新暂存文件失败：{e}"))?;
    drop(out);
    let meta = fs::metadata(&stage_path).map_err(|e| format!("读取暂存文件信息失败：{e}"))?;
    if meta.len() != plan.target_size {
        return Err(format!(
            "暂存文件大小不符：{}（期望 {}，实际 {}）",
            plan.target_rel,
            plan.target_size,
            meta.len()
        ));
    }
    if !plan.target_md5.is_empty() {
        let actual = file_md5(&stage_path)?;
        if !actual.eq_ignore_ascii_case(&plan.target_md5) {
            return Err(format!(
                "完整文件 MD5 校验失败：{}（期望 {}，实际 {actual}）",
                plan.target_rel, plan.target_md5
            ));
        }
    }
    Ok(stage_path)
}

fn chunk_offset(c: &ChunkPlan) -> u64 {
    match c {
        ChunkPlan::Reuse { offset, .. } | ChunkPlan::Cached { offset, .. } => *offset,
    }
}

fn sdk_entry_for_source(path: &str, source_data_dir: &str) -> String {
    let normalized = path.replace('\\', "/");
    let lower = normalized.to_ascii_lowercase();
    for prefix in ["yuanshen_data/", "genshinimpact_data/"] {
        if lower.starts_with(prefix) {
            return format!("{}/{}", source_data_dir, &normalized[prefix.len()..]);
        }
    }
    normalized
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if !dir.is_dir() {
        return Ok(());
    }
    let entries = fs::read_dir(dir).map_err(|e| format!("读取目录 {} 失败：{e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("读取目录项失败：{e}"))?;
        let path = entry.path();
        if path.is_dir() {
            collect_files_recursive(&path, out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn install_old_sdk_cleanup(
    tx: &mut Transaction,
    game_dir: &Path,
    prepared: &crate::workflow::PreparedSwitch,
) -> Result<(), String> {
    let source_data = prepared.source_scheme.data_dir();
    if let Some(entries) = &prepared.old_sdk_manifest {
        for entry in entries {
            let rel = sdk_entry_for_source(&entry.path, source_data);
            let target = join_checked(game_dir, &rel)?;
            tx.remove_file(&target)?;
        }
    }
    let legacy = [
        "sdk_pkg_version".to_string(),
        format!("{source_data}/Plugins/PCGameSDK.dll"),
        format!("{source_data}/Plugins/EOSSDK-Win64-Shipping.dll"),
        format!("{source_data}/Plugins/PluginEOSSDK.dll"),
    ];
    for rel in legacy {
        let target = join_checked(game_dir, &rel)?;
        tx.remove_file(&target)?;
    }
    for data_dir in ["YuanShen_Data", "GenshinImpact_Data"] {
        let sdk_dir = game_dir.join(data_dir).join("Plugins").join("BLPlatform64");
        let mut leftovers = Vec::new();
        collect_files_recursive(&sdk_dir, &mut leftovers)?;
        for path in leftovers {
            tx.remove_file(&path)?;
        }
    }
    Ok(())
}

fn cleanup_deprecated(
    tx: &mut Transaction,
    game_dir: &Path,
    deprecated: &[String],
    preserve: &std::collections::HashSet<String>,
) -> Result<(), String> {
    for raw in deprecated {
        let normalized = raw.replace('\\', "/");
        let lower = normalized.to_ascii_lowercase();
        if lower == "config.ini"
            || lower == "sdk_pkg_version"
            || lower.ends_with("/yuanshen.exe")
            || lower == "yuanshen.exe"
            || lower.ends_with("/genshinimpact.exe")
            || lower == "genshinimpact.exe"
        {
            continue;
        }
        if preserve.contains(&lower) {
            continue;
        }
        let rel = safe_relative_path(&normalized)?;
        let target = game_dir.join(rel);
        if target.is_file() {
            tx.remove_file(&target)?;
        }
    }
    Ok(())
}

pub fn switch_server<F>(
    game_dir: &Path,
    target: ServerScheme,
    opts: &SwitchOptions,
    cancel: &AtomicBool,
    progress: F,
) -> Result<SwitchResult, String>
where
    F: Fn(ServerProgress) + Send + Sync,
{
    let started = Instant::now();
    let game_dir = game_dir.to_path_buf();
    let prepared = prepare_switch(&game_dir, target, opts, cancel, &progress)?;
    if !prepared.preview.blockers.is_empty() {
        return Err(prepared.preview.blockers.join("；"));
    }
    let from = prepared.source_scheme.id().to_string();
    let cache_dir = opts.resolved_cache_dir()?;
    let work_dir = transaction::prepare_work_dir(&game_dir)?;
    let cleanup_work = |work: &Path| {
        let _ = fs::remove_dir_all(work);
    };
    let mut downloaded_bytes = 0u64;

    let stage_result: Result<(), String> = (|| {
        // 1. Download chunks.
        if let Some(plan) = &prepared.branch_plan {
            let jobs: Vec<_> = plan.chunk_jobs.values().cloned().collect();
            let got = download_chunks(&HttpClient::new()?, jobs, &cache_dir, cancel, &progress)?;
            downloaded_bytes += got;
            if cancel.load(Ordering::Relaxed) {
                return Err("已取消切换".to_string());
            }
            // 2. Assemble staged files.
            let total_files = plan.files.len();
            for (idx, file) in plan.files.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    return Err("已取消切换".to_string());
                }
                progress(ServerProgress {
                    phase: "staging".to_string(),
                    message: format!("正在重建文件 {}/{}", idx + 1, total_files),
                    current_item: file.target_rel.clone(),
                    downloaded_bytes: 0,
                    total_download_bytes: 0,
                    completed_units: idx,
                    total_units: total_files,
                    percent: if total_files > 0 {
                        idx as f64 / total_files as f64 * 100.0
                    } else {
                        0.0
                    },
                    timestamp_ms: now_ms(),
                });
                stage_file(file, &game_dir, &work_dir, &cache_dir, cancel)?;
            }
            progress(ServerProgress {
                phase: "staging".to_string(),
                message: "差量文件重建完成".to_string(),
                current_item: String::new(),
                downloaded_bytes: 0,
                total_download_bytes: 0,
                completed_units: total_files,
                total_units: total_files,
                percent: 100.0,
                timestamp_ms: now_ms(),
            });
        }
        // 3. SDK ZIP and extraction.
        if prepared.sdk_action == "install" {
            let pkg = prepared
                .sdk_package
                .as_ref()
                .ok_or_else(|| "缺少 B 服渠道包元数据".to_string())?;
            let client = HttpClient::new()?;
            let (zip_path, got) = acquire_sdk_zip(&client, pkg, &cache_dir, cancel, &progress)?;
            downloaded_bytes += got;
            progress(ServerProgress {
                phase: "extracting_sdk".to_string(),
                message: "正在校验并解压 B 服渠道包…".to_string(),
                current_item: "channel_sdk.zip".to_string(),
                downloaded_bytes: 0,
                total_download_bytes: 0,
                completed_units: 0,
                total_units: 1,
                percent: 0.0,
                timestamp_ms: now_ms(),
            });
            let sdk_stage = work_dir.join("sdk");
            if sdk_stage.exists() {
                fs::remove_dir_all(&sdk_stage).map_err(|e| format!("清理渠道暂存目录失败：{e}"))?;
            }
            let entries = extract_sdk_zip(&zip_path, &sdk_stage)?;
            if entries.is_empty() {
                return Err("渠道包清单为空".to_string());
            }
            for entry in &entries {
                let rel = safe_relative_path(&entry.path)?;
                if !sdk_stage.join(&rel).is_file() {
                    return Err(format!("渠道包解压后缺少 {}", entry.path));
                }
            }
        }
        // 4. Target config.
        if prepared.config_needs_write || !game_dir.join("config.ini").is_file() {
            let sdk_version = prepared.sdk_package.as_ref().map(|p| p.version.as_str());
            let bytes = render_target_config(&game_dir, target, &prepared.target_tag, sdk_version)?;
            fs::write(work_dir.join("config.ini"), &bytes)
                .map_err(|e| format!("写入暂存 config.ini 失败：{e}"))?;
        }
        Ok(())
    })();

    if let Err(err) = stage_result {
        cleanup_work(&work_dir);
        return Err(err);
    }

    // 5. Apply with transaction.
    progress(ServerProgress {
        phase: "applying".to_string(),
        message: "正在应用切换事务…".to_string(),
        current_item: String::new(),
        downloaded_bytes: 0,
        total_download_bytes: 0,
        completed_units: 0,
        total_units: 1,
        percent: 0.0,
        timestamp_ms: now_ms(),
    });
    let mut tx = match Transaction::open(&game_dir, work_dir.clone()) {
        Ok(tx) => tx,
        Err(e) => {
            cleanup_work(&work_dir);
            return Err(e);
        }
    };

    let apply_result: Result<(), String> = (|| {
        // Remove old channel SDK before directory conversion so paths still point at old data dir.
        if prepared.sdk_action != "keep" {
            install_old_sdk_cleanup(&mut tx, &game_dir, &prepared)?;
        }

        if let Some(plan) = &prepared.branch_plan {
            let source_data = game_dir.join(prepared.source_scheme.data_dir());
            let target_data = game_dir.join(target.data_dir());
            if source_data != target_data {
                tx.rename_dir(&source_data, &target_data)?;
            }
            for removed in &plan.removed {
                let target_path = join_checked(&game_dir, &removed.target_rel)?;
                tx.remove_file(&target_path)?;
            }
            for file in &plan.files {
                let rel = safe_relative_path(&file.target_rel)?;
                let staged = work_dir.join("stage").join(&rel);
                let target_path = game_dir.join(&rel);
                tx.install_file(&staged, &target_path)?;
            }
        }

        let mut sdk_preserve = std::collections::HashSet::new();
        if prepared.sdk_action == "install" {
            let sdk_stage = work_dir.join("sdk");
            let manifest_bytes = fs::read(sdk_stage.join("sdk_pkg_version"))
                .map_err(|e| format!("读取渠道清单失败：{e}"))?;
            let entries = crate::sdk::parse_sdk_manifest(&manifest_bytes)?;
            validate_sdk_tree(&sdk_stage, &entries)?;
            sdk_preserve = target_sdk_rel_paths(&entries);
            for entry in &entries {
                let rel = safe_relative_path(&entry.path)?;
                let staged = sdk_stage.join(&rel);
                let target_path = game_dir.join(&rel);
                tx.install_file(&staged, &target_path)?;
            }
            tx.install_file(
                &sdk_stage.join("sdk_pkg_version"),
                &game_dir.join("sdk_pkg_version"),
            )?;
            sdk_preserve.insert("sdk_pkg_version".to_string());
        }

        cleanup_deprecated(&mut tx, &game_dir, &prepared.deprecated, &sdk_preserve)?;

        if prepared.config_needs_write || !game_dir.join("config.ini").is_file() {
            tx.install_file(&work_dir.join("config.ini"), &game_dir.join("config.ini"))?;
        }
        Ok(())
    })();

    if let Err(err) = apply_result {
        let rollback = tx.rollback();
        return match rollback {
            Ok(()) => Err(err),
            Err(rb) => Err(format!("{err}；回滚异常：{rb}")),
        };
    }
    if let Err(err) = tx.commit() {
        // Commit only removes the work directory; the journal has already been cleared.
        cleanup_work(&work_dir);
        return Err(format!("切换已完成，但清理暂存目录失败：{err}"));
    }

    let state = inspect_server(&game_dir);
    progress(ServerProgress {
        phase: "done".to_string(),
        message: "服务器切换完成".to_string(),
        current_item: String::new(),
        downloaded_bytes,
        total_download_bytes: downloaded_bytes,
        completed_units: 1,
        total_units: 1,
        percent: 100.0,
        timestamp_ms: now_ms(),
    });
    Ok(SwitchResult {
        state,
        from,
        to: target.id().to_string(),
        branch_converted: prepared.branch_converted,
        sdk_action: prepared.sdk_action.clone(),
        downloaded_bytes,
        duration_ms: started.elapsed().as_millis() as u64,
        warnings: prepared.preview.warnings.clone(),
    })
}
