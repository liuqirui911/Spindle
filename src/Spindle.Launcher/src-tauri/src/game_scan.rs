use crate::models::{GameScanCandidate, GameScanResult};
use std::collections::{HashMap, HashSet, VecDeque};
use std::env;
use std::ffi::c_void;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_CANCELLED, ERROR_HANDLE_EOF, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, GetDriveTypeW, GetVolumeInformationW, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcessToken, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

const DRIVE_FIXED_TYPE: u32 = 3;
const FSCTL_ENUM_USN_DATA: u32 = 0x0009_00B3;
const GENERIC_READ_FLAG: u32 = 0x8000_0000;
const ROOT_FRN: u64 = 5;
const FRN_MASK: u64 = 0x0000_FFFF_FFFF_FFFF;
const MFT_BUFFER_SIZE: usize = 256 * 1024;
const FALLBACK_TIMEOUT_SECS: u64 = 25;
const ELEVATED_WAIT_MS: u32 = 30_000;

const TARGET_NAMES_LOWER: &[&[u8]] = &[b"yuanshen.exe", b"genshinimpact.exe"];

const IGNORED_DIRS: &[&str] = &[
    "$recycle.bin",
    "system volume information",
    "windows",
    "programdata",
    "recovery",
    "msocache",
    "perflogs",
    "node_modules",
    ".git",
    ".hg",
    ".svn",
    "target",
    "__pycache__",
    ".venv",
    "venv",
    ".cargo",
    ".rustup",
    ".nuget",
    "appdata",
    "winsxs",
    "installer",
    "$windows.~bt",
    "$windows.~ws",
];

#[repr(C)]
struct MftEnumDataV0 {
    start_file_reference_number: u64,
    low_usn: i64,
    high_usn: i64,
}

struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

enum MftDriveError {
    AccessDenied,
    Other(#[allow(dead_code)] String),
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_process_elevated() -> bool {
    let mut token: HANDLE = std::ptr::null_mut();
    let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
    if ok == 0 || token.is_null() {
        return false;
    }
    let _guard = HandleGuard(token);
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut ret_len: u32 = 0;
    let info_ok = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            &mut elevation as *mut _ as *mut c_void,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
    };
    info_ok != 0 && elevation.TokenIsElevated != 0
}

pub fn find_fixed_drives() -> Vec<char> {
    let mut drives = Vec::new();
    for letter in b'A'..=b'Z' {
        let ch = letter as char;
        let root = to_wide_null(&format!("{ch}:\\"));
        let dtype = unsafe { GetDriveTypeW(root.as_ptr()) };
        if dtype == DRIVE_FIXED_TYPE {
            drives.push(ch);
        }
    }
    drives
}

fn is_ntfs_volume(drive: char) -> bool {
    let root = to_wide_null(&format!("{drive}:\\"));
    let mut fs_name = [0u16; 32];
    let ok = unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            fs_name.as_mut_ptr(),
            fs_name.len() as u32,
        )
    };
    if ok == 0 {
        return false;
    }
    let end = fs_name.iter().position(|&c| c == 0).unwrap_or(fs_name.len());
    let name = String::from_utf16_lossy(&fs_name[..end]);
    name.eq_ignore_ascii_case("NTFS")
}

#[inline]
fn is_yuanshen_utf16_bytes(name_bytes: &[u8]) -> bool {
    for target in TARGET_NAMES_LOWER {
        if name_bytes.len() != target.len() * 2 {
            continue;
        }
        let mut matched = true;
        for i in 0..target.len() {
            let lo = name_bytes[i * 2];
            let hi = name_bytes[i * 2 + 1];
            if hi != 0 || lo.to_ascii_lowercase() != target[i] {
                matched = false;
                break;
            }
        }
        if matched {
            return true;
        }
    }
    false
}

fn is_game_exe_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("yuanshen.exe") || name.eq_ignore_ascii_case("genshinimpact.exe")
}

fn decode_utf16_le(bytes: &[u8]) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.chunks_exact(2) {
        units.push(u16::from_le_bytes([chunk[0], chunk[1]]));
    }
    String::from_utf16_lossy(&units)
}

