pub mod anthropic;
pub mod gemini;
pub mod ollama;
pub mod openai_compat;

use crate::config::{ProviderKind, ProviderProfile, ReasoningEffort};
use crate::error::AgentError;
use futures_util::StreamExt;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub type BoxFuture<'a, T> = Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub role: ChatRole,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub tool_calls: Vec<ToolCall>,
    #[serde(default)]
    pub tool_call_id: Option<String>,
    #[serde(default)]
    pub tool_name: Option<String>,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::System,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            tool_name: None,
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::User,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            tool_name: None,
        }
    }

    pub fn assistant(content: impl Into<String>, tool_calls: Vec<ToolCall>) -> Self {
        Self {
            role: ChatRole::Assistant,
            content: content.into(),
            tool_calls,
            tool_call_id: None,
            tool_name: None,
        }
    }

    pub fn tool_result(
        tool_call_id: impl Into<String>,
        tool_name: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        Self {
            role: ChatRole::Tool,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: Some(tool_call_id.into()),
            tool_name: Some(tool_name.into()),
        }
    }
}

/// System-level guidance used whenever a provider/model lacks a native reasoning-effort knob.
/// It only changes how much analysis is spent, never asks the model to expose chain-of-thought.
pub(crate) fn effort_directive(effort: ReasoningEffort) -> &'static str {
    match effort {
        ReasoningEffort::Low => {
            "【本次思考强度：低】优先快速给出结论，只做必要的检查，避免展开无关细节。只输出结论与必要依据，不要复述内部推理过程。"
        }
        ReasoningEffort::Medium => {
            "【本次思考强度：中】先完成必要的分析与校验，再简洁作答；复杂问题分步骤处理。只输出结论与必要依据，不要复述内部推理过程。"
        }
        ReasoningEffort::High => {
            "【本次思考强度：高】作答前充分推敲多种可能，验证关键假设与边界条件，再给出经过核对的结论。只输出结论与必要依据，不要复述内部推理过程。"
        }
        ReasoningEffort::XHigh => {
            "【本次思考强度：极高】投入最多推理预算：系统拆解问题、对比方案、逐项验证假设与风险，再给出最终结论。只输出结论与必要依据，不要复述内部推理过程。"
        }
    }
}

/// Return a copy of the conversation with the effort guidance appended to the system message.
pub(crate) fn with_effort_directive(
    messages: &[ChatMessage],
    effort: ReasoningEffort,
) -> Vec<ChatMessage> {
    let mut out = messages.to_vec();
    let directive = effort_directive(effort);
    if let Some(system) = out.iter_mut().find(|m| m.role == ChatRole::System) {
        if !system.content.trim().is_empty() {
            system.content.push_str("\n\n");
        }
        system.content.push_str(directive);
    } else {
        out.insert(0, ChatMessage::system(directive));
    }
    out
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmUsage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmTurnResponse {
    pub content: String,
    pub reasoning: String,
    pub tool_calls: Vec<ToolCall>,
    pub finish_reason: Option<String>,
    pub usage: LlmUsage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmStreamChunk {
    Delta(String),
    Reasoning(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderTestResult {
    pub ok: bool,
    pub message: String,
    pub latency_ms: u64,
    #[serde(default)]
    pub available_models: Vec<String>,
}

/// Abstract LLM provider interface so mock providers can drive ReAct tests.
pub trait LlmProvider: Send + Sync {
    fn stream_turn<'a>(
        &'a self,
        provider: &'a ProviderProfile,
        messages: &'a [ChatMessage],
        tools: &'a [ToolDefinition],
        reasoning_effort: ReasoningEffort,
        cancel: Arc<AtomicBool>,
        on_chunk: &'a mut (dyn FnMut(LlmStreamChunk) + Send),
    ) -> BoxFuture<'a, Result<LlmTurnResponse, AgentError>>;
}

pub struct RealLlmProvider {
    http: Client,
}

impl RealLlmProvider {
    pub fn new() -> Result<Self, AgentError> {
        Ok(Self {
            http: build_http_client()?,
        })
    }

    pub fn http(&self) -> &Client {
        &self.http
    }
}

impl Default for RealLlmProvider {
    fn default() -> Self {
        Self::new().expect("failed to build reqwest client")
    }
}

impl LlmProvider for RealLlmProvider {
    fn stream_turn<'a>(
        &'a self,
        provider: &'a ProviderProfile,
        messages: &'a [ChatMessage],
        tools: &'a [ToolDefinition],
        reasoning_effort: ReasoningEffort,
        cancel: Arc<AtomicBool>,
        on_chunk: &'a mut (dyn FnMut(LlmStreamChunk) + Send),
    ) -> BoxFuture<'a, Result<LlmTurnResponse, AgentError>> {
        Box::pin(stream_chat(
            &self.http,
            provider,
            messages,
            tools,
            reasoning_effort,
            cancel,
            on_chunk,
        ))
    }
}

pub fn build_http_client() -> Result<Client, AgentError> {
    Client::builder()
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| AgentError::Http(format!("创建 HTTP 客户端失败: {e}")))
}

