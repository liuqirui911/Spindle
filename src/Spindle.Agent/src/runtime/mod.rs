pub mod approval;
pub mod session;

use crate::automation::{AutomationEngine, AutomationRule};
use crate::config::{AgentConfig, ApprovalPolicy};
use crate::error::AgentError;
use crate::llm::{ChatMessage, ChatRole, LlmProvider, LlmStreamChunk};
use crate::runtime::approval::{ApprovalDecision, ApprovalHub};
use crate::runtime::session::{now_ms, save_session, AgentSession, StoredMessage, ToolTraceItem};
use crate::tools::knowledge::{
    fetch_wiki_summary, search_local_docs, search_miyoushe_posts, MIYOUSHE_BBS_SEARCH_BASE,
    MIYOUSHE_OBC_SEARCH_BASE,
};
use crate::tools::{all_tool_definitions, summarize_tool_call, tool_risk, AgentHost, ToolRisk};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const MAX_TOOL_OUTPUT_CHARS: usize = 12_000;

/// Streaming event emitted to `Spindle.Launcher` / frontend during a chat turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStreamEvent {
    pub run_id: String,
    pub session_id: String,
    pub kind: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub tool_call_id: Option<String>,
    #[serde(default)]
    pub tool_name: Option<String>,
    #[serde(default)]
    pub tool_args: Option<Value>,
    #[serde(default)]
    pub tool_result: Option<Value>,
    #[serde(default)]
    pub tool_ok: Option<bool>,
    #[serde(default)]
    pub approval_id: Option<String>,
    #[serde(default)]
    pub risk: Option<ToolRisk>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

fn truncate_json_str(value: &Value) -> String {
    let raw = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    if raw.chars().count() <= MAX_TOOL_OUTPUT_CHARS {
        return raw;
    }
    let truncated: String = raw.chars().take(MAX_TOOL_OUTPUT_CHARS).collect();
    format!("{truncated}...(内容过长已截断)")
}

fn value_as_opt_string(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

pub struct RunContext<'a> {
    pub data_dir: &'a Path,
    pub config: &'a AgentConfig,
    pub provider_override: Option<&'a str>,
    pub http: &'a Client,
    pub llm: &'a dyn LlmProvider,
    pub host: &'a dyn AgentHost,
    pub automations: &'a AutomationEngine,
    pub approvals: &'a ApprovalHub,
    pub remembered_mutating: &'a std::sync::Mutex<HashSet<String>>,
    pub cancel: Arc<AtomicBool>,
}

fn should_require_approval(
    risk: ToolRisk,
    policy: ApprovalPolicy,
    session_id: &str,
    remembered: &std::sync::Mutex<HashSet<String>>,
) -> bool {
    match risk {
        ToolRisk::ReadOnly => false,
        ToolRisk::Action => true,
        ToolRisk::Mutating => match policy {
            ApprovalPolicy::AutoMutating => false,
            ApprovalPolicy::AskAllWrites => true,
            ApprovalPolicy::AskMutating => !remembered
                .lock()
                .map(|set| set.contains(session_id))
                .unwrap_or(false),
        },
    }
}

