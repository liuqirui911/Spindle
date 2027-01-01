use crate::{config_io, discovery, gacha, launcher, miyoushe, prefs};
use serde_json::{json, Value};
use spindle_agent::llm::RealLlmProvider;
use spindle_agent::runtime::session::{
    delete_session, list_sessions, load_session, rename_session, save_session,
    set_session_reasoning_effort, AgentSession, SessionSummary,
};
use spindle_agent::runtime::{AgentRuntime, AgentStreamEvent, RunContext};
use spindle_agent::{
    load_agent_config, save_agent_config, AgentConfig, AgentConfigSaveInput, AgentConfigView,
    AgentError, AgentHost, ApprovalDecision, ApprovalHub, AutomationEngine, AutomationLogEntry,
    AutomationNotification, AutomationRule, BoxFuture, ProviderSaveInput, ProviderTestResult,
    ReasoningEffort, StoredMessage,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

fn agent_data_dir() -> Result<PathBuf, AgentError> {
    let base = dirs::config_dir().ok_or_else(|| AgentError::Io("无法定位系统配置目录".to_string()))?;
    Ok(base.join("SpindleLauncher"))
}

struct AgentState {
    data_dir: PathBuf,
    llm: Arc<RealLlmProvider>,
    automations: Arc<AutomationEngine>,
    approvals: ApprovalHub,
    remembered_mutating: Mutex<HashSet<String>>,
    active_runs: Mutex<HashMap<String, Arc<AtomicBool>>>,
    scheduler_started: AtomicBool,
}

fn global_state() -> Result<&'static AgentState, String> {
    static STATE: OnceLock<AgentState> = OnceLock::new();
    if let Some(st) = STATE.get() {
        return Ok(st);
    }
    let data_dir = agent_data_dir().map_err(|e| e.to_string())?;
    let llm = Arc::new(RealLlmProvider::new().map_err(|e| e.to_string())?);
    let automations = Arc::new(AutomationEngine::new(data_dir.clone()));
    let _ = STATE.set(AgentState {
        data_dir,
        llm,
        automations,
        approvals: ApprovalHub::new(),
        remembered_mutating: Mutex::new(HashSet::new()),
        active_runs: Mutex::new(HashMap::new()),
        scheduler_started: AtomicBool::new(false),
    });
    Ok(STATE.get().expect("agent state initialized"))
}

struct LauncherAgentHost {
    app: AppHandle,
}

impl LauncherAgentHost {
    fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl AgentHost for LauncherAgentHost {
    fn workspace_summary(&self) -> BoxFuture<'_, Result<Value, AgentError>> {
        Box::pin(async move {
            let p = prefs::load_prefs();
            let (runtime_root, runtime_source) = discovery::resolve_runtime_root(&p);
            let (game_exe, game_source) = discovery::find_game_exe(&p);
            let running = discovery::find_running_yuanshen();
            let (mapping_ver, mod_count) = if let Some(ref root) = runtime_root {
                let maps = discovery::discover_mappings(root);
                let active_ver = discovery::select_active_mapping(&maps, game_exe.as_deref())
                    .map(|m| m.version.clone());
                let cfg_root = prefs::runtime_config_dir().unwrap_or_else(|_| root.join("config"));
                let mods = config_io::scan_mods(root, &cfg_root);
                (active_ver, mods.len())
            } else {
                (None, 0)
            };
            let server_info = game_exe
                .as_ref()
                .and_then(|g| g.parent())
                .filter(|dir| dir.is_dir())
                .map(spindle_game_server::detect_game_server);
            Ok(json!({
                "runtimeRoot": runtime_root.map(|r| r.to_string_lossy().to_string()),
                "runtimeRootSource": runtime_source,
                "gameExe": game_exe.map(|g| g.to_string_lossy().to_string()),
                "gameExeSource": game_source,
                "gameRunningPids": running,
                "activeMappingVersion": mapping_ver,
                "modCount": mod_count,
                "injectEnabled": p.inject_enabled,
                "serverScheme": server_info.as_ref().map(|s| s.current.clone()),
                "serverLabel": server_info.as_ref().map(|s| s.current_label.clone()),
                "pendingRecovery": server_info.as_ref().map(|s| s.pending_recovery).unwrap_or(false),
            }))
        })
    }

