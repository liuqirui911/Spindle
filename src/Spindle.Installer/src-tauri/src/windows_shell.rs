use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const UNINSTALL_REG_PATH_HKLM: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Spindle";
const UNINSTALL_REG_PATH_HKCU: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Spindle";
pub const UNINSTALLER_EXE_NAME: &str = "SpindleUninstall.exe";

pub fn default_install_dir() -> PathBuf {
    let base = std::env::var_os("ProgramFiles")
        .or_else(|| std::env::var_os("PROGRAMFILES"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    base.join("Spindle")
}

fn legacy_local_install_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("Programs").join("Spindle"))
}

pub fn launcher_app_data_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public\AppData\Roaming"))
        .join("SpindleLauncher")
}

pub fn desktop_shortcut_path() -> Option<PathBuf> {
    dirs::desktop_dir().map(|d| d.join("Spindle.lnk"))
}

pub fn start_menu_shortcut_path() -> Option<PathBuf> {
    dirs::config_dir().map(|roaming| {
        roaming
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Spindle.lnk")
    })
}

fn ps_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn encode_utf16le_base64(script: &str) -> String {
    let bytes: Vec<u8> = script
        .encode_utf16()
        .flat_map(|unit| unit.to_le_bytes())
        .collect();
    BASE64.encode(bytes)
}

fn build_shortcut_script(
    lnk_path: &Path,
    target_exe: &Path,
    working_dir: &Path,
    description: &str,
) -> String {
    let lnk = ps_single_quote(&lnk_path.to_string_lossy());
    let target = ps_single_quote(&target_exe.to_string_lossy());
    let work = ps_single_quote(&working_dir.to_string_lossy());
    let desc = ps_single_quote(description);
    format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $s = $ws.CreateShortcut({lnk}); \
         $s.TargetPath = {target}; \
         $s.WorkingDirectory = {work}; \
         $s.IconLocation = {target} + ',0'; \
         $s.Description = {desc}; \
         $s.Save();"
    )
}

pub fn create_shortcut(
    lnk_path: &Path,
    target_exe: &Path,
    working_dir: &Path,
    description: &str,
) -> Result<(), String> {
    if let Some(parent) = lnk_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("创建快捷方式目录失败 {}: {e}", parent.display()))?;
    }
    let script = build_shortcut_script(lnk_path, target_exe, working_dir, description);
    let encoded = encode_utf16le_base64(&script);
    let output = Command::new("powershell.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &encoded,
        ])
        .output()
        .map_err(|e| format!("调用 PowerShell 创建快捷方式失败: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("创建快捷方式失败 {}: {}", lnk_path.display(), stderr.trim()));
    }
    Ok(())
}

pub fn remove_shortcuts() {
    if let Some(p) = desktop_shortcut_path() {
        let _ = std::fs::remove_file(p);
    }
    if let Some(p) = start_menu_shortcut_path() {
        let _ = std::fs::remove_file(p);
    }
}

