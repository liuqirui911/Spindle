use crate::client::MysClient;
use crate::config::{GACHA_API_CN_BASE, GACHA_API_OS_BASE};
use crate::ds::DsType;
use crate::error::MysError;
use crate::models::ApiEnvelope;
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;
use std::time::Duration;

const QUERY_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// Canonical Genshin Impact wish banner types and display names (UIGF display/stats buckets).
pub const GENSHIN_GACHA_POOLS: &[(&str, &str)] = &[
    ("301", "角色活动祈愿"),
    ("302", "武器活动祈愿"),
    ("200", "常驻祈愿"),
    ("500", "集录祈愿"),
    ("100", "新手祈愿"),
];

/// Wish banner types queried during sync (includes `"400"` fallback, normalized into `"301"`).
pub const GENSHIN_GACHA_FETCH_POOLS: &[(&str, &str)] = &[
    ("301", "角色活动祈愿"),
    ("400", "角色活动祈愿-2"),
    ("302", "武器活动祈愿"),
    ("200", "常驻祈愿"),
    ("500", "集录祈愿"),
    ("100", "新手祈愿"),
];

/// Normalize `gacha_type` according to UIGF (`"400"` dual-banner merges into `"301"`).
pub fn normalize_uigf_gacha_type(gacha_type: &str) -> String {
    let trimmed = gacha_type.trim();
    if trimmed == "400" {
        "301".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Game `authkey` issued by `/binding/api/genAuthKey`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameAuthKey {
    pub authkey: String,
    pub authkey_ver: i64,
    pub sign_type: i64,
}

impl fmt::Debug for GameAuthKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GameAuthKey")
            .field("authkey", &"[REDACTED]")
            .field("authkey_ver", &self.authkey_ver)
            .field("sign_type", &self.sign_type)
            .finish()
    }
}

/// Parsed parameters required to query `/gacha_info/api/getGachaLog`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GachaUrlConfig {
    pub api_base: String,
    pub authkey: String,
    pub authkey_ver: String,
    pub sign_type: String,
    pub auth_appid: String,
    pub lang: String,
    pub game_biz: String,
    pub region: Option<String>,
}

impl fmt::Debug for GachaUrlConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GachaUrlConfig")
            .field("api_base", &self.api_base)
            .field("authkey", &"[REDACTED]")
            .field("authkey_ver", &self.authkey_ver)
            .field("sign_type", &self.sign_type)
            .field("auth_appid", &self.auth_appid)
            .field("lang", &self.lang)
            .field("game_biz", &self.game_biz)
            .field("region", &self.region)
            .finish()
    }
}

/// Single wish history entry returned by `/gacha_info/api/getGachaLog`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GachaLogItem {
    #[serde(default)]
    pub uid: String,
    #[serde(default)]
    pub gacha_type: String,
    #[serde(default)]
    pub item_id: String,
    #[serde(default)]
    pub count: String,
    #[serde(default)]
    pub time: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub lang: String,
    #[serde(default)]
    pub item_type: String,
    #[serde(default)]
    pub rank_type: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub uigf_gacha_type: String,
}

#[derive(Serialize)]
struct GenAuthKeyBody<'a> {
    auth_appid: &'a str,
    game_biz: &'a str,
    game_uid: Value,
    region: &'a str,
}

fn parse_query_params_preserve_plus(url: &str) -> Vec<(String, String)> {
    let Some((_, rest)) = url.split_once('?') else {
        return Vec::new();
    };
    let query = rest.split('#').next().unwrap_or(rest);
    query
        .split('&')
        .filter_map(|seg| {
            let (k, v) = seg.split_once('=')?;
            // Preserve literal `+` in base64 authkeys; do NOT convert `+` to spaces.
            let dk = percent_decode_str(k).decode_utf8_lossy().into_owned();
            let dv = percent_decode_str(v).decode_utf8_lossy().into_owned();
            Some((dk, dv))
        })
        .collect()
}

