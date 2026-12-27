pub mod manifest;

use crate::models::{
    DownloadProgressEvent, DownloadRequest, SophonBuildInfo, SophonManifestSummary,
};
use futures_util::StreamExt;
use manifest::{decode_manifest_bytes, ProtoChunk, ProtoFile};
use serde::Deserialize;
use serde_json::Value;
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::net::{IpAddr, Ipv4Addr};
use std::os::windows::fs::FileExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, Semaphore};

const SOPHON_BUILD_URL: &str = "https://api-takumi.mihoyo.com/downloader/sophon_chunk/api/getBuild?branch=main&package_id=8xfMve0uwQ&password=CW8GbLNU8f&plat_app=ddxf5qt290cg";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

const MANIFEST_MAX_ATTEMPTS: usize = 10;
const CHUNK_MAX_ATTEMPTS: usize = 6;
const MAX_OPEN_FILES: usize = 24;
const MD5_BUF_SIZE: usize = 4 * 1024 * 1024;
const PROGRESS_TICK_MS: u64 = 250;
const SPEED_WINDOW_SECS: f64 = 2.0;

#[derive(Debug, Clone)]
struct ChunkSource {
    url_prefix: String,
    url_suffix: String,
    compressed: bool,
}

#[derive(Debug, Deserialize)]
struct RawBuildEnvelope {
    retcode: i64,
    #[serde(default)]
    message: String,
    data: Option<RawBuildData>,
}

#[derive(Debug, Deserialize)]
struct RawBuildData {
    #[serde(default)]
    build_id: String,
    #[serde(default)]
    tag: String,
    #[serde(default)]
    manifests: Vec<RawManifestEntry>,
}

#[derive(Debug, Deserialize)]
struct RawManifestEntry {
    #[serde(default)]
    matching_field: String,
    #[serde(default)]
    category_name: String,
    manifest: RawAssetRef,
    manifest_download: RawDownloadSpec,
    chunk_download: RawDownloadSpec,
    #[serde(default)]
    stats: Option<RawManifestStats>,
}

#[derive(Debug, Deserialize)]
struct RawAssetRef {
    #[serde(default)]
    id: String,
    #[serde(default)]
    checksum: String,
}

#[derive(Debug, Deserialize)]
struct RawDownloadSpec {
    #[serde(default)]
    url_prefix: String,
    #[serde(default)]
    url_suffix: String,
    #[serde(default)]
    compression: i64,
}

#[derive(Debug, Deserialize, Default)]
struct RawManifestStats {
    #[serde(default)]
    compressed_size: Value,
    #[serde(default)]
    uncompressed_size: Value,
    #[serde(default)]
    file_count: Value,
    #[serde(default)]
    chunk_count: Value,
}

fn parse_u64_flexible(v: &Value) -> u64 {
    match v {
        Value::Number(n) => n.as_u64().unwrap_or(0),
        Value::String(s) => s.trim().parse::<u64>().unwrap_or(0),
        _ => 0,
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
        .http1_only()
        .pool_max_idle_per_host(128)
        .tcp_nodelay(true)
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| format!("创建下载 HTTP 客户端失败: {e}"))
}

fn build_asset_url(prefix: &str, suffix: &str, id: &str) -> String {
    let base = format!(
        "{}/{}",
        prefix.trim_end_matches('/'),
        id.trim_start_matches('/')
    );
    let s = suffix.trim();
    if s.is_empty() {
        base
    } else if s.starts_with('?') || s.starts_with('&') || s.starts_with('/') {
        format!("{base}{s}")
    } else {
        format!("{base}?{s}")
    }
}

fn sanitize_rel_path(rel: &str) -> Result<PathBuf, String> {
    let normalized = rel.replace('/', "\\");
    let mut clean = PathBuf::new();
    for comp in Path::new(&normalized).components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("拒绝非法相对路径: {rel}"));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(format!("相对路径为空: {rel}"));
    }
    Ok(clean)
}

fn read_local_version(target_dir: Option<&str>) -> Option<String> {
    let dir = target_dir?.trim();
    if dir.is_empty() {
        return None;
    }
    let ver_path = Path::new(dir).join("gid_ver");
    let text = fs::read_to_string(ver_path).ok()?;
    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

fn write_local_version(target_dir: &Path, version: &str) -> Result<(), String> {
    fs::create_dir_all(target_dir).map_err(|e| format!("创建游戏目录失败: {e}"))?;
    let ver_path = target_dir.join("gid_ver");
    fs::write(&ver_path, version.trim()).map_err(|e| format!("写入 gid_ver 失败: {e}"))
}

async fn fetch_build_raw(
    client: &reqwest::Client,
    build_url: &str,
) -> Result<RawBuildData, String> {
    let resp = client
        .get(build_url)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("请求 Sophon 版本信息失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Sophon 接口返回 HTTP {}", resp.status().as_u16()));
    }
    let env: RawBuildEnvelope = resp
        .json()
        .await
        .map_err(|e| format!("解析 Sophon JSON 失败: {e}"))?;
    if env.retcode != 0 {
        return Err(format!(
            "Sophon 接口错误 (retcode={}): {}",
            env.retcode, env.message
        ));
    }
    env.data
        .ok_or_else(|| "Sophon 接口缺少 data 字段".to_string())
}

pub async fn fetch_build_info(target_dir: Option<&str>) -> Result<SophonBuildInfo, String> {
    let client = build_http_client()?;
    let data = fetch_build_raw(&client, SOPHON_BUILD_URL).await?;
    let manifests = data
        .manifests
        .into_iter()
        .map(|m| {
            let stats = m.stats.unwrap_or_default();
            SophonManifestSummary {
                matching_field: m.matching_field,
                category_name: m.category_name,
                manifest_id: m.manifest.id,
                manifest_checksum: m.manifest.checksum,
                file_count: parse_u64_flexible(&stats.file_count),
                chunk_count: parse_u64_flexible(&stats.chunk_count),
                compressed_size: parse_u64_flexible(&stats.compressed_size),
                uncompressed_size: parse_u64_flexible(&stats.uncompressed_size),
            }
        })
        .collect();
    Ok(SophonBuildInfo {
        build_id: data.build_id,
        tag: data.tag,
        local_version: read_local_version(target_dir),
        manifests,
    })
}

