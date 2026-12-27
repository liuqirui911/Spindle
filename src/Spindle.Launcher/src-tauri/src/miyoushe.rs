use crate::background::{cache_root, now_ms, write_bytes_atomic};
use crate::models::{MiyousheNewsFeed, MiyousheNewsItem};
use chrono::{DateTime, Local};
use reqwest::Client;
use serde_json::Value;
use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub const SOURCE_URL: &str = "https://www.miyoushe.com/ys/home/28";
const API_BASE: &str = "https://bbs-api-static.miyoushe.com/painter/wapi/getNewsList";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const CACHE_TTL_MS: u64 = 10 * 60 * 1000;
const PAGE_SIZE: usize = 6;

fn build_client() -> Result<Client, String> {
    Client::builder()
        .user_agent(USER_AGENT)
        .local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("创建米游社 HTTP 客户端失败: {e}"))
}

fn memory_cache() -> &'static Mutex<Option<MiyousheNewsFeed>> {
    static CACHE: OnceLock<Mutex<Option<MiyousheNewsFeed>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn disk_cache_path() -> PathBuf {
    cache_root().join("miyoushe_news.json")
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

pub fn parse_news_list_json(raw: &str, category: &str) -> Result<Vec<MiyousheNewsItem>, String> {
    let root: Value =
        serde_json::from_str(raw).map_err(|e| format!("解析米游社 JSON 失败: {e}"))?;
    let retcode = root.get("retcode").and_then(|v| v.as_i64()).unwrap_or(-1);
    if retcode != 0 {
        let msg = root
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");
        return Err(format!("米游社接口错误 (retcode={retcode}): {msg}"));
    }

    let list = root
        .pointer("/data/list")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "米游社响应缺少 data.list".to_string())?;

    let mut items = Vec::new();
    for entry in list {
        let Some(post) = entry.get("post") else {
            continue;
        };
        let post_id = parse_post_id(post.get("post_id"));
        let subject = post
            .get("subject")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if post_id.is_empty() || subject.is_empty() {
            continue;
        }
        let created_at = post
            .get("created_at")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let cover = post
            .get("cover")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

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
) -> Result<Vec<MiyousheNewsItem>, String> {
    let url = format!(
        "{API_BASE}?client_type=4&gids=2&page_size={PAGE_SIZE}&type={news_type}"
    );
    let resp = client
        .get(&url)
        .header("Referer", SOURCE_URL)
        .send()
        .await
        .map_err(|e| format!("请求米游社 [{category}] 失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "米游社 [{category}] 返回 HTTP {}",
            resp.status().as_u16()
        ));
    }
    let text = resp
        .text()
        .await
        .map_err(|e| format!("读取米游社 [{category}] 响应失败: {e}"))?;
    parse_news_list_json(&text, category)
}

fn load_disk_cache() -> Option<MiyousheNewsFeed> {
    let raw = fs::read_to_string(disk_cache_path()).ok()?;
    let mut feed: MiyousheNewsFeed = serde_json::from_str(&raw).ok()?;
    feed.from_cache = true;
    Some(feed)
}

fn save_disk_cache(feed: &MiyousheNewsFeed) {
    let path = disk_cache_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec(feed) {
        let _ = write_bytes_atomic(&path, &bytes);
    }
}

pub async fn fetch_news_feed(force_refresh: bool) -> Result<MiyousheNewsFeed, String> {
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

    let client = build_client()?;
    let (act_res, ann_res, info_res) = futures_util::join!(
        fetch_category(&client, 2, "activity"),
        fetch_category(&client, 1, "announce"),
        fetch_category(&client, 3, "info"),
    );

    let any_ok = act_res.is_ok() || ann_res.is_ok() || info_res.is_ok();
    if !any_ok {
        if let Some(cached) = load_disk_cache() {
            if let Ok(mut guard) = memory_cache().lock() {
                *guard = Some(cached.clone());
            }
            return Ok(cached);
        }
        let first_err = act_res
            .err()
            .or_else(|| ann_res.err())
            .or_else(|| info_res.err())
            .unwrap_or_else(|| "无法获取米游社资讯".to_string());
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
    save_disk_cache(&feed);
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
        assert!(err.contains("retcode=-1"));
        assert!(err.contains("forbidden"));
    }
}
