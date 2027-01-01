pub mod knowledge;

use crate::error::AgentError;
use crate::llm::ToolDefinition;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::pin::Pin;

pub type BoxFuture<'a, T> = Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// Risk tier governing whether user confirmation is required before running a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolRisk {
    /// Safe read-only query; runs automatically.
    ReadOnly,
    /// Writes config, triggers sync/sign-in, or edits automation rules; asks by default.
    Mutating,
    /// Launches game or touches privileged state; ALWAYS asks.
    Action,
}

impl ToolRisk {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ReadOnly => "read_only",
            Self::Mutating => "mutating",
            Self::Action => "action",
        }
    }
}

/// Host bridge implemented by `Spindle.Launcher` (or mock hosts in tests).
/// Keeps `Spindle.Agent` completely decoupled from Tauri and AGPL `Spindle.Runtime`.
pub trait AgentHost: Send + Sync {
    fn workspace_summary(&self) -> BoxFuture<'_, Result<Value, AgentError>>;
    fn read_diagnostics(&self, log_lines: usize) -> BoxFuture<'_, Result<Value, AgentError>>;
    fn list_mods_and_config(&self) -> BoxFuture<'_, Result<Value, AgentError>>;
    fn update_mod_config(
        &self,
        mod_id: String,
        updates: BTreeMap<String, String>,
    ) -> BoxFuture<'_, Result<Value, AgentError>>;
    fn update_loader_ui_config(
        &self,
        toggle: Option<String>,
        scale: Option<i32>,
        hide_uid: Option<bool>,
    ) -> BoxFuture<'_, Result<Value, AgentError>>;
    fn launch_game(&self, inject: bool) -> BoxFuture<'_, Result<Value, AgentError>>;

    fn mys_list_accounts(&self) -> BoxFuture<'_, Result<Value, AgentError>>;
    fn mys_get_realtime_status(
        &self,
        account_id: Option<String>,
    ) -> BoxFuture<'_, Result<Value, AgentError>>;
    fn mys_daily_sign_in(
        &self,
        account_id: Option<String>,
    ) -> BoxFuture<'_, Result<Value, AgentError>>;

    fn gacha_get_summary(&self, uid: Option<String>) -> BoxFuture<'_, Result<Value, AgentError>>;
    fn gacha_query_records(
        &self,
        uid: Option<String>,
        pool_type: Option<String>,
        rank_type: Option<String>,
        search: Option<String>,
        page: usize,
        page_size: usize,
    ) -> BoxFuture<'_, Result<Value, AgentError>>;
    fn gacha_sync_now(
        &self,
        source: String,
        account_id: Option<String>,
        full_refresh: bool,
    ) -> BoxFuture<'_, Result<Value, AgentError>>;

    fn game_server_state(&self) -> BoxFuture<'_, Result<Value, AgentError>> {
        Box::pin(async move { Err(AgentError::Tool("当前宿主不支持查询服务器状态".to_string())) })
    }
    fn game_server_preview(&self, _target: String) -> BoxFuture<'_, Result<Value, AgentError>> {
        Box::pin(async move { Err(AgentError::Tool("当前宿主不支持预览换服差量".to_string())) })
    }
    fn game_server_switch(&self, _target: String) -> BoxFuture<'_, Result<Value, AgentError>> {
        Box::pin(async move { Err(AgentError::Tool("当前宿主不支持切换服务器".to_string())) })
    }

    fn default_docs_dirs(&self) -> Vec<PathBuf> {
        Vec::new()
    }
}

pub fn tool_risk(name: &str) -> ToolRisk {
    match name {
        "update_mod_config"
        | "update_loader_ui_config"
        | "mys_daily_sign_in"
        | "gacha_sync_now"
        | "upsert_automation" => ToolRisk::Mutating,
        "launch_game" | "game_server_switch" => ToolRisk::Action,
        _ => ToolRisk::ReadOnly,
    }
}

