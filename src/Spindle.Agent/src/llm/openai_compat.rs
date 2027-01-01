use crate::config::{ProviderProfile, ReasoningEffort};
use crate::error::AgentError;
use crate::llm::{
    parse_json_args_lossy, read_response_lines, with_effort_directive, ChatMessage, ChatRole,
    LlmStreamChunk, LlmTurnResponse, ProviderTestResult, ToolCall, ToolDefinition,
};
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;

fn endpoint_url(base_url: &str, suffix: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with("/v1")
        || trimmed.ends_with("/v2")
        || trimmed.ends_with("/v3")
        || trimmed.ends_with("/v4")
    {
        format!("{trimmed}{suffix}")
    } else if trimmed.contains("/v1/") || trimmed.contains("/openai") {
        format!("{trimmed}{suffix}")
    } else {
        format!("{trimmed}/v1{suffix}")
    }
}

fn map_messages(messages: &[ChatMessage]) -> Vec<Value> {
    messages
        .iter()
        .map(|msg| match msg.role {
            ChatRole::System => json!({ "role": "system", "content": msg.content }),
            ChatRole::User => json!({ "role": "user", "content": msg.content }),
            ChatRole::Assistant => {
                if msg.tool_calls.is_empty() {
                    json!({ "role": "assistant", "content": msg.content })
                } else {
                    let calls: Vec<Value> = msg
                        .tool_calls
                        .iter()
                        .map(|tc| {
                            json!({
                                "id": tc.id,
                                "type": "function",
                                "function": {
                                    "name": tc.name,
                                    "arguments": tc.arguments.to_string(),
                                }
                            })
                        })
                        .collect();
                    json!({
                        "role": "assistant",
                        "content": if msg.content.is_empty() { Value::Null } else { Value::String(msg.content.clone()) },
                        "tool_calls": calls,
                    })
                }
            }
            ChatRole::Tool => json!({
                "role": "tool",
                "tool_call_id": msg.tool_call_id.clone().unwrap_or_default(),
                "content": msg.content,
            }),
        })
        .collect()
}

fn map_tools(tools: &[ToolDefinition]) -> Vec<Value> {
    tools
        .iter()
        .map(|t| {
            json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters,
                }
            })
        })
        .collect()
}

/// OpenAI reasoning models accept a native `reasoning_effort` field. Other OpenAI-compatible
/// providers (DeepSeek, Qwen, proxies) may reject unknown parameters, so only the known OpenAI
/// reasoning families get the native field; every other model receives the effort directive.
fn supports_native_reasoning_effort(model: &str) -> bool {
    let m = model.trim().to_ascii_lowercase();
    ["gpt-5", "gpt-oss", "codex", "o1", "o3", "o4"]
        .iter()
        .any(|needle| m.contains(needle))
}

/// `xhigh` is only understood by newer GPT-5.x / Codex Max families; older reasoning models
/// clamp to `high` instead of rejecting the request.
fn native_effort_value(effort: ReasoningEffort, model: &str) -> &'static str {
    match effort {
        ReasoningEffort::Low => "low",
        ReasoningEffort::Medium => "medium",
        ReasoningEffort::High => "high",
        ReasoningEffort::XHigh => {
            let m = model.trim().to_ascii_lowercase();
            if m.contains("gpt-5.") || m.contains("codex-max") {
                "xhigh"
            } else {
                "high"
            }
        }
    }
}

#[derive(Default)]
struct PartialToolCall {
    id: String,
    name: String,
    arguments: String,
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
    let url = endpoint_url(&provider.base_url, "/chat/completions");
    let native_effort = supports_native_reasoning_effort(&provider.model);
    let mapped_messages = if native_effort {
        map_messages(messages)
    } else {
        map_messages(&with_effort_directive(messages, reasoning_effort))
    };
    let mut payload = json!({
        "model": provider.model,
        "messages": mapped_messages,
        "stream": true,
    });
    if native_effort {
        // OpenAI reasoning models use max_completion_tokens and reject non-default temperature.
        payload["max_completion_tokens"] = json!(provider.max_tokens);
        payload["reasoning_effort"] =
            Value::String(native_effort_value(reasoning_effort, &provider.model).to_string());
    } else {
        payload["temperature"] = json!(provider.temperature);
        payload["max_tokens"] = json!(provider.max_tokens);
    }
    if !tools.is_empty() {
        payload["tools"] = Value::Array(map_tools(tools));
        payload["tool_choice"] = Value::String("auto".to_string());
    }

