use crate::config::{BBS_STATIC_BASE, USER_AGENT_WEB};
use crate::error::MysError;
use crate::models::{MiyousheNewsFeed, MiyousheNewsItem};
use chrono::{DateTime, Local};
use reqwest::Client;
use serde_json::Value;
use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const SOURCE_URL: &str = "https://www.miyoushe.com/ys/home/28";
const NEWS_LIST_PATH: &str = "/painter/wapi/getNewsList";
const CACHE_TTL_MS: u64 = 10 * 60 * 1000;
const PAGE_SIZE: usize = 6;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn memory_cache() -> &'static Mutex<Option<MiyousheNewsFeed>> {
    static CACHE: OnceLock<Mutex<Option<MiyousheNewsFeed>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn build_news_client() -> Result<Client, MysError> {
    Client::builder()
        .user_agent(USER_AGENT_WEB)
        .local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| MysError::Http(format!("创建米游社资讯 HTTP 客户端失败: {e}")))
}

fn format_date_label(created_at: i64) -> String {
    if created_at <= 0 {
        return "--/--".to_string();
    }
    DateTime::from_timestamp(created_at, 0)
        .map(|dt| dt.with_timezone(&Local).format("%m/%d").to_string())
        .unwrap_or_else(|| "--/--".to_string())
}

