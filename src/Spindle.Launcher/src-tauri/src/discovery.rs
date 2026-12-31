use crate::models::{LauncherPrefs, MapVerifyResult, MappingVersionInfo};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::RegKey;

const DRIVE_FIXED_TYPE: u32 = 3;

const RELATIVE_GAME_DIRS: &[&str] = &[
    r"Program Files\miHoYo Launcher\games\Genshin Impact Game",
    r"Program Files (x86)\miHoYo Launcher\games\Genshin Impact Game",
    r"Program Files\HoYoPlay\games\Genshin Impact Game",
    r"Program Files (x86)\HoYoPlay\games\Genshin Impact Game",
    r"Program Files\Genshin Impact Game",
    r"Program Files (x86)\Genshin Impact Game",
    r"miHoYo Launcher\games\Genshin Impact Game",
    r"HoYoPlay\games\Genshin Impact Game",
    r"Games\miHoYo Launcher\games\Genshin Impact Game",
    r"Games\HoYoPlay\games\Genshin Impact Game",
    r"Games\Genshin Impact Game",
    r"Genshin Impact Game",
];

pub fn is_valid_runtime_root(dir: &Path) -> bool {
    dir.join("bin").join("SpindleInjector.exe").is_file()
}

pub fn resolve_runtime_root(prefs: &LauncherPrefs) -> (Option<PathBuf>, String) {
    if let Some(ref custom) = prefs.runtime_dir {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if is_valid_runtime_root(&p) {
                return (Some(p), "手动指定".to_string());
            }
            return (Some(p), "手动指定（未检测到注入器）".to_string());
        }
    }

    if let Ok(env_dir) = env::var("SPINDLE_RUNTIME_DIR") {
        let p = PathBuf::from(env_dir.trim());
        if is_valid_runtime_root(&p) {
            return (Some(p), "环境变量".to_string());
        }
    }

    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            if is_valid_runtime_root(dir) {
                return (Some(dir.to_path_buf()), "当前目录".to_string());
            }
            if let Some(parent) = dir.parent() {
                if is_valid_runtime_root(parent) {
                    return (Some(parent.to_path_buf()), "上级目录".to_string());
                }
            }
            for ancestor in dir.ancestors().take(8) {
                let candidate = ancestor.join("dist");
                if is_valid_runtime_root(&candidate) {
                    return (Some(candidate), "自动发现 (dist)".to_string());
                }
            }
        }
    }

    if let Ok(cwd) = env::current_dir() {
        for ancestor in cwd.ancestors().take(8) {
            if is_valid_runtime_root(ancestor) {
                return (Some(ancestor.to_path_buf()), "工作目录".to_string());
            }
            let candidate = ancestor.join("dist");
            if is_valid_runtime_root(&candidate) {
                return (Some(candidate), "自动发现 (dist)".to_string());
            }
        }
    }

    (None, "未检测到".to_string())
}

pub fn normalize_game_exe(input: &str) -> Option<PathBuf> {
    let mut text = input.trim().to_string();
    if text.len() >= 2 && text.starts_with('"') && text.ends_with('"') {
        text = text[1..text.len() - 1].trim().to_string();
    }
    if text.is_empty() {
        return None;
    }
    let path = PathBuf::from(&text);
    if path.is_file() {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if name == "yuanshen.exe" {
            return Some(fs::canonicalize(&path).unwrap_or(path));
        }
        return None;
    }
    if path.is_dir() {
        let candidate = path.join("YuanShen.exe");
        if candidate.is_file() {
            return Some(fs::canonicalize(&candidate).unwrap_or(candidate));
        }
    }
    None
}

fn clean_display_path(raw: PathBuf) -> PathBuf {
    let s = raw.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        raw
    }
}

fn find_fixed_drives() -> Vec<char> {
    let mut drives = Vec::new();
    for letter in b'A'..=b'Z' {
        let ch = letter as char;
        let root: Vec<u16> = format!("{ch}:\\\0").encode_utf16().collect();
        let dtype = unsafe { GetDriveTypeW(root.as_ptr()) };
        if dtype == DRIVE_FIXED_TYPE {
            drives.push(ch);
        }
    }
    drives
}

fn clean_registry_path(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    if let Some(rest) = s.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return rest[..end].trim().to_string();
        }
        return rest.trim().to_string();
    }
    if let Some(comma) = s.find(',') {
        return s[..comma].trim().to_string();
    }
    s.to_string()
}

