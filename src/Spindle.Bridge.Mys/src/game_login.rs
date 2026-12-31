use crate::client::MysClient;
use crate::config::HK4E_SDK_BASE;
use crate::ds::DsType;
use crate::error::MysError;
use crate::models::ApiEnvelope;
use percent_encoding::percent_decode_str;
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

/// Parsed PC game login QR code target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GameQrTarget {
    /// Legacy Panda SDK QR (`qr_code_in_game.html`).
    Panda {
        app_id: String,
        biz_key: String,
        ticket: String,
    },
    /// Porte Passport QR (`login-platform/mobile.html`).
    Passport {
        ticket: String,
        token_types: Vec<String>,
    },
}

/// Result of confirming a PC game login QR code with the authenticated Miyoushe account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameQrConfirmResult {
    /// `"panda"` or `"passport"`.
    pub kind: String,
    /// First 8 chars of the confirmed QR ticket (safe for logs/UI).
    pub ticket_prefix: String,
}

#[derive(Serialize)]
struct PandaScanBody<'a> {
    app_id: i64,
    ticket: &'a str,
    device: &'a str,
    ts: i64,
    passport_app_id: &'a str,
}

#[derive(Serialize)]
struct PandaAccountRaw<'a> {
    uid: &'a str,
    token: &'a str,
}

#[derive(Serialize)]
struct PandaPayload<'a> {
    proto: &'a str,
    raw: String,
}

#[derive(Serialize)]
struct PandaConfirmBody<'a> {
    app_id: i64,
    device: &'a str,
    ticket: &'a str,
    payload: PandaPayload<'a>,
}

#[derive(Serialize)]
struct PassportQrActionBody<'a> {
    ticket: &'a str,
    token_types: &'a [String],
}

fn unix_seconds_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn resolve_panda_sdk_base(configured_base: &str, biz_key: &str) -> String {
    let trimmed = configured_base.trim_end_matches('/');
    if trimmed == HK4E_SDK_BASE {
        if matches!(biz_key, "bh2_cn" | "bh3_cn" | "nxx_cn") {
            return "https://api-sdk.mihoyo.com".to_string();
        }
        let prefix = biz_key.split('_').next().unwrap_or("hk4e");
        return format!("https://{prefix}-sdk.mihoyo.com");
    }
    trimmed.to_string()
}

fn ticket_prefix(ticket: &str) -> String {
    ticket.chars().take(8).collect()
}

fn parse_query_params(url: &str) -> Vec<(String, String)> {
    let Some((_, rest)) = url.split_once('?') else {
        return Vec::new();
    };
    let query = rest.split('#').next().unwrap_or(rest);
    query
        .split('&')
        .filter_map(|seg| {
            let (k, v) = seg.split_once('=')?;
            let dk = percent_decode_str(k).decode_utf8_lossy().into_owned();
            let dv = percent_decode_str(v).decode_utf8_lossy().into_owned();
            Some((dk, dv))
        })
        .collect()
}

fn is_allowed_mihoyo_qr_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://"))
        && (lower.contains(".mihoyo.com/") || lower.contains(".miyoushe.com/"))
}