pub fn summarize_tool_call(name: &str, args: &Value) -> String {
    match name {
        "workspace_summary" => "读取工作区状态".to_string(),
        "read_diagnostics" => {
            let lines = args
                .get("log_lines")
                .and_then(Value::as_u64)
                .unwrap_or(60)
                .clamp(10, 200);
            format!("读取日志（{lines} 行）")
        }
        "list_mods_and_config" => "读取 Mod 与配置".to_string(),
        "update_mod_config" => {
            let mod_id = args.get("mod_id").and_then(Value::as_str).unwrap_or("?");
            format!("修改 Mod「{mod_id}」配置")
        }
        "update_loader_ui_config" => "修改游戏内 Loader UI 配置".to_string(),
        "launch_game" => {
            let inject = args.get("inject").and_then(Value::as_bool).unwrap_or(true);
            if inject {
                "注入并启动原神".to_string()
            } else {
                "纯净启动原神".to_string()
            }
        }
        "mys_list_accounts" => "读取米游社账号".to_string(),
        "mys_get_realtime_status" => "查询树脂与委托".to_string(),
        "mys_daily_sign_in" => "执行米游社原神每日签到".to_string(),
        "gacha_get_summary" => "读取祈愿统计".to_string(),
        "gacha_query_records" => "检索祈愿记录".to_string(),
        "gacha_sync_now" => {
            let src = args.get("source").and_then(Value::as_str).unwrap_or("miyoushe");
            format!("同步祈愿记录（来源：{src}）")
        }
        "game_server_state" => "查询当前游戏服务器状态".to_string(),
        "game_server_preview" => {
            let target = args.get("target").and_then(Value::as_str).unwrap_or("?");
            format!("预览切换到服务器「{target}」的差量")
        }
        "game_server_switch" => {
            let target = args.get("target").and_then(Value::as_str).unwrap_or("?");
            format!("切换游戏客户端到服务器「{target}」")
        }
        "search_local_docs" => "检索本地文档".to_string(),
        "search_miyoushe_posts" => "检索米游社帖子".to_string(),
        "fetch_wiki_summary" => "检索观测枢百科".to_string(),
        "list_automations" => "读取自动化规则".to_string(),
        "upsert_automation" => {
            let nm = args.get("name").and_then(Value::as_str).unwrap_or("规则");
            format!("更新自动化规则「{nm}」")
        }
        other => format!("执行工具 {other}"),
    }
}

