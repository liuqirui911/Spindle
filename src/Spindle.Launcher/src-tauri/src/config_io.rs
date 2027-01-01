use crate::models::{LoaderUiConfig, ModRecord, ModUiSchema};
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawModManifest {
    #[allow(dead_code)]
    schema_version: u32,
    id: String,
    version: String,
    entry: String,
    #[serde(default)]
    dependencies: BTreeMap<String, String>,
}

pub fn parse_kv_file(path: &Path) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(text) = fs::read_to_string(path) else {
        return map;
    };
    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            if !key.is_empty() {
                map.insert(key.to_string(), v.trim().to_string());
            }
        }
    }
    map
}

pub fn write_kv_file_atomic(path: &Path, updates: &BTreeMap<String, String>) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
    }

    let existing = fs::read_to_string(path).unwrap_or_default();
    let line_ending = if existing.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };

    let mut lower_lookup: BTreeMap<String, (&str, &str)> = BTreeMap::new();
    for (k, v) in updates {
        lower_lookup.insert(k.to_ascii_lowercase(), (k.as_str(), v.as_str()));
    }
    let mut written_keys: HashSet<String> = HashSet::new();
    let mut out_lines: Vec<String> = Vec::new();

    if !existing.is_empty() {
        for raw_line in existing.lines() {
            let trimmed_start = raw_line.trim_start();
            if trimmed_start.is_empty()
                || trimmed_start.starts_with('#')
                || trimmed_start.starts_with(';')
            {
                out_lines.push(raw_line.to_string());
                continue;
            }
            if let Some((lhs, _)) = raw_line.split_once('=') {
                let key_trim = lhs.trim();
                let key_lower = key_trim.to_ascii_lowercase();
                if let Some(&(orig_key, new_val)) = lower_lookup.get(&key_lower) {
                    if written_keys.insert(key_lower) {
                        out_lines.push(format!("{orig_key}={new_val}"));
                    }
                    continue;
                }
            }
            out_lines.push(raw_line.to_string());
        }
    }

    for (k, v) in updates {
        let key_lower = k.to_ascii_lowercase();
        if written_keys.insert(key_lower) {
            out_lines.push(format!("{k}={v}"));
        }
    }

    let content = format!("{}{}", out_lines.join(line_ending), line_ending);
    let tmp = path.with_extension(format!("txt.tmp.{}", std::process::id()));
    fs::write(&tmp, content.as_bytes()).map_err(|e| format!("写入临时配置失败: {e}"))?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("替换配置文件失败: {e}")
    })?;
    Ok(())
}

fn json_default_to_string(field_type: &str, value: &serde_json::Value) -> String {
    match field_type {
        "bool" => {
            if value.as_bool().unwrap_or(false) {
                "1".to_string()
            } else {
                "0".to_string()
            }
        }
        "int" => value
            .as_i64()
            .map(|n| n.to_string())
            .or_else(|| value.as_f64().map(|n| (n.round() as i64).to_string()))
            .unwrap_or_else(|| "0".to_string()),
        "float" => value
            .as_f64()
            .map(|n| format!("{n}"))
            .unwrap_or_else(|| "0".to_string()),
        _ => match value {
            serde_json::Value::String(s) => s.clone(),
            _ => value.to_string(),
        },
    }
}

fn find_value_ci(map: &BTreeMap<String, String>, key: &str) -> Option<String> {
    let target = key.to_ascii_lowercase();
    map.iter()
        .find(|(k, _)| k.to_ascii_lowercase() == target)
        .map(|(_, v)| v.clone())
}

fn maybe_migrate_legacy_config_file(target: &Path, legacy: &Path) {
    if target.is_file() || !legacy.is_file() {
        return;
    }
    if let Some(parent) = target.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::copy(legacy, target);
}