async fn execute_tool_inner(
    name: &str,
    args: &Value,
    ctx: &RunContext<'_>,
) -> Result<Value, AgentError> {
    match name {
        "workspace_summary" => ctx.host.workspace_summary().await,
        "read_diagnostics" => {
            let lines = args
                .get("log_lines")
                .and_then(Value::as_u64)
                .unwrap_or(60)
                .clamp(10, 200) as usize;
            ctx.host.read_diagnostics(lines).await
        }
        "list_mods_and_config" => ctx.host.list_mods_and_config().await,
        "update_mod_config" => {
            let mod_id = value_as_opt_string(args.get("mod_id"))
                .ok_or_else(|| AgentError::InvalidConfig("缺少 mod_id".to_string()))?;
            let obj = args
                .get("updates")
                .and_then(Value::as_object)
                .ok_or_else(|| AgentError::InvalidConfig("缺少 updates 对象".to_string()))?;
            let mut updates = BTreeMap::new();
            for (k, v) in obj {
                let s = match v {
                    Value::String(s) => s.clone(),
                    Value::Bool(b) => if *b { "1" } else { "0" }.to_string(),
                    other => other.to_string(),
                };
                updates.insert(k.clone(), s);
            }
            ctx.host.update_mod_config(mod_id, updates).await
        }
        "update_loader_ui_config" => {
            let toggle = value_as_opt_string(args.get("toggle"));
            let scale = args.get("scale").and_then(Value::as_i64).map(|v| v as i32);
            let hide_uid = args.get("hide_uid").and_then(Value::as_bool);
            ctx.host
                .update_loader_ui_config(toggle, scale, hide_uid)
                .await
        }
        "launch_game" => {
            let inject = args.get("inject").and_then(Value::as_bool).unwrap_or(true);
            ctx.host.launch_game(inject).await
        }
        "mys_list_accounts" => ctx.host.mys_list_accounts().await,
        "mys_get_realtime_status" => {
            let account_id = value_as_opt_string(args.get("account_id"));
            ctx.host.mys_get_realtime_status(account_id).await
        }
        "mys_daily_sign_in" => {
            let account_id = value_as_opt_string(args.get("account_id"));
            ctx.host.mys_daily_sign_in(account_id).await
        }
        "gacha_get_summary" => {
            let uid = value_as_opt_string(args.get("uid"));
            ctx.host.gacha_get_summary(uid).await
        }
        "gacha_query_records" => {
            let uid = value_as_opt_string(args.get("uid"));
            let pool_type = value_as_opt_string(args.get("pool_type"));
            let rank_type = value_as_opt_string(args.get("rank_type"));
            let search = value_as_opt_string(args.get("search"));
            let page = args.get("page").and_then(Value::as_u64).unwrap_or(1) as usize;
            let page_size = args
                .get("page_size")
                .and_then(Value::as_u64)
                .unwrap_or(20)
                .clamp(1, 50) as usize;
            ctx.host
                .gacha_query_records(uid, pool_type, rank_type, search, page, page_size)
                .await
        }
        "gacha_sync_now" => {
            let source = value_as_opt_string(args.get("source"))
                .unwrap_or_else(|| "miyoushe".to_string());
            let account_id = value_as_opt_string(args.get("account_id"));
            let full_refresh = args
                .get("full_refresh")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            ctx.host
                .gacha_sync_now(source, account_id, full_refresh)
                .await
        }
        "game_server_state" => ctx.host.game_server_state().await,
        "game_server_preview" => {
            let target = value_as_opt_string(args.get("target"))
                .ok_or_else(|| AgentError::InvalidConfig("缺少 target（cn / bili / os）".to_string()))?;
            ctx.host.game_server_preview(target).await
        }
        "game_server_switch" => {
            let target = value_as_opt_string(args.get("target"))
                .ok_or_else(|| AgentError::InvalidConfig("缺少 target（cn / bili / os）".to_string()))?;
            ctx.host.game_server_switch(target).await
        }
        "search_local_docs" => {
            let query = value_as_opt_string(args.get("query"))
                .ok_or_else(|| AgentError::InvalidConfig("缺少 query".to_string()))?;
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(5) as usize;
            let mut dirs: Vec<PathBuf> = ctx.host.default_docs_dirs();
            for custom in &ctx.config.knowledge_dirs {
                let p = PathBuf::from(custom);
                if !dirs.contains(&p) {
                    dirs.push(p);
                }
            }
            Ok(search_local_docs(&dirs, &query, limit))
        }
        "search_miyoushe_posts" => {
            if !ctx.config.allow_web_knowledge {
                return Err(AgentError::InvalidConfig(
                    "已关闭联网攻略检索，请在「Agent 设置 → 权限与知识」中开启".to_string(),
                ));
            }
            let query = value_as_opt_string(args.get("query"))
                .ok_or_else(|| AgentError::InvalidConfig("缺少 query".to_string()))?;
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(5) as usize;
            search_miyoushe_posts(ctx.http, MIYOUSHE_BBS_SEARCH_BASE, &query, limit).await
        }
        "fetch_wiki_summary" => {
            if !ctx.config.allow_web_knowledge {
                return Err(AgentError::InvalidConfig(
                    "已关闭联网百科检索，请在「Agent 设置 → 权限与知识」中开启".to_string(),
                ));
            }
            let query = value_as_opt_string(args.get("query"))
                .ok_or_else(|| AgentError::InvalidConfig("缺少 query".to_string()))?;
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(5) as usize;
            fetch_wiki_summary(ctx.http, MIYOUSHE_OBC_SEARCH_BASE, &query, limit).await
        }
        "list_automations" => {
            let rules = ctx.automations.list_rules();
            Ok(json!({ "rules": rules }))
        }
        "upsert_automation" => {
            let id = value_as_opt_string(args.get("id"))
                .ok_or_else(|| AgentError::InvalidConfig("缺少规则 id".to_string()))?;
            let rules = ctx.automations.list_rules();
            let mut rule: AutomationRule = rules
                .into_iter()
                .find(|r| r.id == id)
                .ok_or_else(|| AgentError::InvalidConfig(format!("未找到规则 {id}")))?;
            if let Some(name) = value_as_opt_string(args.get("name")) {
                rule.name = name;
            }
            if let Some(enabled) = args.get("enabled").and_then(Value::as_bool) {
                rule.enabled = enabled;
            }
            if let Some(hhmm) = value_as_opt_string(args.get("schedule_hhmm")) {
                rule.schedule_hhmm = hhmm;
            }
            if let Some(iv) = args.get("interval_mins").and_then(Value::as_u64) {
                rule.interval_mins = iv.clamp(5, 1440) as u32;
            }
            if let Some(th) = args.get("resin_threshold").and_then(Value::as_i64) {
                rule.resin_threshold = th.clamp(40, 200);
            }
            if let Some(cd) = args.get("cooldown_mins").and_then(Value::as_u64) {
                rule.cooldown_mins = cd.clamp(10, 1440) as u32;
            }
            if let Some(prompt) = value_as_opt_string(args.get("prompt")) {
                rule.prompt = prompt;
            }
            let updated = ctx.automations.upsert_rule(rule)?;
            Ok(json!({ "updated": updated }))
        }
        other => Err(AgentError::Tool(format!("未知工具: {other}"))),
    }
}