fn write_uninstall_values(
    key: &RegKey,
    install_dir: &Path,
    version: &str,
    uninstaller_exe: &Path,
    launcher_exe: &Path,
    estimated_size_kb: u32,
) -> Result<(), String> {
    let display_ver = version.trim_start_matches("launcher-").trim_start_matches('v');
    let uninstall_cmd = format!("\"{}\" --uninstall", uninstaller_exe.display());
    let quiet_cmd = format!("\"{}\" --uninstall --quiet", uninstaller_exe.display());

    key.set_value("DisplayName", &"Spindle")
        .map_err(|e| e.to_string())?;
    key.set_value("DisplayVersion", &display_ver)
        .map_err(|e| e.to_string())?;
    key.set_value("Publisher", &"Spindle Contributors")
        .map_err(|e| e.to_string())?;
    key.set_value("InstallLocation", &install_dir.to_string_lossy().to_string())
        .map_err(|e| e.to_string())?;
    key.set_value("DisplayIcon", &launcher_exe.to_string_lossy().to_string())
        .map_err(|e| e.to_string())?;
    key.set_value("UninstallString", &uninstall_cmd)
        .map_err(|e| e.to_string())?;
    key.set_value("QuietUninstallString", &quiet_cmd)
        .map_err(|e| e.to_string())?;
    key.set_value("NoModify", &1u32)
        .map_err(|e| e.to_string())?;
    key.set_value("NoRepair", &0u32)
        .map_err(|e| e.to_string())?;
    key.set_value("EstimatedSize", &estimated_size_kb)
        .map_err(|e| e.to_string())?;
    key.set_value("URLInfoAbout", &"https://github.com/Spindle-Genshin/Spindle")
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn register_uninstall_entry(
    install_dir: &Path,
    version: &str,
    uninstaller_exe: &Path,
    launcher_exe: &Path,
    estimated_size_kb: u32,
) -> Result<(), String> {
    // Prefer HKLM for Program Files installs when elevated; fall back to HKCU otherwise.
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    if let Ok((key, _)) = hklm.create_subkey(UNINSTALL_REG_PATH_HKLM) {
        return write_uninstall_values(
            &key,
            install_dir,
            version,
            uninstaller_exe,
            launcher_exe,
            estimated_size_kb,
        );
    }

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(UNINSTALL_REG_PATH_HKCU)
        .map_err(|e| format!("写入卸载注册表失败: {e}"))?;
    write_uninstall_values(
        &key,
        install_dir,
        version,
        uninstaller_exe,
        launcher_exe,
        estimated_size_kb,
    )
}

pub fn read_installed_location() -> Option<(PathBuf, Option<String>)> {
    for (root, path) in [
        (HKEY_LOCAL_MACHINE, UNINSTALL_REG_PATH_HKLM),
        (HKEY_CURRENT_USER, UNINSTALL_REG_PATH_HKCU),
    ] {
        if let Ok(key) = RegKey::predef(root).open_subkey(path) {
            if let Ok(loc) = key.get_value::<String, _>("InstallLocation") {
                let p = PathBuf::from(loc.trim());
                if p.join("Spindle.exe").is_file() {
                    let ver = key.get_value::<String, _>("DisplayVersion").ok();
                    return Some((p, ver));
                }
            }
        }
    }
    let pf = default_install_dir();
    if pf.join("Spindle.exe").is_file() {
        return Some((pf, None));
    }
    if let Some(legacy) = legacy_local_install_dir() {
        if legacy.join("Spindle.exe").is_file() {
            return Some((legacy, None));
        }
    }
    None
}

pub fn unregister_uninstall_entry() {
    let _ = RegKey::predef(HKEY_LOCAL_MACHINE).delete_subkey_all(UNINSTALL_REG_PATH_HKLM);
    let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(UNINSTALL_REG_PATH_HKCU);
}

/// Grant BUILTIN\Users (SID *S-1-5-32-545) modify permission on `<install_dir>\runtime`
/// so unelevated Spindle.exe can download/update Runtime and install mods without UAC.
pub fn grant_users_modify_acl(dir: &Path) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }
    let output = Command::new("icacls.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .arg(dir)
        .args(["/grant", "*S-1-5-32-545:(OI)(CI)M", "/T", "/Q"])
        .output()
        .map_err(|e| format!("调用 icacls 失败: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "设置 runtime 目录权限失败（{}）：{}",
            dir.display(),
            stderr.trim()
        ));
    }
    Ok(())
}

pub fn is_process_running(target_exe_name: &str) -> bool {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return false;
    }
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..unsafe { std::mem::zeroed() }
    };
    let mut found = false;
    if unsafe { Process32FirstW(snapshot, &mut entry) } != 0 {
        loop {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = OsString::from_wide(&entry.szExeFile[..len])
                .to_string_lossy()
                .to_string();
            if name.eq_ignore_ascii_case(target_exe_name) {
                found = true;
                break;
            }
            if unsafe { Process32NextW(snapshot, &mut entry) } == 0 {
                break;
            }
        }
    }
    unsafe { CloseHandle(snapshot) };
    found
}

pub fn schedule_self_cleanup_dir(dir: &Path) -> Result<(), String> {
    let dir_quoted = ps_single_quote(&dir.to_string_lossy());
    let script = format!(
        "Start-Sleep -Milliseconds 1400; \
         for ($i = 0; $i -lt 10; $i++) {{ \
           if (-not (Test-Path -LiteralPath {dir_quoted})) {{ break }}; \
           Remove-Item -LiteralPath {dir_quoted} -Recurse -Force -ErrorAction SilentlyContinue; \
           Start-Sleep -Milliseconds 400; \
         }}"
    );
    let encoded = encode_utf16le_base64(&script);
    Command::new("powershell.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &encoded,
        ])
        .spawn()
        .map_err(|e| format!("启动延迟清理失败: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_single_quotes_in_shortcut_script() {
        let script = build_shortcut_script(
            Path::new(r"C:\Users\O'Brien\Desktop\Spindle.lnk"),
            Path::new(r"D:\Program's\Spindle\Spindle.exe"),
            Path::new(r"D:\Program's\Spindle"),
            "Spindle Launcher",
        );
        assert!(script.contains("'C:\\Users\\O''Brien\\Desktop\\Spindle.lnk'"));
        assert!(script.contains("'D:\\Program''s\\Spindle\\Spindle.exe'"));
        assert!(!encode_utf16le_base64(&script).is_empty());
    }
}
