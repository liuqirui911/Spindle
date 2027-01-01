use std::fmt;

/// Unified error type for `spindle-agent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentError {
    /// Network or reqwest transport error.
    Http(String),
    /// Non-2xx HTTP status returned by an LLM or knowledge endpoint.
    HttpStatus { status: u16, body: String },
    /// JSON serialization or deserialization failure.
    Json(String),
    /// Error payload reported by an LLM provider.
    Provider(String),
    /// Invalid configuration or input parameter.
    InvalidConfig(String),
    /// Active run was cancelled by the user.
    Cancelled,
    /// Tool execution was denied by the user.
    ApprovalDenied(String),
    /// Tool approval request timed out.
    ApprovalTimeout(String),
    /// Tool execution failure.
    Tool(String),
    /// Local filesystem error.
    Io(String),
    /// Credential protection (DPAPI) error.
    Crypto(String),
}

impl fmt::Display for AgentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http(msg) => write!(f, "Agent 网络请求失败: {msg}"),
            Self::HttpStatus { status, body } => {
                if body.trim().is_empty() {
                    write!(f, "Agent 接口返回 HTTP {status}")
                } else {
                    let snippet: String = body.chars().take(400).collect();
                    write!(f, "Agent 接口返回 HTTP {status}: {snippet}")
                }
            }
            Self::Json(msg) => write!(f, "解析 Agent JSON 失败: {msg}"),
            Self::Provider(msg) => write!(f, "模型服务错误: {msg}"),
            Self::InvalidConfig(msg) => write!(f, "Agent 配置无效: {msg}"),
            Self::Cancelled => write!(f, "已取消当前生成"),
            Self::ApprovalDenied(msg) => write!(f, "用户拒绝执行操作: {msg}"),
            Self::ApprovalTimeout(msg) => write!(f, "等待操作审批超时: {msg}"),
            Self::Tool(msg) => write!(f, "工具执行失败: {msg}"),
            Self::Io(msg) => write!(f, "本地 IO 错误: {msg}"),
            Self::Crypto(msg) => write!(f, "密钥加解密错误: {msg}"),
        }
    }
}

impl std::error::Error for AgentError {}