async fn download_manifest_with_retries(
    client: &reqwest::Client,
    entry: &RawManifestEntry,
    cancel_flag: &AtomicBool,
) -> Result<Vec<ProtoFile>, String> {
    let url = build_asset_url(
        &entry.manifest_download.url_prefix,
        &entry.manifest_download.url_suffix,
        &entry.manifest.id,
    );
    let compressed = entry.manifest_download.compression == 1;
    let mut last_err = String::from("未知错误");

    for attempt in 1..=MANIFEST_MAX_ATTEMPTS {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err("已取消下载".to_string());
        }
        let expected_md5 = entry.manifest.checksum.clone();
        let result = async {
            let resp = client
                .get(&url)
                .timeout(Duration::from_secs(60))
                .send()
                .await
                .map_err(|e| format!("请求失败: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("HTTP {}", resp.status().as_u16()));
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| format!("读取响应体失败: {e}"))?;
            tokio::task::spawn_blocking(move || {
                decode_manifest_bytes(&bytes, compressed, &expected_md5)
            })
            .await
            .map_err(|e| format!("manifest 解码任务失败: {e}"))?
        }
        .await;

        match result {
            Ok(m) => return Ok(m.files),
            Err(err) => {
                last_err = err;
                if attempt < MANIFEST_MAX_ATTEMPTS {
                    let backoff_ms = (300u64 * attempt as u64).min(2_000);
                    tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                }
            }
        }
    }

    Err(format!(
        "下载 manifest [{}] 失败（已重试 {} 次）: {}",
        entry.matching_field, MANIFEST_MAX_ATTEMPTS, last_err
    ))
}

struct DownloadController {
    active: bool,
    cancel_flag: Arc<AtomicBool>,
    latest: Option<DownloadProgressEvent>,
}

impl Default for DownloadController {
    fn default() -> Self {
        Self {
            active: false,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            latest: None,
        }
    }
}

fn controller() -> &'static Mutex<DownloadController> {
    static INSTANCE: OnceLock<Mutex<DownloadController>> = OnceLock::new();
    INSTANCE.get_or_init(|| Mutex::new(DownloadController::default()))
}

pub fn get_current_progress() -> Option<DownloadProgressEvent> {
    controller()
        .lock()
        .ok()
        .and_then(|guard| guard.latest.clone())
}

pub fn request_cancel() -> bool {
    if let Ok(guard) = controller().lock() {
        if guard.active {
            guard.cancel_flag.store(true, Ordering::SeqCst);
            return true;
        }
    }
    false
}

fn set_latest_progress(event: &DownloadProgressEvent) {
    if let Ok(mut guard) = controller().lock() {
        guard.latest = Some(event.clone());
    }
}

struct ActiveGuard;

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = controller().lock() {
            guard.active = false;
        }
    }
}

struct SharedCounters {
    downloaded_bytes: AtomicU64,
    total_download_bytes: AtomicU64,
    verified_bytes: AtomicU64,
    total_uncompressed_bytes: AtomicU64,
    files_done: AtomicUsize,
    files_total: AtomicUsize,
    files_skipped: AtomicUsize,
    files_mismatched: AtomicUsize,
    chunks_done: AtomicUsize,
    chunks_total: AtomicUsize,
    phase: Mutex<String>,
    current_item: Mutex<String>,
    message: Mutex<String>,
}

impl SharedCounters {
    fn new() -> Self {
        Self {
            downloaded_bytes: AtomicU64::new(0),
            total_download_bytes: AtomicU64::new(0),
            verified_bytes: AtomicU64::new(0),
            total_uncompressed_bytes: AtomicU64::new(0),
            files_done: AtomicUsize::new(0),
            files_total: AtomicUsize::new(0),
            files_skipped: AtomicUsize::new(0),
            files_mismatched: AtomicUsize::new(0),
            chunks_done: AtomicUsize::new(0),
            chunks_total: AtomicUsize::new(0),
            phase: Mutex::new("fetching_manifest".to_string()),
            current_item: Mutex::new(String::new()),
            message: Mutex::new("正在获取版本与清单…".to_string()),
        }
    }

    fn set_phase(&self, phase: &str, message: impl Into<String>) {
        if let Ok(mut p) = self.phase.lock() {
            *p = phase.to_string();
        }
        if let Ok(mut m) = self.message.lock() {
            *m = message.into();
        }
    }

    fn set_current(&self, item: impl Into<String>) {
        if let Ok(mut c) = self.current_item.lock() {
            *c = item.into();
        }
    }

    fn snapshot(
        &self,
        active: bool,
        mode: &str,
        target_dir: &str,
        version: Option<&str>,
        speed_bytes_per_sec: f64,
        error: Option<String>,
    ) -> DownloadProgressEvent {
        DownloadProgressEvent {
            active,
            phase: self.phase.lock().map(|g| g.clone()).unwrap_or_default(),
            mode: mode.to_string(),
            target_dir: target_dir.to_string(),
            version: version.map(|s| s.to_string()),
            downloaded_bytes: self.downloaded_bytes.load(Ordering::Relaxed),
            total_download_bytes: self.total_download_bytes.load(Ordering::Relaxed),
            verified_bytes: self.verified_bytes.load(Ordering::Relaxed),
            total_uncompressed_bytes: self.total_uncompressed_bytes.load(Ordering::Relaxed),
            files_done: self.files_done.load(Ordering::Relaxed),
            files_total: self.files_total.load(Ordering::Relaxed),
            files_skipped: self.files_skipped.load(Ordering::Relaxed),
            files_mismatched: self.files_mismatched.load(Ordering::Relaxed),
            chunks_done: self.chunks_done.load(Ordering::Relaxed),
            chunks_total: self.chunks_total.load(Ordering::Relaxed),
            speed_bytes_per_sec,
            current_item: self
                .current_item
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default(),
            message: self.message.lock().map(|g| g.clone()).unwrap_or_default(),
            error,
            timestamp_ms: now_ms(),
        }
    }
}