fn split_scheme_and_host_port(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme_lower = if scheme.eq_ignore_ascii_case("https") {
        "https"
    } else if scheme.eq_ignore_ascii_case("http") {
        "http"
    } else {
        return None;
    };
    let host_port = rest
        .split(['/', '?', '#'])
        .next()
        .filter(|s| !s.is_empty())?;
    Some((scheme_lower, host_port))
}

fn host_only(host_port: &str) -> String {
    host_port
        .split(':')
        .next()
        .unwrap_or(host_port)
        .to_ascii_lowercase()
}

fn is_allowed_gacha_host(host: &str) -> bool {
    host == "mihoyo.com"
        || host.ends_with(".mihoyo.com")
        || host == "hoyoverse.com"
        || host.ends_with(".hoyoverse.com")
        || host == "127.0.0.1"
        || host == "localhost"
}

/// Parse a Genshin Impact wish history URL (`webstatic` or `getGachaLog`) into [`GachaUrlConfig`].
pub fn parse_gacha_url(raw_url: &str) -> Result<GachaUrlConfig, MysError> {
    let trimmed = raw_url.trim();
    let Some((scheme, host_port)) = split_scheme_and_host_port(trimmed) else {
        return Err(MysError::InvalidConfig(
            "不是有效的抽卡记录链接（缺少 http/https 协议或主机名）".to_string(),
        ));
    };
    let host = host_only(host_port);
    if !is_allowed_gacha_host(&host) {
        return Err(MysError::InvalidConfig(
            "仅支持米哈游 / HoYoverse 官方抽卡记录链接".to_string(),
        ));
    }

    let params = parse_query_params_preserve_plus(trimmed);
    let get = |key: &str| {
        params
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
            .filter(|v| !v.is_empty())
    };

    let authkey = get("authkey")
        .ok_or_else(|| MysError::InvalidConfig("抽卡链接缺少 authkey 参数".to_string()))?
        .to_string();
    let region = get("region").map(ToOwned::to_owned);
    let is_os = host.contains("hoyoverse.com")
        || region.as_deref().is_some_and(|r| r.starts_with("os_"));

    let authkey_ver = get("authkey_ver").unwrap_or("1").to_string();
    let sign_type = get("sign_type").unwrap_or("2").to_string();
    let auth_appid = get("auth_appid").unwrap_or("webview_gacha").to_string();
    let lang = get("lang").unwrap_or("zh-cn").to_string();
    let game_biz = get("game_biz")
        .unwrap_or(if is_os { "hk4e_global" } else { "hk4e_cn" })
        .to_string();

    let api_base = if host == "127.0.0.1" || host == "localhost" {
        format!("{scheme}://{host_port}")
    } else if is_os {
        GACHA_API_OS_BASE.to_string()
    } else {
        GACHA_API_CN_BASE.to_string()
    };

    Ok(GachaUrlConfig {
        api_base,
        authkey,
        authkey_ver,
        sign_type,
        auth_appid,
        lang,
        game_biz,
        region,
    })
}

fn find_bytes(haystack: &[u8], needle: &[u8], start: usize) -> Option<usize> {
    if needle.is_empty() || start + needle.len() > haystack.len() {
        return None;
    }
    haystack[start..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|rel| start + rel)
}