pub struct AgentRuntime;

impl AgentRuntime {
    /// Run a complete ReAct chat turn, streaming events via `on_event` and persisting `session`.
    pub async fn run_chat_turn(
        run_id: &str,
        session: &mut AgentSession,
        user_message: &str,
        ctx: RunContext<'_>,
        mut on_event: impl FnMut(AgentStreamEvent) + Send,
    ) -> Result<StoredMessage, AgentError> {
        let provider = ctx
            .config
            .active_provider(ctx.provider_override)
            .ok_or_else(|| AgentError::InvalidConfig("未找到可用的模型配置".to_string()))?
            .clone();

        let trimmed_user = user_message.trim();
        if trimmed_user.is_empty() {
            return Err(AgentError::InvalidConfig("消息内容不能为空".to_string()));
        }

        session.maybe_update_title_from_user(trimmed_user);
        let user_entry = StoredMessage {
            id: format!("m_{}", uuid::Uuid::new_v4().simple()),
            role: ChatRole::User,
            content: trimmed_user.to_string(),
            reasoning: String::new(),
            tool_traces: Vec::new(),
            created_at_ms: now_ms(),
        };
        session.messages.push(user_entry);
        session.updated_at_ms = now_ms();
        let _ = save_session(ctx.data_dir, session);

        let mut llm_messages = session.to_llm_history(&ctx.config.system_prompt, 24);
        let tools = all_tool_definitions(ctx.config.allow_web_knowledge);
        let max_steps = ctx.config.max_tool_steps.clamp(1, 16);
        let reasoning_effort = session.reasoning_effort;

        let mut final_content = String::new();
        let mut final_reasoning = String::new();
        let mut traces: Vec<ToolTraceItem> = Vec::new();
        let session_id = session.id.clone();

        for _step in 0..max_steps {
            if ctx.cancel.load(Ordering::Acquire) {
                return Err(AgentError::Cancelled);
            }

            let mut on_chunk = |chunk: LlmStreamChunk| match chunk {
                LlmStreamChunk::Delta(text) => on_event(AgentStreamEvent {
                    run_id: run_id.to_string(),
                    session_id: session_id.clone(),
                    kind: "delta".to_string(),
                    text: Some(text),
                    tool_call_id: None,
                    tool_name: None,
                    tool_args: None,
                    tool_result: None,
                    tool_ok: None,
                    approval_id: None,
                    risk: None,
                    summary: None,
                    error: None,
                }),
                LlmStreamChunk::Reasoning(text) => on_event(AgentStreamEvent {
                    run_id: run_id.to_string(),
                    session_id: session_id.clone(),
                    kind: "reasoning".to_string(),
                    text: Some(text),
                    tool_call_id: None,
                    tool_name: None,
                    tool_args: None,
                    tool_result: None,
                    tool_ok: None,
                    approval_id: None,
                    risk: None,
                    summary: None,
                    error: None,
                }),
            };

            let turn = ctx
                .llm
                .stream_turn(
                    &provider,
                    &llm_messages,
                    &tools,
                    reasoning_effort,
                    ctx.cancel.clone(),
                    &mut on_chunk,
                )
                .await?;

            if !turn.reasoning.is_empty() {
                if !final_reasoning.is_empty() {
                    final_reasoning.push('\n');
                }
                final_reasoning.push_str(&turn.reasoning);
            }
            if !turn.content.is_empty() {
                final_content.push_str(&turn.content);
            }

            if turn.tool_calls.is_empty() {
                break;
            }

            llm_messages.push(ChatMessage::assistant(turn.content, turn.tool_calls.clone()));

            for tc in turn.tool_calls {
                if ctx.cancel.load(Ordering::Acquire) {
                    return Err(AgentError::Cancelled);
                }
                let risk = tool_risk(&tc.name);
                let summary = summarize_tool_call(&tc.name, &tc.arguments);

                on_event(AgentStreamEvent {
                    run_id: run_id.to_string(),
                    session_id: session_id.clone(),
                    kind: "tool_call".to_string(),
                    text: None,
                    tool_call_id: Some(tc.id.clone()),
                    tool_name: Some(tc.name.clone()),
                    tool_args: Some(tc.arguments.clone()),
                    tool_result: None,
                    tool_ok: None,
                    approval_id: None,
                    risk: Some(risk),
                    summary: Some(summary.clone()),
                    error: None,
                });

                let approved = if should_require_approval(
                    risk,
                    ctx.config.approval_policy,
                    &session_id,
                    ctx.remembered_mutating,
                ) {
                    let approval_id = format!("ap_{}", uuid::Uuid::new_v4().simple());
                    let rx = ctx.approvals.register(&approval_id)?;
                    on_event(AgentStreamEvent {
                        run_id: run_id.to_string(),
                        session_id: session_id.clone(),
                        kind: "tool_approval_required".to_string(),
                        text: None,
                        tool_call_id: Some(tc.id.clone()),
                        tool_name: Some(tc.name.clone()),
                        tool_args: Some(tc.arguments.clone()),
                        tool_result: None,
                        tool_ok: None,
                        approval_id: Some(approval_id.clone()),
                        risk: Some(risk),
                        summary: Some(summary.clone()),
                        error: None,
                    });
                    match ctx
                        .approvals
                        .await_decision(&approval_id, rx, &tc.name, 120)
                        .await
                    {
                        Ok(ApprovalDecision {
                            approved: true,
                            remember_for_session,
                        }) => {
                            if remember_for_session && risk == ToolRisk::Mutating {
                                if let Ok(mut set) = ctx.remembered_mutating.lock() {
                                    set.insert(session_id.clone());
                                }
                            }
                            true
                        }
                        Ok(ApprovalDecision { approved: false, .. }) => false,
                        Err(AgentError::Cancelled) => return Err(AgentError::Cancelled),
                        Err(err) => {
                            let val = json!({ "ok": false, "error": err.to_string() });
                            traces.push(ToolTraceItem {
                                id: tc.id.clone(),
                                name: tc.name.clone(),
                                arguments: tc.arguments.clone(),
                                summary: Some(summary.clone()),
                                result: Some(val.clone()),
                                ok: Some(false),
                            });
                            on_event(AgentStreamEvent {
                                run_id: run_id.to_string(),
                                session_id: session_id.clone(),
                                kind: "tool_result".to_string(),
                                text: None,
                                tool_call_id: Some(tc.id.clone()),
                                tool_name: Some(tc.name.clone()),
                                tool_args: None,
                                tool_result: Some(val.clone()),
                                tool_ok: Some(false),
                                approval_id: None,
                                risk: Some(risk),
                                summary: None,
                                error: Some(err.to_string()),
                            });
                            llm_messages.push(ChatMessage::tool_result(
                                tc.id,
                                tc.name,
                                truncate_json_str(&val),
                            ));
                            continue;
                        }
                    }
                } else {
                    true
                };

                let (ok, result_val, err_text) = if !approved {
                    let msg = format!("用户已拒绝执行「{summary}」");
                    (false, json!({ "ok": false, "denied": true, "message": msg }), Some(msg))
                } else {
                    match execute_tool_inner(&tc.name, &tc.arguments, &ctx).await {
                        Ok(v) => (true, v, None),
                        Err(e) => {
                            let msg = e.to_string();
                            (false, json!({ "ok": false, "error": msg }), Some(msg))
                        }
                    }
                };

                traces.push(ToolTraceItem {
                    id: tc.id.clone(),
                    name: tc.name.clone(),
                    arguments: tc.arguments.clone(),
                    summary: Some(summary.clone()),
                    result: Some(result_val.clone()),
                    ok: Some(ok),
                });

                on_event(AgentStreamEvent {
                    run_id: run_id.to_string(),
                    session_id: session_id.clone(),
                    kind: "tool_result".to_string(),
                    text: None,
                    tool_call_id: Some(tc.id.clone()),
                    tool_name: Some(tc.name.clone()),
                    tool_args: None,
                    tool_result: Some(result_val.clone()),
                    tool_ok: Some(ok),
                    approval_id: None,
                    risk: Some(risk),
                    summary: None,
                    error: err_text,
                });

                llm_messages.push(ChatMessage::tool_result(
                    tc.id,
                    tc.name,
                    truncate_json_str(&result_val),
                ));
            }
        }

        let assistant_entry = StoredMessage {
            id: format!("m_{}", uuid::Uuid::new_v4().simple()),
            role: ChatRole::Assistant,
            content: final_content,
            reasoning: final_reasoning,
            tool_traces: traces,
            created_at_ms: now_ms(),
        };
        session.messages.push(assistant_entry.clone());
        session.updated_at_ms = now_ms();
        let _ = save_session(ctx.data_dir, session);

        on_event(AgentStreamEvent {
            run_id: run_id.to_string(),
            session_id,
            kind: "done".to_string(),
            text: None,
            tool_call_id: None,
            tool_name: None,
            tool_args: None,
            tool_result: None,
            tool_ok: None,
            approval_id: None,
            risk: None,
            summary: None,
            error: None,
        });

        Ok(assistant_entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ReasoningEffort;
    use crate::llm::{build_http_client, BoxFuture, LlmTurnResponse, ToolCall};
    use std::collections::VecDeque;
    use std::sync::Mutex;

    struct ScriptedLlm {
        turns: Mutex<VecDeque<LlmTurnResponse>>,
        seen_effort: Mutex<Vec<ReasoningEffort>>,
    }

    impl LlmProvider for ScriptedLlm {
        fn stream_turn<'a>(
            &'a self,
            _provider: &'a crate::config::ProviderProfile,
            _messages: &'a [ChatMessage],
            _tools: &'a [crate::llm::ToolDefinition],
            reasoning_effort: ReasoningEffort,
            _cancel: Arc<AtomicBool>,
            on_chunk: &'a mut (dyn FnMut(LlmStreamChunk) + Send),
        ) -> BoxFuture<'a, Result<LlmTurnResponse, AgentError>> {
            self.seen_effort.lock().unwrap().push(reasoning_effort);
            let turn = self.turns.lock().unwrap().pop_front().expect("turn");
            if !turn.content.is_empty() {
                on_chunk(LlmStreamChunk::Delta(turn.content.clone()));
            }
            Box::pin(async move { Ok(turn) })
        }
    }