struct FilePlan {
    rel_path: String,
    full_path: PathBuf,
    expected_size: u64,
    expected_checksum: String,
    source: Arc<ChunkSource>,
    chunks: Vec<ProtoChunk>,
}

struct PendingFile {
    rel_path: String,
    full_path: PathBuf,
    expected_size: u64,
    expected_checksum: String,
    source: Arc<ChunkSource>,
    chunks: Vec<ProtoChunk>,
    remaining_bytes: u64,
    needs_truncate: bool,
    verify_whole_file_after: bool,
}

struct OpenFileSlot {
    rel_path: String,
    full_path: PathBuf,
    expected_size: u64,
    expected_checksum: String,
    needs_truncate: bool,
    verify_whole_file_after: bool,
    file: Mutex<Option<File>>,
    remaining_chunks: AtomicUsize,
    _permit: tokio::sync::OwnedSemaphorePermit,
}

struct ChunkJob {
    slot: Arc<OpenFileSlot>,
    url: String,
    checksum: String,
    offset: u64,
    uncompressed_size: u64,
    compressed: bool,
}

fn write_all_at(file: &File, mut data: &[u8], mut offset: u64) -> std::io::Result<()> {
    while !data.is_empty() {
        let written = file.seek_write(data, offset)?;
        if written == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::WriteZero,
                "seek_write returned 0 bytes",
            ));
        }
        offset += written as u64;
        data = &data[written..];
    }
    Ok(())
}

fn file_md5_with_cancel(
    path: &Path,
    cancel_flag: &AtomicBool,
    verified_bytes: Option<&AtomicU64>,
) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("打开文件校验失败: {e}"))?;
    let mut ctx = md5::Context::new();
    let mut buf = vec![0u8; MD5_BUF_SIZE];
    loop {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err("已取消校验".to_string());
        }
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("读取文件校验失败: {e}"))?;
        if n == 0 {
            break;
        }
        ctx.consume(&buf[..n]);
        if let Some(counter) = verified_bytes {
            counter.fetch_add(n as u64, Ordering::Relaxed);
        }
    }
    Ok(format!("{:x}", ctx.compute()))
}

fn check_single_file(
    plan: FilePlan,
    verify_only: bool,
    cancel_flag: &AtomicBool,
    verified_bytes: &AtomicU64,
) -> Result<CheckOutcome, String> {
    let meta = match fs::metadata(&plan.full_path) {
        Ok(m) if m.is_file() => Some(m),
        _ => None,
    };

    let Some(meta) = meta else {
        if verify_only {
            return Ok(CheckOutcome::Mismatched);
        }
        let remaining_bytes = plan
            .chunks
            .iter()
            .map(|c| {
                if c.compressed_size > 0 {
                    c.compressed_size
                } else {
                    c.uncompressed_size
                }
            })
            .sum();
        let verify_whole = plan.chunks.iter().any(|c| c.checksum.trim().is_empty());
        return Ok(CheckOutcome::NeedDownload(PendingFile {
            rel_path: plan.rel_path,
            full_path: plan.full_path,
            expected_size: plan.expected_size,
            expected_checksum: plan.expected_checksum,
            source: plan.source,
            chunks: plan.chunks,
            remaining_bytes,
            needs_truncate: true,
            verify_whole_file_after: verify_whole,
        }));
    };

    if meta.len() == plan.expected_size {
        if !plan.expected_checksum.trim().is_empty() {
            let actual = file_md5_with_cancel(&plan.full_path, cancel_flag, Some(verified_bytes))?;
            if actual.eq_ignore_ascii_case(plan.expected_checksum.trim()) {
                return Ok(CheckOutcome::Skipped);
            }
        } else {
            verified_bytes.fetch_add(meta.len(), Ordering::Relaxed);
            return Ok(CheckOutcome::Skipped);
        }

        if verify_only {
            return Ok(CheckOutcome::Mismatched);
        }

        // Chunk-level resume: only re-download damaged/missing chunks
        let mut f = File::open(&plan.full_path).map_err(|e| format!("打开续传校验文件失败: {e}"))?;
        let mut bad_chunks = Vec::new();
        let mut remaining_bytes = 0u64;
        for chunk in plan.chunks {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err("已取消校验".to_string());
            }
            let expected = chunk.checksum.trim();
            if expected.is_empty() || chunk.uncompressed_size == 0 {
                remaining_bytes += if chunk.compressed_size > 0 {
                    chunk.compressed_size
                } else {
                    chunk.uncompressed_size
                };
                bad_chunks.push(chunk);
                continue;
            }
            let mut buf = vec![0u8; chunk.uncompressed_size as usize];
            let chunk_ok = f
                .seek(SeekFrom::Start(chunk.offset))
                .and_then(|_| f.read_exact(&mut buf))
                .map(|_| {
                    let digest = format!("{:x}", md5::compute(&buf));
                    digest.eq_ignore_ascii_case(expected)
                })
                .unwrap_or(false);
            if !chunk_ok {
                remaining_bytes += if chunk.compressed_size > 0 {
                    chunk.compressed_size
                } else {
                    chunk.uncompressed_size
                };
                bad_chunks.push(chunk);
            }
        }

        if bad_chunks.is_empty() {
            return Ok(CheckOutcome::Mismatched);
        }
        let verify_whole = bad_chunks.iter().any(|c| c.checksum.trim().is_empty());
        return Ok(CheckOutcome::NeedDownload(PendingFile {
            rel_path: plan.rel_path,
            full_path: plan.full_path,
            expected_size: plan.expected_size,
            expected_checksum: plan.expected_checksum,
            source: plan.source,
            chunks: bad_chunks,
            remaining_bytes,
            needs_truncate: false,
            verify_whole_file_after: verify_whole,
        }));
    }

    // Wrong file size
    if verify_only {
        return Ok(CheckOutcome::Mismatched);
    }

    let remaining_bytes = plan
        .chunks
        .iter()
        .map(|c| {
            if c.compressed_size > 0 {
                c.compressed_size
            } else {
                c.uncompressed_size
            }
        })
        .sum();
    let verify_whole = plan.chunks.iter().any(|c| c.checksum.trim().is_empty());
    Ok(CheckOutcome::NeedDownload(PendingFile {
        rel_path: plan.rel_path,
        full_path: plan.full_path,
        expected_size: plan.expected_size,
        expected_checksum: plan.expected_checksum,
        source: plan.source,
        chunks: plan.chunks,
        remaining_bytes,
        needs_truncate: true,
        verify_whole_file_after: verify_whole,
    }))
}