/// Extract the newest valid Genshin gacha history URL from Chromium `Cache_Data/data_2` bytes.
pub fn extract_gacha_url_from_cache_bytes(bytes: &[u8]) -> Option<String> {
    let mut latest: Option<String> = None;

    for prefix in [b"1/0/https://" as &[u8], b"https://"] {
        let mut pos = 0usize;
        while let Some(found) = find_bytes(bytes, prefix, pos) {
            let url_start = if prefix.starts_with(b"1/0/") {
                found + 4
            } else {
                found
            };
            let mut url_end = url_start;
            while url_end < bytes.len() {
                let b = bytes[url_end];
                if b <= 0x20 || b >= 0x7f {
                    break;
                }
                url_end += 1;
            }
            if url_end > url_start {
                if let Ok(candidate) = std::str::from_utf8(&bytes[url_start..url_end]) {
                    let is_gacha = candidate.contains("authkey=")
                        && (candidate.contains("gacha_info/api/getGachaLog")
                            || candidate.contains("e20190909gacha"));
                    if is_gacha && parse_gacha_url(candidate).is_ok() {
                        latest = Some(candidate.to_string());
                    }
                }
            }
            pos = url_end.max(found + 1);
        }
        if latest.is_some() {
            return latest;
        }
    }

    None
}

impl MysClient {
    /// Request a temporary game `authkey` via `POST /binding/api/genAuthKey` (`DS_V1`).
    pub async fn gen_auth_key(
        &self,
        game_uid: &str,
        region: &str,
        game_biz: &str,
        auth_appid: &str,
    ) -> Result<GameAuthKey, MysError> {
        let has_ready = self
            .credentials()
            .is_some_and(|c| c.is_bbs_ready());
        if !has_ready {
            return Err(MysError::InvalidConfig(
                "当前米游社账号缺少有效 stoken 凭证".to_string(),
            ));
        }
        let uid_trimmed = game_uid.trim();
        let uid_val = match uid_trimmed.parse::<i64>() {
            Ok(n) => Value::Number(n.into()),
            Err(_) => Value::String(uid_trimmed.to_string()),
        };
        let body = serde_json::to_string(&GenAuthKeyBody {
            auth_appid: if auth_appid.trim().is_empty() {
                "webview_gacha"
            } else {
                auth_appid.trim()
            },
            game_biz: if game_biz.trim().is_empty() {
                "hk4e_cn"
            } else {
                game_biz.trim()
            },
            game_uid: uid_val,
            region: region.trim(),
        })
        .map_err(|e| MysError::Json(e.to_string()))?;

        let data = self
            .send_signed_request(
                &self.config().takumi_base_url,
                Method::POST,
                "/binding/api/genAuthKey",
                &[],
                Some(&body),
                DsType::V1,
                None,
            )
            .await?;

        let authkey = data
            .get("authkey")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if authkey.is_empty() {
            return Err(MysError::Json(
                "genAuthKey 响应缺少 data.authkey".to_string(),
            ));
        }
        let authkey_ver = data.get("authkey_ver").and_then(Value::as_i64).unwrap_or(1);
        let sign_type = data.get("sign_type").and_then(Value::as_i64).unwrap_or(2);
        Ok(GameAuthKey {
            authkey,
            authkey_ver,
            sign_type,
        })
    }

    /// Convert a [`GameAuthKey`] into a [`GachaUrlConfig`] targeting the matching CN/OS endpoint.
    pub fn gacha_config_from_auth_key(
        &self,
        key: &GameAuthKey,
        region: &str,
        game_biz: &str,
    ) -> GachaUrlConfig {
        let is_os = region.starts_with("os_") || game_biz.contains("global");
        let api_base = if is_os {
            self.config().gacha_os_base_url.trim_end_matches('/')
        } else {
            self.config().gacha_cn_base_url.trim_end_matches('/')
        }
        .to_string();
        let biz = if game_biz.trim().is_empty() {
            if is_os { "hk4e_global" } else { "hk4e_cn" }
        } else {
            game_biz.trim()
        }
        .to_string();
        GachaUrlConfig {
            api_base,
            authkey: key.authkey.clone(),
            authkey_ver: key.authkey_ver.to_string(),
            sign_type: key.sign_type.to_string(),
            auth_appid: "webview_gacha".to_string(),
            lang: "zh-cn".to_string(),
            game_biz: biz,
            region: if region.trim().is_empty() {
                None
            } else {
                Some(region.trim().to_string())
            },
        }
    }

