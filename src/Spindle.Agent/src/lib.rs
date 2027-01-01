//! MIT-licensed AI Agent runtime, multi-provider LLM adapters, knowledge retrieval,
//! and background automation engine for Spindle Launcher.
//!
//! Decoupled from the AGPL v3.0 `Spindle.Runtime` via [`AgentHost`].

pub mod automation;
pub mod config;
pub mod error;
pub mod llm;
pub mod runtime;
pub mod tools;

pub use automation::{
    AutomationEngine, AutomationKind, AutomationLogEntry, AutomationNotification, AutomationRule,
};
pub use config::{
    load_agent_config, mask_api_key, save_agent_config, AgentConfig, AgentConfigSaveInput,
    AgentConfigView, ApprovalPolicy, ProviderKind, ProviderProfile, ProviderSaveInput,
    ProviderSummary, ReasoningEffort,
};
pub use error::AgentError;
pub use llm::{
    stream_chat, test_provider, ChatMessage, ChatRole, LlmProvider, LlmStreamChunk,
    LlmTurnResponse, LlmUsage, ProviderTestResult, ToolCall, ToolDefinition,
};
pub use runtime::approval::{ApprovalDecision, ApprovalHub, ApprovalRequest};
pub use runtime::session::{
    delete_session, list_sessions, load_session, rename_session, save_session,
    set_session_reasoning_effort, AgentSession, SessionSummary, StoredMessage, ToolTraceItem,
};
pub use runtime::{AgentRuntime, AgentStreamEvent};
pub use tools::{all_tool_definitions, tool_risk, AgentHost, BoxFuture, ToolRisk};