/// Parse a PC game login QR URL into either a Panda or Porte Passport target.
pub fn parse_game_qr_url(url: &str) -> Result<GameQrTarget, MysError> {
    let trimmed = url.trim();
    if !is_allowed_mihoyo_qr_url(trimmed) {
        return Err(MysError::InvalidConfig(
            "不是有效的米哈游/米游社登录二维码链接".to_string(),
        ));
    }
    let params = parse_query_params(trimmed);
    let get = |key: &str| {
        params
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .filter(|v| !v.is_empty())
    };

    if trimmed.contains("login-platform/mobile.html") || get("tk").is_some() {
        let ticket = get("tk")
            .or_else(|| get("ticket"))
            .ok_or_else(|| MysError::InvalidConfig("Passport 二维码缺少 tk/ticket 参数".to_string()))?
            .to_string();
        let mut token_types: Vec<String> = params
            .iter()
            .filter(|(k, _)| k == "token_types")
            .flat_map(|(_, v)| v.split(','))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        if token_types.is_empty() {
            token_types.push("1".to_string());
        }
        return Ok(GameQrTarget::Passport {
            ticket,
            token_types,
        });
    }

    if trimmed.contains("qr_code_in_game.html") || get("ticket").is_some() {
        let ticket = get("ticket")
            .ok_or_else(|| MysError::InvalidConfig("Panda 二维码缺少 ticket 参数".to_string()))?
            .to_string();
        let app_id = get("app_id").unwrap_or("4").to_string();
        let biz_key = get("biz_key").unwrap_or("hk4e_cn").to_string();
        return Ok(GameQrTarget::Panda {
            app_id,
            biz_key,
            ticket,
        });
    }

    Err(MysError::InvalidConfig(
        "无法识别的米哈游登录二维码格式".to_string(),
    ))
}

impl MysClient {
    /// Exchange the active BBS `stoken` for a temporary `game_token` via `api-takumi.mihoyo.com`.
    pub async fn get_game_token(&self) -> Result<String, MysError> {
        let creds = self
            .credentials()
            .filter(crate::auth::MysCredentials::is_bbs_ready)
            .ok_or_else(|| MysError::InvalidConfig("当前账号缺少有效 stoken 凭证".to_string()))?;
        let data = self
            .get_signed_raw(
                &self.config().takumi_base_url,
                "/auth/api/getGameToken",
                &[("uid", &creds.stuid)],
                DsType::V1,
                None,
            )
            .await?;
        let game_token = data
            .get("game_token")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if game_token.is_empty() {
            return Err(MysError::Json("getGameToken 响应缺少 data.game_token".to_string()));
        }
        Ok(game_token)
    }

