use crate::config::{ProviderProfile, ReasoningEffort};
use crate::error::AgentError;
use crate::llm::{
    read_response_lines, with_effort_directive, ChatMessage, ChatRole, LlmStreamChunk,
    LlmTurnResponse, ProviderTestResult, ToolCall, ToolDefinition,
};
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use reqwest::Client;
use serde_json::{json, Value};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;

fn stream_url(base_url: &str, model: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    let clean_model = model.trim().strip_prefix("models/").unwrap_or(model.trim());
    if trimmed.ends_with("/v1beta") || trimmed.ends_with("/v1") {
        format!("{trimmed}/models/{clean_model}:streamGenerateContent?alt=sse")
    } else {
        format!("{trimmed}/v1beta/models/{clean_model}:streamGenerateContent?alt=sse")
    }
}

fn map_messages(messages: &[ChatMessage]) -> (Option<Value>, Vec<Value>) {
    let mut system_parts: Vec<String> = Vec::new();
    let mut contents: Vec<Value> = Vec::new();

    for msg in messages {
        match msg.role {
            ChatRole::System => {
                if !msg.content.trim().is_empty() {
                    system_parts.push(msg.content.clone());
                }
            }
            ChatRole::User => {
                contents.push(json!({
                    "role": "user",
                    "parts": [{ "text": msg.content }]
                }));
            }
            ChatRole::Assistant => {
                let mut parts: Vec<Value> = Vec::new();
                if !msg.content.is_empty() {
                    parts.push(json!({ "text": msg.content }));
                }
                for tc in &msg.tool_calls {
                    parts.push(json!({
                        "functionCall": {
                            "name": tc.name,
                            "args": tc.arguments,
                        }
                    }));
                }
                if !parts.is_empty() {
                    contents.push(json!({ "role": "model", "parts": parts }));
                }
            }
            ChatRole::Tool => {
                let resp_obj = serde_json::from_str::<Value>(&msg.content)
                    .unwrap_or_else(|_| json!({ "result": msg.content }));
                let fn_part = json!({
                    "functionResponse": {
                        "name": msg.tool_name.clone().unwrap_or_else(|| "tool".to_string()),
                        "response": { "content": resp_obj },
                    }
                });
                let merged = if let Some(last) = contents.last_mut() {
                    if last.get("role").and_then(Value::as_str) == Some("user") {
                        if let Some(parts) = last.get_mut("parts").and_then(Value::as_array_mut) {
                            if parts.iter().all(|p| p.get("functionResponse").is_some()) {
                                parts.push(fn_part.clone());
                                true
                            } else {
                                false
                            }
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
                    contents.push(json!({ "role": "user", "parts": [fn_part] }));
                }
            }
        }
    }

    let system = if system_parts.is_empty() {
        None
    } else {
        Some(json!({ "parts": [{ "text": system_parts.join("\n\n") }] }))
    };
    (system, contents)
}

/// Gemini 2.5 models support a token budget for hidden thinking. Gemini 3+ requires thought
/// signatures across tool turns that the chat schema does not retain yet, so it uses the prompt
/// directive path instead of sending an invalid native config.
fn supports_native_thinking_budget(model: &str, max_tokens: u32) -> bool {
    // Tiny max_tokens values come from connection probes, where a thinking budget is pointless.
    max_tokens > 64 && model.trim().to_ascii_lowercase().contains("gemini-2.5")
}

fn thinking_budget(effort: ReasoningEffort) -> u32 {
    match effort {
        ReasoningEffort::Low => 1_024,
        ReasoningEffort::Medium => 8_192,
        ReasoningEffort::High => 16_384,
        ReasoningEffort::XHigh => 24_576,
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
    let url = stream_url(&provider.base_url, &provider.model);
    let native_thinking = supports_native_thinking_budget(&provider.model, provider.max_tokens);
    let budget = thinking_budget(reasoning_effort);
    let guided;
    let mapped_source = if native_thinking {
        messages
    } else {
        guided = with_effort_directive(messages, reasoning_effort);
        &guided
    };
    let (system, contents) = map_messages(mapped_source);

    let mut generation_config = json!({
        "temperature": provider.temperature,
        // Gemini counts thinking tokens inside the output cap; leave room for the budget.
        "maxOutputTokens": if native_thinking {
            provider.max_tokens.max(budget + 512).min(65_536)
        } else {
            provider.max_tokens
        },
    });
    if native_thinking {
        generation_config["thinkingConfig"] = json!({
            "thinkingBudget": budget,
            // Keep internal reasoning out of the response; we only want deeper thinking per turn.
            "includeThoughts": false,
        });
    }
    let mut payload = json!({
        "contents": contents,
        "generationConfig": generation_config,
    });
    if let Some(sys) = system {
        payload["systemInstruction"] = sys;
    }
    if !tools.is_empty() {
        let decls: Vec<Value> = tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters,
                })
            })
            .collect();
        payload["tools"] = json!([{ "functionDeclarations": decls }]);
    }

    let resp = http
        .post(&url)
        .header(CONTENT_TYPE, "application/json")
        .header(ACCEPT, "text/event-stream")
        .header("x-goog-api-key", provider.api_key.trim())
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
        if let Some(it) = val.pointer("/usageMetadata/promptTokenCount").and_then(Value::as_u64) {
            out.usage.input_tokens = Some(it);
        }
        if let Some(ot) = val.pointer("/usageMetadata/candidatesTokenCount").and_then(Value::as_u64) {
            out.usage.output_tokens = Some(ot);
        }
        if let Some(reason) = val.pointer("/candidates/0/finishReason").and_then(Value::as_str) {
            out.finish_reason = Some(reason.to_string());
        }
        if let Some(parts) = val.pointer("/candidates/0/content/parts").and_then(Value::as_array) {
            for part in parts {
                let is_thought = part.get("thought").and_then(Value::as_bool).unwrap_or(false);
                if let Some(text) = part.get("text").and_then(Value::as_str) {
                    if !text.is_empty() {
                        if is_thought {
                            out.reasoning.push_str(text);
                            on_chunk(LlmStreamChunk::Reasoning(text.to_string()));
                        } else {
                            out.content.push_str(text);
                            on_chunk(LlmStreamChunk::Delta(text.to_string()));
                        }
                    }
                }
                if let Some(fc) = part.get("functionCall") {
                    if let Some(name) = fc.get("name").and_then(Value::as_str) {
                        let args = fc
                            .get("args")
                            .cloned()
                            .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
                        out.tool_calls.push(ToolCall {
                            id: format!("gem_call_{}", out.tool_calls.len()),
                            name: name.to_string(),
                            arguments: args,
                        });
                    }
                }
            }
        }
        Ok(())
    })
    .await?;

    if let Some(err) = sse_error {
        return Err(AgentError::Provider(err));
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
        message: format!("Gemini 连接成功（{} ms）", elapsed),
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
    async fn streams_text_and_function_call_via_header_auth() {
        let chunks = vec![
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"分析完成\"}]}}]}\n\n".to_string(),
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"mys_get_realtime_status\",\"args\":{\"account\":\"active\"}}}]},\"finishReason\":\"STOP\"}]}\n\n".to_string(),
        ];
        let (base, handle) = spawn_mock_sse_server(chunks, "text/event-stream").await;
        let provider = ProviderProfile {
            id: "gem".to_string(),
            name: "Gemini".to_string(),
            kind: ProviderKind::Gemini,
            base_url: base,
            model: "gemini-2.5-flash".to_string(),
            api_key: "AIza-mock".to_string(),
            temperature: 0.4,
            max_tokens: 512,
            enabled: true,
        };
        let http = build_http_client().expect("http");
        let mut text = String::new();
        let res = stream_chat(
            &http,
            &provider,
            &[ChatMessage::user("查树脂")],
            &[ToolDefinition {
                name: "mys_get_realtime_status".to_string(),
                description: "resin".to_string(),
                parameters: json!({"type": "object"}),
            }],
            ReasoningEffort::Medium,
            Arc::new(AtomicBool::new(false)),
            &mut |c| {
                if let LlmStreamChunk::Delta(s) = c {
                    text.push_str(&s);
                }
            },
        )
        .await
        .expect("ok");

        assert_eq!(text, "分析完成");
        assert_eq!(res.tool_calls.len(), 1);
        assert_eq!(res.tool_calls[0].name, "mys_get_realtime_status");
        assert_eq!(res.tool_calls[0].arguments, json!({"account": "active"}));

        let (req_line, hdrs, body) = handle.await.expect("req");
        assert!(body.contains("\"thinkingBudget\":8192"));
        assert!(body.contains("\"maxOutputTokens\":8704"));
        assert_eq!(
            req_line,
            "POST /v1beta/models/gemini-2.5-flash:streamGenerateContent?alt=sse HTTP/1.1"
        );
        assert!(!req_line.contains("key="));
        assert_eq!(
            hdrs.get("x-goog-api-key").map(String::as_str),
            Some("AIza-mock")
        );
    }
}
