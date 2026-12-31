use std::fmt;

/// Unified error type for `spindle-bridge-mys`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MysError {
    /// Network or reqwest client transport error.
    Http(String),
    /// Non-2xx HTTP status returned by the endpoint.
    HttpStatus { status: u16, body: String },
    /// JSON serialization or deserialization failure.
    Json(String),
    /// Unmapped nonzero Miyoushe API `retcode`.
    Api { retcode: i64, message: String },
    /// Session expired or missing `stoken` cookie (`retcode = -100`).
    AuthExpired(String),
    /// DS signature or risk verification rejected (`retcode = -10001`).
    DsOrRiskRejected(String),
    /// Challenge / captcha verification required (`retcode = 1034`).
    VerificationRequired(String),
    /// Passport AIGIS GeeTest verification required (`retcode = -3101`).
    NeedAigis(String),
    /// Passport Web risk verification required (`retcode = -3235`).
    NeedRiskVerify(String),
    /// User already signed in for the day (`retcode = 1008`).
    AlreadySignedIn(String),
    /// Invalid configuration or input parameter.
    InvalidConfig(String),
    /// Local filesystem read/write error.
    Io(String),
    /// Credential protection (DPAPI) or decoding error.
    Crypto(String),
}

impl MysError {
    /// Map a Miyoushe API `retcode` and message to a typed `MysError`.
    pub fn from_retcode(retcode: i64, message: impl Into<String>) -> Self {
        let message = message.into();
        match retcode {
            -100 => Self::AuthExpired(message),
            -10001 => Self::DsOrRiskRejected(message),
            1034 => Self::VerificationRequired(message),
            -3101 => Self::NeedAigis(message),
            -3235 => Self::NeedRiskVerify(message),
            1008 => Self::AlreadySignedIn(message),
            other => Self::Api {
                retcode: other,
                message,
            },
        }
    }

    /// Return the underlying API `retcode` when this error originated from an API envelope.
    pub fn retcode(&self) -> Option<i64> {
        match self {
            Self::AuthExpired(_) => Some(-100),
            Self::DsOrRiskRejected(_) => Some(-10001),
            Self::VerificationRequired(_) => Some(1034),
            Self::NeedAigis(_) => Some(-3101),
            Self::NeedRiskVerify(_) => Some(-3235),
            Self::AlreadySignedIn(_) => Some(1008),
            Self::Api { retcode, .. } => Some(*retcode),
            _ => None,
        }
    }
}

impl fmt::Display for MysError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http(msg) => write!(f, "米游社网络请求失败: {msg}"),
            Self::HttpStatus { status, body } => {
                if body.trim().is_empty() {
                    write!(f, "米游社返回 HTTP {status}")
                } else {
                    write!(f, "米游社返回 HTTP {status}: {body}")
                }
            }
            Self::Json(msg) => write!(f, "解析米游社 JSON 失败: {msg}"),
            Self::Api { retcode, message } => {
                write!(f, "米游社接口错误 (retcode={retcode}): {message}")
            }
            Self::AuthExpired(msg) => write!(f, "米游社登录态已失效 (retcode=-100): {msg}"),
            Self::DsOrRiskRejected(msg) => {
                write!(f, "米游社 DS 签名或风控拒绝 (retcode=-10001): {msg}")
            }
            Self::VerificationRequired(msg) => {
                write!(f, "米游社需要人机验证 (retcode=1034): {msg}")
            }
            Self::NeedAigis(msg) => {
                write!(f, "通行证需要极验 AIGIS 验证 (retcode=-3101): {msg}")
            }
            Self::NeedRiskVerify(msg) => {
                write!(f, "通行证需要风控验证 (retcode=-3235): {msg}")
            }
            Self::AlreadySignedIn(msg) => write!(f, "今日已完成签到 (retcode=1008): {msg}"),
            Self::InvalidConfig(msg) => write!(f, "米游社配置无效: {msg}"),
            Self::Io(msg) => write!(f, "本地 IO 错误: {msg}"),
            Self::Crypto(msg) => write!(f, "凭证加解密错误: {msg}"),
        }
    }
}

impl std::error::Error for MysError {}
