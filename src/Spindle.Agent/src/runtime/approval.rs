use crate::error::AgentError;
use crate::tools::ToolRisk;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalRequest {
    pub approval_id: String,
    pub tool_name: String,
    pub risk: ToolRisk,
    pub summary: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalDecision {
    pub approved: bool,
    #[serde(default)]
    pub remember_for_session: bool,
}

#[derive(Clone, Default)]
pub struct ApprovalHub {
    pending: Arc<Mutex<HashMap<String, oneshot::Sender<ApprovalDecision>>>>,
}

impl ApprovalHub {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a pending approval channel BEFORE emitting the UI approval event (prevents race).
    pub fn register(
        &self,
        approval_id: &str,
    ) -> Result<oneshot::Receiver<ApprovalDecision>, AgentError> {
        let (tx, rx) = oneshot::channel();
        let mut map = self
            .pending
            .lock()
            .map_err(|_| AgentError::Tool("审批状态锁异常".to_string()))?;
        map.insert(approval_id.to_string(), tx);
        Ok(rx)
    }

    /// Await a previously registered approval receiver (with timeout).
    pub async fn await_decision(
        &self,
        approval_id: &str,
        rx: oneshot::Receiver<ApprovalDecision>,
        tool_name: &str,
        timeout_secs: u64,
    ) -> Result<ApprovalDecision, AgentError> {
        let waited = tokio::time::timeout(Duration::from_secs(timeout_secs.max(1)), rx).await;
        match waited {
            Ok(Ok(decision)) => Ok(decision),
            Ok(Err(_)) => Err(AgentError::Cancelled),
            Err(_) => {
                if let Ok(mut map) = self.pending.lock() {
                    map.remove(approval_id);
                }
                Err(AgentError::ApprovalTimeout(tool_name.to_string()))
            }
        }
    }

    /// Register a pending approval and await the user's decision (timeout 120s).
    pub async fn request_approval(
        &self,
        approval_id: &str,
        tool_name: &str,
        timeout_secs: u64,
    ) -> Result<ApprovalDecision, AgentError> {
        let rx = self.register(approval_id)?;
        self.await_decision(approval_id, rx, tool_name, timeout_secs)
            .await
    }

    /// Resolve a pending approval request from UI.
    pub fn resolve(&self, approval_id: &str, decision: ApprovalDecision) -> bool {
        let sender = self
            .pending
            .lock()
            .ok()
            .and_then(|mut m| m.remove(approval_id));
        if let Some(tx) = sender {
            tx.send(decision).is_ok()
        } else {
            false
        }
    }

    /// Cancel all pending approvals (e.g., when a run is stopped).
    pub fn cancel_all(&self) {
        if let Ok(mut map) = self.pending.lock() {
            map.clear();
        }
    }
}