    let resp = http
        .post(&url)
        .header(CONTENT_TYPE, "application/json")
        .header(ACCEPT, "text/event-stream")
        .header(AUTHORIZATION, format!("Bearer {}", provider.api_key.trim()))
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
    let mut tool_acc: BTreeMap<usize, PartialToolCall> = BTreeMap::new();
    let mut sse_error: Option<String> = None;

    read_response_lines(resp, &cancel, |line| {
        let trimmed = line.trim();
        let Some(data) = trimmed.strip_prefix("data:") else {
            return Ok(());
        };
        let data = data.trim();
        if data.is_empty() || data == "[DONE]" {
            return Ok(());
        }
        let val: Value = match serde_json::from_str(data) {
            Ok(v) => v,
            Err(_) => return Ok(()),
        };
        if let Some(err_msg) = val.pointer("/error/message").and_then(Value::as_str) {
            sse_error = Some(err_msg.to_string());
            return Ok(());
        }
        if let Some(usage) = val.get("usage") {
            if let Some(it) = usage.get("prompt_tokens").and_then(Value::as_u64) {
                out.usage.input_tokens = Some(it);
            }
            if let Some(ot) = usage.get("completion_tokens").and_then(Value::as_u64) {
                out.usage.output_tokens = Some(ot);
            }
        }
        let Some(choice) = val.pointer("/choices/0") else {
            return Ok(());
        };
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            out.finish_reason = Some(reason.to_string());
        }
        let Some(delta) = choice.get("delta") else {
            return Ok(());
        };
        if let Some(rc) = delta
            .get("reasoning_content")
            .or_else(|| delta.get("reasoning"))
            .and_then(Value::as_str)
        {
            if !rc.is_empty() {
                out.reasoning.push_str(rc);
                on_chunk(LlmStreamChunk::Reasoning(rc.to_string()));
            }
        }
        if let Some(content) = delta.get("content").and_then(Value::as_str) {
            if !content.is_empty() {
                out.content.push_str(content);
                on_chunk(LlmStreamChunk::Delta(content.to_string()));
            }
        }
        if let Some(tcs) = delta.get("tool_calls").and_then(Value::as_array) {
            for tc in tcs {
                let idx = tc.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let entry = tool_acc.entry(idx).or_default();
                if let Some(id) = tc.get("id").and_then(Value::as_str) {
                    if !id.is_empty() {
                        entry.id = id.to_string();
                    }
                }
                if let Some(name) = tc.pointer("/function/name").and_then(Value::as_str) {
                    if !name.is_empty() {
                        entry.name.push_str(name);
                    }
                }
                if let Some(args) = tc.pointer("/function/arguments").and_then(Value::as_str) {
                    entry.arguments.push_str(args);
                }
            }
        }
        Ok(())
    })
    .await?;

    if let Some(err) = sse_error {
        return Err(AgentError::Provider(err));
    }

    for (idx, tc) in tool_acc {
        if tc.name.trim().is_empty() {
            continue;
        }
        out.tool_calls.push(ToolCall {
            id: if tc.id.is_empty() {
                format!("call_{idx}")
            } else {
                tc.id
            },
            name: tc.name,
            arguments: parse_json_args_lossy(&tc.arguments),
        });
    }

    Ok(out)
}

