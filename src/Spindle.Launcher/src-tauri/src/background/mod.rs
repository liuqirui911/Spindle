pub mod bing;
pub mod hoyoverse;

use crate::models::{BackgroundCacheStats, LocalMediaItem};
use crate::prefs;
use futures_util::StreamExt;
use percent_encoding::percent_decode_str;
use reqwest::Client;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::http::{header, Request, Response, StatusCode};

const MAX_RANGE_CHUNK_BYTES: u64 = 4 * 1024 * 1024;

pub fn cache_root() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("SpindleLauncher")
        .join("Cache")
}

pub fn bing_cache_dir() -> PathBuf {
    cache_root().join("BingBackground")
}

pub fn hoyoverse_cache_dir() -> PathBuf {
    cache_root().join("BackgroundCache")
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn http_client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent("SpindleLauncher/0.1.0")
            .build()
            .expect("failed to build reqwest client")
    })
}

pub async fn fetch_text_with_limit(url: &str, max_bytes: usize) -> Result<String, String> {
    let bytes = download_with_limit(url, max_bytes).await?;
    String::from_utf8(bytes).map_err(|e| format!("响应不是有效 UTF-8: {e}"))
}

pub async fn download_with_limit(url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let resp = http_client()
        .get(url)
        .send()
        .await
        .map_err(|e| format!("网络请求失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP 请求返回错误状态: {}", resp.status()));
    }
    if let Some(len) = resp.content_length() {
        if len as usize > max_bytes {
            return Err(format!(
                "响应体积超过限制（{:.1} MB > {:.1} MB）",
                len as f64 / (1024.0 * 1024.0),
                max_bytes as f64 / (1024.0 * 1024.0)
            ));
        }
    }
    let mut stream = resp.bytes_stream();
    let mut out = Vec::new();
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| format!("下载数据流失败: {e}"))?;
        if out.len().saturating_add(chunk.len()) > max_bytes {
            return Err(format!(
                "下载体积超过限制（>{:.1} MB）",
                max_bytes as f64 / (1024.0 * 1024.0)
            ));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

pub fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建缓存目录失败: {e}"))?;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = path.with_extension(format!("tmp.{}.{}", std::process::id(), nanos));
    fs::write(&tmp, bytes).map_err(|e| format!("写入缓存文件失败: {e}"))?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("替换缓存文件失败: {e}")
    })?;
    Ok(())
}

pub fn detect_media_type(path: &Path) -> Option<&'static str> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "bmp" => Some("image"),
        "mp4" | "webm" | "mov" => Some("video"),
        _ => None,
    }
}

pub fn sniff_mime_type(path: &Path, head: &[u8]) -> &'static str {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" => return "image/jpeg",
        "png" => return "image/png",
        "webp" => return "image/webp",
        "bmp" => return "image/bmp",
        "mp4" => return "video/mp4",
        "webm" => return "video/webm",
        "mov" => return "video/quicktime",
        _ => {}
    }

    if head.len() >= 3 && head[0] == 0xFF && head[1] == 0xD8 && head[2] == 0xFF {
        return "image/jpeg";
    }
    if head.len() >= 4 && &head[0..4] == b"\x89PNG" {
        return "image/png";
    }
    if head.len() >= 12 && &head[0..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        return "image/webp";
    }
    if head.len() >= 2 && &head[0..2] == b"BM" {
        return "image/bmp";
    }
    if head.len() >= 4 && head[0..4] == [0x1A, 0x45, 0xDF, 0xA3] {
        return "video/webm";
    }
    if head.len() >= 8 && &head[4..8] == b"ftyp" {
        return "video/mp4";
    }
    "application/octet-stream"
}