    /// Scan and confirm a Panda game QR code (`hk4e-sdk.mihoyo.com/{biz_key}/combo/panda/qrcode/*`).
    ///
    /// If the scan response returns a non-empty `data.passport_qr_url`, automatically delegates
    /// to Porte Passport QR confirmation.
    pub async fn confirm_panda_game_qr(
        &self,
        app_id: &str,
        biz_key: &str,
        ticket: &str,
    ) -> Result<GameQrConfirmResult, MysError> {
        let creds = self
            .credentials()
            .filter(crate::auth::MysCredentials::is_bbs_ready)
            .ok_or_else(|| MysError::InvalidConfig("当前账号缺少有效 stoken 凭证".to_string()))?;

        let base = resolve_panda_sdk_base(&self.config().hk4e_sdk_base_url, biz_key);
        let device = &self.config().device.device_id;
        let app_id_num: i64 = app_id.trim().parse::<i64>().unwrap_or(4);
        let ts = unix_seconds_now();

        // 1. Scan (PorteQRLoginManager.pandaQRScan schema: int app_id, ts, passport_app_id, x-rpc-* headers)
        let scan_url = format!("{base}/{biz_key}/combo/panda/qrcode/scan");
        let scan_body = serde_json::to_string(&PandaScanBody {
            app_id: app_id_num,
            ticket,
            device,
            ts,
            passport_app_id: &self.config().verify_key,
        })
        .map_err(|e| MysError::Json(e.to_string()))?;
        let mut scan_headers = self.build_passport_headers()?;
        scan_headers.insert(CONTENT_TYPE, "application/json".parse().unwrap());
        scan_headers.insert(ACCEPT, "application/json".parse().unwrap());
        let scan_resp = self
            .http()
            .post(&scan_url)
            .headers(scan_headers)
            .body(scan_body)
            .send()
            .await
            .map_err(|e| MysError::Http(format!("Panda 扫码请求失败: {e}")))?;
        let scan_status = scan_resp.status();
        let scan_text = scan_resp
            .text()
            .await
            .map_err(|e| MysError::Http(format!("读取 Panda 扫码响应失败: {e}")))?;
        if !scan_status.is_success() {
            return Err(MysError::HttpStatus {
                status: scan_status.as_u16(),
                body: scan_text,
            });
        }
        let scan_env: ApiEnvelope<Value> =
            serde_json::from_str(&scan_text).map_err(|e| MysError::Json(e.to_string()))?;
        if scan_env.retcode != 0 {
            return Err(MysError::from_retcode(scan_env.retcode, scan_env.message));
        }

        if let Some(passport_url) = scan_env
            .data
            .as_ref()
            .and_then(|d| d.get("passport_qr_url"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            match parse_game_qr_url(passport_url)? {
                GameQrTarget::Passport {
                    ticket: p_ticket,
                    token_types,
                } => return self.confirm_passport_qr(&p_ticket, &token_types).await,
                GameQrTarget::Panda { .. } => {
                    return Err(MysError::InvalidConfig(
                        "Panda 扫码响应返回的 passport_qr_url 不是有效的 Passport 登录链接"
                            .to_string(),
                    ));
                }
            }
        }

        // 2. Fallback: fetch game_token and confirm via legacy Panda endpoint (int app_id)
        let game_token = self.get_game_token().await?;
        let raw_account = serde_json::to_string(&PandaAccountRaw {
            uid: &creds.stuid,
            token: &game_token,
        })
        .map_err(|e| MysError::Json(e.to_string()))?;

        let confirm_url = format!("{base}/{biz_key}/combo/panda/qrcode/confirm");
        let confirm_body = serde_json::to_string(&PandaConfirmBody {
            app_id: app_id_num,
            device,
            ticket,
            payload: PandaPayload {
                proto: "Account",
                raw: raw_account,
            },
        })
        .map_err(|e| MysError::Json(e.to_string()))?;
        let confirm_resp = self
            .http()
            .post(&confirm_url)
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "application/json")
            .body(confirm_body)
            .send()
            .await
            .map_err(|e| MysError::Http(format!("Panda 确认登录请求失败: {e}")))?;
        let confirm_status = confirm_resp.status();
        let confirm_text = confirm_resp
            .text()
            .await
            .map_err(|e| MysError::Http(format!("读取 Panda 确认响应失败: {e}")))?;
        if !confirm_status.is_success() {
            return Err(MysError::HttpStatus {
                status: confirm_status.as_u16(),
                body: confirm_text,
            });
        }
        let confirm_env: ApiEnvelope<Value> =
            serde_json::from_str(&confirm_text).map_err(|e| MysError::Json(e.to_string()))?;
        if confirm_env.retcode != 0 {
            return Err(MysError::from_retcode(
                confirm_env.retcode,
                confirm_env.message,
            ));
        }

        Ok(GameQrConfirmResult {
            kind: "panda".to_string(),
            ticket_prefix: ticket_prefix(ticket),
        })
    }

    /// Scan and confirm a Porte Passport QR code (`scanQRLogin` -> `confirmQRLogin`).
    pub async fn confirm_passport_qr(
        &self,
        ticket: &str,
        token_types: &[String],
    ) -> Result<GameQrConfirmResult, MysError> {
        let creds = self
            .credentials()
            .filter(crate::auth::MysCredentials::is_bbs_ready)
            .ok_or_else(|| MysError::InvalidConfig("当前账号缺少有效 stoken 凭证".to_string()))?;
        let effective_types: Vec<String> = if token_types.is_empty() {
            vec!["1".to_string()]
        } else {
            token_types.to_vec()
        };
        let body = serde_json::to_string(&PassportQrActionBody {
            ticket,
            token_types: &effective_types,
        })
        .map_err(|e| MysError::Json(e.to_string()))?;

        self.passport_post_with_cookie(
            "/account/ma-cn-passport/app/scanQRLogin",
            &body,
            &creds.stoken,
            &creds.mid,
        )
        .await?;
        self.passport_post_with_cookie(
            "/account/ma-cn-passport/app/confirmQRLogin",
            &body,
            &creds.stoken,
            &creds.mid,
        )
        .await?;

        Ok(GameQrConfirmResult {
            kind: "passport".to_string(),
            ticket_prefix: ticket_prefix(ticket),
        })
    }

