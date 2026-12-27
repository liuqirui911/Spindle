use super::{bing_cache_dir, download_with_limit, fetch_text_with_limit, now_ms, write_bytes_atomic};
use crate::models::{BingBackgroundState, BingMeta, LauncherPrefs};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::Deserialize;
use std::fs;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const MAX_BING_IMAGE_BYTES: usize = 30 * 1024 * 1024;
const MAX_BING_JSON_BYTES: usize = 2 * 1024 * 1024;
const ARCHIVE_TTL: Duration = Duration::from_secs(30 * 60);

struct CachedArchive {
    fetched_at: Instant,
    locale: String,
    items: Vec<BingMeta>,
    cursor: usize,
}

fn archive_cache() -> &'static Mutex<Option<CachedArchive>> {
    static CACHE: OnceLock<Mutex<Option<CachedArchive>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

#[derive(Debug, Deserialize)]
struct OfficialArchiveResponse {
    #[serde(default)]
    images: Vec<OfficialImageEntry>,
}

#[derive(Debug, Deserialize)]
struct OfficialImageEntry {
    #[serde(default)]
    startdate: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    copyright: String,
    #[serde(default)]
    title: String,
}

#[derive(Debug, Deserialize)]
struct RandomMirrorResponse {
    #[serde(default)]
    startdate: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    copyright: String,
    #[serde(default)]
    title: String,
}

pub fn normalize_bing_url(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else if trimmed.starts_with('/') {
        format!("https://www.bing.com{trimmed}")
    } else {
        format!("https://www.bing.com/{trimmed}")
    }
}

fn read_meta_file(path: &std::path::Path) -> Option<BingMeta> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str::<BingMeta>(&text).ok()
}

pub fn get_cached_state() -> BingBackgroundState {
    let dir = bing_cache_dir();
    let current_img = dir.join("current.img");
    let current_json = dir.join("current.json");
    let next_img = dir.join("next.img");
    let next_json = dir.join("next.json");

    BingBackgroundState {
        current_path: if current_img.is_file() {
            Some(current_img.to_string_lossy().to_string())
        } else {
            None
        },
        current_meta: read_meta_file(&current_json),
        has_next_cached: next_img.is_file() && next_json.is_file(),
        cache_dir: dir.to_string_lossy().to_string(),
    }
}

async fn fetch_official_meta(locale: &str) -> Result<BingMeta, String> {
    {
        let mut guard = archive_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref mut cached) = *guard {
            if cached.locale.eq_ignore_ascii_case(locale)
                && cached.fetched_at.elapsed() < ARCHIVE_TTL
                && !cached.items.is_empty()
            {
                let item = cached.items[cached.cursor % cached.items.len()].clone();
                cached.cursor = (cached.cursor + 1) % cached.items.len();
                return Ok(item);
            }
        }
    }

    let encoded_locale = utf8_percent_encode(locale, NON_ALPHANUMERIC).to_string();
    let api_url = format!(
        "https://www.bing.com/HPImageArchive.aspx?format=js&idx=0&n=8&mkt={encoded_locale}"
    );
    let raw = fetch_text_with_limit(&api_url, MAX_BING_JSON_BYTES).await?;
    let parsed: OfficialArchiveResponse =
        serde_json::from_str(&raw).map_err(|e| format!("解析 Bing 接口响应失败: {e}"))?;
    let fetched_at_ms = now_ms();
    let items: Vec<BingMeta> = parsed
        .images
        .into_iter()
        .filter(|i| !i.url.trim().is_empty())
        .map(|i| BingMeta {
            startdate: i.startdate,
            title: i.title,
            copyright: i.copyright,
            url: normalize_bing_url(&i.url),
            source: "official".to_string(),
            fetched_at_ms,
        })
        .collect();
    if items.is_empty() {
        return Err("Bing 官方接口未返回有效图片".to_string());
    }

    let first = items[0].clone();
    let mut guard = archive_cache().lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(CachedArchive {
        fetched_at: Instant::now(),
        locale: locale.to_string(),
        items,
        cursor: 1,
    });
    Ok(first)
}

