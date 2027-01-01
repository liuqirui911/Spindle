use crate::scheme::{SchemeInfo, ServerScheme};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerState {
    pub game_dir: String,
    pub detected: bool,
    pub current: String,
    pub current_label: String,
    pub game_exe: Option<String>,
    pub game_version: Option<String>,
    pub channel: Option<u32>,
    pub sub_channel: Option<u32>,
    pub cps: Option<String>,
    pub config_exists: bool,
    pub sdk_installed: bool,
    pub sdk_entries: usize,
    pub installed_languages: Vec<String>,
    pub pending_recovery: bool,
    pub blockers: Vec<String>,
    pub warnings: Vec<String>,
    pub schemes: Vec<SchemeInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewChange {
    pub path: String,
    pub kind: String,
    pub size: u64,
    pub download_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchPreview {
    pub game_dir: String,
    pub from: String,
    pub to: String,
    pub source_tag: String,
    pub target_tag: String,
    pub up_to_date: bool,
    pub need_branch_conversion: bool,
    pub total_target_files: usize,
    pub unchanged_files: usize,
    pub changed_files: usize,
    pub added_files: usize,
    pub removed_files: usize,
    pub download_chunks: usize,
    pub download_bytes: u64,
    pub reused_chunks: usize,
    pub reused_bytes: u64,
    pub stage_bytes: u64,
    pub metadata_download_bytes: u64,
    pub sdk_action: String,
    pub sdk_version: Option<String>,
    pub sdk_download_bytes: u64,
    pub total_download_bytes: u64,
    pub warnings: Vec<String>,
    pub blockers: Vec<String>,
    pub top_changes: Vec<PreviewChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchResult {
    pub state: ServerState,
    pub from: String,
    pub to: String,
    pub branch_converted: bool,
    pub sdk_action: String,
    pub downloaded_bytes: u64,
    pub duration_ms: u64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerProgress {
    pub phase: String,
    pub message: String,
    pub current_item: String,
    pub downloaded_bytes: u64,
    pub total_download_bytes: u64,
    pub completed_units: usize,
    pub total_units: usize,
    pub percent: f64,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone)]
pub struct SwitchOptions {
    pub cache_dir: Option<PathBuf>,
}

impl Default for SwitchOptions {
    fn default() -> Self {
        Self { cache_dir: None }
    }
}

impl SwitchOptions {
    pub fn resolved_cache_dir(&self) -> Result<PathBuf, String> {
        if let Some(dir) = &self.cache_dir {
            return Ok(dir.clone());
        }
        let base = dirs::cache_dir()
            .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
            .ok_or_else(|| "无法定位缓存目录".to_string())?;
        Ok(base.join("Spindle").join("server-cache"))
    }
}

pub fn default_progress(phase: &str, message: impl Into<String>) -> ServerProgress {
    ServerProgress {
        phase: phase.to_string(),
        message: message.into(),
        current_item: String::new(),
        downloaded_bytes: 0,
        total_download_bytes: 0,
        completed_units: 0,
        total_units: 0,
        percent: 0.0,
        timestamp_ms: now_ms(),
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn scheme_info_list() -> Vec<SchemeInfo> {
    ServerScheme::ALL
        .into_iter()
        .map(|s| s.scheme_info())
        .collect()
}
