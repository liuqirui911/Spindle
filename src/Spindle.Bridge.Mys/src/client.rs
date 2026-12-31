use crate::auth::MysCredentials;
use crate::config::{MysConfig, REFERER_APP, USER_AGENT_APP};
use crate::ds::{
    account_ds, ds_v1, ds_v2, should_use_ds_v2, sort_and_encode_query, DsType,
};
use crate::error::MysError;
use crate::models::ApiEnvelope;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_TYPE, COOKIE, REFERER, USER_AGENT};
use reqwest::{Client, Method};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::RwLock;
use std::time::Duration;

/// HTTP client implementing Miyoushe 2.121.0 `x-rpc-*` headers, query sorting, and DS signing.
pub struct MysClient {
    http: Client,
    config: MysConfig,
    credentials: RwLock<Option<MysCredentials>>,
}

impl MysClient {
    /// Construct a client without pre-loaded credentials.
    pub fn new(config: MysConfig) -> Result<Self, MysError> {
        Self::with_credentials(config, None)
    }

    /// Construct a client with optional authentication credentials.
    pub fn with_credentials(
        config: MysConfig,
        credentials: Option<MysCredentials>,
    ) -> Result<Self, MysError> {
        let http = Client::builder()
            .local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(config.timeout_secs.max(1)))
            .build()
            .map_err(|e| MysError::Http(format!("创建 HTTP 客户端失败: {e}")))?;

