use crate::config::{AgentConfig, ReasoningEffort};
use crate::error::AgentError;
use crate::llm::{ChatMessage, LlmProvider, LlmStreamChunk};
use crate::runtime::session::now_ms;
use crate::tools::AgentHost;
use chrono::{DateTime, Local, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

const MAX_LOG_ENTRIES: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutomationKind {
    DailyMysSignIn,
    ResinThresholdAlert,
    PostGameExitGachaSync,
    ScheduledAgentBrief,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRule {
    pub id: String,
    pub name: String,
    pub kind: AutomationKind,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_hhmm")]
    pub schedule_hhmm: String,
    #[serde(default = "default_interval")]
    pub interval_mins: u32,
    #[serde(default = "default_resin_threshold")]
    pub resin_threshold: i64,
    #[serde(default = "default_cooldown")]
    pub cooldown_mins: u32,
    #[serde(default)]
    pub account_id: Option<String>,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub last_run_ms: u64,
    #[serde(default)]
    pub last_triggered_date: Option<String>,
    #[serde(default)]
    pub last_alert_ms: u64,
    #[serde(default)]
    pub last_status: Option<String>,
}

fn default_hhmm() -> String {
    "09:00".to_string()
}

fn default_interval() -> u32 {
    30
}

fn default_resin_threshold() -> i64 {
    180
}

fn default_cooldown() -> u32 {
    120
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationLogEntry {
    pub timestamp_ms: u64,
    pub rule_id: String,
    pub rule_name: String,
    pub ok: bool,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationNotification {
    pub rule_id: String,
    pub title: String,
    pub message: String,
    pub tone: String,
}

pub fn default_rules() -> Vec<AutomationRule> {
    vec![
        AutomationRule {
            id: "daily_mys_signin".to_string(),
            name: "每日米游社自动签到".to_string(),
            kind: AutomationKind::DailyMysSignIn,
            enabled: false,
            schedule_hhmm: "09:00".to_string(),
            interval_mins: 60,
            resin_threshold: 180,
            cooldown_mins: 120,
            account_id: None,
            prompt: String::new(),
            last_run_ms: 0,
            last_triggered_date: None,
            last_alert_ms: 0,
            last_status: None,
        },
        AutomationRule {
            id: "resin_threshold_alert".to_string(),
            name: "原粹树脂溢出提醒".to_string(),
            kind: AutomationKind::ResinThresholdAlert,
            enabled: false,
            schedule_hhmm: "09:00".to_string(),
            interval_mins: 30,
            resin_threshold: 180,
            cooldown_mins: 120,
            account_id: None,
            prompt: String::new(),
            last_run_ms: 0,
            last_triggered_date: None,
            last_alert_ms: 0,
            last_status: None,
        },
        AutomationRule {
            id: "post_game_exit_gacha_sync".to_string(),
            name: "退出游戏后自动同步抽卡".to_string(),
            kind: AutomationKind::PostGameExitGachaSync,
            enabled: false,
            schedule_hhmm: "09:00".to_string(),
            interval_mins: 30,
            resin_threshold: 180,
            cooldown_mins: 120,
            account_id: None,
            prompt: String::new(),
            last_run_ms: 0,
            last_triggered_date: None,
            last_alert_ms: 0,
            last_status: None,
        },
        AutomationRule {
            id: "scheduled_agent_brief".to_string(),
            name: "定时 AI 每日简报".to_string(),
            kind: AutomationKind::ScheduledAgentBrief,
            enabled: false,
            schedule_hhmm: "12:00".to_string(),
            interval_mins: 60,
            resin_threshold: 180,
            cooldown_mins: 120,
            account_id: None,
            prompt: "请用 3-4 条要点总结今天的原粹树脂、委托状态与建议。".to_string(),
            last_run_ms: 0,
            last_triggered_date: None,
            last_alert_ms: 0,
            last_status: None,
        },
    ]
}

fn parse_hhmm(raw: &str) -> Option<(u32, u32)> {
    let (h_str, m_str) = raw.trim().split_once(':')?;
    let h: u32 = h_str.trim().parse().ok()?;
    let m: u32 = m_str.trim().parse().ok()?;
    if h < 24 && m < 60 {
        Some((h, m))
    } else {
        None
    }
}

pub fn is_daily_rule_due(rule: &AutomationRule, now_local: DateTime<Local>) -> bool {
    if !rule.enabled {
        return false;
    }
    let today = now_local.format("%Y-%m-%d").to_string();
    if rule.last_triggered_date.as_deref() == Some(today.as_str()) {
        return false;
    }
    let Some((target_h, target_m)) = parse_hhmm(&rule.schedule_hhmm) else {
        return false;
    };
    (now_local.hour(), now_local.minute()) >= (target_h, target_m)
}

pub fn is_interval_rule_due(rule: &AutomationRule, now_epoch_ms: u64) -> bool {
    if !rule.enabled {
        return false;
    }
    let interval_ms = (rule.interval_mins.max(5) as u64) * 60_000;
    rule.last_run_ms == 0 || now_epoch_ms.saturating_sub(rule.last_run_ms) >= interval_ms
}

fn should_emit_resin_alert(rule: &AutomationRule, current_resin: i64, now_epoch_ms: u64) -> bool {
    if current_resin < rule.resin_threshold {
        return false;
    }
    let cooldown_ms = (rule.cooldown_mins.max(10) as u64) * 60_000;
    rule.last_alert_ms == 0 || now_epoch_ms.saturating_sub(rule.last_alert_ms) >= cooldown_ms
}

pub struct AutomationEngine {
    data_dir: PathBuf,
    lock: Mutex<()>,
}

impl AutomationEngine {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            lock: Mutex::new(()),
        }
    }

    fn rules_path(&self) -> PathBuf {
        self.data_dir.join("agent_automations.json")
    }

    fn logs_path(&self) -> PathBuf {
        self.data_dir.join("agent_automation_logs.json")
    }

    fn read_rules_unlocked(&self) -> Vec<AutomationRule> {
        let path = self.rules_path();
        let Ok(raw) = fs::read_to_string(&path) else {
            return default_rules();
        };
        let Ok(mut loaded) = serde_json::from_str::<Vec<AutomationRule>>(&raw) else {
            return default_rules();
        };
        for def in default_rules() {
            if !loaded.iter().any(|r| r.id == def.id) {
                loaded.push(def);
            }
        }
        loaded
    }

    fn write_rules_unlocked(&self, rules: &[AutomationRule]) -> Result<(), AgentError> {
        fs::create_dir_all(&self.data_dir).map_err(|e| AgentError::Io(e.to_string()))?;
        let path = self.rules_path();
        let tmp = self.data_dir.join("agent_automations.json.tmp");
        let text = serde_json::to_string_pretty(rules).map_err(|e| AgentError::Json(e.to_string()))?;
        fs::write(&tmp, text.as_bytes()).map_err(|e| AgentError::Io(e.to_string()))?;
        fs::rename(&tmp, &path).map_err(|e| AgentError::Io(e.to_string()))?;
        Ok(())
    }

    fn read_logs_unlocked(&self) -> Vec<AutomationLogEntry> {
        let path = self.logs_path();
        let Ok(raw) = fs::read_to_string(&path) else {
            return Vec::new();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    fn append_log_unlocked(&self, entry: AutomationLogEntry) {
        let mut logs = self.read_logs_unlocked();
        logs.insert(0, entry);
        logs.truncate(MAX_LOG_ENTRIES);
        if fs::create_dir_all(&self.data_dir).is_ok() {
            let path = self.logs_path();
            let tmp = self.data_dir.join("agent_automation_logs.json.tmp");
            if let Ok(text) = serde_json::to_string_pretty(&logs) {
                if fs::write(&tmp, text.as_bytes()).is_ok() {
                    let _ = fs::rename(&tmp, &path);
                }
            }
        }
    }

    pub fn list_rules(&self) -> Vec<AutomationRule> {
        let _guard = self.lock.lock().ok();
        self.read_rules_unlocked()
    }

    pub fn get_logs(&self) -> Vec<AutomationLogEntry> {
        let _guard = self.lock.lock().ok();
        self.read_logs_unlocked()
    }

    pub fn upsert_rule(&self, mut rule: AutomationRule) -> Result<AutomationRule, AgentError> {
        rule.interval_mins = rule.interval_mins.clamp(5, 1440);
        rule.resin_threshold = rule.resin_threshold.clamp(40, 200);
        rule.cooldown_mins = rule.cooldown_mins.clamp(10, 1440);
        let _guard = self
            .lock
            .lock()
            .map_err(|_| AgentError::Tool("自动化锁异常".to_string()))?;
        let mut rules = self.read_rules_unlocked();
        if let Some(existing) = rules.iter_mut().find(|r| r.id == rule.id) {
            // Preserve runtime timestamps if caller didn't bump them
            if rule.last_run_ms == 0 {
                rule.last_run_ms = existing.last_run_ms;
            }
            if rule.last_triggered_date.is_none() {
                rule.last_triggered_date = existing.last_triggered_date.clone();
            }
            if rule.last_alert_ms == 0 {
                rule.last_alert_ms = existing.last_alert_ms;
            }
            *existing = rule.clone();
        } else {
            rules.push(rule.clone());
        }
        self.write_rules_unlocked(&rules)?;
        Ok(rule)
    }

    fn record_outcome(
        &self,
        rule_id: &str,
        ts_ms: u64,
        date_opt: Option<String>,
        alert_ms_opt: Option<u64>,
        ok: bool,
        summary: &str,
    ) {
        let Ok(_guard) = self.lock.lock() else {
            return;
        };
        let mut rules = self.read_rules_unlocked();
        let mut rule_name = rule_id.to_string();
        if let Some(r) = rules.iter_mut().find(|r| r.id == rule_id) {
            rule_name = r.name.clone();
            r.last_run_ms = ts_ms;
            if let Some(d) = date_opt {
                r.last_triggered_date = Some(d);
            }
            if let Some(am) = alert_ms_opt {
                r.last_alert_ms = am;
            }
            r.last_status = Some(summary.to_string());
        }
        let _ = self.write_rules_unlocked(&rules);
        self.append_log_unlocked(AutomationLogEntry {
            timestamp_ms: ts_ms,
            rule_id: rule_id.to_string(),
            rule_name,
            ok,
            summary: summary.to_string(),
        });
    }

    async fn execute_rule(
        &self,
        rule: &AutomationRule,
        host: &dyn AgentHost,
        config: &AgentConfig,
        llm: &dyn LlmProvider,
        today: String,
    ) -> (AutomationLogEntry, Option<AutomationNotification>) {
        let ts = now_ms();
        match rule.kind {
            AutomationKind::DailyMysSignIn => match host.mys_daily_sign_in(rule.account_id.clone()).await {
                Ok(val) => {
                    let msg = val
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("今日签到已执行")
                        .to_string();
                    self.record_outcome(&rule.id, ts, Some(today), None, true, &msg);
                    (
                        AutomationLogEntry {
                            timestamp_ms: ts,
                            rule_id: rule.id.clone(),
                            rule_name: rule.name.clone(),
                            ok: true,
                            summary: msg.clone(),
                        },
                        Some(AutomationNotification {
                            rule_id: rule.id.clone(),
                            title: "每日米游社自动签到".to_string(),
                            message: msg,
                            tone: "ok".to_string(),
                        }),
                    )
                }
                Err(e) => {
                    let msg = e.to_string();
                    self.record_outcome(&rule.id, ts, None, None, false, &msg);
                    (
                        AutomationLogEntry {
                            timestamp_ms: ts,
                            rule_id: rule.id.clone(),
                            rule_name: rule.name.clone(),
                            ok: false,
                            summary: msg.clone(),
                        },
                        Some(AutomationNotification {
                            rule_id: rule.id.clone(),
                            title: "自动签到失败".to_string(),
                            message: msg,
                            tone: "warn".to_string(),
                        }),
                    )
                }
            },
            AutomationKind::ResinThresholdAlert => {
                match host.mys_get_realtime_status(rule.account_id.clone()).await {
                    Ok(val) => {
                        let cur = val
                            .pointer("/widget/currentResin")
                            .or_else(|| val.get("currentResin"))
                            .and_then(Value::as_i64)
                            .unwrap_or(0);
                        let max = val
                            .pointer("/widget/maxResin")
                            .or_else(|| val.get("maxResin"))
                            .and_then(Value::as_i64)
                            .unwrap_or(200);
                        let emit = should_emit_resin_alert(rule, cur, ts);
                        let summary = if emit {
                            format!("原粹树脂已达 {cur}/{max}（阈值 {}）", rule.resin_threshold)
                        } else {
                            format!("当前原粹树脂 {cur}/{max}")
                        };
                        self.record_outcome(
                            &rule.id,
                            ts,
                            None,
                            emit.then_some(ts),
                            true,
                            &summary,
                        );
                        let notif = emit.then(|| AutomationNotification {
                            rule_id: rule.id.clone(),
                            title: "原粹树脂提醒".to_string(),
                            message: summary.clone(),
                            tone: "warn".to_string(),
                        });
                        (
                            AutomationLogEntry {
                                timestamp_ms: ts,
                                rule_id: rule.id.clone(),
                                rule_name: rule.name.clone(),
                                ok: true,
                                summary,
                            },
                            notif,
                        )
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        self.record_outcome(&rule.id, ts, None, None, false, &msg);
                        (
                            AutomationLogEntry {
                                timestamp_ms: ts,
                                rule_id: rule.id.clone(),
                                rule_name: rule.name.clone(),
                                ok: false,
                                summary: msg,
                            },
                            None,
                        )
                    }
                }
            }
            AutomationKind::PostGameExitGachaSync => {
                // Prefer Miyoushe direct sync, automatically falling back to local webCaches.
                let first = host
                    .gacha_sync_now("miyoushe".to_string(), rule.account_id.clone(), false)
                    .await;
                let final_res = match first {
                    Ok(v) => Ok(("米游社", v)),
                    Err(_) => host
                        .gacha_sync_now("cache".to_string(), None, false)
                        .await
                        .map(|v| ("本地缓存", v)),
                };
                match final_res {
                    Ok((src, val)) => {
                        let added = val.get("addedCount").and_then(Value::as_u64).unwrap_or(0);
                        let total = val.get("totalCount").and_then(Value::as_u64).unwrap_or(0);
                        let msg = format!("退游自动同步完成（{src}）：新增 {added} 条（共 {total} 条）");
                        self.record_outcome(&rule.id, ts, None, None, true, &msg);
                        (
                            AutomationLogEntry {
                                timestamp_ms: ts,
                                rule_id: rule.id.clone(),
                                rule_name: rule.name.clone(),
                                ok: true,
                                summary: msg.clone(),
                            },
                            Some(AutomationNotification {
                                rule_id: rule.id.clone(),
                                title: "祈愿记录已自动同步".to_string(),
                                message: msg,
                                tone: "ok".to_string(),
                            }),
                        )
                    }
                    Err(e) => {
                        let msg = format!("退游自动同步抽卡失败：{e}");
                        self.record_outcome(&rule.id, ts, None, None, false, &msg);
                        (
                            AutomationLogEntry {
                                timestamp_ms: ts,
                                rule_id: rule.id.clone(),
                                rule_name: rule.name.clone(),
                                ok: false,
                                summary: msg.clone(),
                            },
                            Some(AutomationNotification {
                                rule_id: rule.id.clone(),
                                title: "自动同步抽卡失败".to_string(),
                                message: msg,
                                tone: "warn".to_string(),
                            }),
                        )
                    }
                }
            }
            AutomationKind::ScheduledAgentBrief => {
                let Some(provider) = config.active_provider(None) else {
                    let msg = "未配置可用模型，跳过定时 AI 简报".to_string();
                    self.record_outcome(&rule.id, ts, None, None, false, &msg);
                    return (
                        AutomationLogEntry {
                            timestamp_ms: ts,
                            rule_id: rule.id.clone(),
                            rule_name: rule.name.clone(),
                            ok: false,
                            summary: msg,
                        },
                        None,
                    );
                };
                let status_ctx = host
                    .mys_get_realtime_status(rule.account_id.clone())
                    .await
                    .ok()
                    .and_then(|v| serde_json::to_string(&v).ok())
                    .unwrap_or_else(|| "暂无实时便笺数据".to_string());
                let prompt = if rule.prompt.trim().is_empty() {
                    "请总结今天的原粹树脂和委托情况。".to_string()
                } else {
                    rule.prompt.clone()
                };
                let messages = vec![
                    ChatMessage::system(&config.system_prompt),
                    ChatMessage::user(format!("当前实时状态 JSON：{status_ctx}\n\n任务：{prompt}")),
                ];
                let mut noop = |_c: LlmStreamChunk| {};
                match llm
                    .stream_turn(
                        provider,
                        &messages,
                        &[],
                        ReasoningEffort::Low,
                        Arc::new(AtomicBool::new(false)),
                        &mut noop,
                    )
                    .await
                {
                    Ok(resp) => {
                        let snippet: String = resp.content.trim().chars().take(180).collect();
                        let msg = if snippet.is_empty() {
                            "AI 简报已生成".to_string()
                        } else {
                            snippet
                        };
                        self.record_outcome(&rule.id, ts, Some(today), None, true, &msg);
                        (
                            AutomationLogEntry {
                                timestamp_ms: ts,
                                rule_id: rule.id.clone(),
                                rule_name: rule.name.clone(),
                                ok: true,
                                summary: msg.clone(),
                            },
                            Some(AutomationNotification {
                                rule_id: rule.id.clone(),
                                title: "定时 AI 每日简报".to_string(),
                                message: msg,
                                tone: "info".to_string(),
                            }),
                        )
                    }
                    Err(e) => {
                        let msg = format!("AI 简报生成失败：{e}");
                        self.record_outcome(&rule.id, ts, None, None, false, &msg);
                        (
                            AutomationLogEntry {
                                timestamp_ms: ts,
                                rule_id: rule.id.clone(),
                                rule_name: rule.name.clone(),
                                ok: false,
                                summary: msg,
                            },
                            None,
                        )
                    }
                }
            }
        }
    }

    /// Evaluate due scheduled rules (called periodically by background task).
    pub async fn tick(
        &self,
        host: &dyn AgentHost,
        config: &AgentConfig,
        llm: &dyn LlmProvider,
    ) -> Vec<AutomationNotification> {
        let now_local = Local::now();
        let today = now_local.format("%Y-%m-%d").to_string();
        let now_epoch_ms = now_ms();
        let rules = self.list_rules();
        let mut notifications = Vec::new();

        for rule in rules {
            let due = match rule.kind {
                AutomationKind::DailyMysSignIn | AutomationKind::ScheduledAgentBrief => {
                    is_daily_rule_due(&rule, now_local)
                }
                AutomationKind::ResinThresholdAlert => is_interval_rule_due(&rule, now_epoch_ms),
                AutomationKind::PostGameExitGachaSync => false,
            };
            if due {
                let (_, notif) = self
                    .execute_rule(&rule, host, config, llm, today.clone())
                    .await;
                if let Some(n) = notif {
                    notifications.push(n);
                }
            }
        }
        notifications
    }

    /// Trigger event-driven rules after `YuanShen.exe` exits.
    pub async fn on_game_exited(
        &self,
        host: &dyn AgentHost,
        config: &AgentConfig,
        llm: &dyn LlmProvider,
    ) -> Vec<AutomationNotification> {
        let rules: Vec<AutomationRule> = self
            .list_rules()
            .into_iter()
            .filter(|r| r.enabled && r.kind == AutomationKind::PostGameExitGachaSync)
            .collect();
        if rules.is_empty() {
            return Vec::new();
        }
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        let today = Local::now().format("%Y-%m-%d").to_string();
        let mut notifications = Vec::new();
        for rule in rules {
            let (_, notif) = self
                .execute_rule(&rule, host, config, llm, today.clone())
                .await;
            if let Some(n) = notif {
                notifications.push(n);
            }
        }
        notifications
    }

    /// Run a rule immediately regardless of schedule/enabled flag.
    pub async fn run_rule_now(
        &self,
        rule_id: &str,
        host: &dyn AgentHost,
        config: &AgentConfig,
        llm: &dyn LlmProvider,
    ) -> Result<(AutomationLogEntry, Option<AutomationNotification>), AgentError> {
        let rule = self
            .list_rules()
            .into_iter()
            .find(|r| r.id == rule_id)
            .ok_or_else(|| AgentError::InvalidConfig(format!("未找到规则 {rule_id}")))?;
        let today = Local::now().format("%Y-%m-%d").to_string();
        Ok(self.execute_rule(&rule, host, config, llm, today).await)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::{BoxFuture, LlmTurnResponse};
    use serde_json::json;
    use std::collections::BTreeMap;

    struct DummyLlm;
    impl LlmProvider for DummyLlm {
        fn stream_turn<'a>(
            &'a self,
            _p: &'a crate::config::ProviderProfile,
            _m: &'a [ChatMessage],
            _t: &'a [crate::llm::ToolDefinition],
            _e: ReasoningEffort,
            _c: Arc<AtomicBool>,
            _cb: &'a mut (dyn FnMut(LlmStreamChunk) + Send),
        ) -> BoxFuture<'a, Result<LlmTurnResponse, AgentError>> {
            Box::pin(async { Ok(LlmTurnResponse::default()) })
        }
    }

    struct FallbackHost;
    impl AgentHost for FallbackHost {
        fn workspace_summary(&self) -> BoxFuture<'_, Result<Value, AgentError>> { Box::pin(async { Ok(json!({})) }) }
        fn read_diagnostics(&self, _n: usize) -> BoxFuture<'_, Result<Value, AgentError>> { Box::pin(async { Ok(json!({})) }) }
        fn list_mods_and_config(&self) -> BoxFuture<'_, Result<Value, AgentError>> { Box::pin(async { Ok(json!({})) }) }
        fn update_mod_config(&self, _m: String, _u: BTreeMap<String, String>) -> BoxFuture<'_, Result<Value, AgentError>> { Box::pin(async { Ok(json!({})) }) }
        fn update_loader_ui_config(&self, _t: Option<String>, _s: Option<i32>, _h: Option<bool>) -> BoxFuture<'_, Result<Value, AgentError>> { Box::pin(async { Ok(json!({})) }) }
        fn launch_game(&self, _i: bool) -> BoxFuture<'_, Result<Value, AgentError>> { Box::pin(async { Ok(json!({})) }) }
        fn mys_list_accounts(&self) -> BoxFuture<'_, Result<Value, AgentError>> { Box::pin(async { Ok(json!([])) }) }
        fn mys_get_realtime_status(&self, _a: Option<String>) -> BoxFuture<'_, Result<Value, AgentError>> {
            Box::pin(async { Ok(json!({ "widget": { "currentResin": 190, "maxResin": 200 } })) })
        }
        fn mys_daily_sign_in(&self, _a: Option<String>) -> BoxFuture<'_, Result<Value, AgentError>> {
            Box::pin(async { Ok(json!({ "message": "签到成功" })) })
        }
        fn gacha_get_summary(&self, _u: Option<String>) -> BoxFuture<'_, Result<Value, AgentError>> { Box::pin(async { Ok(json!({})) }) }
        fn gacha_query_records(&self, _u: Option<String>, _p: Option<String>, _r: Option<String>, _s: Option<String>, _page: usize, _sz: usize) -> BoxFuture<'_, Result<Value, AgentError>> { Box::pin(async { Ok(json!({})) }) }
        fn gacha_sync_now(&self, src: String, _a: Option<String>, _f: bool) -> BoxFuture<'_, Result<Value, AgentError>> {
            if src == "miyoushe" {
                Box::pin(async { Err(AgentError::Tool("auth failed".to_string())) })
            } else {
                Box::pin(async { Ok(json!({ "addedCount": 5, "totalCount": 120 })) })
            }
        }
    }

    #[test]
    fn daily_idempotency_and_resin_cooldown() {
        let now_local = Local::now();
        let today = now_local.format("%Y-%m-%d").to_string();
        let mut rule = default_rules()[0].clone();
        rule.enabled = true;
        rule.schedule_hhmm = "00:00".to_string();
        assert!(is_daily_rule_due(&rule, now_local));
        rule.last_triggered_date = Some(today);
        assert!(!is_daily_rule_due(&rule, now_local));

        let mut resin = default_rules()[1].clone();
        resin.enabled = true;
        resin.resin_threshold = 180;
        resin.cooldown_mins = 60;
        assert!(should_emit_resin_alert(&resin, 185, 1_000_000));
        resin.last_alert_ms = 1_000_000;
        assert!(!should_emit_resin_alert(&resin, 195, 1_000_000 + 30 * 60_000));
        assert!(should_emit_resin_alert(&resin, 195, 1_000_000 + 61 * 60_000));
    }

    #[tokio::test]
    async fn run_now_falls_back_to_cache_and_caps_logs() {
        let dir = std::env::temp_dir().join(format!("spindle-agent-auto-{}", uuid::Uuid::new_v4()));
        let eng = AutomationEngine::new(dir.clone());
        let host = FallbackHost;
        let cfg = AgentConfig::default();
        let llm = DummyLlm;

        let (entry, notif) = eng
            .run_rule_now("post_game_exit_gacha_sync", &host, &cfg, &llm)
            .await
            .expect("ok");
        assert!(entry.ok);
        assert!(entry.summary.contains("本地缓存"));
        assert!(notif.is_some());

        for i in 0..205 {
            eng.append_log_unlocked(AutomationLogEntry {
                timestamp_ms: i,
                rule_id: "r".to_string(),
                rule_name: "n".to_string(),
                ok: true,
                summary: format!("log {i}"),
            });
        }
        assert_eq!(eng.get_logs().len(), MAX_LOG_ENTRIES);

        let _ = fs::remove_dir_all(&dir);
    }
}
