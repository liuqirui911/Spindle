use crate::plan::safe_relative_path;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use zip::ZipArchive;

const SDK_MANIFEST_NAME: &str = "sdk_pkg_version";
const MAX_SDK_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_SDK_ENTRIES: usize = 256;
const MAX_SDK_ZIP_FILES: usize = 256;
const MAX_SDK_FILE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_SDK_TOTAL_BYTES: u64 = 512 * 1024 * 1024;

fn de_u64<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    match value {
        Value::Number(n) => n
            .as_u64()
            .ok_or_else(|| serde::de::Error::custom("文件大小不是非负整数")),
        Value::String(s) => s
            .trim()
            .parse::<u64>()
            .map_err(|_| serde::de::Error::custom("文件大小不是合法数字")),
        _ => Err(serde::de::Error::custom("文件大小类型无效")),
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct SdkManifestEntry {
    #[serde(rename = "remoteName")]
    pub path: String,
    #[serde(rename = "fileSize", deserialize_with = "de_u64")]
    pub size: u64,
    pub md5: String,
}

#[derive(Debug, Clone, Default)]
pub struct SdkInstallState {
    pub manifest_exists: bool,
    pub entries: usize,
    pub has_pc_sdk: bool,
    pub valid: bool,
    pub error: Option<String>,
}

fn is_md5_hex(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn parse_sdk_manifest(bytes: &[u8]) -> Result<Vec<SdkManifestEntry>, String> {
    if bytes.len() as u64 > MAX_SDK_MANIFEST_BYTES {
        return Err("sdk_pkg_version 文件过大".to_string());
    }
    let text = String::from_utf8(bytes.to_vec())
        .map_err(|_| "sdk_pkg_version 不是 UTF-8 文本".to_string())?;
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() {
            continue;
        }
        let item: SdkManifestEntry = serde_json::from_str(trimmed)
            .map_err(|e| format!("sdk_pkg_version 第 {} 行解析失败：{e}", idx + 1))?;
        safe_relative_path(&item.path)
            .map_err(|e| format!("sdk_pkg_version 第 {} 行路径非法：{e}", idx + 1))?;
        if !is_md5_hex(&item.md5) {
            return Err(format!("sdk_pkg_version 第 {} 行 MD5 非法", idx + 1));
        }
        let key = item.path.replace('\\', "/").to_ascii_lowercase();
        if !seen.insert(key) {
            return Err(format!("sdk_pkg_version 存在重复路径：{}", item.path));
        }
        entries.push(item);
        if entries.len() > MAX_SDK_ENTRIES {
            return Err("sdk_pkg_version 条目数量异常".to_string());
        }
    }
    if entries.is_empty() {
        return Err("sdk_pkg_version 为空".to_string());
    }
    Ok(entries)
}

pub fn read_local_sdk_manifest(game_dir: &Path) -> Result<Option<Vec<SdkManifestEntry>>, String> {
    let path = game_dir.join(SDK_MANIFEST_NAME);
    match fs::read(&path) {
        Ok(bytes) => Ok(Some(parse_sdk_manifest(&bytes)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("读取 sdk_pkg_version 失败：{e}")),
    }
}

pub fn inspect_local_sdk(game_dir: &Path) -> SdkInstallState {
    let path = game_dir.join(SDK_MANIFEST_NAME);
    let mut state = SdkInstallState::default();
    let bytes = match fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return state,
        Err(e) => {
            state.manifest_exists = true;
            state.error = Some(format!("读取 sdk_pkg_version 失败：{e}"));
            return state;
        }
    };
    state.manifest_exists = true;
    match parse_sdk_manifest(&bytes) {
        Ok(entries) => {
            state.entries = entries.len();
            let mut all_exist = true;
            for entry in &entries {
                let rel = match safe_relative_path(&entry.path) {
                    Ok(p) => p,
                    Err(e) => {
                        state.error = Some(e);
                        all_exist = false;
                        continue;
                    }
                };
                let p = game_dir.join(&rel);
                if !p.is_file() {
                    all_exist = false;
                }
            }
            state.has_pc_sdk = entries.iter().any(|e| {
                e.path
                    .replace('\\', "/")
                    .to_ascii_lowercase()
                    .ends_with("/pcgamesdk.dll")
                    || e.path.eq_ignore_ascii_case("PCGameSDK.dll")
            });
            state.valid = all_exist && state.has_pc_sdk && state.entries > 0;
        }
        Err(e) => state.error = Some(e),
    }
    state
}

/// Extract the official SDK ZIP into a staging directory, then verify it against sdk_pkg_version.
pub fn extract_sdk_zip(zip_path: &Path, stage_dir: &Path) -> Result<Vec<SdkManifestEntry>, String> {
    let file = File::open(zip_path).map_err(|e| format!("打开渠道包失败：{e}"))?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("解析渠道 ZIP 失败：{e}"))?;
    if archive.len() > MAX_SDK_ZIP_FILES + 16 {
        return Err(format!("渠道 ZIP 条目数异常：{}", archive.len()));
    }
    fs::create_dir_all(stage_dir).map_err(|e| format!("创建渠道包暂存目录失败：{e}"))?;
    let mut names = HashSet::new();
    let mut total_written = 0u64;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("读取渠道 ZIP 条目 {i} 失败：{e}"))?;
        let raw_name = entry.name().replace('\\', "/");
        if raw_name.ends_with('/') {
            continue;
        }
        if raw_name.contains(':') || raw_name.split('/').any(|p| p == "..") {
            return Err(format!("渠道 ZIP 包含非法路径：{raw_name}"));
        }
        let rel = safe_relative_path(&raw_name)?;
        let lower = raw_name.to_ascii_lowercase();
        if lower == "config.ini" || lower.ends_with("/config.ini") {
            return Err("渠道 ZIP 试图覆盖 config.ini，已终止".to_string());
        }
        if names.len() >= MAX_SDK_ZIP_FILES {
            return Err("渠道 ZIP 文件数量超过上限".to_string());
        }
        if !names.insert(lower) {
            return Err(format!("渠道 ZIP 存在重复路径：{raw_name}"));
        }
        let out_path = stage_dir.join(&rel);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建渠道暂存子目录失败：{e}"))?;
        }
        let mut out = File::create(&out_path).map_err(|e| format!("创建渠道暂存文件失败：{e}"))?;
        let mut limited = (&mut entry).take(MAX_SDK_FILE_BYTES + 1);
        let mut buf = Vec::new();
        limited
            .read_to_end(&mut buf)
            .map_err(|e| format!("解压渠道文件 {raw_name} 失败：{e}"))?;
        if buf.len() as u64 > MAX_SDK_FILE_BYTES {
            return Err(format!("渠道文件过大：{raw_name}"));
        }
        total_written += buf.len() as u64;
        if total_written > MAX_SDK_TOTAL_BYTES {
            return Err("渠道包解压总大小超过上限".to_string());
        }
        out.write_all(&buf)
            .map_err(|e| format!("写入渠道暂存文件 {raw_name} 失败：{e}"))?;
    }
    let manifest_bytes = fs::read(stage_dir.join(SDK_MANIFEST_NAME))
        .map_err(|_| "渠道包缺少 sdk_pkg_version".to_string())?;
    let entries = parse_sdk_manifest(&manifest_bytes)?;

    let mut expected: HashSet<String> = entries
        .iter()
        .map(|e| e.path.replace('\\', "/").to_ascii_lowercase())
        .collect();
    let mut actual: HashSet<String> = names
        .iter()
        .filter(|n| n.as_str() != SDK_MANIFEST_NAME)
        .cloned()
        .collect();
    if !expected.remove(SDK_MANIFEST_NAME) {
        // Manifest normally does not list itself; nothing to do.
    }
    if !actual.remove(SDK_MANIFEST_NAME) {
        // names includes sdk_pkg_version; already filtered above.
    }
    if expected != actual {
        let missing: Vec<_> = expected.difference(&actual).take(5).cloned().collect();
        let extra: Vec<_> = actual.difference(&expected).take(5).cloned().collect();
        return Err(format!(
            "渠道包文件清单与 sdk_pkg_version 不一致（缺少 {:?}，多余 {:?}）",
            missing, extra
        ));
    }
    validate_sdk_tree(stage_dir, &entries)?;
    Ok(entries)
}

