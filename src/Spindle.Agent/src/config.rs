use crate::error::AgentError;
use serde::{Deserialize, Serialize};
use spindle_bridge_mys::auth::{load_json_protected, save_json_protected};
use std::collections::HashMap;
use std::fmt;
use std::path::Path;

pub const DEFAULT_SYSTEM_PROMPT: &str = r#"你是 Spindle Launcher 内置的原神桌面助手，语气简洁专业、以中文回答。
你可以调用工具查询本机启动器状态、日志诊断、Mod 配置、米游社实时便笺/签到、祈愿记录统计与明细、本地文档与米游社公开攻略/百科，以及查看或调整自动化规则。
规则：
1. 涉及数据查询时优先调用只读工具获取真实信息，不要编造树脂、抽卡垫抽或日志内容。
2. 严禁要求或复述任何敏感凭证（API Key、stoken、mid、authkey、MIHOYOSDK_ADL_*）。
3. 写配置、签到、同步抽卡、启动游戏或修改自动化规则前遵循系统审批机制，执行后清楚说明结果。
4. 遇到报错日志时给出可定位的原因与具体修改建议。"#;

/// Supported LLM provider protocol adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    OpenaiCompat,
    Anthropic,
    Gemini,
    Ollama,
}

impl ProviderKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::OpenaiCompat => "openai_compat",
            Self::Anthropic => "anthropic",
            Self::Gemini => "gemini",
            Self::Ollama => "ollama",
        }
    }

    pub fn requires_api_key(&self) -> bool {
        !matches!(self, Self::Ollama)
    }
}

/// Approval policy for tool execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalPolicy {
    /// Auto-run ReadOnly; ask before Mutating (with session remember) and Action.
    #[default]
    AskMutating,
    /// Auto-run ReadOnly and Mutating; always ask before Action (launch_game).
    AutoMutating,
    /// Always ask before Mutating (no session remember) and Action.
    AskAllWrites,
}

/// Per-conversation reasoning depth, modeled after Codex's reasoning-effort slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ReasoningEffort {
    Low,
    #[default]
    Medium,
    High,
    XHigh,
}

impl ReasoningEffort {
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::XHigh];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Low => "低",
            Self::Medium => "中",
            Self::High => "高",
            Self::XHigh => "极高",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "xhigh" | "extra_high" | "extra-high" | "extrahigh" => Some(Self::XHigh),
            _ => None,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Low => 0,
            Self::Medium => 1,
            Self::High => 2,
            Self::XHigh => 3,
        }
    }

    pub fn from_index(index: usize) -> Self {
        match index {
            0 => Self::Low,
            2 => Self::High,
            3 => Self::XHigh,
            _ => Self::Medium,
        }
    }
}

/// Full stored LLM provider configuration (API key encrypted via DPAPI on disk).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderProfile {
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub model: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default = "default_temperature")]
    pub temperature: f32,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_temperature() -> f32 {
    0.7
}

fn default_max_tokens() -> u32 {
    2048
}

fn default_true() -> bool {
    true
}

fn default_max_tool_steps() -> usize {
    8
}

fn default_system_prompt() -> String {
    DEFAULT_SYSTEM_PROMPT.to_string()
}

/// Redact an API key for UI/logging while keeping a short prefix and suffix for recognition.
pub fn mask_api_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        return "****".to_string();
    }
    let prefix: String = chars[..3].iter().collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}***{suffix}")
}

impl fmt::Debug for ProviderProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProviderProfile")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field(
                "api_key",
                &if self.api_key.trim().is_empty() {
                    "[EMPTY]"
                } else {
                    "[REDACTED]"
                },
            )
            .field("temperature", &self.temperature)
            .field("max_tokens", &self.max_tokens)
            .field("enabled", &self.enabled)
            .finish()
    }
}

/// Redacted provider summary safe to send to the frontend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSummary {
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub model: String,
    pub has_api_key: bool,
    pub api_key_masked: String,
    pub temperature: f32,
    pub max_tokens: u32,
    pub enabled: bool,
}

impl ProviderProfile {
    pub fn to_summary(&self) -> ProviderSummary {
        let has_api_key = !self.api_key.trim().is_empty();
        ProviderSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            kind: self.kind,
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            has_api_key,
            api_key_masked: mask_api_key(&self.api_key),
            temperature: self.temperature,
            max_tokens: self.max_tokens,
            enabled: self.enabled,
        }
    }
}