pub async fn test_provider(
    http: &Client,
    provider: &ProviderProfile,
) -> Result<ProviderTestResult, AgentError> {
    let start = Instant::now();
    let models_url = endpoint_url(&provider.base_url, "/models");
    let resp = http
        .get(&models_url)
        .header(AUTHORIZATION, format!("Bearer {}", provider.api_key.trim()))
        .send()
        .await;

    if let Ok(r) = resp {
        if r.status().is_success() {
            let text = r.text().await.unwrap_or_default();
            let mut models: Vec<String> = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| {
                    v.get("data").and_then(Value::as_array).map(|arr| {
                        arr.iter()
                            .filter_map(|item| item.get("id").and_then(Value::as_str).map(ToOwned::to_owned))
                            .take(40)
                            .collect()
                    })
                })
                .unwrap_or_default();
            models.sort();
            let elapsed = start.elapsed().as_millis() as u64;
            return Ok(ProviderTestResult {
                ok: true,
                message: format!("连接成功（{} ms，检测到 {} 个可用模型）", elapsed, models.len()),
                latency_ms: elapsed,
                available_models: models,
            });
        }
    }

    // Fallback probe: minimal 1-token chat completion for providers without /models.
    let cancel = Arc::new(AtomicBool::new(false));
    let mut noop = |_chunk: LlmStreamChunk| {};
    let _ = stream_chat(
        http,
        provider,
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
        message: format!("对话测试成功（{} ms）", elapsed),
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
    async fn streams_text_reasoning_and_accumulated_tool_calls() {
        let chunks = vec![
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"先查\"}}]}\n\n".to_string(),
            "data: {\"choices\":[{\"delta\":{\"content\":\"你好，\"}}]}\n\n".to_string(),
            "data: {\"choices\":[{\"delta\":{\"content\":\"旅行者\"}}]}\n\n".to_string(),
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"gacha_get_\",\"arguments\":\"{\\\"pool\\\"\"}}]}}]}\n\n".to_string(),
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"name\":\"summary\",\"arguments\":\":\\\"301\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n".to_string(),
            "data: [DONE]\n\n".to_string(),
        ];
        let (base, handle) = spawn_mock_sse_server(chunks, "text/event-stream").await;
        let provider = ProviderProfile {
            id: "test".to_string(),
            name: "Test".to_string(),
            kind: ProviderKind::OpenaiCompat,
            base_url: base,
            model: "deepseek-chat".to_string(),
            api_key: "sk-mock-123".to_string(),
            temperature: 0.5,
            max_tokens: 512,
            enabled: true,
        };
        let http = build_http_client().expect("http");
        let mut streamed = String::new();
        let mut reasoning = String::new();
        let res = stream_chat(
            &http,
            &provider,
            &[ChatMessage::system("sys"), ChatMessage::user("hi")],
            &[ToolDefinition {
                name: "gacha_get_summary".to_string(),
                description: "desc".to_string(),
                parameters: json!({"type": "object"}),
            }],
            ReasoningEffort::High,
            Arc::new(AtomicBool::new(false)),
            &mut |chunk| match chunk {
                LlmStreamChunk::Delta(s) => streamed.push_str(&s),
                LlmStreamChunk::Reasoning(s) => reasoning.push_str(&s),
            },
        )
        .await
        .expect("stream ok");

        assert_eq!(streamed, "你好，旅行者");
        assert_eq!(reasoning, "先查");
        assert_eq!(res.content, "你好，旅行者");
        assert_eq!(res.tool_calls.len(), 1);
        assert_eq!(res.tool_calls[0].id, "call_1");
        assert_eq!(res.tool_calls[0].name, "gacha_get_summary");
        assert_eq!(res.tool_calls[0].arguments, json!({"pool": "301"}));

        let (req_line, hdrs, body) = handle.await.expect("req");
        assert_eq!(req_line, "POST /v1/chat/completions HTTP/1.1");
        assert_eq!(
            hdrs.get("authorization").map(String::as_str),
            Some("Bearer sk-mock-123")
        );
        // Non-OpenAI compatible models receive the system directive and no unknown field.
        assert!(!body.contains("reasoning_effort"));
        assert!(body.contains("本次思考强度：高"));
    }

    #[tokio::test]
    async fn openai_reasoning_model_uses_native_reasoning_effort() {
        let chunks = vec![
            "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\n".to_string(),
            "data: [DONE]\n\n".to_string(),
        ];
        let (base, handle) = spawn_mock_sse_server(chunks, "text/event-stream").await;
        let provider = ProviderProfile {
            id: "openai-test".to_string(),
            name: "OpenAI".to_string(),
            kind: ProviderKind::OpenaiCompat,
            base_url: base,
            model: "gpt-5.1-codex-max".to_string(),
            api_key: "sk-mock-456".to_string(),
            temperature: 0.2,
            max_tokens: 512,
            enabled: true,
        };
        let http = build_http_client().expect("http");
        let res = stream_chat(
            &http,
            &provider,
            &[ChatMessage::system("sys"), ChatMessage::user("hi")],
            &[],
            ReasoningEffort::XHigh,
            Arc::new(AtomicBool::new(false)),
            &mut |_| {},
        )
        .await
        .expect("stream ok");
        assert_eq!(res.content, "ok");

        let (_, _, body) = handle.await.expect("req");
        assert!(body.contains("\"reasoning_effort\":\"xhigh\""));
        assert!(body.contains("\"max_completion_tokens\":512"));
        assert!(!body.contains("\"temperature\""));
        assert!(body.contains("\"role\":\"system\""));
        assert!(body.contains("\"content\":\"sys\""));
        assert!(!body.contains("本次思考强度"));
    }
}
