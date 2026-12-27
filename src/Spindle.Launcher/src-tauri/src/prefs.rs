use crate::models::LauncherPrefs;
use std::fs;
use std::path::PathBuf;

pub fn prefs_path() -> Result<PathBuf, String> {
    let base = dirs::config_dir().ok_or_else(|| "无法定位系统配置目录".to_string())?;
    Ok(base.join("SpindleLauncher").join("prefs.json"))
}

pub fn load_prefs() -> LauncherPrefs {
    let Ok(path) = prefs_path() else {
        return LauncherPrefs::default();
    };
    let Ok(text) = fs::read_to_string(&path) else {
        return LauncherPrefs::default();
    };
    serde_json::from_str::<LauncherPrefs>(&text).unwrap_or_default()
}

pub fn save_prefs(prefs: &LauncherPrefs) -> Result<(), String> {
    let path = prefs_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
    }
    let json = serde_json::to_string_pretty(prefs).map_err(|e| format!("序列化偏好设置失败: {e}"))?;
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    fs::write(&tmp, format!("{json}\n")).map_err(|e| format!("写入偏好设置失败: {e}"))?;
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp, &path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("保存偏好设置失败: {e}")
    })?;
    Ok(())
}