    fn read_diagnostics(&self, log_lines: usize) -> BoxFuture<'_, Result<Value, AgentError>> {
        Box::pin(async move {
            let p = prefs::load_prefs();
            let (root_opt, _) = discovery::resolve_runtime_root(&p);
            let last_result = launcher::read_last_result(root_opt.as_deref()).map(|r| {
                json!({
                    "ok": r.ok,
                    "status": r.status,
                    "stage": r.stage,
                    "statusCode": r.status_code,
                    "runtimeStatusCode": r.runtime_status_code,
                    "message": r.message,
                    "pid": r.pid,
                    "gameVersion": r.game_version,
                    "loadedMods": r.loaded_mods,
                })
            });
            let tail = launcher::read_recent_log_lines(root_opt.as_deref(), log_lines.clamp(10, 200));
            Ok(json!({
                "lastResult": last_result,
                "recentLogLines": tail,
            }))
        })
    }

    fn list_mods_and_config(&self) -> BoxFuture<'_, Result<Value, AgentError>> {
        Box::pin(async move {
            let p = prefs::load_prefs();
            let (Some(root), _) = discovery::resolve_runtime_root(&p) else {
                return Err(AgentError::Tool("未找到 Runtime 根目录".to_string()));
            };
            let cfg_root = prefs::runtime_config_dir().map_err(AgentError::Tool)?;
            let mods: Vec<Value> = config_io::scan_mods(&root, &cfg_root)
                .into_iter()
                .map(|m| {
                    json!({
                        "id": m.id,
                        "version": m.version,
                        "dllExists": m.dll_exists,
                        "values": m.config_values,
                        "fields": m.ui_schema.map(|s| {
                            s.fields.into_iter().map(|f| json!({
                                "key": f.key,
                                "label": f.label,
                                "type": f.field_type,
                                "min": f.min,
                                "max": f.max,
                                "unit": f.unit,
                                "default": f.default,
                            })).collect::<Vec<_>>()
                        }),
                    })
                })
                .collect();
            let loader_ui = config_io::read_loader_ui_config(Some(&cfg_root), Some(&root));
            Ok(json!({
                "mods": mods,
                "loaderUi": {
                    "toggle": loader_ui.toggle,
                    "scale": loader_ui.scale,
                    "hideUid": loader_ui.hide_uid,
                }
            }))
        })
    }

    fn update_mod_config(
        &self,
        mod_id: String,
        updates: BTreeMap<String, String>,
    ) -> BoxFuture<'_, Result<Value, AgentError>> {
        Box::pin(async move {
            let p = prefs::load_prefs();
            let (Some(root), _) = discovery::resolve_runtime_root(&p) else {
                return Err(AgentError::Tool("未找到 Runtime 根目录".to_string()));
            };
            let cfg_root = prefs::runtime_config_dir().map_err(AgentError::Tool)?;
            let mods = config_io::scan_mods(&root, &cfg_root);
            let record = mods
                .into_iter()
                .find(|m| m.id == mod_id)
                .ok_or_else(|| AgentError::InvalidConfig(format!("未找到 Mod: {mod_id}")))?;
            let schema = record
                .ui_schema
                .ok_or_else(|| AgentError::InvalidConfig(format!("Mod {mod_id} 未声明 UI schema")))?;
            if !config_io::is_safe_config_file(&schema.config_file) {
                return Err(AgentError::InvalidConfig("配置文件名非法".to_string()));
            }

            let mut sanitized = BTreeMap::new();
            for (k, v) in updates {
                let is_allowed_key = schema.fields.iter().any(|f| {
                    f.key.eq_ignore_ascii_case(&k)
                        || (f.field_type == "key"
                            && f.hold_mode.unwrap_or(false)
                            && format!("{}_mode", f.key).eq_ignore_ascii_case(&k))
                });
                if !is_allowed_key {
                    return Err(AgentError::InvalidConfig(format!(
                        "字段 {k} 不在 {mod_id} 的 schema 中"
                    )));
                }
                sanitized.insert(k, v);
            }
            if sanitized.is_empty() {
                return Err(AgentError::InvalidConfig("没有可更新的配置项".to_string()));
            }
            let cfg_path = cfg_root
                .join("mods")
                .join(&record.id)
                .join(&schema.config_file);
            config_io::write_kv_file_atomic(&cfg_path, &sanitized).map_err(AgentError::Tool)?;
            Ok(json!({ "ok": true, "modId": record.id, "updated": sanitized }))
        })
    }

    fn update_loader_ui_config(
        &self,
        toggle: Option<String>,
        scale: Option<i32>,
        hide_uid: Option<bool>,
    ) -> BoxFuture<'_, Result<Value, AgentError>> {
        Box::pin(async move {
            let mut updates = BTreeMap::new();
            if let Some(t) = toggle.filter(|s| !s.trim().is_empty()) {
                updates.insert("toggle".to_string(), t.trim().to_string());
            }
            if let Some(s) = scale {
                updates.insert("scale".to_string(), s.clamp(65, 100).to_string());
            }
            if let Some(h) = hide_uid {
                updates.insert("hide_uid".to_string(), if h { "1" } else { "0" }.to_string());
            }
            if updates.is_empty() {
                return Err(AgentError::InvalidConfig("未提供任何 Loader UI 更新项".to_string()));
            }
            let cfg_root = prefs::runtime_config_dir().map_err(AgentError::Tool)?;
            let cfg_path = cfg_root.join("loader_ui.txt");
            config_io::write_kv_file_atomic(&cfg_path, &updates).map_err(AgentError::Tool)?;
            Ok(json!({ "ok": true, "updated": updates }))
        })
    }

    fn launch_game(&self, inject: bool) -> BoxFuture<'_, Result<Value, AgentError>> {
        let app = self.app.clone();
        Box::pin(async move {
            let p = prefs::load_prefs();
            let (game_exe, _) = discovery::find_game_exe(&p);
            let game_exe = game_exe
                .ok_or_else(|| AgentError::Tool("未找到 YuanShen.exe 或 GenshinImpact.exe，请先指定游戏路径".to_string()))?;
            let running = discovery::find_running_yuanshen();
            if !running.is_empty() {
                return Err(AgentError::Tool(format!(
                    "游戏已在运行（PID: {:?}）",
                    running
                )));
            }
            let (runtime_root, _) = discovery::resolve_runtime_root(&p);
            let root = if inject {
                runtime_root.ok_or_else(|| AgentError::Tool("未找到 Runtime 根目录".to_string()))?
            } else {
                runtime_root.unwrap_or_else(|| PathBuf::from("."))
            };
            let game_version = if inject {
                let maps = discovery::discover_mappings(&root);
                discovery::select_active_mapping(&maps, Some(&game_exe))
                    .map(|m| m.version.clone())
                    .unwrap_or_else(|| "7.3.0".to_string())
            } else {
                "7.3.0".to_string()
            };
            tauri::async_runtime::spawn_blocking(move || {
                launcher::start_launch_job(app, root, game_exe, game_version, p, inject)
            })
            .await
            .map_err(|e| AgentError::Tool(format!("启动任务异常: {e}")))?
            .map_err(AgentError::Tool)?;
            Ok(json!({ "ok": true, "inject": inject, "message": "已发起游戏启动" }))
        })
    }

    fn mys_list_accounts(&self) -> BoxFuture<'_, Result<Value, AgentError>> {
        Box::pin(async move {
            let st = miyoushe::get_workspace_state(false)
                .await
                .map_err(AgentError::Tool)?;
            Ok(json!({
                "activeAccountId": st.active_account_id,
                "accounts": st.accounts,
            }))
        })
    }

    fn mys_get_realtime_status(
        &self,
        account_id: Option<String>,
    ) -> BoxFuture<'_, Result<Value, AgentError>> {
        Box::pin(async move {
            if let Some(id) = account_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let st = miyoushe::get_workspace_state(false)
                    .await
                    .map_err(AgentError::Tool)?;
                if st.active_account_id.as_deref() != Some(id) {
                    let (client, label) =
                        miyoushe::load_client_for_account(Some(id)).map_err(AgentError::Tool)?;
                    let (sign_res, widget_res) = futures_util::join!(
                        client.query_sign_in_status(2),
                        client.get_genshin_widget_v2()
                    );
                    return Ok(json!({
                        "accountName": label,
                        "isSignedToday": sign_res.ok().map(|s| s.is_signed),
                        "widget": widget_res.ok().map(|w| json!({
                            "currentResin": w.current_resin,
                            "maxResin": w.max_resin,
                            "resinRecoveryTime": w.resin_recovery_time,
                            "finishedTaskNum": w.finished_task_num,
                            "totalTaskNum": w.total_task_num,
                            "isExtraTaskRewardReceived": w.is_extra_task_reward_received,
                            "currentHomeCoin": w.current_home_coin,
                            "maxHomeCoin": w.max_home_coin,
                            "currentExpeditionNum": w.current_expedition_num,
                            "maxExpeditionNum": w.max_expedition_num,
                        })),
                    }));
                }
            }
            let st = miyoushe::get_workspace_state(true)
                .await
                .map_err(AgentError::Tool)?;
            let detail = st
                .active_detail
                .ok_or_else(|| AgentError::Tool("尚未添加米游社账号".to_string()))?;
            serde_json::to_value(detail).map_err(|e| AgentError::Json(e.to_string()))
        })
    }

    fn mys_daily_sign_in(
        &self,
        account_id: Option<String>,
    ) -> BoxFuture<'_, Result<Value, AgentError>> {
        Box::pin(async move {
            let msg = miyoushe::daily_sign_in(account_id.as_deref())
                .await
                .map_err(AgentError::Tool)?;
            Ok(json!({ "ok": true, "message": msg }))
        })
    }

    fn gacha_get_summary(&self, uid: Option<String>) -> BoxFuture<'_, Result<Value, AgentError>> {
        Box::pin(async move {
            let ws = gacha::get_workspace(uid.as_deref());
            serde_json::to_value(ws).map_err(|e| AgentError::Json(e.to_string()))
        })
    }

    fn gacha_query_records(
        &self,
        uid: Option<String>,
        pool_type: Option<String>,
        rank_type: Option<String>,
        search: Option<String>,
        page: usize,
        page_size: usize,
    ) -> BoxFuture<'_, Result<Value, AgentError>> {
        Box::pin(async move {
            let res = gacha::query_records(
                uid.as_deref(),
                pool_type.as_deref(),
                rank_type.as_deref(),
                search.as_deref(),
                page,
                page_size,
            );
            serde_json::to_value(res).map_err(|e| AgentError::Json(e.to_string()))
        })
    }

    fn gacha_sync_now(
        &self,
        source: String,
        account_id: Option<String>,
        full_refresh: bool,
    ) -> BoxFuture<'_, Result<Value, AgentError>> {
        let app = self.app.clone();
        Box::pin(async move {
            let res = gacha::sync_gacha(
                app,
                &source,
                account_id.as_deref(),
                None,
                full_refresh,
            )
            .await
            .map_err(AgentError::Tool)?;
            Ok(json!({
                "ok": true,
                "uid": res.uid,
                "addedCount": res.added_count,
                "totalCount": res.total_count,
                "cancelled": res.cancelled,
            }))
        })
    }

    fn game_server_state(&self) -> BoxFuture<'_, Result<Value, AgentError>> {
        Box::pin(async move {
            let state = crate::server_switch::state(None).map_err(AgentError::Tool)?;
            serde_json::to_value(state).map_err(|e| AgentError::Json(e.to_string()))
        })
    }

    fn game_server_preview(&self, target: String) -> BoxFuture<'_, Result<Value, AgentError>> {
        Box::pin(async move {
            let preview = tauri::async_runtime::spawn_blocking(move || {
                crate::server_switch::preview(None, target)
            })
            .await
            .map_err(|e| AgentError::Tool(format!("换服预览任务失败：{e}")))?
            .map_err(AgentError::Tool)?;
            serde_json::to_value(preview).map_err(|e| AgentError::Json(e.to_string()))
        })
    }

    fn game_server_switch(&self, target: String) -> BoxFuture<'_, Result<Value, AgentError>> {
        let app = self.app.clone();
        Box::pin(async move {
            let res = crate::server_switch::switch(app, None, target)
                .await
                .map_err(AgentError::Tool)?;
            serde_json::to_value(res).map_err(|e| AgentError::Json(e.to_string()))
        })
    }

    fn default_docs_dirs(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let p = prefs::load_prefs();
        if let (Some(root), _) = discovery::resolve_runtime_root(&p) {
            if let Some(parent) = root.parent() {
                let docs = parent.join("docs");
                if docs.is_dir() {
                    out.push(docs);
                }
            }
            let dist_docs = root.join("docs");
            if dist_docs.is_dir() && !out.contains(&dist_docs) {
                out.push(dist_docs);
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            for ancestor in cwd.ancestors().take(6) {
                let docs = ancestor.join("docs");
                if docs.is_dir() {
                    if !out.contains(&docs) {
                        out.push(docs);
                    }
                    break;
                }
            }
        }
        out
    }
}