enum CheckOutcome {
    Skipped,
    Mismatched,
    NeedDownload(PendingFile),
}

fn selected_assets_for_mode(mode: &str, lang: &str) -> Result<Vec<String>, String> {
    let lang = if lang.trim().is_empty() {
        "zh-cn"
    } else {
        lang.trim()
    };
    match mode {
        "fast" | "verify" => Ok(vec!["game".to_string(), lang.to_string()]),
        "game" => Ok(vec!["game".to_string()]),
        "lang" => Ok(vec![lang.to_string()]),
        other => Err(format!("不支持的下载模式: {other}")),
    }
}

fn ensure_slot_file(slot: &OpenFileSlot) -> Result<(), String> {
    let mut guard = slot
        .file
        .lock()
        .map_err(|_| "文件句柄锁已损坏".to_string())?;
    if guard.is_some() {
        return Ok(());
    }
    if let Some(parent) = slot.full_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(slot.needs_truncate)
        .open(&slot.full_path)
        .map_err(|e| format!("打开写入文件 {} 失败: {e}", slot.rel_path))?;
    if slot.needs_truncate {
        file.set_len(slot.expected_size)
            .map_err(|e| format!("预分配文件 {} 失败: {e}", slot.rel_path))?;
    }
    *guard = Some(file);
    Ok(())
}

async fn run_chunk_worker(
    client: reqwest::Client,
    rx: Arc<tokio::sync::Mutex<mpsc::Receiver<ChunkJob>>>,
    counters: Arc<SharedCounters>,
    cancel_flag: Arc<AtomicBool>,
    first_error: Arc<Mutex<Option<String>>>,
) {
    loop {
        let job = {
            let mut guard = rx.lock().await;
            guard.recv().await
        };
        let Some(job) = job else {
            break;
        };
        if cancel_flag.load(Ordering::Relaxed) {
            break;
        }

        counters.set_current(&job.slot.rel_path);
        let mut last_err = String::from("未知错误");
        let mut succeeded = false;

        for attempt in 1..=CHUNK_MAX_ATTEMPTS {
            if cancel_flag.load(Ordering::Relaxed) {
                return;
            }
            let mut attempt_bytes = 0u64;
            let result = async {
                let resp = client
                    .get(&job.url)
                    .send()
                    .await
                    .map_err(|e| format!("请求 chunk 失败: {e}"))?;
                if !resp.status().is_success() {
                    return Err(format!("HTTP {}", resp.status().as_u16()));
                }
                let mut stream = resp.bytes_stream();
                let mut raw = Vec::new();
                while let Some(part) = stream.next().await {
                    if cancel_flag.load(Ordering::Relaxed) {
                        return Err("已取消下载".to_string());
                    }
                    let bytes = part.map_err(|e| format!("读取 chunk 流失败: {e}"))?;
                    let n = bytes.len() as u64;
                    attempt_bytes += n;
                    counters.downloaded_bytes.fetch_add(n, Ordering::Relaxed);
                    raw.extend_from_slice(&bytes);
                }

                let slot = Arc::clone(&job.slot);
                let checksum = job.checksum.clone();
                let offset = job.offset;
                let expected_len = job.uncompressed_size;
                let compressed = job.compressed;
                tokio::task::spawn_blocking(move || {
                    let payload = if compressed {
                        zstd::stream::decode_all(Cursor::new(&raw))
                            .map_err(|e| format!("Zstd 解压 chunk 失败: {e}"))?
                    } else {
                        raw
                    };
                    if expected_len > 0 && payload.len() as u64 != expected_len {
                        return Err(format!(
                            "chunk 解压长度不符：期望 {expected_len}，实际 {}",
                            payload.len()
                        ));
                    }
                    let expected_md5 = checksum.trim();
                    if !expected_md5.is_empty() {
                        let actual = format!("{:x}", md5::compute(&payload));
                        if !actual.eq_ignore_ascii_case(expected_md5) {
                            return Err(format!(
                                "chunk MD5 不符：期望 {expected_md5}，实际 {actual}"
                            ));
                        }
                    }
                    ensure_slot_file(&slot)?;
                    let guard = slot
                        .file
                        .lock()
                        .map_err(|_| "文件句柄锁已损坏".to_string())?;
                    let file = guard
                        .as_ref()
                        .ok_or_else(|| "文件句柄未初始化".to_string())?;
                    write_all_at(file, &payload, offset)
                        .map_err(|e| format!("写入文件 {} 失败: {e}", slot.rel_path))?;
                    Ok::<(), String>(())
                })
                .await
                .map_err(|e| format!("chunk 处理任务失败: {e}"))?
            }
            .await;

            match result {
                Ok(()) => {
                    succeeded = true;
                    break;
                }
                Err(err) => {
                    if attempt_bytes > 0 {
                        counters
                            .downloaded_bytes
                            .fetch_sub(attempt_bytes, Ordering::Relaxed);
                    }
                    last_err = err;
                    if attempt < CHUNK_MAX_ATTEMPTS {
                        let backoff_ms = (200u64 * attempt as u64).min(2_000);
                        tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                    }
                }
            }
        }

        if !succeeded {
            let msg = format!(
                "分块下载失败 ({}): {}",
                job.slot.rel_path, last_err
            );
            if let Ok(mut err_slot) = first_error.lock() {
                if err_slot.is_none() {
                    *err_slot = Some(msg);
                }
            }
            cancel_flag.store(true, Ordering::SeqCst);
            return;
        }

        counters.chunks_done.fetch_add(1, Ordering::Relaxed);
        if job.slot.remaining_chunks.fetch_sub(1, Ordering::AcqRel) == 1 {
            // Close the file handle promptly once all of its chunks are written.
            if let Ok(mut guard) = job.slot.file.lock() {
                *guard = None;
            }
            if job.slot.verify_whole_file_after && !job.slot.expected_checksum.trim().is_empty() {
                let path = job.slot.full_path.clone();
                let expected = job.slot.expected_checksum.clone();
                let cancel = Arc::clone(&cancel_flag);
                let ok = tokio::task::spawn_blocking(move || {
                    file_md5_with_cancel(&path, &cancel, None)
                        .map(|actual| actual.eq_ignore_ascii_case(expected.trim()))
                })
                .await
                .map_err(|e| format!("整文件校验任务失败: {e}"))
                .and_then(|r| r);
                match ok {
                    Ok(true) => {}
                    Ok(false) => {
                        if let Ok(mut err_slot) = first_error.lock() {
                            if err_slot.is_none() {
                                *err_slot = Some(format!(
                                    "文件 {} 整文件 MD5 校验失败",
                                    job.slot.rel_path
                                ));
                            }
                        }
                        cancel_flag.store(true, Ordering::SeqCst);
                        return;
                    }
                    Err(err) => {
                        if let Ok(mut err_slot) = first_error.lock() {
                            if err_slot.is_none() {
                                *err_slot = Some(err);
                            }
                        }
                        cancel_flag.store(true, Ordering::SeqCst);
                        return;
                    }
                }
            }
            counters.files_done.fetch_add(1, Ordering::Relaxed);
        }
    }
}

