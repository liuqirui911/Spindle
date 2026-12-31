use crate::auth::MysCredentials;
use crate::client::MysClient;
use crate::config::{QR_LOGIN_APP_ID, USER_AGENT_APP};
use crate::ds::account_ds;
use crate::error::MysError;
use crate::models::ApiEnvelope;
use crate::rsa_crypto::encrypt_passport_field;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use qrcode::{Color, QrCode};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, CONTENT_TYPE, COOKIE, USER_AGENT};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const HEADER_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

const RETCODE_NEED_AIGIS: i64 = -3101;
const RETCODE_NEED_RISK_VERIFY: i64 = -3235;
const RETCODE_QR_EXPIRED: i64 = -106;
const RETCODE_PASSPORT_QR_EXPIRED_1: i64 = -3501;
const RETCODE_PASSPORT_QR_EXPIRED_2: i64 = -3505;

/// Parsed GeeTest challenge returned via response header `x-rpc-aigis` (`retcode = -3101`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AigisChallenge {
    pub session_id: String,
    pub mmt_type: i64,
    pub gt: String,
    pub risk_type: String,
    pub use_v4: bool,
    pub challenge: Option<String>,
    pub raw_header: String,
    pub raw_data: Value,
}

/// Parsed Web risk verification metadata from response header `x-rpc-verify` (`retcode = -3235`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RiskVerifyChallenge {
    pub risk_type: Option<String>,
    pub login_type: Option<String>,
    pub risk: Option<Value>,
    pub stage: Option<Value>,
    pub raw_header: String,
}

/// Successful response from `/account/ma-cn-verifier/verifier/createLoginCaptcha`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendCaptchaResult {
    pub action_type: String,
    pub countdown: i64,
    pub sent_new: bool,
    pub raw: Value,
}

/// Outcome of requesting an SMS login captcha.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", content = "data", rename_all = "camelCase")]
pub enum SendCaptchaOutcome {
    Sent(SendCaptchaResult),
    NeedAigis(AigisChallenge),
    NeedRiskVerify(RiskVerifyChallenge),
}

/// Authenticated session returned by Porte login or `getTokenByGameToken`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginSession {
    pub stoken: String,
    pub token_type: i64,
    pub uid: String,
    pub mid: String,
    pub account_name: String,
    pub login_ticket: Option<String>,
    pub need_realperson: bool,
    pub raw: Value,
}

impl LoginSession {
    /// Convert the passport session into BBS-ready [`MysCredentials`].
    pub fn to_credentials(&self) -> MysCredentials {
        MysCredentials {
            stuid: self.uid.clone(),
            stoken: self.stoken.clone(),
            mid: self.mid.clone(),
            cookie_token_v2: None,
            ltoken_v2: None,
            account_mid_v2: if self.mid.is_empty() {
                None
            } else {
                Some(self.mid.clone())
            },
        }
    }
}

/// Outcome of SMS captcha or password login.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", content = "data", rename_all = "camelCase")]
pub enum LoginOutcome {
    Success(LoginSession),
    NeedAigis(AigisChallenge),
    NeedRiskVerify(RiskVerifyChallenge),
}

/// Result of `/account/auth/api/getCookieAccountInfoBySToken`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CookieTokenInfo {
    pub uid: String,
    pub cookie_token: String,
    pub raw: Value,
}

/// Active QR login ticket returned by `/hk4e_cn/combo/panda/qrcode/fetch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrLoginTicket {
    pub url: String,
    pub ticket: String,
    pub app_id: String,
    pub device: String,
}

/// Polling state returned by `/hk4e_cn/combo/panda/qrcode/query` (legacy game QR flow).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum QrLoginStatus {
    Init,
    Scanned,
    Confirmed { uid: String, game_token: String },
    Expired,
}

/// Active QR login ticket returned by Porte `/account/ma-cn-passport/app/createQRLogin`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PassportQrTicket {
    pub url: String,
    pub ticket: String,
}

/// Polling state returned by Porte `/account/ma-cn-passport/app/queryQRLoginStatus`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", content = "data", rename_all = "camelCase")]
pub enum PassportQrStatus {
    Created,
    Scanned,
    Confirmed(LoginSession),
    Expired,
}

// Exact-order request structs matching `LinkedHashMap` insertion order in Porte SDK 2.44.0.
#[derive(Serialize)]
struct PassportQrQueryBody<'a> {
    ticket: &'a str,
}

#[derive(Serialize)]
struct ExchangeSrcToken<'a> {
    token: &'a str,
    token_type: i64,
}

#[derive(Serialize)]
struct ExchangeTokenBody<'a> {
    dst_token_type: i64,
    src_token: ExchangeSrcToken<'a>,
    mid: &'a str,
}

/// Render `content` as a crisp black-on-white SVG QR code with a 4-module quiet zone.
pub fn render_qr_svg(content: &str, size_px: u32) -> Result<String, MysError> {
    let code = QrCode::new(content.as_bytes())
        .map_err(|e| MysError::InvalidConfig(format!("生成二维码失败: {e}")))?;
    let width = code.width();
    let quiet = 4usize;
    let total = width + quiet * 2;
    let mut svg = String::with_capacity(width * width * 32);
    svg.push_str(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {total} {total}" width="{size_px}" height="{size_px}" shape-rendering="crispEdges">"#
    ));
    svg.push_str(&format!(
        r##"<rect width="{total}" height="{total}" fill="#FFFFFF"/>"##
    ));
    let colors = code.to_colors();
    for y in 0..width {
        for x in 0..width {
            if colors[y * width + x] == Color::Dark {
                let px = x + quiet;
                let py = y + quiet;
                svg.push_str(&format!(
                    r##"<rect x="{px}" y="{py}" width="1" height="1" fill="#000000"/>"##
                ));
            }
        }
    }
    svg.push_str("</svg>");
    Ok(svg)
}

#[derive(Serialize)]
struct SendCaptchaBody {
    area_code: String,
    mobile: String,
}

#[derive(Serialize)]
struct MobileCaptchaLoginBody<'a> {
    area_code: String,
    mobile: String,
    captcha: &'a str,
    action_type: &'a str,
}

#[derive(Serialize)]
struct PasswordLoginBody {
    account: String,
    password: String,
}

#[derive(Serialize)]
struct GameTokenExchangeBody<'a> {
    account_id: i64,
    game_token: &'a str,
}

#[derive(Serialize)]
struct QrFetchBody<'a> {
    app_id: &'a str,
    device: &'a str,
}

#[derive(Serialize)]
struct QrQueryBody<'a> {
    app_id: &'a str,
    device: &'a str,
    ticket: &'a str,
}

fn encode_header_val(s: &str) -> String {
    utf8_percent_encode(s, HEADER_ENCODE_SET).to_string()
}