fn emit_notifications(app: &AppHandle, notes: Vec<AutomationNotification>) {
    for n in notes {
        let _ = app.emit("spindle://agent-event", n);
    }
}

pub fn start_background_scheduler(app: AppHandle) {
    let Ok(st) = global_state() else {
        return;
    };
    if st
        .scheduler_started
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }

    tauri::async_runtime::spawn(async move {
        // Short initial delay so UI finishes mounting before any due rule fires.
        tokio::time::sleep(Duration::from_secs(6)).await;
        let mut interval = tokio::time::interval(Duration::from_secs(30));
        loop {
            interval.tick().await;
            let Ok(st) = global_state() else {
                continue;
            };
            let (cfg, _) = load_agent_config(&st.data_dir);
            let host = LauncherAgentHost::new(app.clone());
            let notes = st.automations.tick(&host, &cfg, st.llm.as_ref()).await;
            emit_notifications(&app, notes);
        }
    });
}

pub fn notify_game_exited(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let Ok(st) = global_state() else {
            return;
        };
        let (cfg, _) = load_agent_config(&st.data_dir);
        let host = LauncherAgentHost::new(app.clone());
        let notes = st
            .automations
            .on_game_exited(&host, &cfg, st.llm.as_ref())
            .await;
        emit_notifications(&app, notes);
    });
}

