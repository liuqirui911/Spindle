use super::{download_with_limit, fetch_text_with_limit, hoyoverse_cache_dir, write_bytes_atomic};
use crate::models::{HoyoverseBackgroundItem, HoyoverseCatalog, LauncherPrefs};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_JSON_BYTES: usize = 4 * 1024 * 1024;
const MAX_IMAGE_BYTES: usize = 30 * 1024 * 1024;
const MAX_VIDEO_BYTES: usize = 80 * 1024 * 1024;

pub const CN_API_URL: &str =
    "https://hyp-api.mihoyo.com/hyp/hyp-connect/api/getAllGameBasicInfo?launcher_id=jGHBHlcOq1&language=zh-cn&game_id=1Z8W5NHUQb";

pub fn resolve_api_url(prefs: &LauncherPrefs) -> String {
    if let Some(ref custom) = prefs.custom_background_api_url {
        let trimmed = custom.trim();
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            return trimmed.to_string();
        }
    }
    if prefs.hoyoverse_region.eq_ignore_ascii_case("global") {
        let lang = if prefs.hoyoverse_language.trim().is_empty() {
            "zh-cn"
        } else {
            prefs.hoyoverse_language.trim()
        };
        let encoded = utf8_percent_encode(lang, NON_ALPHANUMERIC).to_string();
        format!(
            "https://sg-hyp-api.hoyoverse.com/hyp/hyp-connect/api/getAllGameBasicInfo?launcher_id=VYTpXlbWo8&game_id=gopR6Cufr3&language={encoded}"
        )
    } else {
        CN_API_URL.to_string()
    }
}

pub fn compute_json_md5(raw: &str) -> String {
    format!("{:x}", md5::compute(raw.as_bytes()))
}

fn extension_from_url(url: &str, fallback: &str) -> String {
    let without_query = url.split('?').next().unwrap_or(url);
    let ext = Path::new(without_query)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "webp" | "png" | "jpg" | "jpeg" | "bmp" | "webm" | "mp4" | "mov" => ext,
        _ => fallback.to_string(),
    }
}

fn media_cache_path(url: &str, fallback_ext: &str) -> PathBuf {
    let hash = format!("{:x}", md5::compute(url.as_bytes()));
    let ext = extension_from_url(url, fallback_ext);
    hoyoverse_cache_dir().join(format!("{hash}.{ext}"))
}

pub fn parse_backgrounds_json(raw: &str) -> Result<Vec<HoyoverseBackgroundItem>, String> {
    let root: Value =
        serde_json::from_str(raw).map_err(|e| format!("解析背景 API JSON 失败: {e}"))?;

    let backgrounds = root
        .pointer("/data/game_info_list/0/backgrounds")
        .or_else(|| root.get("backgrounds"))
        .and_then(|v| v.as_array())
        .ok_or_else(|| "响应中未找到 backgrounds[] 字段".to_string())?;

    let mut items = Vec::new();
    for bg in backgrounds {
        let id = bg
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let image_url = bg
            .pointer("/background/url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if id.is_empty() || image_url.is_empty() {
            continue;
        }
        let bg_type = bg
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("BACKGROUND_TYPE_UNSPECIFIED")
            .to_string();
        let video_url = bg
            .pointer("/video/url")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let theme_url = bg
            .pointer("/theme/url")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        let img_cache = media_cache_path(&image_url, "webp");
        let vid_cache = video_url.as_deref().map(|u| media_cache_path(u, "webm"));

        items.push(HoyoverseBackgroundItem {
            id,
            bg_type,
            image_url,
            video_url,
            theme_url,
            cached_image_path: if img_cache.is_file() {
                Some(img_cache.to_string_lossy().to_string())
            } else {
                None
            },
            cached_video_path: vid_cache
                .filter(|p| p.is_file())
                .map(|p| p.to_string_lossy().to_string()),
        });
    }

    if items.is_empty() {
        return Err("backgrounds[] 中没有可用的背景项".to_string());
    }
    Ok(items)
}

pub fn apply_hash_check(
    prefs: &mut LauncherPrefs,
    new_hash: &str,
    items: &[HoyoverseBackgroundItem],
) -> bool {
    let changed = prefs.background_json_hash.as_deref() != Some(new_hash);
    if changed {
        prefs.background_json_hash = Some(new_hash.to_string());
        prefs.hoyoverse_selected_id = items.first().map(|i| i.id.clone());
    } else if prefs
        .hoyoverse_selected_id
        .as_deref()
        .map(|sel| !items.iter().any(|i| i.id == sel))
        .unwrap_or(true)
    {
        prefs.hoyoverse_selected_id = items.first().map(|i| i.id.clone());
    }
    changed
}

