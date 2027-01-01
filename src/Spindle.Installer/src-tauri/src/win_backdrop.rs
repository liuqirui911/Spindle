use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use tauri::WebviewWindow;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

// Win11 dwmapi attribute constants.
const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
const DWMWCP_ROUND: u32 = 2;
const DWMSBT_MAINWINDOW: u32 = 2; // Mica

const WEBVIEW2_CLIENT_GUID: &str = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";

pub fn windows_build_number() -> u32 {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let Ok(cv) = hklm.open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion") else {
        return 0;
    };
    let build_str: String = cv.get_value("CurrentBuildNumber").unwrap_or_default();
    build_str.trim().parse::<u32>().unwrap_or(0)
}

pub fn os_display_name() -> String {
    let build = windows_build_number();
    if build >= 22000 {
        format!("Windows 11 (Build {build})")
    } else if build > 0 {
        format!("Windows 10 (Build {build})")
    } else {
        "Windows x64".to_string()
    }
}

pub fn is_windows_11() -> bool {
    windows_build_number() >= 22000
}

pub fn system_prefers_dark() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(key) =
        hkcu.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
    else {
        return true;
    };
    let apps_use_light: u32 = key.get_value("AppsUseLightTheme").unwrap_or(0);
    apps_use_light == 0
}

pub fn apply_window_backdrop(window: &WebviewWindow, dark_override: Option<bool>) -> bool {
    let Ok(hwnd) = window.hwnd() else {
        return false;
    };
    let build = windows_build_number();
    let dark: i32 = if dark_override.unwrap_or_else(system_prefers_dark) {
        1
    } else {
        0
    };

    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd.0 as _,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const i32 as _,
            std::mem::size_of::<i32>() as u32,
        );

        if build >= 22000 {
            let corner: u32 = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd.0 as _,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const u32 as _,
                std::mem::size_of::<u32>() as u32,
            );
        }

        if build >= 22621 {
            let backdrop: u32 = DWMSBT_MAINWINDOW;
            let hr = DwmSetWindowAttribute(
                hwnd.0 as _,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const u32 as _,
                std::mem::size_of::<u32>() as u32,
            );
            return hr == 0;
        }
    }
    false
}

pub fn detect_webview2_version() -> Option<String> {
    let candidates = [
        (
            HKEY_LOCAL_MACHINE,
            format!(r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_CLIENT_GUID}"),
        ),
        (
            HKEY_LOCAL_MACHINE,
            format!(r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_CLIENT_GUID}"),
        ),
        (
            HKEY_CURRENT_USER,
            format!(r"Software\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_CLIENT_GUID}"),
        ),
    ];

    for (root, subkey) in candidates {
        if let Ok(key) = RegKey::predef(root).open_subkey(&subkey) {
            if let Ok(ver) = key.get_value::<String, _>("pv") {
                let trimmed = ver.trim();
                if !trimmed.is_empty() && trimmed != "0.0.0.0" {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    None
}

pub fn query_free_space_bytes(path: &Path) -> Option<u64> {
    // Walk up until we find an existing directory (or drive root).
    let mut probe = path.to_path_buf();
    while !probe.exists() {
        if let Some(parent) = probe.parent() {
            if parent == probe {
                break;
            }
            probe = parent.to_path_buf();
        } else {
            break;
        }
    }
    let wide: Vec<u16> = OsStr::new(&probe)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut free_caller = 0u64;
    let mut total = 0u64;
    let mut total_free = 0u64;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_caller,
            &mut total,
            &mut total_free,
        )
    };
    if ok != 0 {
        Some(free_caller)
    } else {
        None
    }
}