pub fn scan_mods(runtime_root: &Path, config_root: &Path) -> Vec<ModRecord> {
    let mods_dir = runtime_root.join("mods");
    let Ok(entries) = fs::read_dir(&mods_dir) else {
        return Vec::new();
    };
    let mut records = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let manifest_path = path.join("spindle.mod.json");
        let Ok(manifest_text) = fs::read_to_string(&manifest_path) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<RawModManifest>(&manifest_text) else {
            continue;
        };
        let dir_name = entry.file_name().to_string_lossy().to_string();
        let dll_path = path.join(&manifest.entry);
        let dll_meta = fs::metadata(&dll_path).ok();
        let dll_exists = dll_meta.as_ref().map(|m| m.is_file()).unwrap_or(false);
        let dll_size_bytes = dll_meta.map(|m| m.len()).unwrap_or(0);

        let ui_path = path.join("spindle.ui.json");
        let ui_schema = fs::read_to_string(&ui_path)
            .ok()
            .and_then(|t| serde_json::from_str::<ModUiSchema>(&t).ok());

        let (config_path, config_exists, config_values) = if let Some(ref schema) = ui_schema {
            let cfg = config_root
                .join("mods")
                .join(&manifest.id)
                .join(&schema.config_file);
            let legacy_cfg = runtime_root
                .join("config")
                .join("mods")
                .join(&manifest.id)
                .join(&schema.config_file);
            maybe_migrate_legacy_config_file(&cfg, &legacy_cfg);
            let exists = cfg.is_file();
            let raw_kv = if exists {
                parse_kv_file(&cfg)
            } else {
                BTreeMap::new()
            };
            let mut merged = BTreeMap::new();
            for field in &schema.fields {
                let value = find_value_ci(&raw_kv, &field.key)
                    .unwrap_or_else(|| json_default_to_string(&field.field_type, &field.default));
                merged.insert(field.key.clone(), value);
                if field.field_type == "key" && field.hold_mode.unwrap_or(false) {
                    let mode_key = format!("{}_mode", field.key);
                    let mode_val = find_value_ci(&raw_kv, &mode_key)
                        .map(|m| {
                            if m.eq_ignore_ascii_case("HOLD") {
                                "HOLD".to_string()
                            } else {
                                "TOGGLE".to_string()
                            }
                        })
                        .unwrap_or_else(|| "TOGGLE".to_string());
                    merged.insert(mode_key, mode_val);
                }
            }
            (Some(cfg.to_string_lossy().to_string()), exists, merged)
        } else {
            (None, false, BTreeMap::new())
        };

        records.push(ModRecord {
            dir_name,
            id: manifest.id,
            version: manifest.version,
            entry: manifest.entry,
            mod_dir: path.to_string_lossy().to_string(),
            dll_path: dll_path.to_string_lossy().to_string(),
            dll_exists,
            dll_size_bytes,
            dependencies: manifest.dependencies,
            ui_schema,
            config_path,
            config_exists,
            config_values,
        });
    }

    records.sort_by(|a, b| {
        let oa = a.ui_schema.as_ref().map(|s| s.order).unwrap_or(i32::MAX);
        let ob = b.ui_schema.as_ref().map(|s| s.order).unwrap_or(i32::MAX);
        oa.cmp(&ob).then_with(|| a.dir_name.cmp(&b.dir_name))
    });
    records
}

pub fn normalize_language_setting(raw: &str) -> String {
    let tag = raw.trim().replace('_', "-").to_ascii_lowercase();
    if tag.is_empty() || tag == "auto" || tag == "system" {
        return "auto".to_string();
    }
    if tag.starts_with("zh-hant")
        || tag.starts_with("zh-tw")
        || tag.starts_with("zh-hk")
        || tag.starts_with("zh-mo")
    {
        "zh-TW".to_string()
    } else if tag.starts_with("zh") {
        "zh-CN".to_string()
    } else if tag.starts_with("ja") {
        "ja-JP".to_string()
    } else if tag.starts_with("ko") {
        "ko-KR".to_string()
    } else if tag.starts_with("fr") {
        "fr-FR".to_string()
    } else if tag.starts_with("de") {
        "de-DE".to_string()
    } else if tag.starts_with("es") {
        "es-ES".to_string()
    } else if tag.starts_with("ru") {
        "ru-RU".to_string()
    } else if tag.starts_with("en") {
        "en-US".to_string()
    } else {
        "auto".to_string()
    }
}