async fn execute_download_with_url<F>(
    build_url: &str,
    request: DownloadRequest,
    emit: F,
) -> Result<DownloadProgressEvent, String>
where
    F: Fn(DownloadProgressEvent) + Send + Sync + 'static,
{
    let target_dir = request.target_dir.trim().to_string();
    if target_dir.is_empty() {
        return Err("请先选择游戏下载目录".to_string());
    }
    let target_path = PathBuf::from(&target_dir);
    let mode = request.mode.trim().to_string();
    let lang = request.lang.trim().to_string();
    let concurrency = request.concurrency.unwrap_or(64).clamp(16, 96);
    let verify_only = mode == "verify";
    let selected_assets = selected_assets_for_mode(&mode, &lang)?;

    let cancel_flag = {
        let mut guard = controller()
            .lock()
            .map_err(|_| "下载控制器锁已损坏".to_string())?;
        if guard.active {
            return Err("已有下载或校验任务正在进行".to_string());
        }
        let flag = Arc::new(AtomicBool::new(false));
        guard.active = true;
        guard.cancel_flag = Arc::clone(&flag);
        guard.latest = None;
        flag
    };
    let _active_guard = ActiveGuard;

    let counters = Arc::new(SharedCounters::new());
    let emit_arc = Arc::new(emit);
    let version_holder = Arc::new(Mutex::new(None::<String>));

    let tick_counters = Arc::clone(&counters);
    let tick_emit = Arc::clone(&emit_arc);
    let tick_version = Arc::clone(&version_holder);
    let tick_mode = mode.clone();
    let tick_dir = target_dir.clone();
    let tick_stop = Arc::new(AtomicBool::new(false));
    let tick_stop_task = Arc::clone(&tick_stop);
    let ticker = tokio::spawn(async move {
        let mut samples: VecDeque<(Instant, u64)> = VecDeque::new();
        let mut interval = tokio::time::interval(Duration::from_millis(PROGRESS_TICK_MS));
        while !tick_stop_task.load(Ordering::Relaxed) {
            interval.tick().await;
            let now = Instant::now();
            let cur_bytes = tick_counters.downloaded_bytes.load(Ordering::Relaxed);
            samples.push_back((now, cur_bytes));
            while let Some((t, _)) = samples.front() {
                if now.duration_since(*t).as_secs_f64() > SPEED_WINDOW_SECS && samples.len() > 2 {
                    samples.pop_front();
                } else {
                    break;
                }
            }
            let speed = if samples.len() >= 2 {
                let (t0, b0) = samples.front().copied().unwrap();
                let (t1, b1) = samples.back().copied().unwrap();
                let dt = t1.duration_since(t0).as_secs_f64();
                if dt > 0.05 && b1 >= b0 {
                    (b1 - b0) as f64 / dt
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let ver = tick_version.lock().ok().and_then(|v| v.clone());
            let evt = tick_counters.snapshot(true, &tick_mode, &tick_dir, ver.as_deref(), speed, None);
            set_latest_progress(&evt);
            (tick_emit)(evt);
        }
    });

    let run_result: Result<(String, Option<String>), String> = async {
        let client = build_http_client()?;
        if !verify_only {
            fs::create_dir_all(&target_path)
                .map_err(|e| format!("创建目标目录失败: {e}"))?;
        }

        let build = fetch_build_raw(&client, build_url).await?;
        let tag = build.tag.clone();
        if let Ok(mut v) = version_holder.lock() {
            *v = Some(tag.clone());
        }

        let mut all_plans: Vec<FilePlan> = Vec::new();
        for asset in &selected_assets {
            let entry = build
                .manifests
                .iter()
                .find(|m| m.matching_field == *asset)
                .ok_or_else(|| format!("未找到匹配资源包 manifest: {asset}"))?;
            counters.set_phase("fetching_manifest", format!("正在下载 {asset} 清单…"));
            counters.set_current(asset);
            let files = download_manifest_with_retries(&client, entry, &cancel_flag).await?;
            let source = Arc::new(ChunkSource {
                url_prefix: entry.chunk_download.url_prefix.clone(),
                url_suffix: entry.chunk_download.url_suffix.clone(),
                compressed: entry.chunk_download.compression == 1,
            });
            for pf in files {
                let rel_clean = sanitize_rel_path(&pf.path)?;
                let full_path = target_path.join(&rel_clean);
                if pf.is_folder {
                    if !verify_only {
                        fs::create_dir_all(&full_path)
                            .map_err(|e| format!("创建目录失败: {e}"))?;
                    }
                    continue;
                }
                all_plans.push(FilePlan {
                    rel_path: pf.path,
                    full_path,
                    expected_size: pf.size,
                    expected_checksum: pf.checksum,
                    source: Arc::clone(&source),
                    chunks: pf.chunks,
                });
            }
        }

        let total_uncompressed: u64 = all_plans.iter().map(|p| p.expected_size).sum();
        counters.files_total.store(all_plans.len(), Ordering::Relaxed);
        counters
            .total_uncompressed_bytes
            .store(total_uncompressed, Ordering::Relaxed);
        counters.set_phase(
            "checking",
            if verify_only {
                "正在校验本地游戏文件…"
            } else {
                "正在校验本地文件并计算需下载分块…"
            },
        );

        let check_workers = std::thread::available_parallelism()
            .map(|n| (n.get() * 2).clamp(4, 16))
            .unwrap_or(8);
        let check_sem = Arc::new(Semaphore::new(check_workers));
        let mut check_handles = Vec::with_capacity(all_plans.len());
        for plan in all_plans {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err("已取消操作".to_string());
            }
            let permit = check_sem
                .clone()
                .acquire_owned()
                .await
                .map_err(|_| "校验信号量已关闭".to_string())?;
            let cancel = Arc::clone(&cancel_flag);
            let counters_clone = Arc::clone(&counters);
            let rel_for_ui = plan.rel_path.clone();
            check_handles.push(tokio::task::spawn_blocking(move || {
                let _p = permit;
                counters_clone.set_current(rel_for_ui);
                let out = check_single_file(plan, verify_only, &cancel, &counters_clone.verified_bytes);
                out
            }));
        }

        let mut pending_files: Vec<PendingFile> = Vec::new();
        for handle in check_handles {
            let outcome = handle
                .await
                .map_err(|e| format!("校验任务异常: {e}"))??;
            match outcome {
                CheckOutcome::Skipped => {
                    counters.files_skipped.fetch_add(1, Ordering::Relaxed);
                    counters.files_done.fetch_add(1, Ordering::Relaxed);
                }
                CheckOutcome::Mismatched => {
                    counters.files_mismatched.fetch_add(1, Ordering::Relaxed);
                    counters.files_done.fetch_add(1, Ordering::Relaxed);
                }
                CheckOutcome::NeedDownload(pf) => {
                    pending_files.push(pf);
                }
            }
        }

        if cancel_flag.load(Ordering::Relaxed) {
            return Err("已取消操作".to_string());
        }

        if verify_only {
            let mismatched = counters.files_mismatched.load(Ordering::Relaxed);
            let msg = if mismatched == 0 {
                format!("校验完成：全部 {} 个文件完整", counters.files_total.load(Ordering::Relaxed))
            } else {
                format!("校验完成：发现 {mismatched} 个缺失或损坏文件")
            };
            return Ok((msg, Some(tag)));
        }

        let mut total_download_bytes = 0u64;
        let mut total_chunks = 0usize;
        let mut zero_byte_files = 0usize;
        pending_files.retain(|pf| {
            if pf.chunks.is_empty() && pf.expected_size == 0 {
                if let Some(parent) = pf.full_path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = File::create(&pf.full_path);
                zero_byte_files += 1;
                false
            } else {
                true
            }
        });
        if zero_byte_files > 0 {
            counters.files_done.fetch_add(zero_byte_files, Ordering::Relaxed);
        }
        for pf in &pending_files {
            total_download_bytes += pf.remaining_bytes;
            total_chunks += pf.chunks.len();
        }
        counters
            .total_download_bytes
            .store(total_download_bytes, Ordering::Relaxed);
        counters
            .chunks_total
            .store(total_chunks, Ordering::Relaxed);

        if !pending_files.is_empty() {
            // Sort descending by remaining bytes to eliminate tail latency.
            pending_files.sort_by(|a, b| b.remaining_bytes.cmp(&a.remaining_bytes));

            counters.set_phase(
                "downloading",
                format!("正在高速下载（{} 并发）…", concurrency),
            );

            let (tx, rx) = mpsc::channel::<ChunkJob>(concurrency * 4);
            let shared_rx = Arc::new(tokio::sync::Mutex::new(rx));
            let first_error = Arc::new(Mutex::new(None::<String>));
            let open_sem = Arc::new(Semaphore::new(MAX_OPEN_FILES));

            let mut workers = Vec::with_capacity(concurrency);
            for _ in 0..concurrency {
                workers.push(tokio::spawn(run_chunk_worker(
                    client.clone(),
                    Arc::clone(&shared_rx),
                    Arc::clone(&counters),
                    Arc::clone(&cancel_flag),
                    Arc::clone(&first_error),
                )));
            }

            let feeder_cancel = Arc::clone(&cancel_flag);
            let feeder = tokio::spawn(async move {
                for pf in pending_files {
                    if feeder_cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let Ok(permit) = open_sem.clone().acquire_owned().await else {
                        break;
                    };
                    let chunk_count = pf.chunks.len();
                    if chunk_count == 0 {
                        continue;
                    }
                    let slot = Arc::new(OpenFileSlot {
                        rel_path: pf.rel_path,
                        full_path: pf.full_path,
                        expected_size: pf.expected_size,
                        expected_checksum: pf.expected_checksum,
                        needs_truncate: pf.needs_truncate,
                        verify_whole_file_after: pf.verify_whole_file_after,
                        file: Mutex::new(None),
                        remaining_chunks: AtomicUsize::new(chunk_count),
                        _permit: permit,
                    });
                    for chunk in pf.chunks {
                        if feeder_cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        let url = build_asset_url(
                            &pf.source.url_prefix,
                            &pf.source.url_suffix,
                            &chunk.id,
                        );
                        let job = ChunkJob {
                            slot: Arc::clone(&slot),
                            url,
                            checksum: chunk.checksum,
                            offset: chunk.offset,
                            uncompressed_size: chunk.uncompressed_size,
                            compressed: pf.source.compressed,
                        };
                        if tx.send(job).await.is_err() {
                            return;
                        }
                    }
                }
            });

            let _ = feeder.await;
            for w in workers {
                let _ = w.await;
            }

            if let Ok(err_slot) = first_error.lock() {
                if let Some(err) = err_slot.clone() {
                    return Err(err);
                }
            }
            if cancel_flag.load(Ordering::Relaxed) {
                return Err("已取消下载".to_string());
            }
        }

        if mode == "fast" || mode == "game" {
            let _ = write_local_version(&target_path, &tag);
        }

        Ok((
            format!("下载完成：版本 {tag}，共 {} 个文件", counters.files_total.load(Ordering::Relaxed)),
            Some(tag),
        ))
    }
    .await;

    tick_stop.store(true, Ordering::Relaxed);
    let _ = ticker.await;

    let final_event = match &run_result {
        Ok((msg, ver)) => {
            counters.set_phase("done", msg.clone());
            counters.snapshot(false, &mode, &target_dir, ver.as_deref(), 0.0, None)
        }
        Err(err) => {
            let phase = if cancel_flag.load(Ordering::Relaxed) && err.contains("取消") {
                "cancelled"
            } else {
                "error"
            };
            let ver = version_holder.lock().ok().and_then(|v| v.clone());
            counters.set_phase(phase, err.clone());
            counters.snapshot(
                false,
                &mode,
                &target_dir,
                ver.as_deref(),
                0.0,
                Some(err.clone()),
            )
        }
    };
    set_latest_progress(&final_event);
    (emit_arc)(final_event.clone());

    match run_result {
        Ok(_) => Ok(final_event),
        Err(err) => Err(err),
    }
}

pub async fn start_download_job(
    app: AppHandle,
    request: DownloadRequest,
) -> Result<DownloadProgressEvent, String> {
    execute_download_with_url(SOPHON_BUILD_URL, request, move |evt| {
        let _ = app.emit("spindle://download-progress", evt);
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use manifest::ProtoManifest;
    use prost::Message;
    use std::collections::HashMap;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn make_temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "spindle_dl_test_{name}_{}_{}",
            std::process::id(),
            now_ms()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn downloads_and_resumes_chunks_from_local_mock_server() {
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        rt.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local_addr");
        let base_url = format!("http://{}", addr);

        // Prepare 2 files: a 4-chunk binary file and a small text file
        let c0: Vec<u8> = (0..4096).map(|i| (i % 251) as u8).collect();
        let c1: Vec<u8> = (0..4096).map(|i| ((i * 3) % 251) as u8).collect();
        let c2: Vec<u8> = (0..4096).map(|i| ((i * 7) % 251) as u8).collect();
        let c3: Vec<u8> = (0..2048).map(|i| ((i * 11) % 251) as u8).collect();
        let mut full_bin = Vec::new();
        full_bin.extend_from_slice(&c0);
        full_bin.extend_from_slice(&c1);
        full_bin.extend_from_slice(&c2);
        full_bin.extend_from_slice(&c3);
        let full_bin_md5 = format!("{:x}", md5::compute(&full_bin));

        let small_txt = b"spindle-sophon-small-file".to_vec();
        let small_txt_md5 = format!("{:x}", md5::compute(&small_txt));

        let mut routes: HashMap<String, Vec<u8>> = HashMap::new();
        let mut offset = 0u64;
        let mut proto_chunks = Vec::new();
        for (idx, data) in [&c0, &c1, &c2, &c3].iter().enumerate() {
            let id = format!("chunk_{idx}");
            let z = zstd::stream::encode_all(Cursor::new(data.as_slice()), 1).expect("zstd");
            proto_chunks.push(ProtoChunk {
                id: id.clone(),
                checksum: format!("{:x}", md5::compute(data.as_slice())),
                offset,
                compressed_size: z.len() as u64,
                uncompressed_size: data.len() as u64,
                unknown: 0,
            });
            offset += data.len() as u64;
            routes.insert(format!("/chunks/{id}"), z);
        }

        let small_z = zstd::stream::encode_all(Cursor::new(&small_txt), 1).expect("zstd small");
        routes.insert("/chunks/chunk_small".to_string(), small_z.clone());

        let game_manifest = ProtoManifest {
            files: vec![
                ProtoFile {
                    path: "YuanShen_Data/data.bin".to_string(),
                    is_folder: false,
                    size: full_bin.len() as u64,
                    checksum: full_bin_md5.clone(),
                    chunks: proto_chunks,
                },
                ProtoFile {
                    path: "config.ini".to_string(),
                    is_folder: false,
                    size: small_txt.len() as u64,
                    checksum: small_txt_md5.clone(),
                    chunks: vec![ProtoChunk {
                        id: "chunk_small".to_string(),
                        checksum: small_txt_md5.clone(),
                        offset: 0,
                        compressed_size: small_z.len() as u64,
                        uncompressed_size: small_txt.len() as u64,
                        unknown: 0,
                    }],
                },
            ],
        };
        let manifest_raw = game_manifest.encode_to_vec();
        let manifest_md5 = format!("{:x}", md5::compute(&manifest_raw));
        let manifest_z = zstd::stream::encode_all(Cursor::new(&manifest_raw), 1).expect("zstd m");
        routes.insert("/manifests/game_m".to_string(), manifest_z);

        let lang_manifest = ProtoManifest {
            files: vec![],
        };
        let lang_raw = lang_manifest.encode_to_vec();
        let lang_md5 = format!("{:x}", md5::compute(&lang_raw));
        let lang_z = zstd::stream::encode_all(Cursor::new(&lang_raw), 1).expect("zstd lang");
        routes.insert("/manifests/lang_m".to_string(), lang_z);

        let build_json = serde_json::json!({
            "retcode": 0,
            "message": "OK",
            "data": {
                "build_id": "test-build",
                "tag": "7.3.0-test",
                "manifests": [
                    {
                        "matching_field": "game",
                        "category_name": "Game",
                        "manifest": { "id": "game_m", "checksum": manifest_md5 },
                        "manifest_download": {
                            "url_prefix": format!("{base_url}/manifests"),
                            "url_suffix": "",
                            "compression": 1
                        },
                        "chunk_download": {
                            "url_prefix": format!("{base_url}/chunks"),
                            "url_suffix": "",
                            "compression": 1
                        },
                        "stats": {
                            "compressed_size": "1000",
                            "uncompressed_size": full_bin.len().to_string(),
                            "file_count": "2",
                            "chunk_count": "5"
                        }
                    },
                    {
                        "matching_field": "zh-cn",
                        "category_name": "Audio(zh-cn)",
                        "manifest": { "id": "lang_m", "checksum": lang_md5 },
                        "manifest_download": {
                            "url_prefix": format!("{base_url}/manifests"),
                            "url_suffix": "",
                            "compression": 1
                        },
                        "chunk_download": {
                            "url_prefix": format!("{base_url}/chunks"),
                            "url_suffix": "",
                            "compression": 1
                        },
                        "stats": {
                            "compressed_size": "0",
                            "uncompressed_size": "0",
                            "file_count": "0",
                            "chunk_count": "0"
                        }
                    }
                ]
            }
        });
        routes.insert("/getBuild".to_string(), serde_json::to_vec(&build_json).unwrap());

        let hit_counts = Arc::new(Mutex::new(HashMap::<String, usize>::new()));
        let hit_counts_srv = Arc::clone(&hit_counts);
        let routes_arc = Arc::new(routes);

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let routes_c = Arc::clone(&routes_arc);
                let hits_c = Arc::clone(&hit_counts_srv);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    loop {
                        let Ok(n) = sock.read(&mut buf).await else {
                            break;
                        };
                        if n == 0 {
                            break;
                        }
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let path = req
                            .lines()
                            .next()
                            .and_then(|l| l.split_whitespace().nth(1))
                            .unwrap_or("/");
                        if let Ok(mut h) = hits_c.lock() {
                            *h.entry(path.to_string()).or_insert(0) += 1;
                        }
                        if let Some(body) = routes_c.get(path) {
                            let header = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
                                body.len()
                            );
                            if sock.write_all(header.as_bytes()).await.is_err() {
                                break;
                            }
                            if sock.write_all(body).await.is_err() {
                                break;
                            }
                        } else {
                            let _ = sock
                                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                                .await;
                        }
                    }
                });
            }
        });

        let target_dir = make_temp_dir("mock");
        let build_url = format!("{base_url}/getBuild");

        // Pass 1: full download
        let evt1 = execute_download_with_url(
            &build_url,
            DownloadRequest {
                target_dir: target_dir.to_string_lossy().to_string(),
                mode: "game".to_string(),
                lang: "zh-cn".to_string(),
                concurrency: Some(16),
            },
            |_| {},
        )
        .await
        .expect("initial download");

        assert_eq!(evt1.phase, "done");
        assert_eq!(evt1.files_done, 2);
        let downloaded_bin = fs::read(target_dir.join("YuanShen_Data/data.bin")).expect("read bin");
        assert_eq!(downloaded_bin, full_bin);
        assert_eq!(
            fs::read_to_string(target_dir.join("gid_ver")).expect("read gid_ver"),
            "7.3.0-test"
        );
        {
            let h = hit_counts.lock().unwrap();
            assert_eq!(h.get("/chunks/chunk_0").copied().unwrap_or(0), 1);
            assert_eq!(h.get("/chunks/chunk_1").copied().unwrap_or(0), 1);
            assert_eq!(h.get("/chunks/chunk_2").copied().unwrap_or(0), 1);
            assert_eq!(h.get("/chunks/chunk_3").copied().unwrap_or(0), 1);
            assert_eq!(h.get("/chunks/chunk_small").copied().unwrap_or(0), 1);
        }

        // Corrupt a single byte in chunk_2 (offset 8192)
        let mut corrupted = downloaded_bin.clone();
        corrupted[8192] ^= 0xFF;
        fs::write(target_dir.join("YuanShen_Data/data.bin"), &corrupted).expect("write corrupt");

        // Pass 2: verify-only mode must report 1 mismatch and NOT touch the file
        hit_counts.lock().unwrap().clear();
        let evt_verify = execute_download_with_url(
            &build_url,
            DownloadRequest {
                target_dir: target_dir.to_string_lossy().to_string(),
                mode: "verify".to_string(),
                lang: "zh-cn".to_string(),
                concurrency: Some(16),
            },
            |_| {},
        )
        .await
        .expect("verify-only pass");
        assert_eq!(evt_verify.phase, "done");
        assert_eq!(evt_verify.files_mismatched, 1);
        assert_eq!(
            fs::read(target_dir.join("YuanShen_Data/data.bin")).expect("read still corrupt"),
            corrupted
        );

        // Pass 3: chunk-level resume repairs ONLY chunk_2
        hit_counts.lock().unwrap().clear();
        let evt2 = execute_download_with_url(
            &build_url,
            DownloadRequest {
                target_dir: target_dir.to_string_lossy().to_string(),
                mode: "game".to_string(),
                lang: "zh-cn".to_string(),
                concurrency: Some(16),
            },
            |_| {},
        )
        .await
        .expect("resume download");

        assert_eq!(evt2.phase, "done");
        assert_eq!(evt2.files_skipped, 1);
        let repaired = fs::read(target_dir.join("YuanShen_Data/data.bin")).expect("read repaired");
        assert_eq!(repaired, full_bin);
        {
            let h = hit_counts.lock().unwrap();
            assert_eq!(h.get("/chunks/chunk_0").copied().unwrap_or(0), 0);
            assert_eq!(h.get("/chunks/chunk_1").copied().unwrap_or(0), 0);
            assert_eq!(h.get("/chunks/chunk_2").copied().unwrap_or(0), 1);
            assert_eq!(h.get("/chunks/chunk_3").copied().unwrap_or(0), 0);
            assert_eq!(h.get("/chunks/chunk_small").copied().unwrap_or(0), 0);
        }

        server.abort();
        let _ = fs::remove_dir_all(&target_dir);
        });
    }
}