fn parse_usn_v2_buffer(
    buf: &[u8],
    dirs: &mut HashMap<u64, (u64, String)>,
    matches: &mut Vec<(u64, String)>,
) -> Option<u64> {
    if buf.len() < 8 {
        return None;
    }
    let next_frn = u64::from_le_bytes(buf[0..8].try_into().ok()?);
    let mut offset = 8usize;
    while offset + 4 <= buf.len() {
        let rec_len = u32::from_le_bytes(buf[offset..offset + 4].try_into().ok()?) as usize;
        if rec_len == 0 || rec_len < 60 || offset + rec_len > buf.len() {
            break;
        }
        let rec = &buf[offset..offset + rec_len];
        let major_ver = u16::from_le_bytes([rec[4], rec[5]]);
        if major_ver == 2 {
            let frn = u64::from_le_bytes(rec[8..16].try_into().ok()?) & FRN_MASK;
            let parent_frn = u64::from_le_bytes(rec[16..24].try_into().ok()?) & FRN_MASK;
            let attrs = u32::from_le_bytes(rec[52..56].try_into().ok()?);
            let name_len = u16::from_le_bytes([rec[56], rec[57]]) as usize;
            let name_off = u16::from_le_bytes([rec[58], rec[59]]) as usize;
            if name_len > 0 && name_off + name_len <= rec.len() {
                let name_bytes = &rec[name_off..name_off + name_len];
                if (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0 {
                    dirs.insert(frn, (parent_frn, decode_utf16_le(name_bytes)));
                } else if is_yuanshen_utf16_bytes(name_bytes) {
                    matches.push((parent_frn, decode_utf16_le(name_bytes)));
                }
            }
        }
        offset += rec_len;
    }
    Some(next_frn)
}

fn reconstruct_path(
    drive: char,
    parent_frn: u64,
    file_name: &str,
    dirs: &HashMap<u64, (u64, String)>,
) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    let mut cur = parent_frn;
    for _ in 0..128 {
        if cur == ROOT_FRN {
            break;
        }
        let Some((next_parent, name)) = dirs.get(&cur) else {
            break;
        };
        parts.push(name.as_str());
        if *next_parent == cur {
            break;
        }
        cur = *next_parent;
    }
    parts.reverse();

    let mut full = format!("{drive}:\\");
    for seg in parts {
        full.push_str(seg);
        full.push('\\');
    }
    full.push_str(file_name);

    let lower = full.to_ascii_lowercase();
    if lower.contains(r"\$recycle.bin\") || lower.contains(r"\windows\winsxs\") {
        return None;
    }
    Some(full)
}

fn make_candidate(path: String, source: &str) -> GameScanCandidate {
    let has_game_data = Path::new(&path)
        .parent()
        .map(|p| p.join("YuanShen_Data").is_dir() || p.join("GenshinImpact_Data").is_dir())
        .unwrap_or(false);
    GameScanCandidate {
        path,
        has_game_data,
        source: source.to_string(),
    }
}