pub fn validate_sdk_tree(root: &Path, entries: &[SdkManifestEntry]) -> Result<(), String> {
    let mut has_pc_sdk = false;
    for entry in entries {
        let rel = safe_relative_path(&entry.path)?;
        let full = root.join(&rel);
        let meta = fs::metadata(&full).map_err(|_| format!("渠道包缺少文件：{}", entry.path))?;
        if !meta.is_file() || meta.len() != entry.size {
            return Err(format!(
                "渠道文件大小不符：{}（期望 {}，实际 {}）",
                entry.path,
                entry.size,
                meta.len()
            ));
        }
        let bytes =
            fs::read(&full).map_err(|e| format!("读取渠道文件 {} 失败：{e}", entry.path))?;
        let actual_md5 = format!("{:x}", md5::compute(&bytes));
        if !actual_md5.eq_ignore_ascii_case(&entry.md5) {
            return Err(format!("渠道文件 MD5 不符：{}", entry.path));
        }
        if entry
            .path
            .replace('\\', "/")
            .to_ascii_lowercase()
            .ends_with("pcgamesdk.dll")
        {
            has_pc_sdk = true;
        }
    }
    if !has_pc_sdk {
        return Err("渠道包缺少 PCGameSDK.dll".to_string());
    }
    Ok(())
}

pub fn target_sdk_rel_paths(entries: &[SdkManifestEntry]) -> HashSet<String> {
    entries
        .iter()
        .map(|e| e.path.replace('\\', "/").to_ascii_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_manifest_with_number_and_string_sizes() {
        let data = b"{\"remoteName\":\"A/PCGameSDK.dll\",\"fileSize\":123,\"md5\":\"0123456789abcdef0123456789abcdef\"}\n{\"remoteName\":\"A/x.bin\",\"fileSize\":\"456\",\"md5\":\"abcdef0123456789abcdef0123456789\"}";
        let entries = parse_sdk_manifest(data).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].size, 123);
        assert_eq!(entries[1].size, 456);
    }

    #[test]
    fn rejects_duplicate_and_unsafe_paths() {
        let dup = b"{\"remoteName\":\"A/x\",\"fileSize\":1,\"md5\":\"0123456789abcdef0123456789abcdef\"}\n{\"remoteName\":\"a/X\",\"fileSize\":1,\"md5\":\"0123456789abcdef0123456789abcdef\"}";
        assert!(parse_sdk_manifest(dup).is_err());
        let evil = b"{\"remoteName\":\"../x\",\"fileSize\":1,\"md5\":\"0123456789abcdef0123456789abcdef\"}";
        assert!(parse_sdk_manifest(evil).is_err());
    }
}
