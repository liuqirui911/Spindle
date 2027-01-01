use crate::scheme::ServerScheme;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const CONFIG_FILE_NAME: &str = "config.ini";

#[derive(Debug, Clone)]
pub struct IniFile {
    pub bom: bool,
    pub newline: String,
    pub lines: Vec<String>,
    pub trailing_newline: bool,
}

impl IniFile {
    pub fn read(path: &Path) -> Result<Option<Self>, String> {
        match fs::read(path) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes).replace('\u{feff}', "");
                let bom = bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
                Ok(Some(Self::parse_with_bom(&text, bom)))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("读取 config.ini 失败：{e}")),
        }
    }

    #[cfg(test)]
    pub fn parse(text: &str) -> Self {
        Self::parse_with_bom(text, false)
    }

    fn parse_with_bom(text: &str, bom: bool) -> Self {
        let newline = if text.contains("\r\n") { "\r\n" } else { "\n" }.to_string();
        let body = text.strip_prefix('\u{feff}').unwrap_or(text);
        let bom = bom || text.starts_with('\u{feff}');
        let trailing_newline = body.ends_with('\n');
        let mut lines: Vec<String> = body
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
            .collect();
        if trailing_newline {
            lines.pop();
        }
        Self {
            bom,
            newline,
            lines,
            trailing_newline,
        }
    }

    pub fn render(&self) -> Vec<u8> {
        let mut text = self.lines.join(&self.newline);
        if self.trailing_newline {
            text.push_str(&self.newline);
        }
        let mut bytes = Vec::with_capacity(text.len() + 3);
        if self.bom {
            bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        bytes.extend_from_slice(text.as_bytes());
        bytes
    }

    fn is_section_header(line: &str) -> Option<String> {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() >= 2 {
            Some(trimmed[1..trimmed.len() - 1].trim().to_string())
        } else {
            None
        }
    }

    fn key_value(line: &str) -> Option<(&str, &str)> {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            return None;
        }
        let (key, value) = trimmed.split_once('=')?;
        Some((key.trim(), value.trim()))
    }

    /// Last value wins, matching the .NET IniFile behavior used by the official launcher.
    pub fn get_general(&self, key: &str) -> Option<String> {
        let mut section = String::new();
        let mut found = None;
        for line in &self.lines {
            if let Some(name) = Self::is_section_header(line) {
                section = name;
                continue;
            }
            if !section.eq_ignore_ascii_case("General") {
                continue;
            }
            if let Some((k, v)) = Self::key_value(line) {
                if k.eq_ignore_ascii_case(key) {
                    found = Some(v.to_string());
                }
            }
        }
        found
    }

    pub fn set_general(&mut self, updates: &[(String, String)]) {
        let want: BTreeMap<String, String> = updates
            .iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v.clone()))
            .collect();
        let mut found: BTreeMap<String, ()> = BTreeMap::new();
        let mut general_header: Option<usize> = None;
        let mut insert_at: Option<usize> = None;
        let mut current_is_general = false;

        for idx in 0..self.lines.len() {
            if let Some(name) = Self::is_section_header(&self.lines[idx]) {
                if current_is_general && insert_at.is_none() {
                    insert_at = Some(idx);
                }
                current_is_general = name.eq_ignore_ascii_case("General");
                if current_is_general {
                    if general_header.is_none() {
                        general_header = Some(idx);
                    }
                    insert_at = None;
                }
                continue;
            }
            if !current_is_general {
                continue;
            }
            if let Some((k, _)) = Self::key_value(&self.lines[idx]) {
                let lower = k.to_ascii_lowercase();
                if let Some(value) = want.get(&lower) {
                    let key = k.trim().to_string();
                    self.lines[idx] = format!("{key}={value}");
                    found.insert(lower, ());
                }
            }
        }
        if current_is_general && insert_at.is_none() {
            insert_at = Some(self.lines.len());
        }

        let missing: Vec<String> = updates
            .iter()
            .filter(|(k, _)| !found.contains_key(&k.to_ascii_lowercase()))
            .map(|(k, v)| format!("{k}={v}"))
            .collect();

        if general_header.is_none() {
            if !self.lines.is_empty() && !self.lines.last().is_some_and(|l| l.trim().is_empty()) {
                self.lines.push(String::new());
            }
            self.lines.push("[General]".to_string());
            self.lines.extend(missing);
            self.trailing_newline = true;
            return;
        }

        if !missing.is_empty() {
            let at = insert_at.unwrap_or(self.lines.len());
            for (offset, line) in missing.into_iter().enumerate() {
                self.lines.insert(at + offset, line);
            }
            self.trailing_newline = true;
        }
    }

    pub fn remove_general_key(&mut self, key: &str) {
        let mut section = String::new();
        let mut out = Vec::with_capacity(self.lines.len());
        for line in self.lines.drain(..) {
            if let Some(name) = Self::is_section_header(&line) {
                section = name;
                out.push(line);
                continue;
            }
            if section.eq_ignore_ascii_case("General") {
                if let Some((k, _)) = Self::key_value(&line) {
                    if k.eq_ignore_ascii_case(key) {
                        continue;
                    }
                }
            }
            out.push(line);
        }
        self.lines = out;
    }
}