/// Input payload from frontend when updating a provider profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSaveInput {
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub model: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub clear_api_key: bool,
    #[serde(default = "default_temperature")]
    pub temperature: f32,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// Full persisted Agent configuration (stored encrypted via Windows DPAPI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentConfig {
    pub active_provider_id: String,
    pub providers: Vec<ProviderProfile>,
    #[serde(default = "default_system_prompt")]
    pub system_prompt: String,
    #[serde(default)]
    pub knowledge_dirs: Vec<String>,
    #[serde(default = "default_true")]
    pub allow_web_knowledge: bool,
    #[serde(default)]
    pub approval_policy: ApprovalPolicy,
    #[serde(default = "default_max_tool_steps")]
    pub max_tool_steps: usize,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            active_provider_id: "openai-compat".to_string(),
            providers: vec![
                ProviderProfile {
                    id: "openai-compat".to_string(),
                    name: "OpenAI 兼容 / DeepSeek".to_string(),
                    kind: ProviderKind::OpenaiCompat,
                    base_url: "https://api.deepseek.com/v1".to_string(),
                    model: "deepseek-chat".to_string(),
                    api_key: String::new(),
                    temperature: 0.7,
                    max_tokens: 2048,
                    enabled: true,
                },
                ProviderProfile {
                    id: "anthropic".to_string(),
                    name: "Anthropic Claude".to_string(),
                    kind: ProviderKind::Anthropic,
                    base_url: "https://api.anthropic.com".to_string(),
                    model: "claude-sonnet-4-20250514".to_string(),
                    api_key: String::new(),
                    temperature: 0.7,
                    max_tokens: 2048,
                    enabled: true,
                },
                ProviderProfile {
                    id: "gemini".to_string(),
                    name: "Google Gemini".to_string(),
                    kind: ProviderKind::Gemini,
                    base_url: "https://generativelanguage.googleapis.com".to_string(),
                    model: "gemini-2.5-flash".to_string(),
                    api_key: String::new(),
                    temperature: 0.7,
                    max_tokens: 2048,
                    enabled: true,
                },
                ProviderProfile {
                    id: "ollama".to_string(),
                    name: "本地 Ollama".to_string(),
                    kind: ProviderKind::Ollama,
                    base_url: "http://127.0.0.1:11434".to_string(),
                    model: "qwen2.5:7b".to_string(),
                    api_key: String::new(),
                    temperature: 0.7,
                    max_tokens: 2048,
                    enabled: true,
                },
            ],
            system_prompt: DEFAULT_SYSTEM_PROMPT.to_string(),
            knowledge_dirs: Vec::new(),
            allow_web_knowledge: true,
            approval_policy: ApprovalPolicy::AskMutating,
            max_tool_steps: 8,
        }
    }
}

/// Redacted configuration view returned to the UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentConfigView {
    pub active_provider_id: String,
    pub providers: Vec<ProviderSummary>,
    pub system_prompt: String,
    pub knowledge_dirs: Vec<String>,
    pub allow_web_knowledge: bool,
    pub approval_policy: ApprovalPolicy,
    pub max_tool_steps: usize,
    pub storage_warning: Option<String>,
}

/// Input payload from frontend when saving Agent configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentConfigSaveInput {
    pub active_provider_id: String,
    pub providers: Vec<ProviderSaveInput>,
    #[serde(default)]
    pub system_prompt: Option<String>,
    #[serde(default)]
    pub knowledge_dirs: Vec<String>,
    #[serde(default = "default_true")]
    pub allow_web_knowledge: bool,
    #[serde(default)]
    pub approval_policy: ApprovalPolicy,
    #[serde(default = "default_max_tool_steps")]
    pub max_tool_steps: usize,
}

impl AgentConfig {
    pub fn to_view(&self, storage_warning: Option<String>) -> AgentConfigView {
        AgentConfigView {
            active_provider_id: self.active_provider_id.clone(),
            providers: self.providers.iter().map(ProviderProfile::to_summary).collect(),
            system_prompt: self.system_prompt.clone(),
            knowledge_dirs: self.knowledge_dirs.clone(),
            allow_web_knowledge: self.allow_web_knowledge,
            approval_policy: self.approval_policy,
            max_tool_steps: self.max_tool_steps,
            storage_warning,
        }
    }