pub fn get_config() -> Result<AgentConfigView, String> {
    let st = global_state()?;
    let (cfg, warn) = load_agent_config(&st.data_dir);
    Ok(cfg.to_view(warn))
}

pub fn save_config(input: AgentConfigSaveInput) -> Result<AgentConfigView, String> {
    let st = global_state()?;
    let (mut cfg, _) = load_agent_config(&st.data_dir);
    cfg.apply_save_input(input);
    save_agent_config(&st.data_dir, &cfg).map_err(|e| e.to_string())?;
    Ok(cfg.to_view(None))
}

pub async fn test_provider_connection(input: ProviderSaveInput) -> Result<ProviderTestResult, String> {
    let st = global_state()?;
    let (mut cfg, _) = load_agent_config(&st.data_dir);
    let existing = cfg.providers.iter().find(|p| p.id == input.id).cloned();
    let mut profile = existing.unwrap_or(spindle_agent::ProviderProfile {
        id: input.id.clone(),
        name: input.name.clone(),
        kind: input.kind,
        base_url: input.base_url.clone(),
        model: input.model.clone(),
        api_key: String::new(),
        temperature: input.temperature,
        max_tokens: input.max_tokens,
        enabled: true,
    });
    profile.name = input.name.trim().to_string();
    profile.kind = input.kind;
    profile.base_url = input.base_url.trim().trim_end_matches('/').to_string();
    profile.model = input.model.trim().to_string();
    if input.clear_api_key {
        profile.api_key.clear();
    } else if let Some(k) = input.api_key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        profile.api_key = k.to_string();
    }
    let _ = &mut cfg;
    spindle_agent::test_provider(st.llm.http(), &profile)
        .await
        .map_err(|e| e.to_string())
}