pub fn all_tool_definitions(allow_web_knowledge: bool) -> Vec<ToolDefinition> {
    let mut defs = vec![
        ToolDefinition {
            name: "workspace_summary".to_string(),
            description: "查询本机启动器状态：原神路径、Runtime 目录、映射版本、已加载 Mod 数、运行中 PID。".to_string(),
            parameters: json!({ "type": "object", "properties": {} }),
        },
        ToolDefinition {
            name: "read_diagnostics".to_string(),
            description: "读取最近 launch.result.json 及 spindle-loader.log 尾部日志用于诊断报错。".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "log_lines": { "type": "integer", "description": "读取日志尾部行数（默认 60，最大 200）" }
                }
            }),
        },
        ToolDefinition {
            name: "list_mods_and_config".to_string(),
            description: "列出所有随包/已发现 Mod 的 UI schema 字段、范围及当前配置值，以及 Loader UI 配置。".to_string(),
            parameters: json!({ "type": "object", "properties": {} }),
        },
        ToolDefinition {
            name: "update_mod_config".to_string(),
            description: "按 schema 校验后原子修改指定 Mod 配置并热重载。".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["mod_id", "updates"],
                "properties": {
                    "mod_id": { "type": "string", "description": "Mod ID，例如 spindle.sample.fps_unlock" },
                    "updates": {
                        "type": "object",
                        "description": "键值对更新，值统一为字符串，例如 {\"target\": \"165\", \"fov\": \"60\"}",
                        "additionalProperties": { "type": "string" }
                    }
                }
            }),
        },
        ToolDefinition {
            name: "update_loader_ui_config".to_string(),
            description: "修改游戏内 Loader UI 配置（呼出键 toggle、缩放 scale 65-100、隐藏 UID hide_uid）。".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "toggle": { "type": "string", "description": "快捷键名称，例如 PAUSE / F8" },
                    "scale": { "type": "integer", "description": "缩放百分比 65-100" },
                    "hide_uid": { "type": "boolean", "description": "是否隐藏游戏内右下角 UID" }
                }
            }),
        },
        ToolDefinition {
            name: "launch_game".to_string(),
            description: "启动原神（可选是否注入 Spindle Runtime），必须经过用户明确审批。".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "inject": { "type": "boolean", "description": "true 为注入启动，false 为纯净启动" }
                }
            }),
        },
        ToolDefinition {
            name: "mys_list_accounts".to_string(),
            description: "列出已保存的米游社账号别名、角色摘要与脱敏 UID（不含任何密钥）。".to_string(),
            parameters: json!({ "type": "object", "properties": {} }),
        },
        ToolDefinition {
            name: "mys_get_realtime_status".to_string(),
            description: "实时查询指定（或当前激活）米游社账号的原粹树脂、委托、探索派遣、洞天宝钱和今日签到状态。".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "account_id": { "type": "string", "description": "可选，不传则查询当前激活账号" }
                }
            }),
        },
        ToolDefinition {
            name: "mys_daily_sign_in".to_string(),
            description: "执行指定（或当前激活）米游社账号的原神社区每日签到。".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "account_id": { "type": "string", "description": "可选，不传则签到当前激活账号" }
                }
            }),
        },
        ToolDefinition {
            name: "gacha_get_summary".to_string(),
            description: "读取本地祈愿记录各卡池统计：总抽数、折合原石、垫抽、50/50 不歪率、均金、均 UP 及最近五星列表。".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "uid": { "type": "string", "description": "可选，不传则读取当前激活 UID" }
                }
            }),
        },
        ToolDefinition {
            name: "gacha_query_records".to_string(),
            description: "按卡池、星级和名称关键词分页检索本地祈愿明细记录。".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "uid": { "type": "string" },
                    "pool_type": { "type": "string", "description": "301/302/200/500/100/all" },
                    "rank_type": { "type": "string", "description": "5/4/3/all" },
                    "search": { "type": "string", "description": "角色或武器名称关键词" },
                    "page": { "type": "integer" },
                    "page_size": { "type": "integer" }
                }
            }),
        },
        ToolDefinition {
            name: "gacha_sync_now".to_string(),
            description: "同步近 6 个月祈愿记录到本地归档（优先 miyoushe 直连，或 cache 从游戏缓存读取）。".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "source": { "type": "string", "description": "miyoushe 或 cache" },
                    "account_id": { "type": "string" },
                    "full_refresh": { "type": "boolean" }
                }
            }),
        },
        ToolDefinition {
            name: "game_server_state".to_string(),
            description: "查询当前原神客户端所属服务器（cn 国服官服 / bili B 服 / os 国际服）、版本号、渠道信息、已安装语音及是否有未完成切换。".to_string(),
            parameters: json!({ "type": "object", "properties": {} }),
        },
        ToolDefinition {
            name: "game_server_preview".to_string(),
            description: "预览将当前客户端切换到目标服务器（cn / bili / os）的文件差异、预计下载大小与渠道包操作。".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["target"],
                "properties": {
                    "target": { "type": "string", "description": "目标服务器：cn（国服官服）/ bili（B 服）/ os（国际服）" }
                }
            }),
        },
        ToolDefinition {
            name: "game_server_switch".to_string(),
            description: "执行事务性换服（cn / bili / os），修改客户端分支与渠道文件，必须经过用户明确审批且游戏处于关闭状态。".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["target"],
                "properties": {
                    "target": { "type": "string", "description": "目标服务器：cn（国服官服）/ bili（B 服）/ os（国际服）" }
                }
            }),
        },
        ToolDefinition {
            name: "search_local_docs".to_string(),
            description: "在项目公开 docs/ 与用户配置的本地攻略目录中检索 Markdown/TXT 文档片段。".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["query"],
                "properties": {
                    "query": { "type": "string", "description": "检索关键词" },
                    "limit": { "type": "integer", "description": "最多返回条数（默认 5）" }
                }
            }),
        },
        ToolDefinition {
            name: "list_automations".to_string(),
            description: "查看所有定时与事件驱动自动化规则及其开关、触发参数和上次运行状态。".to_string(),
            parameters: json!({ "type": "object", "properties": {} }),
        },
        ToolDefinition {
            name: "upsert_automation".to_string(),
            description: "启用/停用或修改某条自动化规则（每日签到、树脂阈值提醒、退游同步抽卡、定时 AI 简报）。".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string", "description": "规则 ID，例如 daily_mys_signin / resin_threshold_alert / post_game_exit_gacha_sync / scheduled_agent_brief" },
                    "name": { "type": "string" },
                    "enabled": { "type": "boolean" },
                    "schedule_hhmm": { "type": "string", "description": "每日触发时间 HH:MM（24 小时制）" },
                    "interval_mins": { "type": "integer", "description": "轮询间隔分钟数" },
                    "resin_threshold": { "type": "integer", "description": "树脂提醒阈值（40-200）" },
                    "cooldown_mins": { "type": "integer", "description": "提醒冷却分钟数" },
                    "prompt": { "type": "string", "description": "定时简报提示词" }
                }
            }),
        },
    ];

    if allow_web_knowledge {
        defs.push(ToolDefinition {
            name: "search_miyoushe_posts".to_string(),
            description: "搜索米游社原神公开攻略、活动和公告帖子。".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["query"],
                "properties": {
                    "query": { "type": "string", "description": "攻略/角色/活动关键词" },
                    "limit": { "type": "integer", "description": "返回条数（默认 5）" }
                }
            }),
        });
        defs.push(ToolDefinition {
            name: "fetch_wiki_summary".to_string(),
            description: "检索米游社观测枢原神官方百科词条摘要（角色/武器/圣遗物等）。".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["query"],
                "properties": {
                    "query": { "type": "string", "description": "词条名称" },
                    "limit": { "type": "integer", "description": "返回条数（默认 5）" }
                }
            }),
        });
    }

    defs
}