fn scan_drive_mft(drive: char) -> Result<Vec<GameScanCandidate>, MftDriveError> {
    let volume_path = to_wide_null(&format!(r"\\.\{drive}:"));
    let handle = unsafe {
        CreateFileW(
            volume_path.as_ptr(),
            GENERIC_READ_FLAG,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        let err = unsafe { GetLastError() };
        if err == ERROR_ACCESS_DENIED {
            return Err(MftDriveError::AccessDenied);
        }
        return Err(MftDriveError::Other(format!("CreateFileW failed: {err}")));
    }
    let _guard = HandleGuard(handle);

    let mut med = MftEnumDataV0 {
        start_file_reference_number: 0,
        low_usn: 0,
        high_usn: i64::MAX,
    };
    let mut buf = vec![0u8; MFT_BUFFER_SIZE];
    let mut dirs: HashMap<u64, (u64, String)> = HashMap::new();
    let mut matches: Vec<(u64, String)> = Vec::new();

    loop {
        let mut bytes_returned: u32 = 0;
        let ok = unsafe {
            DeviceIoControl(
                handle,
                FSCTL_ENUM_USN_DATA,
                &med as *const _ as *const c_void,
                std::mem::size_of::<MftEnumDataV0>() as u32,
                buf.as_mut_ptr() as *mut c_void,
                buf.len() as u32,
                &mut bytes_returned,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            if err == ERROR_HANDLE_EOF {
                break;
            }
            if err == ERROR_ACCESS_DENIED {
                return Err(MftDriveError::AccessDenied);
            }
            return Err(MftDriveError::Other(format!(
                "DeviceIoControl(FSCTL_ENUM_USN_DATA) failed: {err}"
            )));
        }
        if bytes_returned <= 8 {
            break;
        }
        let Some(next_frn) = parse_usn_v2_buffer(
            &buf[..bytes_returned as usize],
            &mut dirs,
            &mut matches,
        ) else {
            break;
        };
        if next_frn == med.start_file_reference_number {
            break;
        }
        med.start_file_reference_number = next_frn;
    }

    let mut out = Vec::new();
    for (parent_frn, file_name) in matches {
        if let Some(full_path) = reconstruct_path(drive, parent_frn, &file_name, &dirs) {
            if Path::new(&full_path).is_file() {
                out.push(make_candidate(full_path, "ntfs_mft"));
            }
        }
    }
    Ok(out)
}

fn should_skip_dir_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    IGNORED_DIRS.iter().any(|ignored| *ignored == lower)
}

pub fn scan_roots_pruned(roots: Vec<PathBuf>, timeout: Duration) -> Vec<GameScanCandidate> {
    if roots.is_empty() {
        return Vec::new();
    }
    let deadline = Instant::now() + timeout;
    let timed_out = AtomicBool::new(false);
    let queue: Mutex<(VecDeque<PathBuf>, usize)> = Mutex::new((roots.into_iter().collect(), 0));
    let found: Mutex<Vec<GameScanCandidate>> = Mutex::new(Vec::new());
    let worker_count = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 8))
        .unwrap_or(4);

    std::thread::scope(|s| {
        for _ in 0..worker_count {
            s.spawn(|| loop {
                if Instant::now() >= deadline {
                    timed_out.store(true, Ordering::Relaxed);
                    break;
                }
                let dir = {
                    let Ok(mut state) = queue.lock() else {
                        break;
                    };
                    if let Some(next) = state.0.pop_front() {
                        state.1 += 1;
                        Some(next)
                    } else if state.1 == 0 {
                        None
                    } else {
                        drop(state);
                        std::thread::yield_now();
                        continue;
                    }
                };
                let Some(dir) = dir else {
                    break;
                };

                let mut subdirs = Vec::new();
                let mut local_hits = Vec::new();
                if let Ok(entries) = fs::read_dir(&dir) {
                    for entry in entries.flatten() {
                        if timed_out.load(Ordering::Relaxed) {
                            break;
                        }
                        let Ok(meta) = entry.metadata() else {
                            continue;
                        };
                        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                            continue;
                        }
                        let name = entry.file_name();
                        let name_str = name.to_string_lossy();
                        if meta.is_dir() {
                            if !should_skip_dir_name(&name_str) {
                                subdirs.push(entry.path());
                            }
                        } else if meta.is_file() && is_game_exe_name(&name_str) {
                            let full = entry.path().to_string_lossy().to_string();
                            local_hits.push(make_candidate(full, "pruned_walk"));
                        }
                    }
                }

                if !local_hits.is_empty() {
                    if let Ok(mut out) = found.lock() {
                        out.extend(local_hits);
                    }
                }
                if let Ok(mut state) = queue.lock() {
                    state.0.extend(subdirs);
                    state.1 = state.1.saturating_sub(1);
                }
            });
        }
    });

    found.into_inner().unwrap_or_default()
}

fn dedup_and_rank(mut candidates: Vec<GameScanCandidate>) -> Vec<GameScanCandidate> {
    let mut seen: HashSet<String> = HashSet::new();
    candidates.retain(|c| seen.insert(c.path.to_ascii_lowercase()));
    candidates.sort_by(|a, b| {
        b.has_game_data
            .cmp(&a.has_game_data)
            .then_with(|| a.path.len().cmp(&b.path.len()))
            .then_with(|| a.path.to_ascii_lowercase().cmp(&b.path.to_ascii_lowercase()))
    });
    candidates
}