#[derive(Debug, Clone)]
pub struct ConfigIdentity {
    pub channel: Option<u32>,
    pub sub_channel: Option<u32>,
    pub cps: Option<String>,
    pub game_version: Option<String>,
    pub plugin_sdk_version: Option<String>,
    pub exists: bool,
}

pub fn read_config_identity(game_dir: &Path) -> Result<ConfigIdentity, String> {
    let ini = IniFile::read(&game_dir.join(CONFIG_FILE_NAME))?;
    let Some(ini) = ini else {
        return Ok(ConfigIdentity {
            channel: None,
            sub_channel: None,
            cps: None,
            game_version: None,
            plugin_sdk_version: None,
            exists: false,
        });
    };
    let channel = ini
        .get_general("channel")
        .and_then(|v| v.trim().parse::<u32>().ok());
    let sub_channel = ini
        .get_general("sub_channel")
        .and_then(|v| v.trim().parse::<u32>().ok());
    Ok(ConfigIdentity {
        channel,
        sub_channel,
        cps: ini.get_general("cps"),
        game_version: ini.get_general("game_version"),
        plugin_sdk_version: ini.get_general("plugin_sdk_version"),
        exists: true,
    })
}

pub fn config_identity_matches(identity: &ConfigIdentity, target: ServerScheme) -> bool {
    if !identity.exists {
        return false;
    }
    identity.channel == Some(target.channel())
        && identity.sub_channel == Some(target.sub_channel())
        && identity
            .cps
            .as_deref()
            .is_some_and(|c| c.eq_ignore_ascii_case(target.cps()))
}

fn build_new_config(
    target: ServerScheme,
    game_version: &str,
    sdk_version: Option<&str>,
) -> IniFile {
    let uapc = format!(
        "{{\"{}\":{{\"uapc\":\"\"}},\"hyp\":{{\"uapc\":\"\"}}}}",
        target.business()
    );
    let mut lines = vec![
        "[General]".to_string(),
        format!("uapc={uapc}"),
        format!("channel={}", target.channel()),
        format!("sub_channel={}", target.sub_channel()),
        format!("cps={}", target.cps()),
        format!("game_version={}", game_version.trim()),
    ];
    if let Some(version) = sdk_version.filter(|v| !v.trim().is_empty()) {
        if target.extra_sdk() {
            lines.push(format!("plugin_sdk_version={}", version.trim()));
        }
    }
    IniFile {
        bom: false,
        newline: "\r\n".to_string(),
        lines,
        trailing_newline: true,
    }
}