pub fn list_agent_sessions() -> Result<Vec<SessionSummary>, String> {
    let st = global_state()?;
    Ok(list_sessions(&st.data_dir))
}

pub fn get_agent_session(session_id: &str) -> Result<AgentSession, String> {
    let st = global_state()?;
    load_session(&st.data_dir, session_id).map_err(|e| e.to_string())
}

pub fn create_agent_session(
    title: Option<&str>,
    reasoning_effort: Option<ReasoningEffort>,
) -> Result<AgentSession, String> {
    let st = global_state()?;
    let mut session = AgentSession::new(title);
    if let Some(effort) = reasoning_effort {
        session.reasoning_effort = effort;
    }
    save_session(&st.data_dir, &session).map_err(|e| e.to_string())?;
    Ok(session)
}

pub fn rename_agent_session(session_id: &str, title: &str) -> Result<AgentSession, String> {
    let st = global_state()?;
    rename_session(&st.data_dir, session_id, title).map_err(|e| e.to_string())
}

pub fn set_agent_reasoning_effort(
    session_id: &str,
    effort: ReasoningEffort,
) -> Result<AgentSession, String> {
    let st = global_state()?;
    set_session_reasoning_effort(&st.data_dir, session_id, effort).map_err(|e| e.to_string())
}

pub fn remove_agent_session(session_id: &str) -> Result<bool, String> {
    let st = global_state()?;
    if let Ok(mut set) = st.remembered_mutating.lock() {
        set.remove(session_id);
    }
    delete_session(&st.data_dir, session_id).map_err(|e| e.to_string())
}