pub fn scan_local_direct() -> GameScanResult {
    let started = Instant::now();
    let elevated = is_process_elevated();
    let drives = find_fixed_drives();

    let per_drive: Mutex<(Vec<String>, Vec<String>, Vec<GameScanCandidate>)> =
        Mutex::new((Vec::new(), Vec::new(), Vec::new()));

    std::thread::scope(|s| {
        for drive in drives {
            let per_drive_ref = &per_drive;
            s.spawn(move || {
                if is_ntfs_volume(drive) {
                    match scan_drive_mft(drive) {
                        Ok(hits) => {
                            if let Ok(mut g) = per_drive_ref.lock() {
                                g.0.push(format!("{drive}:"));
                                g.2.extend(hits);
                            }
                            return;
                        }
                        Err(_) => {
                            // Fall through to pruned directory walk for this drive.
                        }
                    }
                }
                let hits = scan_roots_pruned(
                    vec![PathBuf::from(format!("{drive}:\\"))],
                    Duration::from_secs(FALLBACK_TIMEOUT_SECS),
                );
                if let Ok(mut g) = per_drive_ref.lock() {
                    g.1.push(format!("{drive}:"));
                    g.2.extend(hits);
                }
            });
        }
    });

    let (mut drives_mft, mut drives_fallback, raw_candidates) =
        per_drive.into_inner().unwrap_or_default();
    drives_mft.sort();
    drives_fallback.sort();
    let candidates = dedup_and_rank(raw_candidates);

    let method = match (!drives_mft.is_empty(), !drives_fallback.is_empty()) {
        (true, false) => "ntfs_mft",
        (true, true) => "hybrid",
        _ => "pruned_walk",
    }
    .to_string();

    GameScanResult {
        candidates,
        method,
        elapsed_ms: started.elapsed().as_millis() as u64,
        drives_mft,
        drives_fallback,
        uac_cancelled: false,
        elevated,
    }
}

fn spawn_elevated_scan() -> Result<GameScanResult, bool> {
    let exe = env::current_exe().map_err(|_| false)?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let temp_json = env::temp_dir().join(format!(
        "spindle_mft_scan_{}_{}.json",
        std::process::id(),
        stamp
    ));
    let verb = to_wide_null("runas");
    let exe_w = to_wide_null(&exe.to_string_lossy());
    let params_w = to_wide_null(&format!("--scan-game-exe \"{}\"", temp_json.to_string_lossy()));

    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = SEE_MASK_NOCLOSEPROCESS;
    sei.lpVerb = verb.as_ptr();
    sei.lpFile = exe_w.as_ptr();
    sei.lpParameters = params_w.as_ptr();
    sei.nShow = SW_HIDE;

    let ok = unsafe { ShellExecuteExW(&mut sei) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        let _ = fs::remove_file(&temp_json);
        return Err(err == ERROR_CANCELLED);
    }

    if !sei.hProcess.is_null() {
        let _guard = HandleGuard(sei.hProcess);
        let wait_res = unsafe { WaitForSingleObject(sei.hProcess, ELEVATED_WAIT_MS) };
        if wait_res != WAIT_OBJECT_0 {
            let _ = fs::remove_file(&temp_json);
            return Err(false);
        }
    }

    let raw = fs::read_to_string(&temp_json).map_err(|_| {
        let _ = fs::remove_file(&temp_json);
        false
    })?;
    let _ = fs::remove_file(&temp_json);
    serde_json::from_str::<GameScanResult>(&raw).map_err(|_| false)
}

pub fn scan_with_optional_elevation(allow_elevate: bool) -> GameScanResult {
    if is_process_elevated() || !allow_elevate {
        return scan_local_direct();
    }

    let has_ntfs = find_fixed_drives().into_iter().any(is_ntfs_volume);
    if !has_ntfs {
        return scan_local_direct();
    }

    match spawn_elevated_scan() {
        Ok(res) => res,
        Err(cancelled) => {
            let mut fallback = scan_local_direct();
            fallback.uac_cancelled = cancelled;
            fallback
        }
    }
}