pub fn read_loader_ui_config(
    config_root: Option<&Path>,
    legacy_runtime_root: Option<&Path>,
) -> LoaderUiConfig {
    let Some(root) = config_root else {
        return LoaderUiConfig {
            config_path: None,
            config_exists: false,
            toggle: "PAUSE".to_string(),
            scale: 85,
            hide_uid: false,
            language: "auto".to_string(),
        };
    };
    let path = root.join("loader_ui.txt");
    if let Some(legacy_root) = legacy_runtime_root {
        let legacy_path = legacy_root.join("config").join("loader_ui.txt");
        maybe_migrate_legacy_config_file(&path, &legacy_path);
    }
    let exists = path.is_file();
    let kv = if exists {
        parse_kv_file(&path)
    } else {
        BTreeMap::new()
    };
    let toggle = find_value_ci(&kv, "toggle")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "PAUSE".to_string());
    let scale = find_value_ci(&kv, "scale")
        .and_then(|s| {
            if let Ok(v) = s.parse::<f64>() {
                if v > 0.0 && v <= 1.0 {
                    return Some((v * 100.0).round() as i32);
                }
                return Some(v.round() as i32);
            }
            None
        })
        .map(|v| v.clamp(65, 100))
        .unwrap_or(85);
    let hide_uid = find_value_ci(&kv, "hide_uid")
        .map(|s| matches!(s.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"))
        .unwrap_or(false);
    let language = find_value_ci(&kv, "language")
        .map(|s| normalize_language_setting(&s))
        .unwrap_or_else(|| "auto".to_string());

    LoaderUiConfig {
        config_path: Some(path.to_string_lossy().to_string()),
        config_exists: exists,
        toggle,
        scale,
        hide_uid,
        language,
    }
}

pub fn default_values_for_schema(schema: &ModUiSchema) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for field in &schema.fields {
        map.insert(
            field.key.clone(),
            json_default_to_string(&field.field_type, &field.default),
        );
        if field.field_type == "key" && field.hold_mode.unwrap_or(false) {
            map.insert(format!("{}_mode", field.key), "TOGGLE".to_string());
        }
    }
    map
}