        Ok(Self {
            http,
            config,
            credentials: RwLock::new(credentials),
        })
    }

    /// Access the active configuration.
    pub fn config(&self) -> &MysConfig {
        &self.config
    }

    pub(crate) fn http(&self) -> &Client {
        &self.http
    }

    /// Replace or clear the stored credentials.
    pub fn set_credentials(&self, creds: Option<MysCredentials>) {
        if let Ok(mut guard) = self.credentials.write() {
            *guard = creds;
        }
    }

    /// Return a clone of the stored credentials, if any.
    pub fn credentials(&self) -> Option<MysCredentials> {
        self.credentials.read().ok().and_then(|g| g.clone())
    }

    fn build_base_headers(&self) -> Result<HeaderMap, MysError> {
        let mut headers = HeaderMap::new();
        let d = &self.config.device;
        let pairs = [
            ("x-rpc-verify_key", self.config.verify_key.as_str()),
            ("x-rpc-client_type", self.config.client_type.as_str()),
            ("x-rpc-app_version", self.config.app_version.as_str()),
            ("x-rpc-sys_version", d.sys_version.as_str()),
            ("x-rpc-channel", d.channel.as_str()),
            ("x-rpc-device_id", d.device_id.as_str()),
            ("x-rpc-device_fp", d.device_fp.as_str()),
            ("x-rpc-device_name", d.device_name.as_str()),
            ("x-rpc-device_model", d.device_model.as_str()),
            (
                "x-rpc-h265_supported",
                if d.h265_supported { "1" } else { "0" },
            ),
        ];
        for (name, val) in pairs {
            let hn = HeaderName::from_bytes(name.as_bytes())
                .map_err(|e| MysError::InvalidConfig(format!("无效请求头名称 {name}: {e}")))?;
            let hv = HeaderValue::from_str(val)
                .map_err(|e| MysError::InvalidConfig(format!("无效请求头值 {name}: {e}")))?;
            headers.insert(hn, hv);
        }
        headers.insert(
            REFERER,
            HeaderValue::from_static(REFERER_APP),
        );
        headers.insert(
            USER_AGENT,
            HeaderValue::from_static(USER_AGENT_APP),
        );
        Ok(headers)
    }

    /// Execute a signed request against `base_url` and unwrap `ApiEnvelope.data`.
    #[allow(clippy::too_many_arguments)]
    pub async fn send_signed_request(
        &self,
        base_url: &str,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body_json: Option<&str>,
        ds_type: DsType,
        extra_headers: Option<&[(&str, &str)]>,
    ) -> Result<Value, MysError> {
        let normalized_path = if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{path}")
        };
        let canonical_query = sort_and_encode_query(query);
        let base = base_url.trim_end_matches('/');
        let url = if canonical_query.is_empty() {
            format!("{base}{normalized_path}")
        } else {
            format!("{base}{normalized_path}?{canonical_query}")
        };

        let mut headers = self.build_base_headers()?;

        // Inspect and strip `dsType` before hitting the wire.
        let mut header_ds_type: Option<&str> = None;
        if let Some(extras) = extra_headers {
            for &(k, v) in extras {
                if k.eq_ignore_ascii_case("dsType") {
                    header_ds_type = Some(v);
                    continue;
                }
                let hn = HeaderName::from_bytes(k.as_bytes())
                    .map_err(|e| MysError::InvalidConfig(format!("无效请求头名称 {k}: {e}")))?;
                let hv = HeaderValue::from_str(v)
                    .map_err(|e| MysError::InvalidConfig(format!("无效请求头值 {k}: {e}")))?;
                headers.insert(hn, hv);
            }
        }

        // Attach BBS stoken cookie when available and ready.
        if let Some(creds) = self.credentials() {
            if creds.is_bbs_ready() {
                let cookie_val = creds.to_bbs_cookie_header()?;
                let hv = HeaderValue::from_str(&cookie_val)
                    .map_err(|e| MysError::InvalidConfig(format!("无效 Cookie 头: {e}")))?;
                headers.insert(COOKIE, hv);
            }
        }

        let body_str = body_json.unwrap_or("");
        let ds_value: Option<String> = match ds_type {
            DsType::Auto => {
                if should_use_ds_v2(&normalized_path, header_ds_type, &self.config.v2_paths) {
                    Some(ds_v2(&self.config.salts.http_v2, body_str, &canonical_query))
                } else {
                    Some(ds_v1(&self.config.salts.http_v1))
                }
            }
            DsType::V1 => Some(ds_v1(&self.config.salts.http_v1)),
            DsType::V2 => Some(ds_v2(&self.config.salts.http_v2, body_str, &canonical_query)),
            DsType::AccountProd => Some(account_ds(&self.config.salts.account_prod, body_str)),
            DsType::AccountDev => Some(account_ds(&self.config.salts.account_dev, body_str)),
            DsType::None => None,
        };

        if let Some(ds) = ds_value {
            let hv = HeaderValue::from_str(&ds)
                .map_err(|e| MysError::Crypto(format!("生成 DS 头失败: {e}")))?;
            headers.insert(HeaderName::from_static("ds"), hv);
        }

        let mut req = self.http.request(method, &url).headers(headers);
        if let Some(b) = body_json {
            req = req
                .header(CONTENT_TYPE, "application/json; charset=utf-8")
                .body(b.to_string());
        }

        let resp = req
            .send()
            .await
            .map_err(|e| MysError::Http(e.to_string()))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| MysError::Http(format!("读取响应失败: {e}")))?;
        if !status.is_success() {
            return Err(MysError::HttpStatus {
                status: status.as_u16(),
                body: text,
            });
        }

        let envelope: ApiEnvelope<Value> =
            serde_json::from_str(&text).map_err(|e| MysError::Json(e.to_string()))?;
        if envelope.retcode != 0 {
            return Err(MysError::from_retcode(envelope.retcode, envelope.message));
        }
        Ok(envelope.data.unwrap_or(Value::Null))
    }

    /// Execute a signed request against `config.bbs_base_url` and unwrap `ApiEnvelope.data`.
    pub async fn send_bbs_request(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body_json: Option<&str>,
        ds_type: DsType,
        extra_headers: Option<&[(&str, &str)]>,
    ) -> Result<Value, MysError> {
        self.send_signed_request(
            &self.config.bbs_base_url,
            method,
            path,
            query,
            body_json,
            ds_type,
            extra_headers,
        )
        .await
    }

    /// Perform a signed GET against an explicit `base_url` returning the raw `data` JSON value.
    pub async fn get_signed_raw(
        &self,
        base_url: &str,
        path: &str,
        query: &[(&str, &str)],
        ds_type: DsType,
        extra_headers: Option<&[(&str, &str)]>,
    ) -> Result<Value, MysError> {
        self.send_signed_request(base_url, Method::GET, path, query, None, ds_type, extra_headers)
            .await
    }

    /// Perform a signed GET returning the raw unwrapped `data` JSON value.
    pub async fn get_bbs_raw(
        &self,
        path: &str,
        query: &[(&str, &str)],
        ds_type: DsType,
        extra_headers: Option<&[(&str, &str)]>,
    ) -> Result<Value, MysError> {
        self.send_bbs_request(Method::GET, path, query, None, ds_type, extra_headers)
            .await
    }

    /// Perform a signed POST returning the raw unwrapped `data` JSON value.
    pub async fn post_bbs_raw(
        &self,
        path: &str,
        query: &[(&str, &str)],
        body_json: Option<&str>,
        ds_type: DsType,
        extra_headers: Option<&[(&str, &str)]>,
    ) -> Result<Value, MysError> {
        self.send_bbs_request(Method::POST, path, query, body_json, ds_type, extra_headers)
            .await
    }

    /// Perform a signed GET and deserialize `data` into `T`.
    pub async fn get_bbs<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
        ds_type: DsType,
    ) -> Result<T, MysError> {
        let value = self.get_bbs_raw(path, query, ds_type, None).await?;
        serde_json::from_value(value).map_err(|e| MysError::Json(e.to_string()))
    }

    /// Perform a signed POST with a JSON body and deserialize `data` into `T`.
    pub async fn post_bbs<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
        body: &B,
        ds_type: DsType,
    ) -> Result<T, MysError> {
        let body_json = serde_json::to_string(body).map_err(|e| MysError::Json(e.to_string()))?;
        let value = self
            .post_bbs_raw(path, query, Some(&body_json), ds_type, None)
            .await?;
        serde_json::from_value(value).map_err(|e| MysError::Json(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ds::{ds_v1_with, ds_v2_with};
    use std::collections::BTreeMap;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    struct CapturedRequest {
        request_line: String,
        headers: BTreeMap<String, String>,
        body: String,
    }

    async fn spawn_mock_server(response_body: String) -> (String, tokio::task::JoinHandle<CapturedRequest>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local addr");
        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            let header_end;
            loop {
                let n = socket.read(&mut tmp).await.expect("read");
                if n == 0 {
                    panic!("eof before headers complete");
                }
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = pos + 4;
                    break;
                }
            }
            let head_str = String::from_utf8_lossy(&buf[..header_end]).to_string();
            let mut lines = head_str.split("\r\n");
            let request_line = lines.next().unwrap_or("").to_string();
            let mut headers = BTreeMap::new();
            for line in lines {
                if let Some((k, v)) = line.split_once(':') {
                    headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                }
            }
            let content_len: usize = headers
                .get("content-length")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            while buf.len() - header_end < content_len {
                let n = socket.read(&mut tmp).await.expect("read body");
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
            }
            let body = String::from_utf8_lossy(&buf[header_end..header_end + content_len]).to_string();

            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response_body.len(),
                response_body
            );
            socket.write_all(resp.as_bytes()).await.expect("write");
            let _ = socket.shutdown().await;

            CapturedRequest {
                request_line,
                headers,
                body,
            }
        });
        (format!("http://{addr}"), handle)
    }

    fn test_client(base_url: String) -> MysClient {
        let mut cfg = MysConfig::default();
        cfg.bbs_base_url = base_url.clone();
        cfg.takumi_base_url = base_url.clone();
        cfg.takumi_record_base_url = base_url;
        let creds = MysCredentials {
            stuid: "10000001".to_string(),
            stoken: "v2_test_stoken".to_string(),
            mid: "test_mid".to_string(),
            cookie_token_v2: None,
            ltoken_v2: None,
            account_mid_v2: None,
        };
        MysClient::with_credentials(cfg, Some(creds)).expect("client")
    }

    #[tokio::test]
    async fn query_sign_in_status_sends_ds_v1_and_required_headers() {
        let (url, handle) = spawn_mock_server(
            r#"{"retcode":0,"message":"OK","data":{"is_signed":true,"total_sign_day":5}}"#.to_string(),
        )
        .await;
        let client = test_client(url);
        let status = client.query_sign_in_status(2).await.expect("status ok");
        assert!(status.is_signed);
        assert_eq!(status.total_sign_day, Some(5));

        let req = handle.await.expect("captured");
        assert_eq!(
            req.request_line,
            "GET /apihub/sapi/querySignInStatus?gids=2 HTTP/1.1"
        );
        assert_eq!(
            req.headers.get("x-rpc-verify_key").map(String::as_str),
            Some("bll8iq97cem8")
        );
        assert_eq!(
            req.headers.get("x-rpc-app_version").map(String::as_str),
            Some("2.121.0")
        );
        assert_eq!(
            req.headers.get("cookie").map(String::as_str),
            Some("stuid=10000001;stoken=v2_test_stoken;mid=test_mid;")
        );
        let ds = req.headers.get("ds").expect("ds header");
        let parts: Vec<&str> = ds.split(',').collect();
        assert_eq!(parts.len(), 3);
        let t: i64 = parts[0].parse().expect("t");
        assert_eq!(parts[1].len(), 6);
        assert!(parts[1]
            .chars()
            .all(|c| ('0'..='9').contains(&c) || ('a'..='p').contains(&c)));
        assert_eq!(ds, &ds_v1_with(&client.config().salts.http_v1, t, parts[1]));
    }

    #[tokio::test]
    async fn sign_in_sends_single_md5_ds_v2_and_compact_body() {
        let (url, handle) =
            spawn_mock_server(r#"{"retcode":0,"message":"OK","data":{"points":30}}"#.to_string())
                .await;
        let client = test_client(url);
        let result = client.sign_in(2).await.expect("sign_in ok");
        assert_eq!(result.points, 30);

        let req = handle.await.expect("captured");
        assert_eq!(req.request_line, "POST /apihub/app/api/signIn HTTP/1.1");
        assert_eq!(req.body, r#"{"gids":"2"}"#);
        let ds = req.headers.get("ds").expect("ds header");
        let parts: Vec<&str> = ds.split(',').collect();
        assert_eq!(parts.len(), 3);
        let t: i64 = parts[0].parse().expect("t");
        let r: u32 = parts[1].parse().expect("r");
        assert!((100_001..=200_000).contains(&r));
        assert_eq!(
            ds,
            &ds_v2_with(&client.config().salts.http_v2, r#"{"gids":"2"}"#, "", t, r)
        );
    }

    #[tokio::test]
    async fn get_genshin_widget_v2_uses_ds_v2_and_parses_fields() {
        let (url, handle) = spawn_mock_server(
            r#"{
                "retcode":0,
                "message":"OK",
                "data":{
                    "current_resin":120,
                    "max_resin":200,
                    "resin_recovery_time":"38400",
                    "finished_task_num":4,
                    "total_task_num":4,
                    "is_extra_task_reward_received":true,
                    "current_home_coin":1000,
                    "max_home_coin":2400,
                    "current_expedition_num":2,
                    "max_expedition_num":5,
                    "expeditions":[
                        {"avatar_side_icon":"https://example.com/a.png","status":"Ongoing","remained_time":"1200"}
                    ]
                }
            }"#
            .to_string(),
        )
        .await;
        let client = test_client(url);
        let widget = client.get_genshin_widget_v2().await.expect("widget ok");
        assert_eq!(widget.current_resin, 120);
        assert_eq!(widget.max_resin, 200);
        assert_eq!(widget.finished_task_num, 4);
        assert!(widget.is_extra_task_reward_received);
        assert_eq!(widget.expeditions.len(), 1);

        let req = handle.await.expect("captured");
        let ds = req.headers.get("ds").expect("ds header");
        let parts: Vec<&str> = ds.split(',').collect();
        let t: i64 = parts[0].parse().expect("t");
        let r: u32 = parts[1].parse().expect("r");
        assert!((100_001..=200_000).contains(&r));
        assert_eq!(
            ds,
            &ds_v2_with(&client.config().salts.http_v2, "", "", t, r)
        );
    }

    #[tokio::test]
    async fn ds_type_override_strips_header_and_sorts_query_for_ds_v2() {
        let (url, handle) =
            spawn_mock_server(r#"{"retcode":0,"message":"OK","data":{}}"#.to_string()).await;
        let client = test_client(url);
        let _ = client
            .get_bbs_raw(
                "/custom/non_whitelist/path",
                &[("z_param", "last"), ("a_param", "hello world")],
                DsType::Auto,
                Some(&[("dsType", "DS_V2")]),
            )
            .await
            .expect("ok");

        let req = handle.await.expect("captured");
        assert!(!req.headers.contains_key("dstype"));
        let expected_query = "a_param=hello%20world&z_param=last";
        assert_eq!(
            req.request_line,
            format!("GET /custom/non_whitelist/path?{expected_query} HTTP/1.1")
        );
        let ds = req.headers.get("ds").expect("ds header");
        let parts: Vec<&str> = ds.split(',').collect();
        let t: i64 = parts[0].parse().expect("t");
        let r: u32 = parts[1].parse().expect("r");
        assert!((100_001..=200_000).contains(&r));
        assert_eq!(
            ds,
            &ds_v2_with(&client.config().salts.http_v2, "", expected_query, t, r)
        );
    }

    #[tokio::test]
    async fn maps_known_retcodes_to_typed_errors() {
        for (code, expected_check) in [
            (-100_i64, "auth"),
            (-10001_i64, "ds"),
            (1034_i64, "verify"),
            (1008_i64, "signed"),
        ] {
            let (url, handle) = spawn_mock_server(format!(
                r#"{{"retcode":{code},"message":"msg_{code}","data":null}}"#
            ))
            .await;
            let client = test_client(url);
            let err = client
                .get_bbs_raw("/apihub/sapi/querySignInStatus", &[("gids", "2")], DsType::Auto, None)
                .await
                .expect_err("must error");
            let _ = handle.await;
            match expected_check {
                "auth" => assert!(matches!(err, MysError::AuthExpired(_))),
                "ds" => assert!(matches!(err, MysError::DsOrRiskRejected(_))),
                "verify" => assert!(matches!(err, MysError::VerificationRequired(_))),
                "signed" => assert!(matches!(err, MysError::AlreadySignedIn(_))),
                _ => unreachable!(),
            }
            assert_eq!(err.retcode(), Some(code));
        }
    }
}