pub async fn send_message(
    app: AppHandle,
    session_id: String,
    run_id: String,
    message: String,
    provider_id: Option<String>,
    reasoning_effort: Option<ReasoningEffort>,
) -> Result<StoredMessage, String> {
    let st = global_state()?;
    let (mut cfg, _): (AgentConfig, _) = load_agent_config(&st.data_dir);
    let user_lang = config_io::normalize_language_setting(&prefs::load_prefs().language);
    if let Some(directive) = match user_lang.as_str() {
        "zh-TW" => Some("Unless the user writes in another language, reply in Traditional Chinese (繁體中文)."),
        "en-US" => Some("Unless the user writes in another language, reply in English."),
        "ja-JP" => Some("Unless the user writes in another language, reply in Japanese (日本語)."),
        "ko-KR" => Some("Unless the user writes in another language, reply in Korean (한국어)."),
        "fr-FR" => Some("Unless the user writes in another language, reply in French (Français)."),
        "de-DE" => Some("Unless the user writes in another language, reply in German (Deutsch)."),
        "es-ES" => Some("Unless the user writes in another language, reply in Spanish (Español)."),
        "ru-RU" => Some("Unless the user writes in another language, reply in Russian (Русский)."),
        _ => None,
    } {
        if !cfg.system_prompt.trim().is_empty() {
            cfg.system_prompt.push_str("\n\n");
        }
        cfg.system_prompt.push_str(directive);
    }
    let mut session = load_session(&st.data_dir, &session_id).unwrap_or_else(|_| {
        let mut s = AgentSession::new(None);
        s.id = session_id.clone();
        s
    });
    if let Some(effort) = reasoning_effort {
        session.reasoning_effort = effort;
    }

    let cancel = Arc::new(AtomicBool::new(false));
    if let Ok(mut runs) = st.active_runs.lock() {
        runs.insert(run_id.clone(), cancel.clone());
    }

    let host = LauncherAgentHost::new(app.clone());
    let run_id_for_ev = run_id.clone();
    let app_for_ev = app.clone();
    let result = AgentRuntime::run_chat_turn(
        &run_id,
        &mut session,
        &message,
        RunContext {
            data_dir: &st.data_dir,
            config: &cfg,
            provider_override: provider_id.as_deref(),
            http: st.llm.http(),
            llm: st.llm.as_ref(),
            host: &host,
            automations: st.automations.as_ref(),
            approvals: &st.approvals,
            remembered_mutating: &st.remembered_mutating,
            cancel,
        },
        move |ev| {
            let _ = app_for_ev.emit("spindle://agent-stream", ev);
        },
    )
    .await;

    if let Ok(mut runs) = st.active_runs.lock() {
        runs.remove(&run_id_for_ev);
    }

    match result {
        Ok(msg) => Ok(msg),
        Err(err) => {
            let _ = app.emit(
                "spindle://agent-stream",
                AgentStreamEvent {
                    run_id: run_id_for_ev,
                    session_id,
                    kind: if matches!(err, AgentError::Cancelled) {
                        "cancelled".to_string()
                    } else {
                        "error".to_string()
                    },
                    text: None,
                    tool_call_id: None,
                    tool_name: None,
                    tool_args: None,
                    tool_result: None,
                    tool_ok: None,
                    approval_id: None,
                    risk: None,
                    summary: None,
                    error: Some(err.to_string()),
                },
            );
            Err(err.to_string())
        }
    }
}