pub fn is_safe_config_file(name: &str) -> bool {
    !name.is_empty()
        && !name.contains("..")
        && !name.contains('/')
        && !name.contains('\\')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(prefix: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn write_kv_preserves_comments_and_unknown_keys() {
        let dir = make_temp_dir("spindle_kv_test");
        let file = dir.join("fps_unlock.txt");
        fs::write(
            &file,
            "# header comment\ntarget=120\ncustom_unknown=hello\n\n# tail\nfov=45\n",
        )
        .unwrap();

        let mut updates = BTreeMap::new();
        updates.insert("target".to_string(), "165".to_string());
        updates.insert("disable_burst_anim".to_string(), "1".to_string());
        write_kv_file_atomic(&file, &updates).unwrap();

        let content = fs::read_to_string(&file).unwrap();
        assert!(content.contains("# header comment"));
        assert!(content.contains("custom_unknown=hello"));
        assert!(content.contains("# tail"));
        assert!(content.contains("target=165"));
        assert!(content.contains("fov=45"));
        assert!(content.contains("disable_burst_anim=1"));

        let parsed = parse_kv_file(&file);
        assert_eq!(parsed.get("target").map(String::as_str), Some("165"));
        assert_eq!(
            parsed.get("custom_unknown").map(String::as_str),
            Some("hello")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_mods_reads_manifest_schema_and_merges_defaults() {
        let root = make_temp_dir("spindle_mods_test");
        let mod_dir = root.join("mods").join("sample");
        let cfg_dir = root.join("config").join("mods").join("spindle.test.sample");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::create_dir_all(&cfg_dir).unwrap();
        fs::write(mod_dir.join("sample.dll"), b"mz").unwrap();
        fs::write(
            mod_dir.join("spindle.mod.json"),
            r#"{"schemaVersion":1,"id":"spindle.test.sample","version":"0.1.0","entry":"sample.dll","dependencies":{"spindle":">=0.1.0"}}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("spindle.ui.json"),
            r#"{"schemaVersion":1,"order":10,"title":"测试","description":"desc","configFile":"sample.txt","fields":[{"key":"toggle","label":"开关","type":"key","default":"END","holdMode":true},{"key":"rate","label":"速率","type":"int","min":1,"max":10,"step":1,"default":5}]}"#,
        )
        .unwrap();
        fs::write(cfg_dir.join("sample.txt"), "toggle=F9\ntoggle_mode=HOLD\n").unwrap();

        let mods = scan_mods(&root, &root.join("config"));
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].id, "spindle.test.sample");
        assert!(mods[0].dll_exists);
        assert!(mods[0].config_exists);
        assert_eq!(
            mods[0].config_values.get("toggle").map(String::as_str),
            Some("F9")
        );
        assert_eq!(
            mods[0].config_values.get("toggle_mode").map(String::as_str),
            Some("HOLD")
        );
        assert_eq!(
            mods[0].config_values.get("rate").map(String::as_str),
            Some("5")
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_schema_i18n_and_loader_language() {
        let root = make_temp_dir("spindle_i18n_test");
        let mod_dir = root.join("mods").join("sample");
        let cfg_dir = root.join("config");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::create_dir_all(&cfg_dir).unwrap();
        fs::write(mod_dir.join("sample.dll"), b"mz").unwrap();
        fs::write(
            mod_dir.join("spindle.mod.json"),
            r#"{"schemaVersion":1,"id":"spindle.test.i18n","version":"0.1.0","entry":"sample.dll","dependencies":{}}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("spindle.ui.json"),
            r#"{"schemaVersion":1,"order":10,"title":"测试","description":"desc","configFile":"sample.txt","fields":[{"key":"rate","label":"速率","type":"int","min":1,"max":10,"step":1,"default":5}],"i18n":{"fr-FR":{"title":"Test FR","description":"Desc FR","fields":{"rate":{"label":"Vitesse","hint":"Aide FR"}}}}}"#,
        )
        .unwrap();
        fs::write(cfg_dir.join("loader_ui.txt"), "toggle=PAUSE\nscale=85\nhide_uid=0\nlanguage=fr_FR\n").unwrap();

        let mods = scan_mods(&root, &cfg_dir);
        let fr = mods[0].ui_schema.as_ref().unwrap().i18n.get("fr-FR").unwrap();
        assert_eq!(fr.title.as_deref(), Some("Test FR"));
        assert_eq!(fr.fields.get("rate").unwrap().label.as_deref(), Some("Vitesse"));

        let loader = read_loader_ui_config(Some(&cfg_dir), None);
        assert_eq!(loader.language, "fr-FR");
        assert_eq!(normalize_language_setting("zh_Hant_TW"), "zh-TW");
        assert_eq!(normalize_language_setting("unknown"), "auto");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn migrates_legacy_runtime_configs_into_appdata_config_root() {
        let runtime_root = make_temp_dir("spindle_migrate_rt");
        let app_cfg = make_temp_dir("spindle_migrate_app");
        let mod_dir = runtime_root.join("mods").join("sample");
        let legacy_cfg_dir = runtime_root.join("config");
        let legacy_mod_cfg_dir = legacy_cfg_dir.join("mods").join("spindle.test.mig");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::create_dir_all(&legacy_mod_cfg_dir).unwrap();
        fs::write(mod_dir.join("sample.dll"), b"mz").unwrap();
        fs::write(
            mod_dir.join("spindle.mod.json"),
            r#"{"schemaVersion":1,"id":"spindle.test.mig","version":"0.1.0","entry":"sample.dll","dependencies":{}}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("spindle.ui.json"),
            r#"{"schemaVersion":1,"order":10,"title":"迁移","description":"desc","configFile":"sample.txt","fields":[{"key":"rate","label":"速率","type":"int","min":1,"max":10,"step":1,"default":5}]}"#,
        )
        .unwrap();
        fs::write(legacy_mod_cfg_dir.join("sample.txt"), "rate=9\n").unwrap();
        fs::write(
            legacy_cfg_dir.join("loader_ui.txt"),
            "toggle=F8\nscale=90\nhide_uid=1\nlanguage=en-US\n",
        )
        .unwrap();

        let mods = scan_mods(&runtime_root, &app_cfg);
        assert_eq!(mods[0].config_values.get("rate").map(String::as_str), Some("9"));
        assert!(app_cfg.join("mods").join("spindle.test.mig").join("sample.txt").is_file());

        let loader = read_loader_ui_config(Some(&app_cfg), Some(&runtime_root));
        assert_eq!(loader.toggle, "F8");
        assert_eq!(loader.scale, 90);
        assert!(loader.hide_uid);
        assert_eq!(loader.language, "en-US");
        assert!(app_cfg.join("loader_ui.txt").is_file());

        let _ = fs::remove_dir_all(&runtime_root);
        let _ = fs::remove_dir_all(&app_cfg);
    }
}