fn value_to_string(val: Option<&Value>) -> String {
    match val {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// Parse the JSON value of the `x-rpc-aigis` response header into [`AigisChallenge`].
pub fn parse_aigis_header(header_json: &str) -> Result<AigisChallenge, MysError> {
    let outer: Value = serde_json::from_str(header_json)
        .map_err(|e| MysError::Json(format!("解析 x-rpc-aigis 响应头失败: {e}")))?;
    let session_id = outer
        .get("session_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mmt_type = outer.get("mmt_type").and_then(Value::as_i64).unwrap_or(0);
    let raw_data = match outer.get("data") {
        Some(Value::String(s)) => serde_json::from_str::<Value>(s)
            .map_err(|e| MysError::Json(format!("解析 x-rpc-aigis.data JSON 字符串失败: {e}")))?,
        Some(v) => v.clone(),
        None => Value::Object(serde_json::Map::new()),
    };
    let gt = raw_data
        .get("gt")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let risk_type = value_to_string(raw_data.get("risk_type"));
    let use_v4 = raw_data
        .get("use_v4")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let challenge = raw_data
        .get("challenge")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);

    Ok(AigisChallenge {
        session_id,
        mmt_type,
        gt,
        risk_type,
        use_v4,
        challenge,
        raw_header: header_json.to_string(),
        raw_data,
    })
}

/// Parse the JSON value of the `x-rpc-verify` response header into [`RiskVerifyChallenge`].
pub fn parse_risk_verify_header(header_json: &str) -> Result<RiskVerifyChallenge, MysError> {
    let outer: Value = serde_json::from_str(header_json)
        .map_err(|e| MysError::Json(format!("解析 x-rpc-verify 响应头失败: {e}")))?;
    Ok(RiskVerifyChallenge {
        risk_type: outer.get("risk_type").map(|v| value_to_string(Some(v))),
        login_type: outer.get("login_type").map(|v| value_to_string(Some(v))),
        risk: outer.get("risk").cloned(),
        stage: outer.get("stage").cloned(),
        raw_header: header_json.to_string(),
    })
}

/// Build the `x-rpc-aigis` retry header value (`session_id;base64_no_wrap(result_json)`).
pub fn build_aigis_ticket(session_id: &str, geetest_result_json: &str) -> String {
    format!("{session_id};{}", STANDARD.encode(geetest_result_json.as_bytes()))
}

fn parse_login_session(data: Value) -> Result<LoginSession, MysError> {
    let stoken = data
        .pointer("/token/token")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let token_type = data
        .pointer("/token/token_type")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let uid = value_to_string(data.pointer("/user_info/aid"));
    let mid = data
        .pointer("/user_info/mid")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let account_name = data
        .pointer("/user_info/account_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let login_ticket = data
        .get("login_ticket")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let need_realperson = data
        .get("need_realperson")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if stoken.is_empty() {
        return Err(MysError::Json("登录响应缺少 data.token.token".to_string()));
    }
    Ok(LoginSession {
        stoken,
        token_type,
        uid,
        mid,
        account_name,
        login_ticket,
        need_realperson,
        raw: data,
    })
}

fn extract_ticket_from_url(url: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == "ticket" && !v.is_empty() {
                return Some(percent_decode_str(v).decode_utf8_lossy().into_owned());
            }
        }
    }
    None
}

impl MysClient {
    /// Build Porte Account SDK 2.44.0 request headers (intentionally omits `x-rpc-verify_key`).
    pub(crate) fn build_passport_headers(&self) -> Result<HeaderMap, MysError> {
        let cfg = self.config();
        let d = &cfg.device;
        let mut headers = HeaderMap::new();
        let pairs = [
            ("x-rpc-app_id", cfg.verify_key.clone()),
            ("x-rpc-client_type", cfg.client_type.clone()),
            ("x-rpc-device_id", d.device_id.clone()),
            ("x-rpc-device_fp", encode_header_val(&d.device_fp)),
            ("x-rpc-device_name", encode_header_val(&d.device_name)),
            ("x-rpc-device_model", encode_header_val(&d.device_model)),
            ("x-rpc-sys_version", encode_header_val(&d.sys_version)),
            ("x-rpc-game_biz", cfg.passport_game_biz.clone()),
            ("x-rpc-app_version", encode_header_val(&cfg.app_version)),
            ("x-rpc-sdk_version", cfg.passport_sdk_version.clone()),
            ("x-rpc-lifecycle_id", cfg.lifecycle_id.clone()),
            ("x-rpc-account_version", cfg.passport_sdk_version.clone()),
        ];
        for (name, val) in pairs {
            let hn = HeaderName::from_bytes(name.as_bytes())
                .map_err(|e| MysError::InvalidConfig(format!("无效请求头名称 {name}: {e}")))?;
            let hv = HeaderValue::from_str(&val)
                .map_err(|e| MysError::InvalidConfig(format!("无效请求头值 {name}: {e}")))?;
            headers.insert(hn, hv);
        }
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert(USER_AGENT, HeaderValue::from_static(USER_AGENT_APP));
        Ok(headers)
    }

    async fn passport_post_with_headers(
        &self,
        path: &str,
        body_json: &str,
        aigis_ticket: Option<&str>,
    ) -> Result<(ApiEnvelope<Value>, HeaderMap), MysError> {
        let base = self.config().passport_base_url.trim_end_matches('/');
        let url = format!("{base}{path}");
        let mut headers = self.build_passport_headers()?;
        let ds = account_ds(&self.config().salts.account_prod, body_json);
        headers.insert(
            HeaderName::from_static("ds"),
            HeaderValue::from_str(&ds)
                .map_err(|e| MysError::Crypto(format!("生成账号 DS 头失败: {e}")))?,
        );
        if let Some(ticket) = aigis_ticket {
            headers.insert(
                HeaderName::from_static("x-rpc-aigis"),
                HeaderValue::from_str(ticket)
                    .map_err(|e| MysError::InvalidConfig(format!("无效 x-rpc-aigis 头: {e}")))?,
            );
        }

        let resp = self
            .http()
            .post(&url)
            .headers(headers)
            .body(body_json.to_string())
            .send()
            .await
            .map_err(|e| MysError::Http(e.to_string()))?;
        let status = resp.status();
        let resp_headers = resp.headers().clone();
        let text = resp
            .text()
            .await
            .map_err(|e| MysError::Http(format!("读取通行证响应失败: {e}")))?;
        if !status.is_success() {
            return Err(MysError::HttpStatus {
                status: status.as_u16(),
                body: text,
            });
        }
        let envelope: ApiEnvelope<Value> =
            serde_json::from_str(&text).map_err(|e| MysError::Json(e.to_string()))?;
        Ok((envelope, resp_headers))
    }

    pub(crate) async fn passport_post_with_cookie(
        &self,
        path: &str,
        body_json: &str,
        stoken: &str,
        mid: &str,
    ) -> Result<Value, MysError> {
        let base = self.config().passport_base_url.trim_end_matches('/');
        let url = format!("{base}{path}");
        let mut headers = self.build_passport_headers()?;
        let ds = account_ds(&self.config().salts.account_prod, body_json);
        headers.insert(
            HeaderName::from_static("ds"),
            HeaderValue::from_str(&ds)
                .map_err(|e| MysError::Crypto(format!("生成账号 DS 头失败: {e}")))?,
        );
        let cookie = format!("stoken={};mid={}", stoken.trim(), mid.trim());
        headers.insert(
            COOKIE,
            HeaderValue::from_str(&cookie)
                .map_err(|e| MysError::InvalidConfig(format!("无效 Cookie 头: {e}")))?,
        );

        let resp = self
            .http()
            .post(&url)
            .headers(headers)
            .body(body_json.to_string())
            .send()
            .await
            .map_err(|e| MysError::Http(e.to_string()))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| MysError::Http(format!("读取通行证响应失败: {e}")))?;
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

    async fn passport_get_with_stoken(
        &self,
        path: &str,
        stoken: &str,
        mid: &str,
    ) -> Result<Value, MysError> {
        let base = self.config().takumi_base_url.trim_end_matches('/');
        let url = format!("{base}{path}");
        let mut headers = self.build_passport_headers()?;
        // Porte SDK calls `createSign(new HashMap())`, so GET DS body MUST be "{}" (not "").
        let ds = account_ds(&self.config().salts.account_prod, "{}");
        headers.insert(
            HeaderName::from_static("ds"),
            HeaderValue::from_str(&ds)
                .map_err(|e| MysError::Crypto(format!("生成账号 DS 头失败: {e}")))?,
        );
        let cookie = format!("stoken={};mid={}", stoken.trim(), mid.trim());
        headers.insert(
            COOKIE,
            HeaderValue::from_str(&cookie)
                .map_err(|e| MysError::InvalidConfig(format!("无效 Cookie 头: {e}")))?,
        );

        let resp = self
            .http()
            .get(&url)
            .headers(headers)
            .send()
            .await
            .map_err(|e| MysError::Http(e.to_string()))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| MysError::Http(format!("读取通行证响应失败: {e}")))?;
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

    fn handle_login_challenge(
        retcode: i64,
        message: String,
        headers: &HeaderMap,
    ) -> Result<LoginOutcome, MysError> {
        match retcode {
            RETCODE_NEED_AIGIS => {
                let raw = headers
                    .get("x-rpc-aigis")
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| MysError::NeedAigis(message))?;
                Ok(LoginOutcome::NeedAigis(parse_aigis_header(raw)?))
            }
            RETCODE_NEED_RISK_VERIFY => {
                let raw = headers
                    .get("x-rpc-verify")
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| MysError::NeedRiskVerify(message))?;
                Ok(LoginOutcome::NeedRiskVerify(parse_risk_verify_header(raw)?))
            }
            other => Err(MysError::from_retcode(other, message)),
        }
    }

    /// Step 1 of SMS login: send a login captcha to `area_code` (e.g. `"+86"`) + `mobile`.
    ///
    /// Pass `None` on the first call (sends `x-rpc-aigis: ""`). When `NeedAigis` is returned,
    /// complete GeeTest, construct the ticket with [`build_aigis_ticket`], and retry with `Some(&ticket)`.
    pub async fn send_login_captcha(
        &self,
        area_code: &str,
        mobile: &str,
        aigis_ticket: Option<&str>,
    ) -> Result<SendCaptchaOutcome, MysError> {
        let body = serde_json::to_string(&SendCaptchaBody {
            area_code: encrypt_passport_field(area_code)?,
            mobile: encrypt_passport_field(mobile)?,
        })
        .map_err(|e| MysError::Json(e.to_string()))?;

        let (env, resp_headers) = self
            .passport_post_with_headers(
                "/account/ma-cn-verifier/verifier/createLoginCaptcha",
                &body,
                Some(aigis_ticket.unwrap_or("")),
            )
            .await?;

        match env.retcode {
            0 => {
                let data = env.data.unwrap_or(Value::Null);
                let action_type = data
                    .get("action_type")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let countdown = data
                    .get("countdown")
                    .and_then(Value::as_i64)
                    .unwrap_or(60);
                let sent_new = data
                    .get("sent_new")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                Ok(SendCaptchaOutcome::Sent(SendCaptchaResult {
                    action_type,
                    countdown,
                    sent_new,
                    raw: data,
                }))
            }
            RETCODE_NEED_AIGIS => {
                let raw = resp_headers
                    .get("x-rpc-aigis")
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| MysError::NeedAigis(env.message))?;
                Ok(SendCaptchaOutcome::NeedAigis(parse_aigis_header(raw)?))
            }
            RETCODE_NEED_RISK_VERIFY => {
                let raw = resp_headers
                    .get("x-rpc-verify")
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| MysError::NeedRiskVerify(env.message))?;
                Ok(SendCaptchaOutcome::NeedRiskVerify(parse_risk_verify_header(
                    raw,
                )?))
            }
            other => Err(MysError::from_retcode(other, env.message)),
        }
    }

    /// Step 2 of SMS login: verify `captcha` + `action_type` to obtain `stoken` and `mid`.
    pub async fn login_by_mobile_captcha(
        &self,
        area_code: &str,
        mobile: &str,
        captcha: &str,
        action_type: &str,
    ) -> Result<LoginOutcome, MysError> {
        let body = serde_json::to_string(&MobileCaptchaLoginBody {
            area_code: encrypt_passport_field(area_code)?,
            mobile: encrypt_passport_field(mobile)?,
            captcha,
            action_type,
        })
        .map_err(|e| MysError::Json(e.to_string()))?;

        // Per Porte Retrofit annotation, `loginByMobileCaptcha` does NOT carry `x-rpc-aigis`.
        let (env, resp_headers) = self
            .passport_post_with_headers(
                "/account/ma-cn-passport/app/loginByMobileCaptcha",
                &body,
                None,
            )
            .await?;

        if env.retcode == 0 {
            let session = parse_login_session(env.data.unwrap_or(Value::Null))?;
            Ok(LoginOutcome::Success(session))
        } else {
            Self::handle_login_challenge(env.retcode, env.message, &resp_headers)
        }
    }

    /// Password login with RSA-1024 PKCS#1 v1.5 encrypted `account` and `password`.
    pub async fn login_by_password(
        &self,
        account: &str,
        password: &str,
        aigis_ticket: Option<&str>,
    ) -> Result<LoginOutcome, MysError> {
        let body = serde_json::to_string(&PasswordLoginBody {
            account: encrypt_passport_field(account)?,
            password: encrypt_passport_field(password)?,
        })
        .map_err(|e| MysError::Json(e.to_string()))?;

        let (env, resp_headers) = self
            .passport_post_with_headers(
                "/account/ma-cn-passport/app/loginByPassword",
                &body,
                Some(aigis_ticket.unwrap_or("")),
            )
            .await?;

        if env.retcode == 0 {
            let session = parse_login_session(env.data.unwrap_or(Value::Null))?;
            Ok(LoginOutcome::Success(session))
        } else {
            Self::handle_login_challenge(env.retcode, env.message, &resp_headers)
        }
    }

    /// Exchange `stoken` + `mid` for `cookie_token` and `uid` (GET DS uses `b={}`).
    pub async fn get_cookie_account_info_by_stoken(
        &self,
        stoken: &str,
        mid: &str,
    ) -> Result<CookieTokenInfo, MysError> {
        let data = self
            .passport_get_with_stoken(
                "/account/auth/api/getCookieAccountInfoBySToken",
                stoken,
                mid,
            )
            .await?;
        let uid = value_to_string(data.get("uid"));
        let cookie_token = data
            .get("cookie_token")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if cookie_token.is_empty() {
            return Err(MysError::Json(
                "响应缺少 data.cookie_token".to_string(),
            ));
        }
        Ok(CookieTokenInfo {
            uid,
            cookie_token,
            raw: data,
        })
    }

    /// Exchange `stoken` + `mid` for `ltoken` (GET DS uses `b={}`).
    pub async fn get_ltoken_by_stoken(&self, stoken: &str, mid: &str) -> Result<String, MysError> {
        let data = self
            .passport_get_with_stoken("/account/auth/api/getLTokenBySToken", stoken, mid)
            .await?;
        let ltoken = data
            .get("ltoken")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if ltoken.is_empty() {
            return Err(MysError::Json("响应缺少 data.ltoken".to_string()));
        }
        Ok(ltoken)
    }

    /// Exchange `stoken` + `mid` for another token type via Porte v2 `/account/ma-cn-session/app/exchange`.
    ///
    /// Common `dst_token_type` values: `2 = ltoken`, `4 = cookie_token`.
    pub async fn exchange_token_by_stoken(
        &self,
        stoken: &str,
        mid: &str,
        dst_token_type: i64,
    ) -> Result<String, MysError> {
        let body = serde_json::to_string(&ExchangeTokenBody {
            dst_token_type,
            src_token: ExchangeSrcToken {
                token: stoken.trim(),
                token_type: 1,
            },
            mid: mid.trim(),
        })
        .map_err(|e| MysError::Json(e.to_string()))?;

        let (env, _) = self
            .passport_post_with_headers("/account/ma-cn-session/app/exchange", &body, None)
            .await?;
        if env.retcode != 0 {
            return Err(MysError::from_retcode(env.retcode, env.message));
        }
        let data = env.data.unwrap_or(Value::Null);
        let token = data
            .pointer("/token/token")
            .or_else(|| data.get("token"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if token.is_empty() {
            return Err(MysError::Json(format!(
                "exchange 响应缺少 dst_token_type={dst_token_type} token"
            )));
        }
        Ok(token)
    }

    /// Populate `cookie_token_v2`, `ltoken_v2`, `account_mid_v2`, and missing `stuid` on `creds`.
    ///
    /// Prefers Porte v2 `/account/ma-cn-session/app/exchange` (`dst_token_type = 4 / 2`), and falls
    /// back to legacy V1 `getCookieAccountInfoBySToken` / `getLTokenBySToken` on non-auth errors.
    pub async fn complete_web_tokens(&self, creds: &mut MysCredentials) -> Result<(), MysError> {
        let cookie_token = match self
            .exchange_token_by_stoken(&creds.stoken, &creds.mid, 4)
            .await
        {
            Ok(t) => t,
            Err(MysError::AuthExpired(msg)) => return Err(MysError::AuthExpired(msg)),
            Err(_) => {
                let info = self
                    .get_cookie_account_info_by_stoken(&creds.stoken, &creds.mid)
                    .await?;
                if creds.stuid.trim().is_empty() && !info.uid.is_empty() {
                    creds.stuid = info.uid;
                }
                info.cookie_token
            }
        };

        let ltoken = match self
            .exchange_token_by_stoken(&creds.stoken, &creds.mid, 2)
            .await
        {
            Ok(t) => t,
            Err(MysError::AuthExpired(msg)) => return Err(MysError::AuthExpired(msg)),
            Err(_) => self.get_ltoken_by_stoken(&creds.stoken, &creds.mid).await?,
        };

        creds.cookie_token_v2 = Some(cookie_token);
        creds.ltoken_v2 = Some(ltoken);
        if creds.account_mid_v2.is_none() && !creds.mid.trim().is_empty() {
            creds.account_mid_v2 = Some(creds.mid.clone());
        }
        Ok(())
    }

    /// Create a native Porte App QR login ticket (`token_types=1`, yields `stoken` directly).
    ///
    /// Preferred over the legacy Panda `create_qr_login` + `get_token_by_game_token` flow
    /// (which currently returns `retcode = -5300` on live servers).
    pub async fn create_passport_qr_login(&self) -> Result<PassportQrTicket, MysError> {
        let (env, _) = self
            .passport_post_with_headers("/account/ma-cn-passport/app/createQRLogin", "{}", None)
            .await?;
        if env.retcode != 0 {
            return Err(MysError::from_retcode(env.retcode, env.message));
        }
        let data = env.data.unwrap_or(Value::Null);
        let url = data
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let ticket = data
            .get("ticket")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if url.is_empty() || ticket.is_empty() {
            return Err(MysError::Json(
                "createQRLogin 响应缺少 url 或 ticket".to_string(),
            ));
        }
        Ok(PassportQrTicket { url, ticket })
    }

    /// Poll a native Porte App QR ticket created by [`Self::create_passport_qr_login`].
    pub async fn query_passport_qr_login(
        &self,
        ticket: &str,
    ) -> Result<PassportQrStatus, MysError> {
        let body = serde_json::to_string(&PassportQrQueryBody { ticket })
            .map_err(|e| MysError::Json(e.to_string()))?;
        let (env, _) = self
            .passport_post_with_headers(
                "/account/ma-cn-passport/app/queryQRLoginStatus",
                &body,
                None,
            )
            .await?;
        if env.retcode == RETCODE_PASSPORT_QR_EXPIRED_1
            || env.retcode == RETCODE_PASSPORT_QR_EXPIRED_2
        {
            return Ok(PassportQrStatus::Expired);
        }
        if env.retcode != 0 {
            return Err(MysError::from_retcode(env.retcode, env.message));
        }
        let data = env.data.unwrap_or(Value::Null);
        match data.get("status").and_then(Value::as_str).unwrap_or("") {
            "Created" => Ok(PassportQrStatus::Created),
            "Scanned" => Ok(PassportQrStatus::Scanned),
            "Expired" => Ok(PassportQrStatus::Expired),
            "Confirmed" => {
                let tokens = data
                    .get("tokens")
                    .and_then(Value::as_array)
                    .ok_or_else(|| MysError::Json("扫码确认响应缺少 data.tokens".to_string()))?;
                let chosen = tokens
                    .iter()
                    .find(|t| t.get("token_type").and_then(Value::as_i64) == Some(1))
                    .or_else(|| tokens.first())
                    .ok_or_else(|| MysError::Json("扫码确认响应 data.tokens 为空".to_string()))?;
                let stoken = chosen
                    .get("token")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let token_type = chosen
                    .get("token_type")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                if stoken.is_empty() {
                    return Err(MysError::Json("扫码确认响应 token 为空".to_string()));
                }
                let uid = value_to_string(data.pointer("/user_info/aid"));
                let mid = data
                    .pointer("/user_info/mid")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let account_name = data
                    .pointer("/user_info/account_name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let need_realperson = data
                    .get("need_realperson")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                Ok(PassportQrStatus::Confirmed(LoginSession {
                    stoken,
                    token_type,
                    uid,
                    mid,
                    account_name,
                    login_ticket: None,
                    need_realperson,
                    raw: data,
                }))
            }
            other => Err(MysError::Json(format!("未知通行证二维码状态: {other}"))),
        }
    }

    /// Exchange a QR-confirmed `(account_id, game_token)` pair for `stoken` and `mid`.
    ///
    /// Note: live servers currently return `retcode = -5300` on `getTokenByGameToken`;
    /// prefer [`Self::create_passport_qr_login`] + [`Self::query_passport_qr_login`].
    pub async fn get_token_by_game_token(
        &self,
        account_id: i64,
        game_token: &str,
    ) -> Result<LoginSession, MysError> {
        let body = serde_json::to_string(&GameTokenExchangeBody {
            account_id,
            game_token,
        })
        .map_err(|e| MysError::Json(e.to_string()))?;
        let (env, _) = self
            .passport_post_with_headers(
                "/account/ma-cn-session/app/getTokenByGameToken",
                &body,
                None,
            )
            .await?;
        if env.retcode != 0 {
            return Err(MysError::from_retcode(env.retcode, env.message));
        }
        parse_login_session(env.data.unwrap_or(Value::Null))
    }

    /// Create a new Genshin CN QR login ticket via `hk4e-sdk.mihoyo.com` (legacy game QR flow).
    ///
    /// Note: the follow-up `get_token_by_game_token` currently returns `retcode = -5300` on live
    /// servers; prefer [`Self::create_passport_qr_login`] + [`Self::query_passport_qr_login`].
    pub async fn create_qr_login(&self) -> Result<QrLoginTicket, MysError> {
        let base = self.config().hk4e_sdk_base_url.trim_end_matches('/');
        let url = format!("{base}/hk4e_cn/combo/panda/qrcode/fetch");
        let device = &self.config().device.device_id;
        let body = serde_json::to_string(&QrFetchBody {
            app_id: QR_LOGIN_APP_ID,
            device,
        })
        .map_err(|e| MysError::Json(e.to_string()))?;

        let resp = self
            .http()
            .post(&url)
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "application/json")
            .body(body)
            .send()
            .await
            .map_err(|e| MysError::Http(e.to_string()))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| MysError::Http(format!("读取二维码响应失败: {e}")))?;
        if !status.is_success() {
            return Err(MysError::HttpStatus {
                status: status.as_u16(),
                body: text,
            });
        }
        let env: ApiEnvelope<Value> =
            serde_json::from_str(&text).map_err(|e| MysError::Json(e.to_string()))?;
        if env.retcode != 0 {
            return Err(MysError::from_retcode(env.retcode, env.message));
        }
        let data = env.data.unwrap_or(Value::Null);
        let qr_url = data
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let ticket = extract_ticket_from_url(&qr_url)
            .ok_or_else(|| MysError::Json("二维码响应 URL 中缺少 ticket 参数".to_string()))?;
        Ok(QrLoginTicket {
            url: qr_url,
            ticket,
            app_id: QR_LOGIN_APP_ID.to_string(),
            device: device.clone(),
        })
    }

    /// Poll a QR login ticket created by [`Self::create_qr_login`] (legacy game QR flow).
    ///
    /// Prefer [`Self::query_passport_qr_login`] for obtaining `stoken` directly.
    pub async fn query_qr_login(&self, ticket: &str) -> Result<QrLoginStatus, MysError> {
        let base = self.config().hk4e_sdk_base_url.trim_end_matches('/');
        let url = format!("{base}/hk4e_cn/combo/panda/qrcode/query");
        let device = &self.config().device.device_id;
        let body = serde_json::to_string(&QrQueryBody {
            app_id: QR_LOGIN_APP_ID,
            device,
            ticket,
        })
        .map_err(|e| MysError::Json(e.to_string()))?;

        let resp = self
            .http()
            .post(&url)
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "application/json")
            .body(body)
            .send()
            .await
            .map_err(|e| MysError::Http(e.to_string()))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| MysError::Http(format!("读取扫码状态响应失败: {e}")))?;
        if !status.is_success() {
            return Err(MysError::HttpStatus {
                status: status.as_u16(),
                body: text,
            });
        }
        let env: ApiEnvelope<Value> =
            serde_json::from_str(&text).map_err(|e| MysError::Json(e.to_string()))?;
        if env.retcode == RETCODE_QR_EXPIRED {
            return Ok(QrLoginStatus::Expired);
        }
        if env.retcode != 0 {
            return Err(MysError::from_retcode(env.retcode, env.message));
        }
        let data = env.data.unwrap_or(Value::Null);
        match data.get("stat").and_then(Value::as_str).unwrap_or("") {
            "Init" => Ok(QrLoginStatus::Init),
            "Scanned" => Ok(QrLoginStatus::Scanned),
            "Confirmed" => {
                let raw_payload = data
                    .pointer("/payload/raw")
                    .and_then(Value::as_str)
                    .ok_or_else(|| MysError::Json("扫码确认响应缺少 payload.raw".to_string()))?;
                let parsed: Value = serde_json::from_str(raw_payload)
                    .map_err(|e| MysError::Json(format!("解析 payload.raw 失败: {e}")))?;
                let uid = value_to_string(parsed.get("uid"));
                let game_token = parsed
                    .get("token")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if uid.is_empty() || game_token.is_empty() {
                    return Err(MysError::Json(
                        "扫码确认 payload.raw 缺少 uid 或 token".to_string(),
                    ));
                }
                Ok(QrLoginStatus::Confirmed { uid, game_token })
            }
            other => Err(MysError::Json(format!("未知二维码状态: {other}"))),
        }
    }

    /// Complete QR login: exchange `(account_id, game_token)` for `stoken` and populate Web tokens.
    pub async fn login_by_qr_confirmed(
        &self,
        account_id: i64,
        game_token: &str,
    ) -> Result<MysCredentials, MysError> {
        let session = self.get_token_by_game_token(account_id, game_token).await?;
        let mut creds = session.to_credentials();
        self.complete_web_tokens(&mut creds).await?;
        Ok(creds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MysConfig;
    use crate::ds::account_ds_with;
    use std::collections::BTreeMap;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    struct CapturedRequest {
        request_line: String,
        headers: BTreeMap<String, String>,
        body: String,
    }

    async fn spawn_mock_with_headers(
        response_body: String,
        extra_resp_headers: Vec<(String, String)>,
    ) -> (String, tokio::task::JoinHandle<CapturedRequest>) {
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
            let body =
                String::from_utf8_lossy(&buf[header_end..header_end + content_len]).to_string();

            let mut resp_hdrs = String::new();
            for (k, v) in extra_resp_headers {
                resp_hdrs.push_str(&format!("{k}: {v}\r\n"));
            }
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{resp_hdrs}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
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

    fn passport_test_client(base_url: String) -> MysClient {
        let mut cfg = MysConfig::default();
        cfg.passport_base_url = base_url.clone();
        cfg.takumi_base_url = base_url.clone();
        cfg.hk4e_sdk_base_url = base_url;
        cfg.device.device_name = "Test Device".to_string();
        cfg.device.device_model = "Model X".to_string();
        MysClient::new(cfg).expect("client")
    }

    fn assert_valid_account_ds(ds: &str, salt: &str, expected_body: &str) {
        let parts: Vec<&str> = ds.split(',').collect();
        assert_eq!(parts.len(), 3);
        let t: i64 = parts[0].parse().expect("t");
        assert_eq!(parts[1].len(), 6);
        assert!(parts[1].chars().all(|c| c.is_ascii_alphanumeric()));
        assert_eq!(ds, account_ds_with(salt, expected_body, t, parts[1]));
    }

    #[tokio::test]
    async fn send_login_captcha_handles_aigis_challenge_and_retry_ticket() {
        let aigis_header = r#"{"data":"{\"gt\":\"gt_123\",\"risk_type\":\"login\",\"use_v4\":true}","mmt_type":1,"session_id":"sess_abc"}"#;
        let (url, handle) = spawn_mock_with_headers(
            r#"{"retcode":-3101,"message":"need aigis","data":null}"#.to_string(),
            vec![("x-rpc-aigis".to_string(), aigis_header.to_string())],
        )
        .await;
        let client = passport_test_client(url);
        let outcome = client
            .send_login_captcha("+86", "13800138000", None)
            .await
            .expect("outcome");
        let req = handle.await.expect("captured");

        assert_eq!(
            req.request_line,
            "POST /account/ma-cn-verifier/verifier/createLoginCaptcha HTTP/1.1"
        );
        assert!(!req.headers.contains_key("x-rpc-verify_key"));
        assert_eq!(
            req.headers.get("x-rpc-app_id").map(String::as_str),
            Some("bll8iq97cem8")
        );
        assert_eq!(
            req.headers.get("x-rpc-sdk_version").map(String::as_str),
            Some("2.44.0")
        );
        assert_eq!(
            req.headers.get("x-rpc-account_version").map(String::as_str),
            Some("2.44.0")
        );
        assert_eq!(
            req.headers.get("x-rpc-game_biz").map(String::as_str),
            Some("bbs_cn")
        );
        assert_eq!(
            req.headers.get("x-rpc-device_name").map(String::as_str),
            Some("Test%20Device")
        );
        assert_eq!(req.headers.get("x-rpc-aigis").map(String::as_str), Some(""));
        assert!(req.body.starts_with(r#"{"area_code":""#));
        let area_idx = req.body.find("\"area_code\"").unwrap();
        let mobile_idx = req.body.find("\"mobile\"").unwrap();
        assert!(area_idx < mobile_idx);
        let body_val: Value = serde_json::from_str(&req.body).expect("json");
        assert_eq!(body_val["area_code"].as_str().unwrap().len(), 172);
        assert_eq!(body_val["mobile"].as_str().unwrap().len(), 172);
        assert_valid_account_ds(
            req.headers.get("ds").expect("ds"),
            &client.config().salts.account_prod,
            &req.body,
        );

        let challenge = match outcome {
            SendCaptchaOutcome::NeedAigis(c) => c,
            other => panic!("expected NeedAigis, got {other:?}"),
        };
        assert_eq!(challenge.session_id, "sess_abc");
        assert_eq!(challenge.gt, "gt_123");
        assert_eq!(challenge.risk_type, "login");
        assert!(challenge.use_v4);

        let ticket = build_aigis_ticket(&challenge.session_id, r#"{"lot_number":"ln1"}"#);
        assert_eq!(ticket, format!("sess_abc;{}", STANDARD.encode(r#"{"lot_number":"ln1"}"#)));

        let (url2, handle2) = spawn_mock_with_headers(
            r#"{"retcode":0,"message":"OK","data":{"action_type":"login_by_mobile_captcha","countdown":60,"sent_new":true}}"#.to_string(),
            vec![],
        )
        .await;
        let client2 = passport_test_client(url2);
        let outcome2 = client2
            .send_login_captcha("+86", "13800138000", Some(&ticket))
            .await
            .expect("retry ok");
        let req2 = handle2.await.expect("captured retry");
        assert_eq!(
            req2.headers.get("x-rpc-aigis").map(String::as_str),
            Some(ticket.as_str())
        );
        match outcome2 {
            SendCaptchaOutcome::Sent(s) => {
                assert_eq!(s.action_type, "login_by_mobile_captcha");
                assert_eq!(s.countdown, 60);
                assert!(s.sent_new);
            }
            other => panic!("expected Sent, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn login_by_mobile_captcha_orders_fields_and_omits_aigis() {
        let (url, handle) = spawn_mock_with_headers(
            r#"{"retcode":0,"message":"OK","data":{"token":{"token":"v2_dummy","token_type":1},"user_info":{"aid":"10001","mid":"mid_01","account_name":"Traveler"},"login_ticket":"lt_1","need_realperson":false}}"#.to_string(),
            vec![],
        )
        .await;
        let client = passport_test_client(url);
        let outcome = client
            .login_by_mobile_captcha("+86", "13800138000", "123456", "login_by_mobile_captcha")
            .await
            .expect("login ok");
        let req = handle.await.expect("captured");

        assert!(!req.headers.contains_key("x-rpc-aigis"));
        let i1 = req.body.find("\"area_code\"").unwrap();
        let i2 = req.body.find("\"mobile\"").unwrap();
        let i3 = req.body.find("\"captcha\":\"123456\"").unwrap();
        let i4 = req
            .body
            .find("\"action_type\":\"login_by_mobile_captcha\"")
            .unwrap();
        assert!(i1 < i2 && i2 < i3 && i3 < i4);
        assert_valid_account_ds(
            req.headers.get("ds").expect("ds"),
            &client.config().salts.account_prod,
            &req.body,
        );

        let session = match outcome {
            LoginOutcome::Success(s) => s,
            other => panic!("expected Success, got {other:?}"),
        };
        assert_eq!(session.stoken, "v2_dummy");
        assert_eq!(session.uid, "10001");
        assert_eq!(session.mid, "mid_01");
        let creds = session.to_credentials();
        assert!(creds.is_bbs_ready());
    }

    #[tokio::test]
    async fn login_by_password_maps_risk_verify_header() {
        let verify_hdr = r#"{"risk_type":"new_device","login_type":"pwd","risk":{"id":1},"stage":2}"#;
        let (url, handle) = spawn_mock_with_headers(
            r#"{"retcode":-3235,"message":"risk verify","data":null}"#.to_string(),
            vec![("x-rpc-verify".to_string(), verify_hdr.to_string())],
        )
        .await;
        let client = passport_test_client(url);
        let outcome = client
            .login_by_password("dummy_account", "dummy_password", None)
            .await
            .expect("outcome");
        let req = handle.await.expect("captured");

        assert_eq!(req.headers.get("x-rpc-aigis").map(String::as_str), Some(""));
        assert!(req.body.find("\"account\"").unwrap() < req.body.find("\"password\"").unwrap());
        assert_valid_account_ds(
            req.headers.get("ds").expect("ds"),
            &client.config().salts.account_prod,
            &req.body,
        );
        match outcome {
            LoginOutcome::NeedRiskVerify(r) => {
                assert_eq!(r.risk_type.as_deref(), Some("new_device"));
                assert_eq!(r.login_type.as_deref(), Some("pwd"));
            }
            other => panic!("expected NeedRiskVerify, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn stoken_get_exchanges_sign_ds_with_empty_json_object() {
        let (url1, h1) = spawn_mock_with_headers(
            r#"{"retcode":0,"message":"OK","data":{"uid":10001,"cookie_token":"ct_abc"}}"#.to_string(),
            vec![],
        )
        .await;
        let client1 = passport_test_client(url1);
        let ct = client1
            .get_cookie_account_info_by_stoken("v2_st", "mid_1")
            .await
            .expect("cookie token");
        let req1 = h1.await.expect("req1");
        assert_eq!(ct.uid, "10001");
        assert_eq!(ct.cookie_token, "ct_abc");
        assert_eq!(
            req1.headers.get("cookie").map(String::as_str),
            Some("stoken=v2_st;mid=mid_1")
        );
        assert_valid_account_ds(
            req1.headers.get("ds").expect("ds"),
            &client1.config().salts.account_prod,
            "{}",
        );

        let (url2, h2) = spawn_mock_with_headers(
            r#"{"retcode":0,"message":"OK","data":{"ltoken":"lt_xyz"}}"#.to_string(),
            vec![],
        )
        .await;
        let client2 = passport_test_client(url2);
        let lt = client2
            .get_ltoken_by_stoken("v2_st", "mid_1")
            .await
            .expect("ltoken");
        let req2 = h2.await.expect("req2");
        assert_eq!(lt, "lt_xyz");
        assert_valid_account_ds(
            req2.headers.get("ds").expect("ds"),
            &client2.config().salts.account_prod,
            "{}",
        );
    }

    #[tokio::test]
    async fn qr_login_fetch_query_and_exchange_work_end_to_end() {
        let (url_fetch, h_fetch) = spawn_mock_with_headers(
            r#"{"retcode":0,"message":"OK","data":{"url":"https://user.mihoyo.com/qr_code_in_game.html?app_id=4&ticket=tkt_999"}}"#.to_string(),
            vec![],
        )
        .await;
        let c_fetch = passport_test_client(url_fetch);
        let qr = c_fetch.create_qr_login().await.expect("fetch ok");
        let _ = h_fetch.await.expect("h_fetch");
        assert_eq!(qr.ticket, "tkt_999");

        for (resp_json, expected) in [
            (
                r#"{"retcode":0,"message":"OK","data":{"stat":"Init","payload":{"raw":""}}}"#,
                QrLoginStatus::Init,
            ),
            (
                r#"{"retcode":0,"message":"OK","data":{"stat":"Scanned","payload":{"raw":""}}}"#,
                QrLoginStatus::Scanned,
            ),
            (
                r#"{"retcode":0,"message":"OK","data":{"stat":"Confirmed","payload":{"raw":"{\"uid\":\"10001\",\"token\":\"gt_888\"}"}}}"#,
                QrLoginStatus::Confirmed {
                    uid: "10001".to_string(),
                    game_token: "gt_888".to_string(),
                },
            ),
            (
                r#"{"retcode":-106,"message":"expired","data":null}"#,
                QrLoginStatus::Expired,
            ),
        ] {
            let (u, h) = spawn_mock_with_headers(resp_json.to_string(), vec![]).await;
            let c = passport_test_client(u);
            let st = c.query_qr_login("tkt_999").await.expect("query ok");
            let _ = h.await.expect("h");
            assert_eq!(st, expected);
        }

        let (url_ex, h_ex) = spawn_mock_with_headers(
            r#"{"retcode":0,"message":"OK","data":{"token":{"token":"v2_qr_st","token_type":1},"user_info":{"aid":"10001","mid":"mid_qr","account_name":"Traveler"}}}"#.to_string(),
            vec![],
        )
        .await;
        let c_ex = passport_test_client(url_ex);
        let session = c_ex
            .get_token_by_game_token(10001, "gt_888")
            .await
            .expect("exchange ok");
        let req_ex = h_ex.await.expect("h_ex");
        assert_eq!(req_ex.body, r#"{"account_id":10001,"game_token":"gt_888"}"#);
        assert_valid_account_ds(
            req_ex.headers.get("ds").expect("ds"),
            &c_ex.config().salts.account_prod,
            &req_ex.body,
        );
        assert_eq!(session.stoken, "v2_qr_st");
        assert_eq!(session.mid, "mid_qr");
    }

    #[tokio::test]
    async fn passport_app_qr_login_create_and_query_all_states() {
        let (url_c, h_c) = spawn_mock_with_headers(
            r#"{"retcode":0,"message":"OK","data":{"url":"https://user.mihoyo.com/login-platform/mobile.html?tk=tkt_p1&token_types=1#/login/qr","ticket":"tkt_p1"}}"#.to_string(),
            vec![],
        )
        .await;
        let c_create = passport_test_client(url_c);
        let qr = c_create.create_passport_qr_login().await.expect("create ok");
        let req_c = h_c.await.expect("req_c");
        assert_eq!(
            req_c.request_line,
            "POST /account/ma-cn-passport/app/createQRLogin HTTP/1.1"
        );
        assert_eq!(req_c.body, "{}");
        assert_valid_account_ds(
            req_c.headers.get("ds").expect("ds"),
            &c_create.config().salts.account_prod,
            "{}",
        );
        assert_eq!(qr.ticket, "tkt_p1");

        for (resp_json, expected_tag) in [
            (
                r#"{"retcode":0,"message":"OK","data":{"status":"Created","tokens":[],"user_info":null}}"#,
                "created",
            ),
            (
                r#"{"retcode":0,"message":"OK","data":{"status":"Scanned","tokens":[],"user_info":null}}"#,
                "scanned",
            ),
            (
                r#"{"retcode":-3501,"message":"expired","data":null}"#,
                "expired",
            ),
        ] {
            let (u, h) = spawn_mock_with_headers(resp_json.to_string(), vec![]).await;
            let c = passport_test_client(u);
            let st = c.query_passport_qr_login("tkt_p1").await.expect("query ok");
            let req = h.await.expect("req");
            assert_eq!(req.body, r#"{"ticket":"tkt_p1"}"#);
            assert_valid_account_ds(
                req.headers.get("ds").expect("ds"),
                &c.config().salts.account_prod,
                &req.body,
            );
            match (expected_tag, st) {
                ("created", PassportQrStatus::Created)
                | ("scanned", PassportQrStatus::Scanned)
                | ("expired", PassportQrStatus::Expired) => {}
                (tag, other) => panic!("expected {tag}, got {other:?}"),
            }
        }

        let (u_ok, h_ok) = spawn_mock_with_headers(
            r#"{"retcode":0,"message":"OK","data":{"status":"Confirmed","tokens":[{"token_type":1,"token":"v2_passport_qr_st"}],"user_info":{"aid":"10002","mid":"mid_pqr","account_name":"Lumine"},"need_realperson":false}}"#.to_string(),
            vec![],
        )
        .await;
        let c_ok = passport_test_client(u_ok);
        let st_ok = c_ok
            .query_passport_qr_login("tkt_p1")
            .await
            .expect("confirmed ok");
        let _ = h_ok.await.expect("h_ok");
        match st_ok {
            PassportQrStatus::Confirmed(s) => {
                assert_eq!(s.stoken, "v2_passport_qr_st");
                assert_eq!(s.token_type, 1);
                assert_eq!(s.uid, "10002");
                assert_eq!(s.mid, "mid_pqr");
                assert_eq!(s.account_name, "Lumine");
                assert!(s.to_credentials().is_bbs_ready());
            }
            other => panic!("expected Confirmed, got {other:?}"),
        }
    }

    #[test]
    fn renders_crisp_qr_svg_markup() {
        let svg = render_qr_svg("https://user.mihoyo.com/login-platform/mobile.html?tk=abc", 220)
            .expect("svg ok");
        assert!(svg.starts_with("<svg "));
        assert!(svg.ends_with("</svg>"));
        assert!(svg.contains(r#"width="220" height="220""#));
        assert!(svg.contains(r##"fill="#FFFFFF""##));
        assert!(svg.contains(r##"fill="#000000""##));
    }

    #[tokio::test]
    async fn exchange_token_by_stoken_orders_fields_and_signs_body() {
        let (url, h) = spawn_mock_with_headers(
            r#"{"retcode":0,"message":"OK","data":{"token":{"token":"ct_v2_from_exchange","token_type":4}}}"#.to_string(),
            vec![],
        )
        .await;
        let client = passport_test_client(url);
        let tok = client
            .exchange_token_by_stoken("v2_st_ex", "mid_ex", 4)
            .await
            .expect("exchange ok");
        let req = h.await.expect("req");
        assert_eq!(
            req.request_line,
            "POST /account/ma-cn-session/app/exchange HTTP/1.1"
        );
        assert_eq!(
            req.body,
            r#"{"dst_token_type":4,"src_token":{"token":"v2_st_ex","token_type":1},"mid":"mid_ex"}"#
        );
        assert_valid_account_ds(
            req.headers.get("ds").expect("ds"),
            &client.config().salts.account_prod,
            &req.body,
        );
        assert_eq!(tok, "ct_v2_from_exchange");
    }

    #[tokio::test]
    async fn complete_web_tokens_uses_exchange_for_cookie_and_ltoken() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            for (dst_type, resp_tok) in [(4_i64, "ct_ex_1"), (2_i64, "lt_ex_1")] {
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
                let content_len: usize = head
                    .lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        if k.trim().eq_ignore_ascii_case("content-length") {
                            v.trim().parse().ok()
                        } else {
                            None
                        }
                    })
                    .unwrap_or(0);
                while buf.len() - header_end < content_len {
                    let n = socket.read(&mut tmp).await.expect("body");
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                let body = String::from_utf8_lossy(&buf[header_end..header_end + content_len]).to_string();
                assert!(body.contains(&format!(r#""dst_token_type":{dst_type}"#)));
                let resp_body = format!(
                    r#"{{"retcode":0,"message":"OK","data":{{"token":{{"token":"{resp_tok}","token_type":{dst_type}}}}}}}"#
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    resp_body.len(),
                    resp_body
                );
                socket.write_all(resp.as_bytes()).await.expect("write");
                let _ = socket.shutdown().await;
            }
        });

        let client = passport_test_client(format!("http://{addr}"));
        let mut creds = MysCredentials {
            stuid: "10001".to_string(),
            stoken: "v2_st_ex".to_string(),
            mid: "mid_ex".to_string(),
            cookie_token_v2: None,
            ltoken_v2: None,
            account_mid_v2: None,
        };
        client
            .complete_web_tokens(&mut creds)
            .await
            .expect("complete ok");
        server.await.expect("server done");
        assert_eq!(creds.cookie_token_v2.as_deref(), Some("ct_ex_1"));
        assert_eq!(creds.ltoken_v2.as_deref(), Some("lt_ex_1"));
        assert_eq!(creds.account_mid_v2.as_deref(), Some("mid_ex"));
    }
}