/// Render target config while preserving existing keys, BOM, comments and duplicate sections.
/// Existing uapc is intentionally kept: it may contain account state used by the official SDK.
pub fn render_target_config(
    game_dir: &Path,
    target: ServerScheme,
    game_version: &str,
    sdk_version: Option<&str>,
) -> Result<Vec<u8>, String> {
    let path = game_dir.join(CONFIG_FILE_NAME);
    let mut ini = match IniFile::read(&path)? {
        Some(ini) => ini,
        None => return Ok(build_new_config(target, game_version, sdk_version).render()),
    };
    if ini.lines.iter().all(|line| line.trim().is_empty()) && !ini.bom {
        ini = build_new_config(target, game_version, sdk_version);
        return Ok(ini.render());
    }
    let mut updates = vec![
        ("channel".to_string(), target.channel().to_string()),
        ("sub_channel".to_string(), target.sub_channel().to_string()),
        ("cps".to_string(), target.cps().to_string()),
        ("game_version".to_string(), game_version.trim().to_string()),
    ];
    if target.extra_sdk() {
        if let Some(version) = sdk_version.filter(|v| !v.trim().is_empty()) {
            updates.push(("plugin_sdk_version".to_string(), version.trim().to_string()));
        }
    } else {
        ini.remove_general_key("plugin_sdk_version");
    }
    ini.set_general(&updates);
    Ok(ini.render())
}

pub fn clear_readonly(path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_bom_duplicate_sections_and_unknown_keys() {
        let text = "\u{feff}[General]\r\nchannel = 1\r\ncps = mihoyo\r\nsub_channel = 1\r\ngame_version=7.0.0\r\n[General]\r\nuapc={\"hk4e_cn\":{}}\r\ngame_version=7.3.0\r\n[Other]\r\nchannel=9\r\n";
        let mut ini = IniFile::parse(text);
        ini.set_general(&[
            ("channel".to_string(), "14".to_string()),
            ("sub_channel".to_string(), "0".to_string()),
            ("cps".to_string(), "bilibili".to_string()),
        ]);
        let out = String::from_utf8(ini.render()).unwrap();
        assert!(out.starts_with('\u{feff}'));
        assert!(out.contains("channel=14"));
        assert!(out.contains("sub_channel=0"));
        assert!(out.contains("cps=bilibili"));
        assert!(out.contains("uapc={\"hk4e_cn\":{}}"));
        assert!(out.contains("[Other]\r\nchannel=9"));
        assert!(!out.contains("channel = 1"));
    }

    #[test]
    fn creates_new_config_and_keeps_existing_uapc() {
        let dir = tempfile::tempdir().unwrap();
        let bili =
            render_target_config(dir.path(), ServerScheme::Bili, "7.3.0", Some("5.0.4")).unwrap();
        let text = String::from_utf8(bili).unwrap();
        assert!(text.contains("channel=14"));
        assert!(text.contains("sub_channel=0"));
        assert!(text.contains("cps=bilibili"));
        assert!(text.contains("uapc={\"hk4e_cn\""));
        assert!(text.contains("plugin_sdk_version=5.0.4"));
        let os = render_target_config(dir.path(), ServerScheme::Global, "7.3.0", None).unwrap();
        let os_text = String::from_utf8(os).unwrap();
        assert!(os_text.contains("channel=1"));
        assert!(!os_text.contains("plugin_sdk_version"));
        let cn = render_target_config(dir.path(), ServerScheme::CnOfficial, "7.3.0", None).unwrap();
        assert!(String::from_utf8(cn).unwrap().contains("sub_channel=1"));
    }

    #[test]
    fn appends_general_when_absent() {
        let mut ini = IniFile::parse("[Other]\nfoo=bar\n");
        ini.set_general(&[("channel".to_string(), "1".to_string())]);
        let text = String::from_utf8(ini.render()).unwrap();
        assert!(text.contains("[General]\nchannel=1"));
        assert!(text.contains("[Other]\nfoo=bar"));
    }

    #[test]
    fn reads_last_general_value() {
        let ini = IniFile::parse("[General]\nchannel=1\n[General]\nchannel=14\n");
        assert_eq!(ini.get_general("channel").as_deref(), Some("14"));
    }
}
