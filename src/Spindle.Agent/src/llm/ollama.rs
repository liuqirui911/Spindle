use crate::config::{ProviderProfile, ReasoningEffort};
use crate::error::AgentError;
use crate::llm::{
    parse_json_args_lossy, read_response_lines, with_effort_directive, ChatMessage, ChatRole,
    LlmStreamChunk, LlmTurnResponse, ProviderTestResult, ToolCall, ToolDefinition,
};
use reqwest::header::CONTENT_TYPE;
use reqwest::Client;
use serde_json::{json, Value};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;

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
                                "function": {
                                    "name": tc.name,
                                    "arguments": tc.arguments,
                                }
                            })
                        })
                        .collect();
                    json!({
                        "role": "assistant",
                        "content": msg.content,
                        "tool_calls": calls,
                    })
                }
            }
            ChatRole::Tool => json!({
                "role": "tool",
                "content": msg.content,
            }),
        })
        .collect()
}

/// Ollama rejects `think` on models that were not trained for it (for example qwen2.5:7b),
/// so only enable the native flag for known thinking-capable families.
fn native_thinking_kind(model: &str) -> Option<&'static str> {
    let m = model.trim().to_ascii_lowercase();
    if m.contains("gpt-oss") {
        return Some("gpt-oss");
    }
    if [
        "qwen3",
        "deepseek-r1",
        "deepseek-v3.1",
        "qwq",
        "magistral",
        "glm-4.5",
        "glm-4.7",
        "kimi-k2",
        "granite4",
        "reasoning",
        "thinking",
    ]
    .iter()
    .any(|needle| m.contains(needle))
    {
        return Some("boolean");
    }
    None
}

fn gpt_oss_think_level(effort: ReasoningEffort) -> &'static str {
    match effort {
        ReasoningEffort::Low => "low",
        ReasoningEffort::Medium => "medium",
        ReasoningEffort::High | ReasoningEffort::XHigh => "high",
    }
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
    let url = format!("{}/api/chat", provider.base_url.trim().trim_end_matches('/'));
    let thinking = native_thinking_kind(&provider.model);
    let native_exact_level = thinking == Some("gpt-oss");
    let guided;
    let mapped_source = if native_exact_level {
        messages
    } else {
        guided = with_effort_directive(messages, reasoning_effort);
        &guided
    };
    let mut payload = json!({
        "model": provider.model,
        "messages": map_messages(mapped_source),
        "stream": true,
        "options": {
            "temperature": provider.temperature,
            "num_predict": provider.max_tokens,
        }
    });
    match thinking {
        Some("gpt-oss") => {
            payload["think"] = Value::String(gpt_oss_think_level(reasoning_effort).to_string());
        }
        Some(_) => {
            payload["think"] = Value::Bool(true);
        }
        None => {}
    }
    if !tools.is_empty() {
        let defs: Vec<Value> = tools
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
            .collect();
        payload["tools"] = Value::Array(defs);
    }

    let resp = http
        .post(&url)
        .header(CONTENT_TYPE, "application/json")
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
    let mut ollama_err: Option<String> = None;

    read_response_lines(resp, &cancel, |line| {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let val: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(_) => return Ok(()),
        };
        if let Some(err) = val.get("error").and_then(Value::as_str) {
            ollama_err = Some(err.to_string());
            return Ok(());
        }
        if let Some(msg) = val.get("message") {
            if let Some(thinking) = msg.get("thinking").and_then(Value::as_str) {
                if !thinking.is_empty() {
                    out.reasoning.push_str(thinking);
                    on_chunk(LlmStreamChunk::Reasoning(thinking.to_string()));
                }
            }
            if let Some(content) = msg.get("content").and_then(Value::as_str) {
                if !content.is_empty() {
                    out.content.push_str(content);
                    on_chunk(LlmStreamChunk::Delta(content.to_string()));
                }
            }
            if let Some(tcs) = msg.get("tool_calls").and_then(Value::as_array) {
                for tc in tcs {
                    let Some(name) = tc.pointer("/function/name").and_then(Value::as_str) else {
                        continue;
                    };
                    let args = match tc.pointer("/function/arguments") {
                        Some(Value::String(s)) => parse_json_args_lossy(s),
                        Some(v) => v.clone(),
                        None => Value::Object(serde_json::Map::new()),
                    };
                    out.tool_calls.push(ToolCall {
                        id: format!("ollama_call_{}", out.tool_calls.len()),
                        name: name.to_string(),
                        arguments: args,
                    });
                }
            }
        }
        if val.get("done").and_then(Value::as_bool).unwrap_or(false) {
            out.finish_reason = Some("stop".to_string());
            out.usage.input_tokens = val.get("prompt_eval_count").and_then(Value::as_u64);
            out.usage.output_tokens = val.get("eval_count").and_then(Value::as_u64);
        }
        Ok(())
    })
    .await?;

    if let Some(err) = ollama_err {
        return Err(AgentError::Provider(err));
    }
    Ok(out)
}