    /// Parse a PC game login QR URL and confirm it using the client's active `stoken` credentials.
    pub async fn confirm_game_qr_url(&self, qr_url: &str) -> Result<GameQrConfirmResult, MysError> {
        match parse_game_qr_url(qr_url)? {
            GameQrTarget::Panda {
                app_id,
                biz_key,
                ticket,
            } => self.confirm_panda_game_qr(&app_id, &biz_key, &ticket).await,
            GameQrTarget::Passport {
                ticket,
                token_types,
            } => self.confirm_passport_qr(&ticket, &token_types).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::MysCredentials;
    use crate::config::MysConfig;
    use crate::ds::account_ds_with;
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

    fn client_with_creds(base: String) -> MysClient {
        let mut cfg = MysConfig::default();
        cfg.bbs_base_url = base.clone();
        cfg.takumi_base_url = base.clone();
        cfg.passport_base_url = base.clone();
        cfg.hk4e_sdk_base_url = base;
        let creds = MysCredentials {
            stuid: "10000001".to_string(),
            stoken: "v2_game_qr_st".to_string(),
            mid: "mid_game_qr".to_string(),
            cookie_token_v2: None,
            ltoken_v2: None,
            account_mid_v2: None,
        };
        MysClient::with_credentials(cfg, Some(creds)).expect("client")
    }

    #[test]
    fn resolves_panda_sdk_host_by_biz_key() {
        assert_eq!(
            resolve_panda_sdk_base(HK4E_SDK_BASE, "hk4e_cn"),
            "https://hk4e-sdk.mihoyo.com"
        );
        assert_eq!(
            resolve_panda_sdk_base(HK4E_SDK_BASE, "hkrpg_cn"),
            "https://hkrpg-sdk.mihoyo.com"
        );
        assert_eq!(
            resolve_panda_sdk_base(HK4E_SDK_BASE, "bh3_cn"),
            "https://api-sdk.mihoyo.com"
        );
        assert_eq!(
            resolve_panda_sdk_base("http://127.0.0.1:9999/", "hk4e_cn"),
            "http://127.0.0.1:9999"
        );
    }

    #[test]
    fn parses_panda_and_passport_game_qr_urls() {
        let panda = parse_game_qr_url(
            "https://user.mihoyo.com/qr_code_in_game.html?app_id=4&app_name=%E5%8E%9F%E7%A5%9E&biz_key=hk4e_cn&ticket=tkt_panda_1",
        )
        .expect("panda ok");
        assert_eq!(
            panda,
            GameQrTarget::Panda {
                app_id: "4".to_string(),
                biz_key: "hk4e_cn".to_string(),
                ticket: "tkt_panda_1".to_string(),
            }
        );

        let passport_single = parse_game_qr_url(
            "https://user.mihoyo.com/login-platform/mobile.html?expire=1799&tk=uuid-1&token_types=1#/login/qr",
        )
        .expect("passport single ok");
        assert_eq!(
            passport_single,
            GameQrTarget::Passport {
                ticket: "uuid-1".to_string(),
                token_types: vec!["1".to_string()],
            }
        );

        let passport_csv = parse_game_qr_url(
            "https://user.mihoyo.com/login-platform/mobile.html?expire=1799&tk=uuid-1234&token_types=1,4#/login/qr",
        )
        .expect("passport csv ok");
        assert_eq!(
            passport_csv,
            GameQrTarget::Passport {
                ticket: "uuid-1234".to_string(),
                token_types: vec!["1".to_string(), "4".to_string()],
            }
        );

        let passport_repeated = parse_game_qr_url(
            "https://user.mihoyo.com/login-platform/mobile.html?tk=uuid-rep&token_types=1&token_types=4#/login/qr",
        )
        .expect("passport repeated ok");
        assert_eq!(
            passport_repeated,
            GameQrTarget::Passport {
                ticket: "uuid-rep".to_string(),
                token_types: vec!["1".to_string(), "4".to_string()],
            }
        );

        let passport_default = parse_game_qr_url(
            "https://user.mihoyo.com/login-platform/mobile.html?tk=uuid-def#/login/qr",
        )
        .expect("passport default ok");
        assert_eq!(
            passport_default,
            GameQrTarget::Passport {
                ticket: "uuid-def".to_string(),
                token_types: vec!["1".to_string()],
            }
        );

        assert!(parse_game_qr_url("https://example.com/evil?ticket=123").is_err());
        assert!(parse_game_qr_url("not-a-url").is_err());
    }

    #[tokio::test]
    async fn confirms_panda_upgraded_to_passport_qr_end_to_end() {
        let (base, h) = spawn_sequence_server(vec![
            r#"{"retcode":0,"message":"OK","data":{"passport_qr_url":"https://user.mihoyo.com/login-platform/mobile.html?expire=1798756856&tk=df3152f7-b22d-453e-bd85-fe4c20106e40&token_types=1#/login/qr"}}"#.to_string(),
            r#"{"retcode":0,"message":"OK","data":{}}"#.to_string(),
            r#"{"retcode":0,"message":"OK","data":{}}"#.to_string(),
        ])
        .await;
        let client = client_with_creds(base);
        let res = client
            .confirm_game_qr_url(
                "https://user.mihoyo.com/qr_code_in_game.html?app_id=4&biz_key=hk4e_cn&ticket=panda_upgrade_1",
            )
            .await
            .expect("upgrade confirm ok");
        assert_eq!(res.kind, "passport");
        assert_eq!(res.ticket_prefix, "df3152f7");

        let reqs = h.await.expect("reqs");
        assert_eq!(reqs.len(), 3);
        assert_eq!(
            reqs[0].0,
            "POST /hk4e_cn/combo/panda/qrcode/scan HTTP/1.1"
        );
        assert_eq!(
            reqs[0].1.get("x-rpc-app_id").map(String::as_str),
            Some("bll8iq97cem8")
        );
        let scan_json: Value = serde_json::from_str(&reqs[0].2).expect("scan json");
        assert_eq!(scan_json["app_id"], 4);
        assert_eq!(scan_json["ticket"], "panda_upgrade_1");
        assert_eq!(scan_json["passport_app_id"], "bll8iq97cem8");
        assert!(scan_json["ts"].as_i64().unwrap_or(0) > 0);

        assert_eq!(
            reqs[1].0,
            "POST /account/ma-cn-passport/app/scanQRLogin HTTP/1.1"
        );
        assert_eq!(
            reqs[2].0,
            "POST /account/ma-cn-passport/app/confirmQRLogin HTTP/1.1"
        );
        for (_, hdrs, body) in &reqs[1..] {
            assert_eq!(
                hdrs.get("cookie").map(String::as_str),
                Some("stoken=v2_game_qr_st;mid=mid_game_qr")
            );
            assert_eq!(
                body,
                r#"{"ticket":"df3152f7-b22d-453e-bd85-fe4c20106e40","token_types":["1"]}"#
            );
            let ds = hdrs.get("ds").expect("ds");
            let parts: Vec<&str> = ds.split(',').collect();
            let t: i64 = parts[0].parse().expect("t");
            assert_eq!(
                ds,
                &account_ds_with(&client.config().salts.account_prod, body, t, parts[1])
            );
        }
    }

    #[tokio::test]
    async fn confirms_panda_game_qr_end_to_end() {
        let (base, h) = spawn_sequence_server(vec![
            r#"{"retcode":0,"message":"OK","data":{"passport_qr_url":""}}"#.to_string(),
            r#"{"retcode":0,"message":"OK","data":{"game_token":"gt_test_99"}}"#.to_string(),
            r#"{"retcode":0,"message":"OK","data":{}}"#.to_string(),
        ])
        .await;
        let client = client_with_creds(base);
        let res = client
            .confirm_game_qr_url(
                "https://user.mihoyo.com/qr_code_in_game.html?app_id=4&biz_key=hk4e_cn&ticket=abcdef123456",
            )
            .await
            .expect("confirm panda ok");
        assert_eq!(res.kind, "panda");
        assert_eq!(res.ticket_prefix, "abcdef12");

        let reqs = h.await.expect("reqs");
        assert_eq!(reqs.len(), 3);
        assert_eq!(
            reqs[0].0,
            "POST /hk4e_cn/combo/panda/qrcode/scan HTTP/1.1"
        );
        let scan_json: Value = serde_json::from_str(&reqs[0].2).expect("scan json");
        assert_eq!(scan_json["app_id"], 4);
        assert_eq!(scan_json["passport_app_id"], "bll8iq97cem8");
        assert!(scan_json["ts"].as_i64().unwrap_or(0) > 0);
        assert_eq!(
            reqs[1].0,
            "GET /auth/api/getGameToken?uid=10000001 HTTP/1.1"
        );
        assert_eq!(
            reqs[2].0,
            "POST /hk4e_cn/combo/panda/qrcode/confirm HTTP/1.1"
        );
        let conf: Value = serde_json::from_str(&reqs[2].2).expect("confirm json");
        assert_eq!(conf["app_id"], 4);
        assert_eq!(conf["payload"]["proto"], "Account");
        let raw_inner: Value =
            serde_json::from_str(conf["payload"]["raw"].as_str().unwrap()).expect("raw inner");
        assert_eq!(raw_inner["uid"], "10000001");
        assert_eq!(raw_inner["token"], "gt_test_99");
    }

    #[tokio::test]
    async fn confirms_passport_game_qr_end_to_end() {
        let (base, h) = spawn_sequence_server(vec![
            r#"{"retcode":0,"message":"OK","data":{}}"#.to_string(),
            r#"{"retcode":0,"message":"OK","data":{}}"#.to_string(),
        ])
        .await;
        let client = client_with_creds(base);
        let res = client
            .confirm_game_qr_url(
                "https://user.mihoyo.com/login-platform/mobile.html?tk=pqrtkt_999&token_types=1,4#/login/qr",
            )
            .await
            .expect("confirm passport ok");
        assert_eq!(res.kind, "passport");
        assert_eq!(res.ticket_prefix, "pqrtkt_9");

        let reqs = h.await.expect("reqs");
        assert_eq!(reqs.len(), 2);
        assert_eq!(
            reqs[0].0,
            "POST /account/ma-cn-passport/app/scanQRLogin HTTP/1.1"
        );
        assert_eq!(
            reqs[1].0,
            "POST /account/ma-cn-passport/app/confirmQRLogin HTTP/1.1"
        );
        for (_, hdrs, body) in &reqs {
            assert_eq!(
                hdrs.get("cookie").map(String::as_str),
                Some("stoken=v2_game_qr_st;mid=mid_game_qr")
            );
            assert_eq!(body, r#"{"ticket":"pqrtkt_999","token_types":["1","4"]}"#);
            let ds = hdrs.get("ds").expect("ds");
            let parts: Vec<&str> = ds.split(',').collect();
            let t: i64 = parts[0].parse().expect("t");
            assert_eq!(
                ds,
                &account_ds_with(&client.config().salts.account_prod, body, t, parts[1])
            );
        }
    }
}