    pub fn active_provider(&self, override_id: Option<&str>) -> Option<&ProviderProfile> {
        let wanted = override_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(self.active_provider_id.as_str());
        self.providers
            .iter()
            .find(|p| p.id == wanted)
            .or_else(|| self.providers.iter().find(|p| p.enabled))
    }

    /// Merge frontend edits while preserving stored API keys when `api_key` is omitted/empty.
    pub fn apply_save_input(&mut self, input: AgentConfigSaveInput) {
        let existing_keys: HashMap<String, String> = self
            .providers
            .iter()
            .map(|p| (p.id.clone(), p.api_key.clone()))
            .collect();

        let mut next_providers = Vec::with_capacity(input.providers.len());
        for p in input.providers {
            let id = p.id.trim().to_string();
            if id.is_empty() {
                continue;
            }
            let api_key = if p.clear_api_key {
                String::new()
            } else if let Some(new_key) = p.api_key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                new_key.to_string()
            } else {
                existing_keys.get(&id).cloned().unwrap_or_default()
            };
            next_providers.push(ProviderProfile {
                id,
                name: p.name.trim().to_string(),
                kind: p.kind,
                base_url: p.base_url.trim().trim_end_matches('/').to_string(),
                model: p.model.trim().to_string(),
                api_key,
                temperature: p.temperature.clamp(0.0, 2.0),
                max_tokens: p.max_tokens.clamp(64, 32_768),
                enabled: p.enabled,
            });
        }

        if !next_providers.is_empty() {
            self.providers = next_providers;
        }
        let wanted_active = input.active_provider_id.trim();
        if self.providers.iter().any(|p| p.id == wanted_active) {
            self.active_provider_id = wanted_active.to_string();
        } else if let Some(first) = self.providers.first() {
            self.active_provider_id = first.id.clone();
        }

        if let Some(prompt) = input.system_prompt {
            let trimmed = prompt.trim();
            self.system_prompt = if trimmed.is_empty() {
                DEFAULT_SYSTEM_PROMPT.to_string()
            } else {
                trimmed.to_string()
            };
        }

        let mut dirs: Vec<String> = Vec::new();
        for d in input.knowledge_dirs {
            let trimmed = d.trim();
            if !trimmed.is_empty() && !dirs.iter().any(|e| e.eq_ignore_ascii_case(trimmed)) {
                dirs.push(trimmed.to_string());
            }
        }
        self.knowledge_dirs = dirs;
        self.allow_web_knowledge = input.allow_web_knowledge;
        self.approval_policy = input.approval_policy;
        self.max_tool_steps = input.max_tool_steps.clamp(1, 16);
    }
}

pub fn config_file_path(data_dir: &Path) -> std::path::PathBuf {
    data_dir.join("agent_providers.dat")
}

/// Load encrypted Agent configuration from `<data_dir>/agent_providers.dat`.
pub fn load_agent_config(data_dir: &Path) -> (AgentConfig, Option<String>) {
    let path = config_file_path(data_dir);
    if !path.exists() {
        return (AgentConfig::default(), None);
    }
    match load_json_protected::<AgentConfig>(&path) {
        Ok(Some(mut cfg)) => {
            if cfg.providers.is_empty() {
                cfg.providers = AgentConfig::default().providers;
            }
            if !cfg.providers.iter().any(|p| p.id == cfg.active_provider_id) {
                cfg.active_provider_id = cfg.providers[0].id.clone();
            }
            cfg.max_tool_steps = cfg.max_tool_steps.clamp(1, 16);
            (cfg, None)
        }
        Ok(None) => (AgentConfig::default(), None),
        Err(e) => (
            AgentConfig::default(),
            Some(format!("读取加密 Agent 配置失败：{e}")),
        ),
    }
}