    /// Fetch a single page of wish logs from `{api_base}/gacha_info/api/getGachaLog`.
    ///
    /// Automatically retries up to 3 times on `retcode = -110` (rate limit).
    pub async fn fetch_gacha_log_page(
        &self,
        cfg: &GachaUrlConfig,
        gacha_type: &str,
        page: u32,
        size: u32,
        end_id: &str,
    ) -> Result<(Vec<GachaLogItem>, Option<String>), MysError> {
        let base = cfg.api_base.trim_end_matches('/');
        let encoded_authkey = utf8_percent_encode(&cfg.authkey, QUERY_ENCODE_SET).to_string();
        let mut query_parts = vec![
            format!(
                "authkey_ver={}",
                utf8_percent_encode(&cfg.authkey_ver, QUERY_ENCODE_SET)
            ),
            format!(
                "sign_type={}",
                utf8_percent_encode(&cfg.sign_type, QUERY_ENCODE_SET)
            ),
            format!(
                "auth_appid={}",
                utf8_percent_encode(&cfg.auth_appid, QUERY_ENCODE_SET)
            ),
            "init_type=301".to_string(),
            format!(
                "gacha_type={}",
                utf8_percent_encode(gacha_type, QUERY_ENCODE_SET)
            ),
            format!("lang={}", utf8_percent_encode(&cfg.lang, QUERY_ENCODE_SET)),
            format!(
                "game_biz={}",
                utf8_percent_encode(&cfg.game_biz, QUERY_ENCODE_SET)
            ),
            format!("page={page}"),
            format!("size={size}"),
            format!(
                "end_id={}",
                utf8_percent_encode(end_id, QUERY_ENCODE_SET)
            ),
            format!("authkey={encoded_authkey}"),
        ];
        if let Some(ref reg) = cfg.region {
            if !reg.trim().is_empty() {
                query_parts.push(format!(
                    "region={}",
                    utf8_percent_encode(reg.trim(), QUERY_ENCODE_SET)
                ));
            }
        }
        let url = format!("{base}/gacha_info/api/getGachaLog?{}", query_parts.join("&"));

        let retry_delays_ms = [1200_u64, 2000, 3000, 4500, 6000];
        let mut attempt = 0usize;
        loop {
            let resp = self
                .http()
                .get(&url)
                .send()
                .await
                .map_err(|e| MysError::Http(format!("请求抽卡记录失败: {e}")))?;
            let status = resp.status();
            let text = resp
                .text()
                .await
                .map_err(|e| MysError::Http(format!("读取抽卡记录响应失败: {e}")))?;
            if !status.is_success() {
                return Err(MysError::HttpStatus {
                    status: status.as_u16(),
                    body: text,
                });
            }
            let env: ApiEnvelope<Value> =
                serde_json::from_str(&text).map_err(|e| MysError::Json(e.to_string()))?;
            match env.retcode {
                0 => {
                    let data = env.data.unwrap_or(Value::Null);
                    let region = data
                        .get("region")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned);
                    let list_val = data
                        .get("list")
                        .cloned()
                        .unwrap_or_else(|| Value::Array(Vec::new()));
                    let mut items: Vec<GachaLogItem> =
                        serde_json::from_value(list_val).map_err(|e| MysError::Json(e.to_string()))?;
                    for item in &mut items {
                        item.uigf_gacha_type = normalize_uigf_gacha_type(&item.gacha_type);
                    }
                    return Ok((items, region));
                }
                -110 if attempt < retry_delays_ms.len() => {
                    let delay = retry_delays_ms[attempt];
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                -101 => {
                    return Err(MysError::AuthExpired(
                        "抽卡 Authkey 已过期，请重新获取".to_string(),
                    ));
                }
                -100 => {
                    return Err(MysError::AuthExpired("抽卡 Authkey 无效".to_string()));
                }
                other => {
                    return Err(MysError::from_retcode(other, env.message));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::MysCredentials;
    use crate::config::MysConfig;
    use std::collections::BTreeMap;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_sequence_server(
        responses: Vec<String>,
    ) -> (String, tokio::task::JoinHandle<Vec<(String, BTreeMap<String, String>, String)>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handle = tokio::spawn(async move {
            let mut captured = Vec::new();
            for body_resp in responses {
                let (mut socket, _) = listener.accept().await.expect("accept");
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let header_end;
                loop {
                    let n = socket.read(&mut tmp).await.expect("read");
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = pos + 4;
                        break;
                    }
                }
                let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
                let mut lines = head.split("\r\n");
                let req_line = lines.next().unwrap_or("").to_string();
                let mut hdrs = BTreeMap::new();
                for l in lines {
                    if let Some((k, v)) = l.split_once(':') {
                        hdrs.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                    }
                }
                let cl: usize = hdrs
                    .get("content-length")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                while buf.len() - header_end < cl {
                    let n = socket.read(&mut tmp).await.expect("body");
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                let req_body =
                    String::from_utf8_lossy(&buf[header_end..header_end + cl]).to_string();
                captured.push((req_line, hdrs, req_body));

                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body_resp.len(),
                    body_resp
                );
                socket.write_all(resp.as_bytes()).await.expect("write");
                let _ = socket.shutdown().await;
            }
            captured
        });
        (format!("http://{addr}"), handle)
    }

    #[test]
    fn parses_cn_os_and_webstatic_gacha_urls() {
        let cn = parse_gacha_url(
            "https://webstatic.mihoyo.com/hk4e/event/e20190909gacha-v3/index.html?authkey_ver=1&sign_type=2&auth_appid=webview_gacha&region=cn_gf01&lang=zh-cn&authkey=abc%2Bdef%2Fghi%3D%3D#/log",
        )
        .expect("cn url");
        assert_eq!(cn.api_base, GACHA_API_CN_BASE);
        assert_eq!(cn.authkey, "abc+def/ghi==");
        assert_eq!(cn.game_biz, "hk4e_cn");
        assert_eq!(cn.region.as_deref(), Some("cn_gf01"));

        let cn_raw_plus = parse_gacha_url(
            "https://public-operation-hk4e.mihoyo.com/gacha_info/api/getGachaLog?authkey=raw+plus/key==",
        )
        .expect("raw plus url");
        assert_eq!(cn_raw_plus.authkey, "raw+plus/key==");

        let os = parse_gacha_url(
            "https://hoyo-web.hoyoverse.com/hk4e/event/e20190909gacha-v3/index.html?region=os_usa&authkey=osKey%2B1%3D",
        )
        .expect("os url");
        assert_eq!(os.api_base, GACHA_API_OS_BASE);
        assert_eq!(os.game_biz, "hk4e_global");
        assert_eq!(os.authkey, "osKey+1=");

        assert!(parse_gacha_url("https://example.com/gacha?authkey=abc").is_err());
        assert!(parse_gacha_url("https://webstatic.mihoyo.com/hk4e/event/e20190909gacha-v3/index.html").is_err());
    }

    #[test]
    fn extracts_latest_gacha_url_from_chromium_cache_bytes() {
        let old_url = "https://webstatic.mihoyo.com/hk4e/event/e20190909gacha-v3/index.html?authkey=oldKey111&lang=zh-cn";
        let new_url = "https://public-operation-hk4e.mihoyo.com/gacha_info/api/getGachaLog?authkey=newKey%2B222&lang=zh-cn";
        let mut buf = Vec::new();
        buf.extend_from_slice(b"junk\0\x011/0/");
        buf.extend_from_slice(old_url.as_bytes());
        buf.extend_from_slice(b"\0other\x001/0/https://example.com/ignore?authkey=bad\0");
        buf.extend_from_slice(b"1/0/");
        buf.extend_from_slice(new_url.as_bytes());
        buf.extend_from_slice(b"\0tail");

        let extracted = extract_gacha_url_from_cache_bytes(&buf).expect("extracted");
        assert_eq!(extracted, new_url);
    }

    #[tokio::test]
    async fn gen_auth_key_sends_ds_v1_and_int_game_uid() {
        let (base, h) = spawn_sequence_server(vec![
            r#"{"retcode":0,"message":"OK","data":{"authkey":"ak+test/1==","authkey_ver":1,"sign_type":2}}"#.to_string(),
        ])
        .await;
        let mut cfg = MysConfig::default();
        cfg.takumi_base_url = base;
        let creds = MysCredentials {
            stuid: "100001".to_string(),
            stoken: "v2_tok".to_string(),
            mid: "mid_1".to_string(),
            cookie_token_v2: None,
            ltoken_v2: None,
            account_mid_v2: None,
        };
        let client = MysClient::with_credentials(cfg, Some(creds)).expect("client");
        let key = client
            .gen_auth_key("123456789", "cn_gf01", "hk4e_cn", "webview_gacha")
            .await
            .expect("gen_auth_key ok");
        assert_eq!(key.authkey, "ak+test/1==");
        assert!(format!("{key:?}").contains("[REDACTED]"));

        let reqs = h.await.expect("reqs");
        assert_eq!(reqs[0].0, "POST /binding/api/genAuthKey HTTP/1.1");
        assert!(reqs[0].1.contains_key("ds"));
        let body: Value = serde_json::from_str(&reqs[0].2).expect("body");
        assert_eq!(body["auth_appid"], "webview_gacha");
        assert_eq!(body["game_biz"], "hk4e_cn");
        assert_eq!(body["game_uid"], 123456789);
        assert_eq!(body["region"], "cn_gf01");
    }

    #[test]
    fn fetch_pools_include_400_and_normalize_to_301() {
        assert!(GENSHIN_GACHA_FETCH_POOLS.iter().any(|(id, _)| *id == "400"));
        assert!(!GENSHIN_GACHA_POOLS.iter().any(|(id, _)| *id == "400"));
        assert_eq!(normalize_uigf_gacha_type("400"), "301");
        assert_eq!(normalize_uigf_gacha_type("301"), "301");
    }

    #[tokio::test]
    async fn fetch_gacha_log_page_percent_encodes_authkey_and_retries_rate_limit() {
        let (base, h) = spawn_sequence_server(vec![
            r#"{"retcode":-110,"message":"visit too frequently","data":null}"#.to_string(),
            r#"{"retcode":0,"message":"OK","data":{"region":"cn_gf01","list":[{"uid":"123456789","gacha_type":"400","item_id":"","count":"1","time":"2026-12-01 12:00:00","name":"芙宁娜","lang":"zh-cn","item_type":"角色","rank_type":"5","id":"1700000000000000001"}]}}"#.to_string(),
        ])
        .await;
        let client = MysClient::new(MysConfig::default()).expect("client");
        let cfg = GachaUrlConfig {
            api_base: base,
            authkey: "ab+cd/ef==".to_string(),
            authkey_ver: "1".to_string(),
            sign_type: "2".to_string(),
            auth_appid: "webview_gacha".to_string(),
            lang: "zh-cn".to_string(),
            game_biz: "hk4e_cn".to_string(),
            region: Some("cn_gf01".to_string()),
        };
        let (items, region) = client
            .fetch_gacha_log_page(&cfg, "301", 1, 20, "0")
            .await
            .expect("fetch ok");
        assert_eq!(region.as_deref(), Some("cn_gf01"));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "芙宁娜");
        assert_eq!(items[0].uigf_gacha_type, "301");

        let reqs = h.await.expect("reqs");
        assert_eq!(reqs.len(), 2);
        assert!(reqs[0].0.contains("authkey=ab%2Bcd%2Fef%3D%3D"));
        assert!(reqs[0].0.contains("gacha_type=301"));
        assert!(reqs[0].0.contains("end_id=0"));
    }
}
