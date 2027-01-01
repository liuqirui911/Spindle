use crate::config::read_config_identity;
use crate::model::{scheme_info_list, ServerState};
use crate::scheme::{
    installed_categories, language_categories, ServerScheme, DATA_DIR_CN, DATA_DIR_OS, GAME_EXE_CN,
    GAME_EXE_OS,
};
use crate::sdk::inspect_local_sdk;
use crate::transaction::has_pending_recovery;
use std::fs;
use std::path::Path;

fn read_gid_ver(game_dir: &Path) -> Option<String> {
    fs::read_to_string(game_dir.join("gid_ver"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn inspect_server(game_dir: &Path) -> ServerState {
    let game_dir_text = game_dir.to_string_lossy().to_string();
    let mut blockers = Vec::new();
    let mut warnings = Vec::new();
    let dir_exists = game_dir.is_dir();
    if !dir_exists {
        blockers.push("游戏目录不存在".to_string());
    }
    let has_cn_exe = game_dir.join(GAME_EXE_CN).is_file();
    let has_os_exe = game_dir.join(GAME_EXE_OS).is_file();
    let has_cn_data = game_dir.join(DATA_DIR_CN).is_dir();
    let has_os_data = game_dir.join(DATA_DIR_OS).is_dir();

    if dir_exists && !has_cn_exe && !has_os_exe {
        blockers.push(format!("未找到 {GAME_EXE_CN} 或 {GAME_EXE_OS}"));
    }
    if has_cn_data && has_os_data {
        blockers.push("同时存在 YuanShen_Data 与 GenshinImpact_Data，请先清理重复目录".to_string());
    }
    if has_cn_exe && has_os_exe {
        warnings.push(
            "同时存在 YuanShen.exe 与 GenshinImpact.exe，将按数据目录判断当前分支".to_string(),
        );
    }

    let identity = match read_config_identity(game_dir) {
        Ok(id) => id,
        Err(e) => {
            warnings.push(format!("读取 config.ini 失败：{e}"));
            crate::config::ConfigIdentity {
                channel: None,
                sub_channel: None,
                cps: None,
                game_version: None,
                plugin_sdk_version: None,
                exists: game_dir.join("config.ini").is_file(),
            }
        }
    };
    if !identity.exists && dir_exists {
        warnings.push("config.ini 不存在，切换时会按目标服务器生成".to_string());
    }

    let is_os = if has_os_data && !has_cn_data {
        true
    } else if has_cn_data && !has_os_data {
        false
    } else if has_os_exe && !has_cn_exe {
        true
    } else if has_cn_exe && !has_os_exe {
        false
    } else if let Some(channel) = identity.channel {
        if channel == 14 {
            false
        } else {
            has_os_data || has_os_exe
        }
    } else {
        has_os_data || has_os_exe
    };

    let scheme = if is_os {
        ServerScheme::Global
    } else if identity.channel == Some(14)
        || identity
            .cps
            .as_deref()
            .is_some_and(|c| c.eq_ignore_ascii_case("bilibili"))
    {
        ServerScheme::Bili
    } else {
        ServerScheme::CnOfficial
    };

    let base_exe = game_dir.join(scheme.exe_name());
    let game_exe = if base_exe.is_file() {
        Some(base_exe)
    } else {
        [GAME_EXE_CN, GAME_EXE_OS]
            .into_iter()
            .map(|n| game_dir.join(n))
            .find(|p| p.is_file())
    }
    .map(|p| p.to_string_lossy().to_string());

    let sdk_state = inspect_local_sdk(game_dir);
    let sdk_installed = sdk_state.manifest_exists
        && (sdk_state.valid || sdk_state.has_pc_sdk || sdk_state.entries > 0);
    if let Some(err) = &sdk_state.error {
        warnings.push(format!("sdk_pkg_version 检查失败：{err}"));
    }
    if dir_exists && scheme == ServerScheme::Bili && !sdk_state.valid {
        warnings.push("B 服渠道组件尚未安装或文件不完整".to_string());
    }
    if dir_exists && scheme != ServerScheme::Bili && sdk_installed {
        warnings.push("检测到残留的 B 服渠道组件，切换时可清理".to_string());
    }
    if dir_exists && !scheme.is_oversea() && !has_cn_data && has_cn_exe {
        warnings.push("YuanShen_Data 目录不存在，请先用官方启动器校验客户端".to_string());
    }
    if dir_exists && scheme.is_oversea() && !has_os_data && has_os_exe {
        warnings.push("GenshinImpact_Data 目录不存在，请先用官方启动器校验客户端".to_string());
    }

    let languages = installed_categories(game_dir)
        .into_iter()
        .filter(|c| c != "game")
        .collect::<Vec<_>>();
    let known_languages: Vec<&str> = language_categories().iter().map(|(c, _)| *c).collect();
    let _ = known_languages;

    let game_version = identity
        .game_version
        .clone()
        .or_else(|| read_gid_ver(game_dir))
        .filter(|s| !s.trim().is_empty());
    let pending_recovery = has_pending_recovery(game_dir);

    ServerState {
        game_dir: game_dir_text,
        detected: dir_exists && (has_cn_exe || has_os_exe || has_cn_data || has_os_data),
        current: if dir_exists {
            scheme.id().to_string()
        } else {
            String::new()
        },
        current_label: if dir_exists {
            scheme.label().to_string()
        } else {
            "未检测到".to_string()
        },
        game_exe,
        game_version,
        channel: identity.channel,
        sub_channel: identity.sub_channel,
        cps: identity.cps,
        config_exists: identity.exists,
        sdk_installed,
        sdk_entries: sdk_state.entries,
        installed_languages: languages,
        pending_recovery,
        blockers,
        warnings,
        schemes: scheme_info_list(),
    }
}

/// Detect only the current scheme from config / executable / data directory.
pub fn detect_scheme(game_dir: &Path) -> ServerScheme {
    let state = inspect_server(game_dir);
    ServerScheme::parse(&state.current).unwrap_or(ServerScheme::CnOfficial)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_cn_bili_and_os() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join(GAME_EXE_CN), b"exe").unwrap();
        fs::create_dir_all(root.join(DATA_DIR_CN)).unwrap();
        let state = inspect_server(root);
        assert_eq!(state.current, "cn");
        assert!(state.config_exists == false);

        fs::write(
            root.join("config.ini"),
            "[General]\nchannel=14\nsub_channel=0\ncps=bilibili\n",
        )
        .unwrap();
        assert_eq!(inspect_server(root).current, "bili");

        fs::remove_file(root.join(GAME_EXE_CN)).unwrap();
        fs::remove_dir_all(root.join(DATA_DIR_CN)).unwrap();
        fs::write(root.join(GAME_EXE_OS), b"exe").unwrap();
        fs::create_dir_all(root.join(DATA_DIR_OS)).unwrap();
        fs::write(
            root.join("config.ini"),
            "[General]\nchannel=1\nsub_channel=0\ncps=mihoyo\n",
        )
        .unwrap();
        assert_eq!(inspect_server(root).current, "os");
    }

    #[test]
    fn reports_missing_directory() {
        let state = inspect_server(Path::new("Z:/definitely/missing/path"));
        assert!(!state.detected);
        assert!(!state.blockers.is_empty());
    }
}