pub fn scan_slideshow_folder(folder: &Path, allow_video: bool) -> Result<Vec<LocalMediaItem>, String> {
    if !folder.is_dir() {
        return Err(format!("文件夹不存在: {}", folder.display()));
    }
    let entries = fs::read_dir(folder).map_err(|e| format!("读取文件夹失败: {e}"))?;
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(media_type) = detect_media_type(&path) else {
            continue;
        };
        if media_type == "video" && !allow_video {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        items.push(LocalMediaItem {
            path: path.to_string_lossy().to_string(),
            name,
            media_type: media_type.to_string(),
        });
    }
    items.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    Ok(items)
}

fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            total += entry.metadata().map(|m| m.len()).unwrap_or(0);
        } else if p.is_dir() {
            total += dir_size(&p);
        }
    }
    total
}

pub fn get_background_cache_stats() -> BackgroundCacheStats {
    BackgroundCacheStats {
        cache_root: cache_root().to_string_lossy().to_string(),
        bing_bytes: dir_size(&bing_cache_dir()),
        hoyoverse_bytes: dir_size(&hoyoverse_cache_dir()),
    }
}

pub fn clear_background_cache() -> Result<BackgroundCacheStats, String> {
    for dir in [bing_cache_dir(), hoyoverse_cache_dir()] {
        if dir.is_dir() {
            fs::remove_dir_all(&dir).map_err(|e| format!("清理缓存目录失败: {e}"))?;
        }
    }
    Ok(get_background_cache_stats())
}

fn is_path_allowed(canonical_target: &Path) -> bool {
    if let Ok(bing) = fs::canonicalize(bing_cache_dir()) {
        if canonical_target.starts_with(&bing) {
            return true;
        }
    }
    if let Ok(hoyo) = fs::canonicalize(hoyoverse_cache_dir()) {
        if canonical_target.starts_with(&hoyo) {
            return true;
        }
    }
    let p = prefs::load_prefs();
    if let Some(ref custom_path) = p.custom_wallpaper_path {
        if let Ok(canon_custom) = fs::canonicalize(custom_path) {
            if canonical_target == canon_custom {
                return true;
            }
        }
    }
    if let Some(ref folder) = p.background_slideshow_folder {
        if let Ok(canon_folder) = fs::canonicalize(folder) {
            if canonical_target.starts_with(&canon_folder) {
                return true;
            }
        }
    }
    false
}

fn parse_byte_range(header_val: &str, total: u64) -> Option<(u64, u64)> {
    let spec = header_val.trim().strip_prefix("bytes=")?;
    let (start_str, end_str) = spec.split_once('-')?;
    if total == 0 {
        return None;
    }
    if start_str.is_empty() {
        let suffix: u64 = end_str.trim().parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total.saturating_sub(suffix);
        return Some((start, total - 1));
    }
    let start: u64 = start_str.trim().parse().ok()?;
    if start >= total {
        return None;
    }
    let raw_end = if end_str.trim().is_empty() {
        total - 1
    } else {
        end_str.trim().parse::<u64>().ok()?.min(total - 1)
    };
    if raw_end < start {
        return None;
    }
    let capped_end = raw_end.min(start.saturating_add(MAX_RANGE_CHUNK_BYTES - 1));
    Some((start, capped_end))
}

fn build_error_response(status: StatusCode, msg: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(msg.as_bytes().to_vec())
        .unwrap()
}

