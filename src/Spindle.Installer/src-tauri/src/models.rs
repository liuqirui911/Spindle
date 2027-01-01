use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvCheck {
    pub os_name: String,
    pub os_arch: String,
    pub is_windows_11: bool,
    pub webview2_version: Option<String>,
    pub webview2_ok: bool,
    pub mica_supported: bool,
    pub free_space_bytes: Option<u64>,
    pub launcher_running: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallerInitState {
    pub installer_version: String,
    pub payload_version: Option<String>,
    pub has_payload: bool,
    pub mode: String, // "install" | "uninstall"
    pub default_install_dir: String,
    pub existing_install_dir: Option<String>,
    pub existing_launcher_version: Option<String>,
    pub app_data_dir: String,
    pub prefers_dark: bool,
    pub mica_applied: bool,
    pub env: EnvCheck,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallRequest {
    pub install_dir: String,
    pub create_shortcuts: bool,
    pub register_uninstall: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageItem {
    pub id: String,
    pub status: String, // "pending" | "active" | "done" | "error"
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallProgressEvent {
    pub phase: String, // "verifying" | "extracting" | "registering" | "done" | "cancelled" | "error"
    pub stage_id: String,
    pub message: String,
    pub percent: f64,
    pub indeterminate: bool,
    pub stages: Vec<StageItem>,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallResult {
    pub install_dir: String,
    pub launcher_exe: String,
    pub version: String,
    pub app_data_dir: String,
    pub shortcuts_created: bool,
    pub uninstall_registered: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallRequest {
    pub install_dir: String,
    pub remove_app_data: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallResult {
    pub install_dir: String,
    pub removed_app_data: bool,
    pub deferred_self_cleanup: bool,
}