pub async fn fetch_catalog(
    prefs: &mut LauncherPrefs,
    force_refresh: bool,
) -> Result<(HoyoverseCatalog, bool), String> {
    let dir = hoyoverse_cache_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建 BackgroundCache 目录失败: {e}"))?;
    let json_path = dir.join("backgrounds.json");
    let api_url = resolve_api_url(prefs);

    let (raw, fetched_fresh) = if !force_refresh && json_path.is_file() {
        let cached =
            fs::read_to_string(&json_path).map_err(|e| format!("读取背景 JSON 缓存失败: {e}"))?;
        (cached, false)
    } else {
        let text = fetch_text_with_limit(&api_url, MAX_JSON_BYTES).await?;
        write_bytes_atomic(&json_path, text.as_bytes())?;
        (text, true)
    };

    let items = parse_backgrounds_json(&raw)?;
    let json_hash = compute_json_md5(&raw);
    let hash_changed = apply_hash_check(prefs, &json_hash, &items);

    let catalog = HoyoverseCatalog {
        region: prefs.hoyoverse_region.clone(),
        api_url,
        json_hash,
        hash_changed,
        selected_id: prefs.hoyoverse_selected_id.clone(),
        items,
        cache_dir: dir.to_string_lossy().to_string(),
    };
    Ok((catalog, fetched_fresh || hash_changed))
}

pub async fn ensure_item_media(
    item: &HoyoverseBackgroundItem,
    download_video: bool,
) -> Result<HoyoverseBackgroundItem, String> {
    let mut updated = item.clone();

    let img_path = media_cache_path(&item.image_url, "webp");
    if !img_path.is_file() {
        let bytes = download_with_limit(&item.image_url, MAX_IMAGE_BYTES).await?;
        write_bytes_atomic(&img_path, &bytes)?;
    }
    updated.cached_image_path = Some(img_path.to_string_lossy().to_string());

    if download_video && item.bg_type == "BACKGROUND_TYPE_VIDEO" {
        if let Some(ref vid_url) = item.video_url {
            let vid_path = media_cache_path(vid_url, "webm");
            if !vid_path.is_file() {
                let bytes = download_with_limit(vid_url, MAX_VIDEO_BYTES).await?;
                write_bytes_atomic(&vid_path, &bytes)?;
            }
            updated.cached_video_path = Some(vid_path.to_string_lossy().to_string());
        }
    }

    Ok(updated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_official_cn_and_video_backgrounds() {
        let sample = r#"{
            "retcode": 0,
            "message": "OK",
            "data": {
                "game_info_list": [{
                    "game": { "id": "1Z8W5NHUQb", "biz": "hk4e_cn" },
                    "backgrounds": [
                        {
                            "id": "vid1",
                            "type": "BACKGROUND_TYPE_VIDEO",
                            "background": { "url": "https://example.com/a.webp" },
                            "video": { "url": "https://example.com/a.webm" },
                            "theme": { "url": "https://example.com/theme.webp" }
                        },
                        {
                            "id": "img1",
                            "type": "BACKGROUND_TYPE_UNSPECIFIED",
                            "background": { "url": "https://example.com/b.webp" },
                            "video": { "url": "" },
                            "theme": { "url": "" }
                        }
                    ]
                }]
            }
        }"#;
        let items = parse_backgrounds_json(sample).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "vid1");
        assert_eq!(items[0].bg_type, "BACKGROUND_TYPE_VIDEO");
        assert_eq!(
            items[0].video_url.as_deref(),
            Some("https://example.com/a.webm")
        );
        assert_eq!(items[1].id, "img1");
        assert!(items[1].video_url.is_none());
    }

    #[test]
    fn md5_hash_change_triggers_reset() {
        let mut prefs = LauncherPrefs::default();
        prefs.background_json_hash = Some("old_hash".to_string());
        prefs.hoyoverse_selected_id = Some("old_id".to_string());

        let items = vec![
            HoyoverseBackgroundItem {
                id: "new_first".to_string(),
                bg_type: "BACKGROUND_TYPE_VIDEO".to_string(),
                image_url: "https://example.com/1.webp".to_string(),
                video_url: None,
                theme_url: None,
                cached_image_path: None,
                cached_video_path: None,
            },
            HoyoverseBackgroundItem {
                id: "new_second".to_string(),
                bg_type: "BACKGROUND_TYPE_UNSPECIFIED".to_string(),
                image_url: "https://example.com/2.webp".to_string(),
                video_url: None,
                theme_url: None,
                cached_image_path: None,
                cached_video_path: None,
            },
        ];

        assert!(apply_hash_check(&mut prefs, "new_hash", &items));
        assert_eq!(prefs.background_json_hash.as_deref(), Some("new_hash"));
        assert_eq!(prefs.hoyoverse_selected_id.as_deref(), Some("new_first"));

        prefs.hoyoverse_selected_id = Some("new_second".to_string());
        assert!(!apply_hash_check(&mut prefs, "new_hash", &items));
        assert_eq!(prefs.hoyoverse_selected_id.as_deref(), Some("new_second"));
    }
}
