use crate::config::{config_identity_matches, read_config_identity};
use crate::detect::inspect_server;
use crate::manifest;
use crate::model::{default_progress, now_ms, ServerProgress, SwitchOptions, SwitchPreview};
use crate::net::{
    fetch_branch, fetch_build, fetch_channel_sdk, fetch_deprecated_files, BranchInfo, HttpClient,
    SdkPackage,
};
use crate::plan::{build_branch_plan, BranchPlan, LoadedCategory};
use crate::scheme::{installed_categories, ServerScheme};
use crate::sdk::{inspect_local_sdk, read_local_sdk_manifest, SdkInstallState, SdkManifestEntry};
use crate::transaction;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) struct PreparedSwitch {
    pub source_scheme: ServerScheme,
    pub target_tag: String,
    pub branch_converted: bool,
    pub branch_plan: Option<BranchPlan>,
    pub sdk_package: Option<SdkPackage>,
    pub sdk_action: String,
    pub old_sdk_manifest: Option<Vec<SdkManifestEntry>>,
    pub deprecated: Vec<String>,
    pub config_needs_write: bool,
    pub preview: SwitchPreview,
}

fn emit(progress: &dyn Fn(ServerProgress), mut event: ServerProgress) {
    event.timestamp_ms = now_ms();
    if event.percent <= 0.0 && event.total_units > 0 && event.completed_units > 0 {
        event.percent =
            (event.completed_units as f64 / event.total_units as f64 * 100.0).min(100.0);
    }
    progress(event);
}

fn legacy_sdk_file_exists(game_dir: &Path) -> bool {
    if game_dir.join("sdk_pkg_version").is_file() {
        return true;
    }
    for data_dir in ["YuanShen_Data", "GenshinImpact_Data"] {
        for rel in [
            "Plugins/PCGameSDK.dll",
            "Plugins/EOSSDK-Win64-Shipping.dll",
            "Plugins/PluginEOSSDK.dll",
        ] {
            if game_dir.join(data_dir).join(rel).is_file() {
                return true;
            }
        }
    }
    game_dir
        .join("YuanShen_Data")
        .join("Plugins")
        .join("BLPlatform64")
        .is_dir()
        || game_dir
            .join("GenshinImpact_Data")
            .join("Plugins")
            .join("BLPlatform64")
            .is_dir()
}

fn choose_categories(build: &crate::net::BuildInfo, desired: &[String]) -> Vec<String> {
    let available: Vec<&str> = build
        .manifests
        .iter()
        .map(|m| m.matching_field.as_str())
        .collect();
    desired
        .iter()
        .filter(|c| available.iter().any(|a| a == c))
        .cloned()
        .collect()
}

fn load_categories(
    client: &HttpClient,
    build: &crate::net::BuildInfo,
    fields: &[String],
    cache_dir: &Path,
    cancel: &AtomicBool,
    progress: &dyn Fn(ServerProgress),
    label: &str,
) -> Result<(Vec<LoadedCategory>, u64, Vec<String>), String> {
    let mut loaded = Vec::new();
    let mut metadata_bytes = 0u64;
    let mut warnings = Vec::new();
    for (idx, field) in fields.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消操作".to_string());
        }
        let Some(entry) = build.manifests.iter().find(|m| m.matching_field == *field) else {
            warnings.push(format!("{label} 缺少资源分类 {field}，已跳过"));
            continue;
        };
        metadata_bytes += entry.manifest_compressed_size;
        let mut evt =
            default_progress("fetching_manifest", format!("正在获取{label}清单：{field}"));
        evt.current_item = field.clone();
        evt.completed_units = idx;
        evt.total_units = fields.len();
        evt.percent = (idx as f64 / fields.len().max(1) as f64) * 100.0;
        emit(progress, evt);
        let files = manifest::load_manifest(client, entry, cache_dir, Some(cancel))?;
        loaded.push(LoadedCategory {
            field: field.clone(),
            entry: entry.clone(),
            files,
        });
    }
    Ok((loaded, metadata_bytes, warnings))
}

fn schema_tag_mismatch(source: &BranchInfo, target: &BranchInfo) -> bool {
    !source.tag.trim().eq_ignore_ascii_case(target.tag.trim())
}