fn find_game_from_registry() -> Option<PathBuf> {
    let roots: &[(winreg::HKEY, &str)] = &[
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
    ];
    let tokens = ["genshin", "yuanshen", "mihoyo", "hoyoverse", "hoyoplay"];

    for (hkey, subkey) in roots {
        let root = RegKey::predef(*hkey);
        let Ok(uninstall) = root.open_subkey_with_flags(subkey, KEY_READ) else {
            continue;
        };
        for name in uninstall.enum_keys().flatten() {
            let Ok(child) = uninstall.open_subkey_with_flags(&name, KEY_READ) else {
                continue;
            };
            let display_name: String = child.get_value("DisplayName").unwrap_or_default();
            let lower = display_name.to_ascii_lowercase();
            if !tokens.iter().any(|t| lower.contains(t)) {
                continue;
            }
            for prop in ["InstallLocation", "DisplayIcon", "UninstallString"] {
                let raw: String = child.get_value(prop).unwrap_or_default();
                let cleaned = clean_registry_path(&raw);
                if cleaned.is_empty() {
                    continue;
                }
                if let Some(found) = normalize_game_exe(&cleaned) {
                    return Some(clean_display_path(found));
                }
                let p = PathBuf::from(&cleaned);
                let mut current = if p.is_dir() {
                    Some(p.as_path())
                } else {
                    p.parent()
                };
                for _ in 0..4 {
                    let Some(dir) = current else { break };
                    if let Some(found) = normalize_game_exe(&dir.to_string_lossy()) {
                        return Some(clean_display_path(found));
                    }
                    current = dir.parent();
                }
            }
        }
    }
    None
}

pub fn find_game_exe(prefs: &LauncherPrefs) -> (Option<PathBuf>, String) {
    if let Some(ref saved) = prefs.game_exe {
        let trimmed = saved.trim();
        if !trimmed.is_empty() {
            if let Some(found) = normalize_game_exe(trimmed) {
                return (Some(clean_display_path(found)), "手动指定".to_string());
            }
            return (
                Some(PathBuf::from(trimmed)),
                "手动指定（文件不存在）".to_string(),
            );
        }
    }

    if let Ok(env_dir) = env::var("SPINDLE_GAME_DIR") {
        if let Some(found) = normalize_game_exe(&env_dir) {
            return (Some(clean_display_path(found)), "环境变量".to_string());
        }
    }

    for drive in find_fixed_drives() {
        for rel in RELATIVE_GAME_DIRS {
            let candidate = PathBuf::from(format!("{drive}:\\{rel}"));
            if let Some(found) = normalize_game_exe(&candidate.to_string_lossy()) {
                return (Some(clean_display_path(found)), "自动检测".to_string());
            }
        }
    }

    if let Some(found) = find_game_from_registry() {
        return (Some(found), "注册表检测".to_string());
    }

    if crate::game_scan::is_process_elevated() {
        let scanned = crate::game_scan::scan_local_direct();
        if let Some(best) = scanned.candidates.into_iter().next() {
            let label = if best.source == "ntfs_mft" {
                "NTFS MFT 扫描"
            } else {
                "目录扫描"
            };
            return (Some(PathBuf::from(best.path)), label.to_string());
        }
    }

    (None, "未检测到".to_string())
}

pub fn find_running_yuanshen() -> Vec<u32> {
    let mut pids = Vec::new();
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return pids;
    }
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..unsafe { std::mem::zeroed() }
    };
    if unsafe { Process32FirstW(snapshot, &mut entry) } != 0 {
        loop {
            let end = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = OsString::from_wide(&entry.szExeFile[..end])
                .to_string_lossy()
                .to_ascii_lowercase();
            if name == "yuanshen.exe" || name == "yuanshen" {
                pids.push(entry.th32ProcessID);
            }
            if unsafe { Process32NextW(snapshot, &mut entry) } == 0 {
                break;
            }
        }
    }
    unsafe { CloseHandle(snapshot) };
    pids
}

pub fn is_dotted_numeric_version(value: &str) -> bool {
    if value.is_empty() {
        return false;
    }
    value
        .split('.')
        .all(|seg| !seg.is_empty() && seg.chars().all(|c| c.is_ascii_digit()))
}

pub fn compare_dotted_versions_desc(a: &str, b: &str) -> Ordering {
    let pa: Vec<u64> = a.split('.').filter_map(|s| s.parse::<u64>().ok()).collect();
    let pb: Vec<u64> = b.split('.').filter_map(|s| s.parse::<u64>().ok()).collect();
    let len = pa.len().max(pb.len());
    for i in 0..len {
        let va = pa.get(i).copied().unwrap_or(0);
        let vb = pb.get(i).copied().unwrap_or(0);
        if va != vb {
            return vb.cmp(&va);
        }
    }
    b.cmp(a)
}