/// Save Agent configuration encrypted with Windows DPAPI to `<data_dir>/agent_providers.dat`.
pub fn save_agent_config(data_dir: &Path, config: &AgentConfig) -> Result<(), AgentError> {
    let path = config_file_path(data_dir);
    save_json_protected(&path, config).map_err(|e| AgentError::Crypto(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_config_roundtrip_and_redaction() {
        let dir = std::env::temp_dir().join(format!("spindle-agent-cfg-{}", uuid::Uuid::new_v4()));
        let mut cfg = AgentConfig::default();
        cfg.providers[0].api_key = "sk-test-secret-value-9f2a".to_string();
        let dbg = format!("{:?}", cfg.providers[0]);
        assert!(!dbg.contains("sk-test-secret-value-9f2a"));
        assert!(dbg.contains("[REDACTED]"));

        save_agent_config(&dir, &cfg).expect("save ok");
        let (loaded, warn) = load_agent_config(&dir);
        assert!(warn.is_none());
        assert_eq!(loaded.providers[0].api_key, "sk-test-secret-value-9f2a");

        let view = loaded.to_view(None);
        assert!(view.providers[0].has_api_key);
        assert_eq!(view.providers[0].api_key_masked, "sk-***9f2a");
        assert!(!format!("{view:?}").contains("secret-value"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_preserves_existing_api_key_unless_replaced_or_cleared() {
        let mut cfg = AgentConfig::default();
        cfg.providers[0].api_key = "sk-keep-me-1234".to_string();
        cfg.providers[1].api_key = "sk-ant-old-5678".to_string();
        cfg.providers[2].api_key = "AIza-clear-me-9999".to_string();

        cfg.apply_save_input(AgentConfigSaveInput {
            active_provider_id: "anthropic".to_string(),
            providers: vec![
                ProviderSaveInput {
                    id: "openai-compat".to_string(),
                    name: "DeepSeek".to_string(),
                    kind: ProviderKind::OpenaiCompat,
                    base_url: "https://api.deepseek.com/v1/".to_string(),
                    model: "deepseek-reasoner".to_string(),
                    api_key: Some("   ".to_string()),
                    clear_api_key: false,
                    temperature: 0.5,
                    max_tokens: 4096,
                    enabled: true,
                },
                ProviderSaveInput {
                    id: "anthropic".to_string(),
                    name: "Claude".to_string(),
                    kind: ProviderKind::Anthropic,
                    base_url: "https://api.anthropic.com".to_string(),
                    model: "claude-sonnet-4-20250514".to_string(),
                    api_key: Some("sk-ant-new-0000".to_string()),
                    clear_api_key: false,
                    temperature: 0.7,
                    max_tokens: 2048,
                    enabled: true,
                },
                ProviderSaveInput {
                    id: "gemini".to_string(),
                    name: "Gemini".to_string(),
                    kind: ProviderKind::Gemini,
                    base_url: "https://generativelanguage.googleapis.com".to_string(),
                    model: "gemini-2.5-flash".to_string(),
                    api_key: None,
                    clear_api_key: true,
                    temperature: 0.7,
                    max_tokens: 2048,
                    enabled: true,
                },
            ],
            system_prompt: None,
            knowledge_dirs: vec!["D:\\Docs".to_string(), "d:\\docs".to_string()],
            allow_web_knowledge: true,
            approval_policy: ApprovalPolicy::AskMutating,
            max_tool_steps: 99,
        });

        assert_eq!(cfg.active_provider_id, "anthropic");
        assert_eq!(cfg.providers[0].api_key, "sk-keep-me-1234");
        assert_eq!(cfg.providers[0].base_url, "https://api.deepseek.com/v1");
        assert_eq!(cfg.providers[1].api_key, "sk-ant-new-0000");
        assert_eq!(cfg.providers[2].api_key, "");
        assert_eq!(cfg.knowledge_dirs, vec!["D:\\Docs"]);
        assert_eq!(cfg.max_tool_steps, 16);
    }

    #[test]
    fn reasoning_effort_serde_and_roundtrip() {
        assert_eq!(ReasoningEffort::default(), ReasoningEffort::Medium);
        assert_eq!(ReasoningEffort::from_index(3), ReasoningEffort::XHigh);
        assert_eq!(ReasoningEffort::parse("XHIGH"), Some(ReasoningEffort::XHigh));
        assert_eq!(ReasoningEffort::parse("bogus"), None);
        let encoded = serde_json::to_string(&ReasoningEffort::XHigh).unwrap();
        assert_eq!(encoded, "\"xhigh\"");
        let decoded: ReasoningEffort = serde_json::from_str("\"low\"").unwrap();
        assert_eq!(decoded, ReasoningEffort::Low);
    }
}
