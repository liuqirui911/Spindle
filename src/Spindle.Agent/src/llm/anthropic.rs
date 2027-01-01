use crate::config::{ProviderProfile, ReasoningEffort};
use crate::error::AgentError;
use crate::llm::{
    parse_json_args_lossy, read_response_lines, with_effort_directive, ChatMessage, ChatRole,
    LlmStreamChunk, LlmTurnResponse, ProviderTestResult, ToolCall, ToolDefinition,
};
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;

fn messages_url(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with("/v1") {
        format!("{trimmed}/messages")
    } else {
        format!("{trimmed}/v1/messages")
    }
}

fn map_messages(messages: &[ChatMessage]) -> (Option<String>, Vec<Value>) {
    let mut system_parts: Vec<String> = Vec::new();
    let mut out: Vec<Value> = Vec::new();

    for msg in messages {
        match msg.role {
            ChatRole::System => {
                if !msg.content.trim().is_empty() {
                    system_parts.push(msg.content.clone());
                }
            }
            ChatRole::User => {
                out.push(json!({ "role": "user", "content": msg.content }));
            }
            ChatRole::Assistant => {
                let mut blocks: Vec<Value> = Vec::new();
                if !msg.content.is_empty() {
                    blocks.push(json!({ "type": "text", "text": msg.content }));
                }
                for tc in &msg.tool_calls {
                    blocks.push(json!({
                        "type": "tool_use",
                        "id": tc.id,
                        "name": tc.name,
                        "input": tc.arguments,
                    }));
                }
                if !blocks.is_empty() {
                    out.push(json!({ "role": "assistant", "content": blocks }));
                }
            }
            ChatRole::Tool => {
                let block = json!({
                    "type": "tool_result",
                    "tool_use_id": msg.tool_call_id.clone().unwrap_or_default(),
                    "content": msg.content,
                });
                // Merge consecutive tool results into one user message per Anthropic schema.
                let merged = if let Some(last) = out.last_mut() {
                    if last.get("role").and_then(Value::as_str) == Some("user") {
                        if let Some(arr) = last.get_mut("content").and_then(Value::as_array_mut) {
                            arr.push(block.clone());
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                } else {
                    false
                };
                if !merged {
                    out.push(json!({ "role": "user", "content": [block] }));
                }
            }
        }
    }

    let system = if system_parts.is_empty() {
        None
    } else {
        Some(system_parts.join("\n\n"))
    };
    (system, out)
}

fn map_tools(tools: &[ToolDefinition]) -> Vec<Value> {
    tools
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "input_schema": t.parameters,
            })
        })
        .collect()
}

struct PartialToolBlock {
    id: String,
    name: String,
    json_buf: String,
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
    let url = messages_url(&provider.base_url);
    // Extended thinking blocks need to be echoed back across tool turns; until the message schema
    // stores signatures, guide depth through the system prompt so tool loops stay valid.
    let guided = with_effort_directive(messages, reasoning_effort);
    let (system, mapped) = map_messages(&guided);
    let mut payload = json!({
        "model": provider.model,
        "messages": mapped,
        "max_tokens": provider.max_tokens,
        "temperature": provider.temperature,
        "stream": true,
    });
    if let Some(sys) = system {
        payload["system"] = Value::String(sys);
    }
    if !tools.is_empty() {
        payload["tools"] = Value::Array(map_tools(tools));
    }