pub async fn test_provider(
    http: &Client,
    provider: &ProviderProfile,
) -> Result<ProviderTestResult, AgentError> {
    let start = Instant::now();
    let url = format!("{}/api/tags", provider.base_url.trim().trim_end_matches('/'));
    let resp = http
        .get(&url)
        .send()
        .await
        .map_err(|e| AgentError::Http(format!("无法连接本地 Ollama：{e}")))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(AgentError::HttpStatus {
            status: status.as_u16(),
            body: text,
        });
    }
    let models: Vec<String> = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| {
            v.get("models").and_then(Value::as_array).map(|arr| {
                arr.iter()
                    .filter_map(|m| m.get("name").and_then(Value::as_str).map(ToOwned::to_owned))
                    .collect()
            })
        })
        .unwrap_or_default();
    let elapsed = start.elapsed().as_millis() as u64;
    Ok(ProviderTestResult {
        ok: true,
        message: format!("Ollama 连接成功（{} ms，{} 个本地模型）", elapsed, models.len()),
        latency_ms: elapsed,
        available_models: models,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ProviderKind;
    use crate::llm::{build_http_client, spawn_mock_sse_server};

    #[tokio::test]
    async fn streams_ndjson_content_and_tool_calls() {
        let chunks = vec![
            "{\"message\":{\"content\":\"本地\"}}\n".to_string(),
            "{\"message\":{\"content\":\"回复\",\"tool_calls\":[{\"function\":{\"name\":\"list_mods_and_config\",\"arguments\":{}}}]},\"done\":false}\n".to_string(),
            "{\"done\":true,\"prompt_eval_count\":10,\"eval_count\":5}\n".to_string(),
        ];
        let (base, handle) = spawn_mock_sse_server(chunks, "application/x-ndjson").await;
        let provider = ProviderProfile {
            id: "ol".to_string(),
            name: "Ollama".to_string(),
            kind: ProviderKind::Ollama,
            base_url: base,
            model: "qwen2.5:7b".to_string(),
            api_key: String::new(),
            temperature: 0.5,
            max_tokens: 512,
            enabled: true,
        };
        let http = build_http_client().expect("http");
        let mut streamed = String::new();
        let res = stream_chat(
            &http,
            &provider,
            &[ChatMessage::user("列出 mod")],
            &[],
            ReasoningEffort::High,
            Arc::new(AtomicBool::new(false)),
            &mut |c| {
                if let LlmStreamChunk::Delta(s) = c {
                    streamed.push_str(&s);
                }
            },
        )
        .await
        .expect("ok");

        assert_eq!(streamed, "本地回复");
        assert_eq!(res.tool_calls.len(), 1);
        assert_eq!(res.tool_calls[0].name, "list_mods_and_config");
        assert_eq!(res.usage.input_tokens, Some(10));
        assert_eq!(res.usage.output_tokens, Some(5));

        let (req_line, _hdrs, body) = handle.await.expect("req");
        assert_eq!(req_line, "POST /api/chat HTTP/1.1");
        // qwen2.5 does not support `think`; effort is conveyed via the system directive.
        assert!(!body.contains("\"think\""));
        assert!(body.contains("本次思考强度：高"));
    }

    #[test]
    fn thinking_capability_detection_and_levels() {
        assert_eq!(native_thinking_kind("qwen2.5:7b"), None);
        assert_eq!(native_thinking_kind("qwen3:8b"), Some("boolean"));
        assert_eq!(native_thinking_kind("gpt-oss:20b"), Some("gpt-oss"));
        assert_eq!(native_thinking_kind("deepseek-r1:14b"), Some("boolean"));
        assert_eq!(gpt_oss_think_level(ReasoningEffort::XHigh), "high");
        assert_eq!(gpt_oss_think_level(ReasoningEffort::Low), "low");
    }
}