fn count_core_targets(core_path: &Path) -> (usize, usize) {
    let Ok(text) = fs::read_to_string(core_path) else {
        return (0, 0);
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) else {
        return (0, 0);
    };
    let Some(targets) = val.get("targets").and_then(|v| v.as_array()) else {
        return (0, 0);
    };
    let prologue_count = targets
        .iter()
        .filter(|t| {
            t.get("prologue")
                .map(|p| match p {
                    serde_json::Value::String(s) => !s.trim().is_empty(),
                    serde_json::Value::Array(a) => !a.is_empty(),
                    _ => false,
                })
                .unwrap_or(false)
        })
        .count();
    (targets.len(), prologue_count)
}

fn read_sidecar_hash(sidecar_path: &Path) -> Option<String> {
    let text = fs::read_to_string(sidecar_path).ok()?;
    text.split_whitespace().next().map(|s| s.to_ascii_lowercase())
}

pub fn discover_mappings(runtime_root: &Path) -> Vec<MappingVersionInfo> {
    let genshin_dir = runtime_root.join("mappings").join("genshin");
    let Ok(entries) = fs::read_dir(&genshin_dir) else {
        return Vec::new();
    };
    let mut versions = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let version = entry.file_name().to_string_lossy().to_string();
        if !is_dotted_numeric_version(&version) {
            continue;
        }
        let core_path = path.join("core.json");
        let core_exists = core_path.is_file();
        let (target_count, prologue_count) = if core_exists {
            count_core_targets(&core_path)
        } else {
            (0, 0)
        };
        let map_path = path.join("spindle.map");
        let map_meta = fs::metadata(&map_path).ok();
        let map_exists = map_meta.as_ref().map(|m| m.is_file()).unwrap_or(false);
        let map_size_bytes = map_meta.map(|m| m.len()).unwrap_or(0);
        let sidecar_path = path.join("spindle.map.sha256");
        let sidecar_exists = sidecar_path.is_file();
        let sidecar_hash = if sidecar_exists {
            read_sidecar_hash(&sidecar_path)
        } else {
            None
        };
        versions.push(MappingVersionInfo {
            version,
            core_json_path: core_path.to_string_lossy().to_string(),
            core_exists,
            target_count,
            prologue_count,
            map_path: map_path.to_string_lossy().to_string(),
            map_exists,
            map_size_bytes,
            sidecar_exists,
            sidecar_hash,
        });
    }
    versions.sort_by(|a, b| compare_dotted_versions_desc(&a.version, &b.version));
    versions
}

pub fn verify_map_sha256(runtime_root: &Path, version: &str) -> Result<MapVerifyResult, String> {
    let dir = runtime_root.join("mappings").join("genshin").join(version);
    let map_path = dir.join("spindle.map");
    if !map_path.is_file() {
        return Err(format!("未找到 spindle.map：{}", map_path.display()));
    }
    let sidecar_path = dir.join("spindle.map.sha256");
    let expected = read_sidecar_hash(&sidecar_path);

    let file = File::open(&map_path).map_err(|e| format!("打开 spindle.map 失败: {e}"))?;
    let mut reader = BufReader::with_capacity(1024 * 1024, file);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("读取 spindle.map 失败: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual = hex::encode(hasher.finalize());
    let (ok, message) = match &expected {
        Some(exp) if exp.eq_ignore_ascii_case(&actual) => (
            true,
            format!("spindle.map SHA-256 校验通过（{version}）"),
        ),
        Some(exp) => (
            false,
            format!("SHA-256 不匹配：期望 {exp}，实际 {actual}"),
        ),
        None => (false, "缺少 spindle.map.sha256 旁路校验文件".to_string()),
    };

    Ok(MapVerifyResult {
        version: version.to_string(),
        ok,
        actual_hash: actual,
        expected_hash: expected,
        message,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_dotted_versions_numerically_desc() {
        let mut versions = vec!["2.0.0", "10.0.0", "7.3.0", "7.10.0", "7.3.1"];
        versions.sort_by(|a, b| compare_dotted_versions_desc(a, b));
        assert_eq!(versions, vec!["10.0.0", "7.10.0", "7.3.1", "7.3.0", "2.0.0"]);
    }

    #[test]
    fn validates_dotted_numeric_version() {
        assert!(is_dotted_numeric_version("7.3.0"));
        assert!(is_dotted_numeric_version("10.0"));
        assert!(!is_dotted_numeric_version(""));
        assert!(!is_dotted_numeric_version("7.3.x"));
        assert!(!is_dotted_numeric_version("7..0"));
    }
}