pub(crate) fn prepare_switch(
    game_dir: &Path,
    target: ServerScheme,
    opts: &SwitchOptions,
    cancel: &AtomicBool,
    progress: &dyn Fn(ServerProgress),
) -> Result<PreparedSwitch, String> {
    let game_dir = game_dir.to_path_buf();
    emit(
        progress,
        default_progress("fetching_metadata", "正在检查当前客户端…"),
    );
    transaction::recover_pending(&game_dir)?;
    let state = inspect_server(&game_dir);
    if !state.detected {
        let detail = state
            .blockers
            .first()
            .cloned()
            .unwrap_or_else(|| "未检测到原神客户端".to_string());
        return Err(detail);
    }
    let source_scheme = ServerScheme::parse(&state.current).unwrap_or(ServerScheme::CnOfficial);
    let source_base = source_scheme.content_branch();
    let target_base = target.content_branch();
    let need_branch = source_base != target_base;
    let cache_dir = opts.resolved_cache_dir()?;
    std::fs::create_dir_all(&cache_dir).map_err(|e| format!("创建缓存目录失败：{e}"))?;

    let client = HttpClient::new()?;
    let mut warnings: Vec<String> = state.warnings.clone();
    let mut blockers: Vec<String> = Vec::new();
    for b in &state.blockers {
        // Data-dir mismatch is handled by branch conversion; retain other blockers.
        if b.contains("同时存在 YuanShen_Data") {
            blockers.push(b.clone());
        } else if b.contains("未找到") || b.contains("游戏目录不存在") {
            blockers.push(b.clone());
        }
    }

    emit(
        progress,
        default_progress("fetching_metadata", "正在获取官方分支信息…"),
    );
    let source_branch = fetch_branch(&client, source_scheme)?;
    let target_branch = fetch_branch(&client, target)?;
    let tags_match = !schema_tag_mismatch(&source_branch, &target_branch);
    if !tags_match {
        blockers.push(format!(
            "国服分支版本 {} 与目标分支版本 {} 不一致，请先用官方启动器更新到同一版本",
            source_branch.tag, target_branch.tag
        ));
    }

    let identity = read_config_identity(&game_dir).unwrap_or(crate::config::ConfigIdentity {
        channel: None,
        sub_channel: None,
        cps: None,
        game_version: None,
        plugin_sdk_version: None,
        exists: false,
    });
    let local_version = identity
        .game_version
        .clone()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| {
            std::fs::read_to_string(game_dir.join("gid_ver"))
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        });
    if need_branch {
        if let Some(local) = &local_version {
            if !local.trim().eq_ignore_ascii_case(source_branch.tag.trim()) {
                blockers.push(format!(
                    "本地客户端版本 {local} 与官方分支版本 {} 不一致，请先用官方启动器更新或校验",
                    source_branch.tag
                ));
            }
        } else {
            warnings.push("未读取到本地版本号，将按官方最新版本清单进行差量分析".to_string());
        }
        if !game_dir.join(source_scheme.data_dir()).is_dir() {
            blockers.push(format!(
                "缺少源数据目录 {}，请先用官方启动器校验客户端",
                source_scheme.data_dir()
            ));
        }
        if game_dir.join(target.data_dir()).exists() {
            blockers.push(format!(
                "目标数据目录 {} 已存在，无法安全执行目录切换",
                target.data_dir()
            ));
        }
    }

    let mut branch_plan: Option<BranchPlan> = None;
    let mut metadata_download_bytes = 0u64;
    if need_branch && tags_match {
        emit(
            progress,
            default_progress("fetching_metadata", "正在获取资源构建信息…"),
        );
        let source_build = fetch_build(&client, &source_branch)?;
        let target_build = fetch_build(&client, &target_branch)?;
        let categories = installed_categories(&game_dir);
        let source_fields = choose_categories(&source_build, &categories);
        let target_fields = choose_categories(&target_build, &categories);
        if source_fields != target_fields {
            blockers.push(format!(
                "源分支与目标分支的可用资源分类不一致（源：{}，目标：{}），已停止差量计划",
                source_fields.join(","),
                target_fields.join(",")
            ));
        } else if source_fields.iter().any(|c| c == "game")
            && target_fields.iter().any(|c| c == "game")
        {
            let source_fields_set: Vec<String> = source_fields.clone();
            emit(
                progress,
                default_progress("fetching_manifest", "正在加载源分支资源清单…"),
            );
            let (source_categories, source_meta, mut w1) = load_categories(
                &client,
                &source_build,
                &source_fields_set,
                &cache_dir,
                cancel,
                progress,
                "源分支",
            )?;
            emit(
                progress,
                default_progress("fetching_manifest", "正在加载目标分支资源清单…"),
            );
            let (target_categories, target_meta, mut w2) = load_categories(
                &client,
                &target_build,
                &target_fields,
                &cache_dir,
                cancel,
                progress,
                "目标分支",
            )?;
            metadata_download_bytes = source_meta + target_meta;
            warnings.append(&mut w1);
            warnings.append(&mut w2);
            emit(
                progress,
                default_progress("planning", "正在比较清单并计算差量…"),
            );
            let plan = build_branch_plan(
                source_base,
                target_base,
                &source_categories,
                &target_categories,
                metadata_download_bytes,
            )?;
            warnings.extend(plan_extra_warnings(&plan));
            branch_plan = Some(plan);
        } else {
            blockers.push("官方分支清单缺少 game 资源分类，无法计算差量".to_string());
        }
    }

    // SDK handling metadata.
    let old_sdk_state: SdkInstallState = inspect_local_sdk(&game_dir);
    let old_sdk_manifest = match read_local_sdk_manifest(&game_dir) {
        Ok(m) => m,
        Err(e) => {
            warnings.push(format!(
                "现有 sdk_pkg_version 无法解析，将在切换时清理：{e}"
            ));
            None
        }
    };
    let has_sdk_leftover = old_sdk_state.manifest_exists || legacy_sdk_file_exists(&game_dir);
    let sdk_package = if target.extra_sdk() {
        emit(
            progress,
            default_progress("fetching_metadata", "正在获取 B 服官方渠道包信息…"),
        );
        let pkg = fetch_channel_sdk(&client, target)?
            .ok_or_else(|| "官方接口未返回 B 服渠道包".to_string())?;
        Some(pkg)
    } else {
        None
    };
    let (sdk_action, sdk_download_bytes, sdk_version) = if target.extra_sdk() {
        let pkg = sdk_package.as_ref().unwrap();
        let already = source_scheme == target && old_sdk_state.valid;
        if already {
            ("keep".to_string(), 0u64, Some(pkg.version.clone()))
        } else {
            ("install".to_string(), pkg.size, Some(pkg.version.clone()))
        }
    } else if has_sdk_leftover {
        ("remove".to_string(), 0u64, None)
    } else {
        ("none".to_string(), 0u64, None)
    };
    if let Some(pkg) = &sdk_package {
        if pkg.decompressed_size > 0 && pkg.decompressed_size < pkg.size {
            warnings.push(
                "官方渠道包解压大小字段偏小，将按实际 ZIP 内容校验并预留 512 MiB".to_string(),
            );
        }
    }

    let deprecated = match fetch_deprecated_files(&client, target) {
        Ok(list) => list,
        Err(e) => {
            warnings.push(format!("获取弃用文件清单失败（将跳过清理）：{e}"));
            Vec::new()
        }
    };

    let config_matches = config_identity_matches(&identity, target);
    let sdk_version_matches = if target.extra_sdk() {
        let expected = sdk_package.as_ref().map(|p| p.version.trim()).unwrap_or("");
        !expected.is_empty()
            && identity
                .plugin_sdk_version
                .as_deref()
                .is_some_and(|v| v.trim() == expected)
    } else {
        identity.plugin_sdk_version.is_none()
    };
    let config_needs_write = !config_matches || !sdk_version_matches;
    // Same branch without conversion still requires exe/data presence checks.
    if target != source_scheme && source_base == target_base {
        // nothing else
    }

    let (
        unchanged_files,
        changed_files,
        added_files,
        removed_files,
        total_target_files,
        download_chunks,
        download_bytes,
        reused_chunks,
        reused_bytes,
        stage_bytes,
        top_changes,
    ) = if let Some(plan) = &branch_plan {
        let changed = plan.files.iter().filter(|f| f.kind == "changed").count();
        let added = plan.files.iter().filter(|f| f.kind == "added").count();
        (
            plan.unchanged_files,
            changed,
            added,
            plan.removed.len(),
            plan.total_target_files,
            plan.download_chunks,
            plan.download_bytes,
            plan.reused_chunks,
            plan.reused_bytes,
            plan.stage_bytes,
            plan.preview_changes.clone(),
        )
    } else {
        (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, Vec::new())
    };

    let up_to_date = source_scheme == target
        && !need_branch
        && !config_needs_write
        && matches!(sdk_action.as_str(), "keep" | "none")
        && blockers.is_empty();

    let preview = SwitchPreview {
        game_dir: state.game_dir.clone(),
        from: source_scheme.id().to_string(),
        to: target.id().to_string(),
        source_tag: source_branch.tag.clone(),
        target_tag: target_branch.tag.clone(),
        up_to_date,
        need_branch_conversion: need_branch,
        total_target_files,
        unchanged_files,
        changed_files,
        added_files,
        removed_files,
        download_chunks,
        download_bytes,
        reused_chunks,
        reused_bytes,
        stage_bytes,
        metadata_download_bytes,
        sdk_action: sdk_action.clone(),
        sdk_version,
        sdk_download_bytes,
        total_download_bytes: download_bytes.saturating_add(sdk_download_bytes),
        warnings,
        blockers,
        top_changes,
    };

    Ok(PreparedSwitch {
        source_scheme,
        target_tag: target_branch.tag,
        branch_converted: need_branch,
        branch_plan,
        sdk_package,
        sdk_action,
        old_sdk_manifest,
        deprecated,
        config_needs_write,
        preview,
    })
}

fn plan_extra_warnings(plan: &BranchPlan) -> Vec<String> {
    let mut out = Vec::new();
    if plan.download_bytes > 0 {
        out.push(format!(
            "将下载约 {:.1} MiB 资源分块，另需约 {:.1} MiB 暂存空间",
            plan.download_bytes as f64 / (1024.0 * 1024.0),
            plan.stage_bytes as f64 / (1024.0 * 1024.0)
        ));
    }
    if plan.reused_chunks > 0 {
        out.push(format!(
            "复用 {} 个本地分块（约 {:.1} MiB），无需重复下载",
            plan.reused_chunks,
            plan.reused_bytes as f64 / (1024.0 * 1024.0)
        ));
    }
    out
}

pub fn preview_switch(
    game_dir: &Path,
    target: ServerScheme,
    opts: &SwitchOptions,
) -> Result<SwitchPreview, String> {
    let cancel = AtomicBool::new(false);
    let prepared = prepare_switch(game_dir, target, opts, &cancel, &|_| {})?;
    Ok(prepared.preview)
}