fn parse_post_id(val: Option<&Value>) -> String {
    match val {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// Parse a `painter/wapi/getNewsList` JSON payload into normalized [`MiyousheNewsItem`] records.
pub fn parse_news_list_json(raw: &str, category: &str) -> Result<Vec<MiyousheNewsItem>, MysError> {
    let root: Value = serde_json::from_str(raw).map_err(|e| MysError::Json(e.to_string()))?;
    let retcode = root.get("retcode").and_then(Value::as_i64).unwrap_or(-1);
    if retcode != 0 {
        let msg = root
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        return Err(MysError::from_retcode(retcode, msg));
    }

    let list = root
        .pointer("/data/list")
        .and_then(Value::as_array)
        .ok_or_else(|| MysError::Json("米游社响应缺少 data.list".to_string()))?;

    let mut items = Vec::new();
    for entry in list {
        let Some(post) = entry.get("post") else {
            continue;
        };
        let post_id = parse_post_id(post.get("post_id"));
        let subject = post
            .get("subject")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if post_id.is_empty() || subject.is_empty() {
            continue;
        }
        let created_at = post.get("created_at").and_then(Value::as_i64).unwrap_or(0);
        let cover = post
            .get("cover")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        items.push(MiyousheNewsItem {
            url: format!("https://www.miyoushe.com/ys/article/{post_id}"),
            post_id,
            subject,
            created_at,
            date_label: format_date_label(created_at),
            cover,
            category: category.to_string(),
        });
    }

    Ok(items)
}

async fn fetch_category(
    client: &Client,
    news_type: u8,
    category: &str,
) -> Result<Vec<MiyousheNewsItem>, MysError> {
    let url = format!(
        "{BBS_STATIC_BASE}{NEWS_LIST_PATH}?client_type=4&gids=2&page_size={PAGE_SIZE}&type={news_type}"
    );
    let resp = client
        .get(&url)
        .header("Referer", SOURCE_URL)
        .send()
        .await
        .map_err(|e| MysError::Http(format!("请求米游社 [{category}] 失败: {e}")))?;
    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| MysError::Http(format!("读取米游社 [{category}] 响应失败: {e}")))?;
    if !status.is_success() {
        return Err(MysError::HttpStatus {
            status: status.as_u16(),
            body: text,
        });
    }
    parse_news_list_json(&text, category)
}

fn load_disk_cache(cache_path: &Path) -> Option<MiyousheNewsFeed> {
    let raw = fs::read_to_string(cache_path).ok()?;
    let mut feed: MiyousheNewsFeed = serde_json::from_str(&raw).ok()?;
    feed.from_cache = true;
    Some(feed)
}

fn save_disk_cache(cache_path: &Path, feed: &MiyousheNewsFeed) {
    if let Some(parent) = cache_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec(feed) {
        let tmp = cache_path.with_extension("tmp");
        if fs::write(&tmp, &bytes).is_ok() {
            let _ = fs::rename(&tmp, cache_path);
        }
    }
}

/// Fetch official Genshin Impact news (活动 / 公告 / 资讯) with 10-minute memory cache
/// and optional atomic disk cache fallback.
pub async fn fetch_news_feed(
    cache_path: Option<&Path>,
    force_refresh: bool,
) -> Result<MiyousheNewsFeed, MysError> {
    let now = now_ms();
    if !force_refresh {
        if let Ok(guard) = memory_cache().lock() {
            if let Some(ref cached) = *guard {
                if now.saturating_sub(cached.fetched_at_ms) < CACHE_TTL_MS {
                    return Ok(cached.clone());
                }
            }
        }
    }

    let client = build_news_client()?;
    let (act_res, ann_res, info_res) = futures_util::join!(
        fetch_category(&client, 2, "activity"),
        fetch_category(&client, 1, "announce"),
        fetch_category(&client, 3, "info"),
    );

    let any_ok = act_res.is_ok() || ann_res.is_ok() || info_res.is_ok();
    if !any_ok {
        if let Some(path) = cache_path {
            if let Some(cached) = load_disk_cache(path) {
                if let Ok(mut guard) = memory_cache().lock() {
                    *guard = Some(cached.clone());
                }
                return Ok(cached);
            }
        }
        let first_err = act_res
            .err()
            .or_else(|| ann_res.err())
            .or_else(|| info_res.err())
            .unwrap_or_else(|| MysError::Http("无法获取米游社资讯".to_string()));
        return Err(first_err);
    }

    let feed = MiyousheNewsFeed {
        activity: act_res.unwrap_or_default(),
        announce: ann_res.unwrap_or_default(),
        info: info_res.unwrap_or_default(),
        fetched_at_ms: now,
        source_url: SOURCE_URL.to_string(),
        from_cache: false,
    };

    if let Ok(mut guard) = memory_cache().lock() {
        *guard = Some(feed.clone());
    }
    if let Some(path) = cache_path {
        save_disk_cache(path, &feed);
    }
    Ok(feed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_miyoushe_news_list_and_builds_article_urls() {
        let sample = r#"{
            "retcode": 0,
            "message": "OK",
            "data": {
                "list": [
                    {
                        "post": {
                            "post_id": "80508964",
                            "subject": "「提瓦特拼好豆」原神拼豆创作征集活动开启！",
                            "created_at": 1798159810,
                            "cover": "https://upload-bbs.miyoushe.com/sample.png"
                        }
                    },
                    {
                        "post": {
                            "post_id": 80313163,
                            "subject": "【米游币兑换中心】原神商品上新！",
                            "created_at": 1797415210,
                            "cover": ""
                        }
                    }
                ]
            }
        }"#;

        let items = parse_news_list_json(sample, "activity").expect("parse ok");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].post_id, "80508964");
        assert_eq!(
            items[0].subject,
            "「提瓦特拼好豆」原神拼豆创作征集活动开启！"
        );
        assert_eq!(
            items[0].url,
            "https://www.miyoushe.com/ys/article/80508964"
        );
        assert_eq!(items[0].category, "activity");
        assert_eq!(
            items[0].cover.as_deref(),
            Some("https://upload-bbs.miyoushe.com/sample.png")
        );
        assert_eq!(items[0].date_label.len(), 5);
        assert!(items[0].date_label.contains('/'));

        assert_eq!(items[1].post_id, "80313163");
        assert_eq!(
            items[1].url,
            "https://www.miyoushe.com/ys/article/80313163"
        );
        assert!(items[1].cover.is_none());
    }

    #[test]
    fn rejects_nonzero_miyoushe_retcode() {
        let sample = r#"{"retcode": -1, "message": "forbidden", "data": {}}"#;
        let err = parse_news_list_json(sample, "announce").expect_err("should fail");
        assert_eq!(err.retcode(), Some(-1));
        assert!(err.to_string().contains("forbidden"));
    }
}