    struct MockHost {
        launched: AtomicBool,
    }

    impl AgentHost for MockHost {
        fn workspace_summary(&self) -> BoxFuture<'_, Result<Value, AgentError>> {
            Box::pin(async { Ok(json!({ "mappingVersion": "7.3.0" })) })
        }
        fn read_diagnostics(&self, _n: usize) -> BoxFuture<'_, Result<Value, AgentError>> {
            Box::pin(async { Ok(json!({})) })
        }
        fn list_mods_and_config(&self) -> BoxFuture<'_, Result<Value, AgentError>> {
            Box::pin(async { Ok(json!({})) })
        }
        fn update_mod_config(
            &self,
            _m: String,
            _u: BTreeMap<String, String>,
        ) -> BoxFuture<'_, Result<Value, AgentError>> {
            Box::pin(async { Ok(json!({ "ok": true })) })
        }
        fn update_loader_ui_config(
            &self,
            _t: Option<String>,
            _s: Option<i32>,
            _h: Option<bool>,
        ) -> BoxFuture<'_, Result<Value, AgentError>> {
            Box::pin(async { Ok(json!({ "ok": true })) })
        }
        fn launch_game(&self, _inject: bool) -> BoxFuture<'_, Result<Value, AgentError>> {
            self.launched.store(true, Ordering::Release);
            Box::pin(async { Ok(json!({ "launched": true })) })
        }
        fn mys_list_accounts(&self) -> BoxFuture<'_, Result<Value, AgentError>> {
            Box::pin(async { Ok(json!([])) })
        }
        fn mys_get_realtime_status(
            &self,
            _a: Option<String>,
        ) -> BoxFuture<'_, Result<Value, AgentError>> {
            Box::pin(async { Ok(json!({ "currentResin": 150 })) })
        }
        fn mys_daily_sign_in(
            &self,
            _a: Option<String>,
        ) -> BoxFuture<'_, Result<Value, AgentError>> {
            Box::pin(async { Ok(json!({ "ok": true })) })
        }
        fn gacha_get_summary(&self, _u: Option<String>) -> BoxFuture<'_, Result<Value, AgentError>> {
            Box::pin(async { Ok(json!({})) })
        }
        fn gacha_query_records(
            &self,
            _u: Option<String>,
            _p: Option<String>,
            _r: Option<String>,
            _s: Option<String>,
            _page: usize,
            _size: usize,
        ) -> BoxFuture<'_, Result<Value, AgentError>> {
            Box::pin(async { Ok(json!({})) })
        }
        fn gacha_sync_now(
            &self,
            _src: String,
            _acc: Option<String>,
            _full: bool,
        ) -> BoxFuture<'_, Result<Value, AgentError>> {
            Box::pin(async { Ok(json!({ "ok": true })) })
        }
    }

    #[tokio::test]
    async fn react_loop_auto_runs_readonly_and_guards_action_tools() {
        let dir = std::env::temp_dir().join(format!("spindle-agent-rt-{}", uuid::Uuid::new_v4()));
        let cfg = AgentConfig::default();
        let http = build_http_client().expect("http");
        let llm = ScriptedLlm {
            seen_effort: Mutex::new(Vec::new()),
            turns: Mutex::new(VecDeque::from(vec![
                LlmTurnResponse {
                    content: String::new(),
                    reasoning: String::new(),
                    tool_calls: vec![
                        ToolCall {
                            id: "t1".to_string(),
                            name: "workspace_summary".to_string(),
                            arguments: json!({}),
                        },
                        ToolCall {
                            id: "t2".to_string(),
                            name: "launch_game".to_string(),
                            arguments: json!({ "inject": true }),
                        },
                    ],
                    finish_reason: Some("tool_calls".to_string()),
                    usage: Default::default(),
                },
                LlmTurnResponse {
                    content: "已查询状态，启动操作已按你的决定取消。".to_string(),
                    reasoning: String::new(),
                    tool_calls: Vec::new(),
                    finish_reason: Some("stop".to_string()),
                    usage: Default::default(),
                },
            ])),
        };
        let host = MockHost {
            launched: AtomicBool::new(false),
        };
        let autos = AutomationEngine::new(dir.clone());
        let approvals = ApprovalHub::new();
        let remembered = std::sync::Mutex::new(HashSet::new());
        let mut session = AgentSession::new(None);
        session.reasoning_effort = ReasoningEffort::High;
        let events = Arc::new(Mutex::new(Vec::new()));
        let events_cb = events.clone();
        let approvals_bg = approvals.clone();

        let msg = AgentRuntime::run_chat_turn(
            "run_1",
            &mut session,
            "看看状态并启动游戏",
            RunContext {
                data_dir: &dir,
                config: &cfg,
                provider_override: None,
                http: &http,
                llm: &llm,
                host: &host,
                automations: &autos,
                approvals: &approvals,
                remembered_mutating: &remembered,
                cancel: Arc::new(AtomicBool::new(false)),
            },
            move |ev| {
                if ev.kind == "tool_approval_required" {
                    let aid = ev.approval_id.clone().unwrap();
                    approvals_bg.resolve(
                        &aid,
                        ApprovalDecision {
                            approved: false,
                            remember_for_session: false,
                        },
                    );
                }
                events_cb.lock().unwrap().push(ev);
            },
        )
        .await
        .expect("turn ok");

        assert!(!host.launched.load(Ordering::Acquire));
        assert_eq!(msg.tool_traces.len(), 2);
        assert_eq!(msg.tool_traces[0].ok, Some(true));
        assert_eq!(msg.tool_traces[1].ok, Some(false));
        assert!(msg.content.contains("已查询状态"));
        assert_eq!(
            *llm.seen_effort.lock().unwrap(),
            vec![ReasoningEffort::High, ReasoningEffort::High]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn server_switch_tools_are_registered_with_expected_risks() {
        let defs = all_tool_definitions(false);
        assert!(defs.iter().any(|d| d.name == "game_server_state"));
        assert!(defs.iter().any(|d| d.name == "game_server_preview"));
        assert!(defs.iter().any(|d| d.name == "game_server_switch"));
        assert_eq!(tool_risk("game_server_state"), ToolRisk::ReadOnly);
        assert_eq!(tool_risk("game_server_preview"), ToolRisk::ReadOnly);
        assert_eq!(tool_risk("game_server_switch"), ToolRisk::Action);
    }
}