pub async fn stream_chat(
    http: &Client,
    provider: &ProviderProfile,
    messages: &[ChatMessage],
    tools: &[ToolDefinition],
    reasoning_effort: ReasoningEffort,
    cancel: Arc<AtomicBool>,
    on_chunk: &mut (dyn FnMut(LlmStreamChunk) + Send),
) -> Result<LlmTurnResponse, AgentError> {
    if provider.base_url.trim().is_empty() {
        return Err(AgentError::InvalidConfig("模型 Base URL 不能为空".to_string()));
    }
    if provider.model.trim().is_empty() {
        return Err(AgentError::InvalidConfig("模型名称不能为空".to_string()));
    }
    if provider.kind.requires_api_key() && provider.api_key.trim().is_empty() {
        return Err(AgentError::InvalidConfig(format!(
            "「{}」尚未配置 API Key，请先在「Agent 设置 → 模型」中填写",
            provider.name
        )));
    }
    match provider.kind {
        ProviderKind::OpenaiCompat => {
            openai_compat::stream_chat(
                http,
                provider,
                messages,
                tools,
                reasoning_effort,
                cancel,
                on_chunk,
            )
            .await
        }
        ProviderKind::Anthropic => {
            anthropic::stream_chat(
                http,
                provider,
                messages,
                tools,
                reasoning_effort,
                cancel,
                on_chunk,
            )
            .await
        }
        ProviderKind::Gemini => {
            gemini::stream_chat(
                http,
                provider,
                messages,
                tools,
                reasoning_effort,
                cancel,
                on_chunk,
            )
            .await
        }
        ProviderKind::Ollama => {
            ollama::stream_chat(
                http,
                provider,
                messages,
                tools,
                reasoning_effort,
                cancel,
                on_chunk,
            )
            .await
        }
    }
}

pub async fn test_provider(
    http: &Client,
    provider: &ProviderProfile,
) -> Result<ProviderTestResult, AgentError> {
    if provider.base_url.trim().is_empty() {
        return Err(AgentError::InvalidConfig("模型 Base URL 不能为空".to_string()));
    }
    if provider.kind.requires_api_key() && provider.api_key.trim().is_empty() {
        return Err(AgentError::InvalidConfig("请先填写 API Key".to_string()));
    }
    match provider.kind {
        ProviderKind::OpenaiCompat => openai_compat::test_provider(http, provider).await,
        ProviderKind::Anthropic => anthropic::test_provider(http, provider).await,
        ProviderKind::Gemini => gemini::test_provider(http, provider).await,
        ProviderKind::Ollama => ollama::test_provider(http, provider).await,
    }
}

pub(crate) fn parse_json_args_lossy(raw: &str) -> Value {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Value::Object(serde_json::Map::new());
    }
    serde_json::from_str::<Value>(trimmed).unwrap_or_else(|_| Value::Object(serde_json::Map::new()))
}

/// Read an HTTP response body line-by-line safely across arbitrary UTF-8 TCP chunk boundaries.
pub(crate) async fn read_response_lines(
    resp: reqwest::Response,
    cancel: &AtomicBool,
    mut on_line: impl FnMut(&str) -> Result<(), AgentError>,
) -> Result<(), AgentError> {
    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::with_capacity(4096);

    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(AgentError::Cancelled);
        }
        let next = tokio::time::timeout(Duration::from_millis(250), stream.next()).await;
        let maybe_chunk = match next {
            Ok(item) => item,
            Err(_) => continue,
        };
        let Some(chunk_res) = maybe_chunk else {
            break;
        };
        let chunk = chunk_res.map_err(|e| AgentError::Http(format!("读取流式响应失败: {e}")))?;
        buf.extend_from_slice(&chunk);

        while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let mut line_bytes: Vec<u8> = buf.drain(..=pos).collect();
            while matches!(line_bytes.last(), Some(b'\n' | b'\r')) {
                line_bytes.pop();
            }
            let line = String::from_utf8_lossy(&line_bytes);
            on_line(&line)?;
        }
    }

    if !buf.is_empty() {
        while matches!(buf.last(), Some(b'\n' | b'\r')) {
            buf.pop();
        }
        let line = String::from_utf8_lossy(&buf);
        if !line.trim().is_empty() {
            on_line(&line)?;
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) async fn spawn_mock_sse_server(
    chunks: Vec<String>,
    content_type: &'static str,
) -> (
    String,
    tokio::task::JoinHandle<(String, std::collections::BTreeMap<String, String>, String)>,
) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let handle = tokio::spawn(async move {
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
        let mut hdrs = std::collections::BTreeMap::new();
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
        let req_body = String::from_utf8_lossy(&buf[header_end..header_end + cl]).to_string();

        let head_resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nConnection: close\r\n\r\n"
        );
        socket.write_all(head_resp.as_bytes()).await.expect("head");
        for chunk in chunks {
            socket.write_all(chunk.as_bytes()).await.expect("chunk");
            socket.flush().await.expect("flush");
        }
        let _ = socket.shutdown().await;
        (req_line, hdrs, req_body)
    });
    (format!("http://{addr}"), handle)
}