pub fn cancel_run(run_id: &str) -> Result<bool, String> {
    let st = global_state()?;
    let found = st
        .active_runs
        .lock()
        .ok()
        .and_then(|map| map.get(run_id).cloned());
    if let Some(flag) = found {
        flag.store(true, Ordering::Release);
        st.approvals.cancel_all();
        Ok(true)
    } else {
        Ok(false)
    }
}

pub fn respond_approval(
    approval_id: &str,
    approved: bool,
    remember_for_session: bool,
) -> Result<bool, String> {
    let st = global_state()?;
    Ok(st.approvals.resolve(
        approval_id,
        ApprovalDecision {
            approved,
            remember_for_session,
        },
    ))
}

pub fn list_automations() -> Result<Vec<AutomationRule>, String> {
    let st = global_state()?;
    Ok(st.automations.list_rules())
}

pub fn save_automation(rule: AutomationRule) -> Result<AutomationRule, String> {
    let st = global_state()?;
    st.automations.upsert_rule(rule).map_err(|e| e.to_string())
}

pub async fn run_automation_now(app: AppHandle, rule_id: &str) -> Result<AutomationLogEntry, String> {
    let st = global_state()?;
    let (cfg, _) = load_agent_config(&st.data_dir);
    let host = LauncherAgentHost::new(app.clone());
    let (entry, notif) = st
        .automations
        .run_rule_now(rule_id, &host, &cfg, st.llm.as_ref())
        .await
        .map_err(|e| e.to_string())?;
    if let Some(n) = notif {
        emit_notifications(&app, vec![n]);
    }
    Ok(entry)
}

pub fn get_automation_logs() -> Result<Vec<AutomationLogEntry>, String> {
    let st = global_state()?;
    Ok(st.automations.get_logs())
}