pub fn handle_media_protocol(request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let raw_path = request.uri().path();
    let trimmed = raw_path.strip_prefix('/').unwrap_or(raw_path);
    let decoded = percent_decode_str(trimmed).decode_utf8_lossy().into_owned();
    if decoded.is_empty() {
        return build_error_response(StatusCode::BAD_REQUEST, "empty media path");
    }
    let normalized = decoded.replace('/', "\\");
    let candidate = PathBuf::from(&normalized);
    let Ok(canonical) = fs::canonicalize(&candidate) else {
        return build_error_response(StatusCode::NOT_FOUND, "media file not found");
    };
    if !canonical.is_file() {
        return build_error_response(StatusCode::NOT_FOUND, "media target is not a file");
    }
    if !is_path_allowed(&canonical) {
        return build_error_response(StatusCode::FORBIDDEN, "media path not allowed");
    }

    let Ok(mut file) = File::open(&canonical) else {
        return build_error_response(StatusCode::INTERNAL_SERVER_ERROR, "failed to open file");
    };
    let Ok(meta) = file.metadata() else {
        return build_error_response(StatusCode::INTERNAL_SERVER_ERROR, "failed to stat file");
    };
    let total = meta.len();

    let mut head = [0u8; 16];
    let head_len = file.read(&mut head).unwrap_or(0);
    let mime = sniff_mime_type(&canonical, &head[..head_len]);

    let range_header = request
        .headers()
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok());

    if let Some(range_str) = range_header {
        if let Some((start, end)) = parse_byte_range(range_str, total) {
            let length = (end - start + 1) as usize;
            let mut buf = vec![0u8; length];
            if file.seek(SeekFrom::Start(start)).is_ok() && file.read_exact(&mut buf).is_ok() {
                drop(file);
                return Response::builder()
                    .status(StatusCode::PARTIAL_CONTENT)
                    .header(header::CONTENT_TYPE, mime)
                    .header(header::ACCEPT_RANGES, "bytes")
                    .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{total}"))
                    .header(header::CONTENT_LENGTH, length.to_string())
                    .header(header::CACHE_CONTROL, "no-cache")
                    .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                    .body(buf)
                    .unwrap();
            }
            return build_error_response(StatusCode::RANGE_NOT_SATISFIABLE, "invalid byte range");
        }
        return build_error_response(StatusCode::RANGE_NOT_SATISFIABLE, "unsatisfiable range");
    }

    if file.seek(SeekFrom::Start(0)).is_err() {
        return build_error_response(StatusCode::INTERNAL_SERVER_ERROR, "seek failed");
    }
    let mut full = Vec::with_capacity(total.min(64 * 1024 * 1024) as usize);
    if file.read_to_end(&mut full).is_err() {
        return build_error_response(StatusCode::INTERNAL_SERVER_ERROR, "read failed");
    }
    drop(file);

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, full.len().to_string())
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(full)
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_magic_bytes_for_img_files() {
        let p = Path::new("next.img");
        assert_eq!(sniff_mime_type(p, &[0xFF, 0xD8, 0xFF, 0xE0]), "image/jpeg");
        assert_eq!(sniff_mime_type(p, b"\x89PNG\r\n\x1a\n"), "image/png");
        assert_eq!(sniff_mime_type(p, b"RIFF1234WEBP"), "image/webp");
        assert_eq!(sniff_mime_type(p, &[0x1A, 0x45, 0xDF, 0xA3]), "video/webm");
        assert_eq!(sniff_mime_type(p, b"\x00\x00\x00\x20ftypisom"), "video/mp4");
    }

    #[test]
    fn scans_slideshow_respecting_allow_video() {
        let dir = std::env::temp_dir().join(format!("spindle_slide_test_{}", now_ms()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("b.png"), b"png").unwrap();
        fs::write(dir.join("a.mp4"), b"mp4").unwrap();
        fs::write(dir.join("c.txt"), b"txt").unwrap();

        let images_only = scan_slideshow_folder(&dir, false).unwrap();
        assert_eq!(images_only.len(), 1);
        assert_eq!(images_only[0].name, "b.png");

        let with_video = scan_slideshow_folder(&dir, true).unwrap();
        assert_eq!(with_video.len(), 2);
        assert_eq!(with_video[0].name, "a.mp4");
        assert_eq!(with_video[0].media_type, "video");
        assert_eq!(with_video[1].name, "b.png");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_http_byte_ranges() {
        assert_eq!(parse_byte_range("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_byte_range("bytes=500-", 1000), Some((500, 999)));
        assert_eq!(parse_byte_range("bytes=-100", 1000), Some((900, 999)));
        assert_eq!(parse_byte_range("bytes=1000-1200", 1000), None);
    }
}
