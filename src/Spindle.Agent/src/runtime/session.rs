use crate::config::ReasoningEffort;
use crate::error::AgentError;
use crate::llm::{ChatMessage, ChatRole};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn sanitize_session_id(raw: &str) -> Result<String, AgentError> {
    let clean: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if clean.is_empty() || clean.len() > 80 {
        return Err(AgentError::InvalidConfig("无效的会话 ID".to_string()));
    }
    Ok(clean)
}

pub fn sessions_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("agent_sessions")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolTraceItem {
    pub id: String,
    pub name: String,
    pub arguments: Value,
    /// Chinese one-line summary persisted for history rendering.
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub result: Option<Value>,
    #[serde(default)]
    pub ok: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredMessage {
    pub id: String,
    pub role: ChatRole,
    pub content: String,
    #[serde(default)]
    pub reasoning: String,
    #[serde(default)]
    pub tool_traces: Vec<ToolTraceItem>,
    pub created_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSession {
    pub id: String,
    pub title: String,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    #[serde(default)]
    pub messages: Vec<StoredMessage>,
    /// Per-conversation reasoning depth, persisted so reopening a conversation restores its slider.
    #[serde(default)]
    pub reasoning_effort: ReasoningEffort,
}

impl AgentSession {
    pub fn new(title: Option<&str>) -> Self {
        let ts = now_ms();
        Self {
            id: format!("s_{}", uuid::Uuid::new_v4().simple()),
            title: title
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("新会话")
                .to_string(),
            created_at_ms: ts,
            updated_at_ms: ts,
            messages: Vec::new(),
            reasoning_effort: ReasoningEffort::default(),
        }
    }

    pub fn to_llm_history(&self, system_prompt: &str, max_turns: usize) -> Vec<ChatMessage> {
        let mut out = Vec::new();
        if !system_prompt.trim().is_empty() {
            out.push(ChatMessage::system(system_prompt.to_string()));
        }
        let start = self.messages.len().saturating_sub(max_turns);
        for msg in &self.messages[start..] {
            match msg.role {
                ChatRole::User => out.push(ChatMessage::user(msg.content.clone())),
                ChatRole::Assistant => {
                    if !msg.content.trim().is_empty() {
                        out.push(ChatMessage::assistant(msg.content.clone(), Vec::new()));
                    }
                }
                _ => {}
            }
        }
        out
    }

    pub fn maybe_update_title_from_user(&mut self, user_text: &str) {
        if self.title == "新会话" || self.title == "新对话" || self.title.trim().is_empty() {
            let clean = user_text.trim().replace('\n', " ");
            let mut title: String = clean.chars().take(24).collect();
            if clean.chars().count() > 24 {
                title.push('…');
            }
            if !title.is_empty() {
                self.title = title;
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub id: String,
    pub title: String,
    pub message_count: usize,
    pub updated_at_ms: u64,
}

pub fn list_sessions(data_dir: &Path) -> Vec<SessionSummary> {
    let dir = sessions_dir(data_dir);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        if let Ok(sess) = serde_json::from_str::<AgentSession>(&raw) {
            items.push(SessionSummary {
                id: sess.id,
                title: sess.title,
                message_count: sess.messages.len(),
                updated_at_ms: sess.updated_at_ms,
            });
        }
    }
    items.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms));
    items
}

pub fn load_session(data_dir: &Path, session_id: &str) -> Result<AgentSession, AgentError> {
    let safe_id = sanitize_session_id(session_id)?;
    let path = sessions_dir(data_dir).join(format!("{safe_id}.json"));
    let raw = fs::read_to_string(&path)
        .map_err(|e| AgentError::Io(format!("读取会话 {safe_id} 失败: {e}")))?;
    serde_json::from_str(&raw).map_err(|e| AgentError::Json(e.to_string()))
}

pub fn save_session(data_dir: &Path, session: &AgentSession) -> Result<(), AgentError> {
    let safe_id = sanitize_session_id(&session.id)?;
    let dir = sessions_dir(data_dir);
    fs::create_dir_all(&dir).map_err(|e| AgentError::Io(e.to_string()))?;
    let path = dir.join(format!("{safe_id}.json"));
    let tmp = dir.join(format!("{safe_id}.json.tmp"));
    let json = serde_json::to_string_pretty(session).map_err(|e| AgentError::Json(e.to_string()))?;
    fs::write(&tmp, json.as_bytes()).map_err(|e| AgentError::Io(e.to_string()))?;
    fs::rename(&tmp, &path).map_err(|e| AgentError::Io(e.to_string()))?;
    Ok(())
}

pub fn rename_session(
    data_dir: &Path,
    session_id: &str,
    title: &str,
) -> Result<AgentSession, AgentError> {
    let clean = normalize_session_title(title)?;
    let mut session = load_session(data_dir, session_id)?;
    if session.title == clean {
        return Ok(session);
    }
    session.title = clean;
    save_session(data_dir, &session)?;
    Ok(session)
}

pub fn set_session_reasoning_effort(
    data_dir: &Path,
    session_id: &str,
    effort: ReasoningEffort,
) -> Result<AgentSession, AgentError> {
    let mut session = load_session(data_dir, session_id)?;
    if session.reasoning_effort == effort {
        return Ok(session);
    }
    session.reasoning_effort = effort;
    save_session(data_dir, &session)?;
    Ok(session)
}

pub fn normalize_session_title(raw: &str) -> Result<String, AgentError> {
    let clean = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() {
        return Err(AgentError::InvalidConfig("会话标题不能为空".to_string()));
    }
    if clean.chars().count() > 64 {
        return Err(AgentError::InvalidConfig(
            "会话标题最长 64 个字符".to_string(),
        ));
    }
    Ok(clean)
}

pub fn delete_session(data_dir: &Path, session_id: &str) -> Result<bool, AgentError> {
    let safe_id = sanitize_session_id(session_id)?;
    let path = sessions_dir(data_dir).join(format!("{safe_id}.json"));
    if path.exists() {
        fs::remove_file(&path).map_err(|e| AgentError::Io(e.to_string()))?;
        Ok(true)
    } else {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_data_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "spindle-agent-session-{tag}-{}-{}",
            std::process::id(),
            now_ms()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rename_session_persists_clean_title_and_keeps_order() {
        let dir = temp_data_dir("rename");
        let mut session = AgentSession::new(None);
        session.updated_at_ms = 1_700_000_000_000;
        save_session(&dir, &session).unwrap();

        let renamed = rename_session(&dir, &session.id, "  树脂\n  巡检  ").unwrap();
        assert_eq!(renamed.title, "树脂 巡检");
        assert_eq!(renamed.updated_at_ms, 1_700_000_000_000);

        let loaded = load_session(&dir, &session.id).unwrap();
        assert_eq!(loaded.title, "树脂 巡检");
        let summaries = list_sessions(&dir);
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].title, "树脂 巡检");

        // A user-chosen title must survive later auto-titling.
        let mut loaded = loaded;
        loaded.maybe_update_title_from_user("第一轮提问");
        assert_eq!(loaded.title, "树脂 巡检");

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rename_session_rejects_empty_and_overlong_titles() {
        let dir = temp_data_dir("rename-invalid");
        let session = AgentSession::new(Some("旧标题"));
        save_session(&dir, &session).unwrap();

        assert!(rename_session(&dir, &session.id, "   \n\t ").is_err());
        let long = "很".repeat(65);
        assert!(rename_session(&dir, &session.id, &long).is_err());
        assert_eq!(load_session(&dir, &session.id).unwrap().title, "旧标题");

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reasoning_effort_persists_and_defaults_to_medium() {
        let dir = temp_data_dir("effort");
        let session = AgentSession::new(Some("强度测试"));
        assert_eq!(session.reasoning_effort, ReasoningEffort::Medium);
        save_session(&dir, &session).unwrap();

        let updated = set_session_reasoning_effort(&dir, &session.id, ReasoningEffort::XHigh).unwrap();
        assert_eq!(updated.reasoning_effort, ReasoningEffort::XHigh);
        assert_eq!(updated.updated_at_ms, session.updated_at_ms);
        assert_eq!(
            load_session(&dir, &session.id).unwrap().reasoning_effort,
            ReasoningEffort::XHigh
        );

        // Legacy session JSON without the field must hydrate as Medium.
        let path = sessions_dir(&dir).join(format!("{}.json", session.id));
        let mut raw: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        raw.as_object_mut().unwrap().remove("reasoningEffort");
        fs::write(&path, serde_json::to_string(&raw).unwrap()).unwrap();
        assert_eq!(
            load_session(&dir, &session.id).unwrap().reasoning_effort,
            ReasoningEffort::Medium
        );

        fs::remove_dir_all(&dir).unwrap();
    }
}