    let resp = http
        .post(&url)
        .header(CONTENT_TYPE, "application/json")
        .header(ACCEPT, "text/event-stream")
        .header("x-api-key", provider.api_key.trim())
        .header("anthropic-version", "2023-06-01")
        .json(&payload)
        .send()
        .await
        .map_err(|e| AgentError::Http(e.to_string()))?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(AgentError::HttpStatus {
            status: status.as_u16(),
            body,
        });
    }

    let mut out = LlmTurnResponse::default();
    let mut tool_blocks: BTreeMap<usize, PartialToolBlock> = BTreeMap::new();
    let mut sse_error: Option<String> = None;

    read_response_lines(resp, &cancel, |line| {
        let trimmed = line.trim();
        let Some(data) = trimmed.strip_prefix("data:") else {
            return Ok(());
        };
        let data = data.trim();
        if data.is_empty() {
            return Ok(());
        }
        let val: Value = match serde_json::from_str(data) {
            Ok(v) => v,
            Err(_) => return Ok(()),
        };
        let ev_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        match ev_type {
            "error" => {
                let msg = val
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("Anthropic SSE error");
                sse_error = Some(msg.to_string());
            }
            "message_start" => {
                if let Some(it) = val.pointer("/message/usage/input_tokens").and_then(Value::as_u64) {
                    out.usage.input_tokens = Some(it);
                }
            }
            "message_delta" => {
                if let Some(reason) = val.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    out.finish_reason = Some(reason.to_string());
                }
                if let Some(ot) = val.pointer("/usage/output_tokens").and_then(Value::as_u64) {
                    out.usage.output_tokens = Some(ot);
                }
            }
            "content_block_start" => {
                let idx = val.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let cb = val.get("content_block").unwrap_or(&Value::Null);
                if cb.get("type").and_then(Value::as_str) == Some("tool_use") {
                    let id = cb.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                    let name = cb.get("name").and_then(Value::as_str).unwrap_or("").to_string();
                    let initial_input = cb
                        .get("input")
                        .filter(|v| v.as_object().is_some_and(|m| !m.is_empty()))
                        .map(Value::to_string)
                        .unwrap_or_default();
                    tool_blocks.insert(
                        idx,
                        PartialToolBlock {
                            id,
                            name,
                            json_buf: initial_input,
                        },
                    );
                }
            }
            "content_block_delta" => {
                let idx = val.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let delta = val.get("delta").unwrap_or(&Value::Null);
                match delta.get("type").and_then(Value::as_str).unwrap_or("") {
                    "text_delta" => {
                        if let Some(text) = delta.get("text").and_then(Value::as_str) {
                            if !text.is_empty() {
                                out.content.push_str(text);
                                on_chunk(LlmStreamChunk::Delta(text.to_string()));
                            }
                        }
                    }
                    "thinking_delta" => {
                        if let Some(text) = delta.get("thinking").and_then(Value::as_str) {
                            if !text.is_empty() {
                                out.reasoning.push_str(text);
                                on_chunk(LlmStreamChunk::Reasoning(text.to_string()));
                            }
                        }
                    }
                    "input_json_delta" => {
                        if let Some(part) = delta.get("partial_json").and_then(Value::as_str) {
                            if let Some(tb) = tool_blocks.get_mut(&idx) {
                                tb.json_buf.push_str(part);
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    })
    .await?;

    if let Some(err) = sse_error {
        return Err(AgentError::Provider(err));
    }

    for (idx, tb) in tool_blocks {
        if tb.name.trim().is_empty() {
            continue;
        }
        out.tool_calls.push(ToolCall {
            id: if tb.id.is_empty() {
                format!("toolu_{idx}")
            } else {
                tb.id
            },
            name: tb.name,
            arguments: parse_json_args_lossy(&tb.json_buf),
        });
    }

    Ok(out)
}

pub async fn test_provider(
    http: &Client,
    provider: &ProviderProfile,
) -> Result<ProviderTestResult, AgentError> {
    let start = Instant::now();
    let cancel = Arc::new(AtomicBool::new(false));
    let mut noop = |_chunk: LlmStreamChunk| {};
    let mut test_profile = provider.clone();
    test_profile.max_tokens = 16;
    let _ = stream_chat(
        http,
        &test_profile,
        &[ChatMessage::user("ping")],
        &[],
        ReasoningEffort::Low,
        cancel,
        &mut noop,
    )
    .await?;
    let elapsed = start.elapsed().as_millis() as u64;
    Ok(ProviderTestResult {
        ok: true,
        message: format!("Anthropic 连接成功（{} ms）", elapsed),
        latency_ms: elapsed,
        available_models: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ProviderKind;
    use crate::llm::{build_http_client, spawn_mock_sse_server};

    #[tokio::test]
    async fn streams_text_and_tool_use_blocks() {
        let chunks = vec![
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":42}}}\n\n".to_string(),
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"正在查询\"}}\n\n".to_string(),
            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_9\",\"name\":\"workspace_summary\",\"input\":{}}}\n\n".to_string(),
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"verbose\\\":true}\"}}\n\n".to_string(),
            "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":12}}\n\n".to_string(),
        ];
        let (base, handle) = spawn_mock_sse_server(chunks, "text/event-stream").await;
        let provider = ProviderProfile {
            id: "ant".to_string(),
            name: "Claude".to_string(),
            kind: ProviderKind::Anthropic,
            base_url: base,
            model: "claude-sonnet-4-20250514".to_string(),
            api_key: "sk-ant-mock".to_string(),
            temperature: 0.3,
            max_tokens: 512,
            enabled: true,
        };
        let http = build_http_client().expect("http");
        let mut streamed = String::new();
        let res = stream_chat(
            &http,
            &provider,
            &[ChatMessage::system("sys"), ChatMessage::user("status")],
            &[ToolDefinition {
                name: "workspace_summary".to_string(),
                description: "summary".to_string(),
                parameters: json!({"type": "object"}),
            }],
            ReasoningEffort::Medium,
            Arc::new(AtomicBool::new(false)),
            &mut |c| {
                if let LlmStreamChunk::Delta(s) = c {
                    streamed.push_str(&s);
                }
            },
        )
        .await
        .expect("ok");

        assert_eq!(streamed, "正在查询");
        assert_eq!(res.usage.input_tokens, Some(42));
        assert_eq!(res.usage.output_tokens, Some(12));
        assert_eq!(res.tool_calls.len(), 1);
        assert_eq!(res.tool_calls[0].id, "toolu_9");
        assert_eq!(res.tool_calls[0].arguments, json!({"verbose": true}));

        let (req_line, hdrs, body) = handle.await.expect("req");
        assert_eq!(req_line, "POST /v1/messages HTTP/1.1");
        assert_eq!(hdrs.get("x-api-key").map(String::as_str), Some("sk-ant-mock"));
        assert_eq!(hdrs.get("anthropic-version").map(String::as_str), Some("2023-06-01"));
        assert!(body.contains("\"system\":\"sys"));
        assert!(body.contains("本次思考强度：中"));
    }
}