pub fn run_cli_scan_to_file(out_path: &str) -> i32 {
    let result = scan_local_direct();
    let json = match serde_json::to_string(&result) {
        Ok(s) => s,
        Err(_) => return 1,
    };
    let target = Path::new(out_path);
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    if fs::write(target, json).is_err() {
        return 1;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_utf16_bytes(s: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(s.len() * 2);
        for unit in s.encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out
    }

    fn append_usn_v2(buf: &mut Vec<u8>, frn: u64, parent_frn: u64, attrs: u32, name: &str) {
        let name_bytes = encode_utf16_bytes(name);
        let raw_len = 60 + name_bytes.len();
        let rec_len = (raw_len + 7) & !7;
        let mut rec = vec![0u8; rec_len];
        rec[0..4].copy_from_slice(&(rec_len as u32).to_le_bytes());
        rec[4..6].copy_from_slice(&2u16.to_le_bytes()); // MajorVersion = 2
        rec[6..8].copy_from_slice(&0u16.to_le_bytes()); // MinorVersion = 0
        rec[8..16].copy_from_slice(&frn.to_le_bytes());
        rec[16..24].copy_from_slice(&parent_frn.to_le_bytes());
        rec[52..56].copy_from_slice(&attrs.to_le_bytes());
        rec[56..58].copy_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        rec[58..60].copy_from_slice(&60u16.to_le_bytes());
        rec[60..60 + name_bytes.len()].copy_from_slice(&name_bytes);
        buf.extend_from_slice(&rec);
    }

    #[test]
    fn matches_yuanshen_utf16_case_insensitively() {
        assert!(is_yuanshen_utf16_bytes(&encode_utf16_bytes("YuanShen.exe")));
        assert!(is_yuanshen_utf16_bytes(&encode_utf16_bytes("yuanshen.exe")));
        assert!(is_yuanshen_utf16_bytes(&encode_utf16_bytes("YUANSHEN.EXE")));
        assert!(!is_yuanshen_utf16_bytes(&encode_utf16_bytes("YuanShen.ex")));
        assert!(!is_yuanshen_utf16_bytes(&encode_utf16_bytes("launcher.exe")));
        assert!(!is_yuanshen_utf16_bytes(&encode_utf16_bytes("YuanShen_Data")));
        assert!(is_yuanshen_utf16_bytes(&encode_utf16_bytes("GenshinImpact.exe")));
        assert!(is_yuanshen_utf16_bytes(&encode_utf16_bytes("genshinimpact.exe")));
        assert!(!is_yuanshen_utf16_bytes(&encode_utf16_bytes("GenshinImpact_Data")));
    }

    #[test]
    fn parses_usn_record_v2_buffer_and_reconstructs_paths() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&999u64.to_le_bytes()); // next FRN
        append_usn_v2(&mut buf, 10, ROOT_FRN, FILE_ATTRIBUTE_DIRECTORY, "Games");
        append_usn_v2(&mut buf, 11, 10, FILE_ATTRIBUTE_DIRECTORY, "Genshin Impact Game");
        append_usn_v2(&mut buf, 12, 11, 0x20, "YuanShen.exe");
        append_usn_v2(&mut buf, 13, 11, 0x20, "other.exe");
        // Recycled copy should be filtered out
        append_usn_v2(&mut buf, 20, ROOT_FRN, FILE_ATTRIBUTE_DIRECTORY, "$Recycle.Bin");
        append_usn_v2(&mut buf, 21, 20, 0x20, "YuanShen.exe");

        let mut dirs = HashMap::new();
        let mut matches = Vec::new();
        let next = parse_usn_v2_buffer(&buf, &mut dirs, &mut matches);
        assert_eq!(next, Some(999));
        assert_eq!(matches.len(), 2);

        let paths: Vec<String> = matches
            .iter()
            .filter_map(|(parent, name)| reconstruct_path('D', *parent, name, &dirs))
            .collect();
        assert_eq!(paths, vec![r"D:\Games\Genshin Impact Game\YuanShen.exe"]);
    }

    #[test]
    fn pruned_parallel_scan_finds_yuanshen_and_skips_ignored_dirs() {
        let base = env::temp_dir().join(format!(
            "spindle_scan_test_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        let _ = fs::remove_dir_all(&base);
        let good_dir = base.join("Games").join("Genshin Impact Game");
        let good_data = good_dir.join("YuanShen_Data");
        let ignored_dir = base.join("node_modules").join("fake");
        fs::create_dir_all(&good_data).unwrap();
        fs::create_dir_all(&ignored_dir).unwrap();
        let good_exe = good_dir.join("YuanShen.exe");
        let ignored_exe = ignored_dir.join("YuanShen.exe");
        fs::write(&good_exe, b"stub").unwrap();
        fs::write(&ignored_exe, b"stub").unwrap();

        let hits = dedup_and_rank(scan_roots_pruned(vec![base.clone()], Duration::from_secs(5)));
        assert_eq!(hits.len(), 1);
        assert!(hits[0].has_game_data);
        assert_eq!(hits[0].source, "pruned_walk");
        assert!(hits[0].path.ends_with(r"Games\Genshin Impact Game\YuanShen.exe"));

        let _ = fs::remove_dir_all(&base);
    }
}