async fn fetch_mirror_meta(date: Option<&str>) -> Result<BingMeta, String> {
    let api_url = match date {
        Some(d) => {
            let clean = d.trim();
            if clean.len() != 8 || !clean.chars().all(|c| c.is_ascii_digit()) {
                return Err("日期格式应为 YYYYMMDD（例如 20261025）".to_string());
            }
            format!("https://bingw.jasonzeng.dev/?date={clean}&format=json")
        }
        None => "https://bingw.jasonzeng.dev/?index=random&format=json".to_string(),
    };
    let raw = fetch_text_with_limit(&api_url, MAX_BING_JSON_BYTES).await?;
    let parsed: RandomMirrorResponse =
        serde_json::from_str(&raw).map_err(|e| format!("解析 Bing 镜像响应失败: {e}"))?;
    if parsed.url.trim().is_empty() {
        return Err("Bing 镜像未返回图片地址".to_string());
    }
    Ok(BingMeta {
        startdate: parsed.startdate,
        title: parsed.title,
        copyright: parsed.copyright,
        url: normalize_bing_url(&parsed.url),
        source: if date.is_some() { "date" } else { "random" }.to_string(),
        fetched_at_ms: now_ms(),
    })
}

async fn download_bing_entry(
    mode: &str,
    locale: &str,
    date: Option<&str>,
) -> Result<(BingMeta, Vec<u8>), String> {
    let meta = if date.is_some() || mode.eq_ignore_ascii_case("random") {
        fetch_mirror_meta(date).await?
    } else {
        fetch_official_meta(locale).await?
    };
    let bytes = download_with_limit(&meta.url, MAX_BING_IMAGE_BYTES).await?;
    Ok((meta, bytes))
}

fn spawn_prefetch_next(mode: String, locale: String) {
    tauri::async_runtime::spawn(async move {
        let dir = bing_cache_dir();
        if let Ok((meta, bytes)) = download_bing_entry(&mode, &locale, None).await {
            if let Ok(meta_json) = serde_json::to_vec_pretty(&meta) {
                let _ = write_bytes_atomic(&dir.join("next.img"), &bytes);
                let _ = write_bytes_atomic(&dir.join("next.json"), &meta_json);
            }
        }
    });
}

pub async fn fetch_next_and_prefetch(
    prefs: &LauncherPrefs,
    date: Option<String>,
    force_network: bool,
) -> Result<BingBackgroundState, String> {
    if !prefs.is_bing_background_enabled {
        return Err("Bing 每日壁纸尚未开启，请在界面中手动启用后再联网获取".to_string());
    }

    let dir = bing_cache_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建 Bing 缓存目录失败: {e}"))?;
    let current_img = dir.join("current.img");
    let current_json = dir.join("current.json");
    let next_img = dir.join("next.img");
    let next_json = dir.join("next.json");

    let clean_date = date.as_deref().map(str::trim).filter(|s| !s.is_empty());

    if clean_date.is_none() && !force_network && next_img.is_file() && next_json.is_file() {
        let img_bytes = fs::read(&next_img).map_err(|e| format!("读取 Bing 缓存图片失败: {e}"))?;
        let json_bytes = fs::read(&next_json).map_err(|e| format!("读取 Bing 缓存元数据失败: {e}"))?;
        write_bytes_atomic(&current_img, &img_bytes)?;
        write_bytes_atomic(&current_json, &json_bytes)?;
        let _ = fs::remove_file(&next_img);
        let _ = fs::remove_file(&next_json);

        spawn_prefetch_next(prefs.bing_mode.clone(), prefs.bing_locale.clone());
        return Ok(get_cached_state());
    }

    let (meta, bytes) =
        download_bing_entry(&prefs.bing_mode, &prefs.bing_locale, clean_date).await?;
    let meta_json = serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?;
    write_bytes_atomic(&current_img, &bytes)?;
    write_bytes_atomic(&current_json, &meta_json)?;

    if clean_date.is_none() {
        spawn_prefetch_next(prefs.bing_mode.clone(), prefs.bing_locale.clone());
    }

    Ok(get_cached_state())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_relative_and_absolute_urls() {
        assert_eq!(
            normalize_bing_url("/th?id=OHR.Test_1920x1080.jpg"),
            "https://www.bing.com/th?id=OHR.Test_1920x1080.jpg"
        );
        assert_eq!(
            normalize_bing_url("https://www.bing.com/th?id=OHR.Abs.jpg"),
            "https://www.bing.com/th?id=OHR.Abs.jpg"
        );
    }
}
