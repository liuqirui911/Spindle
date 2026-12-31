use sha2::{Digest, Sha256};
use spindle_bridge_mys::parse_game_qr_url;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use winreg::enums::{RegType, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
use winreg::{RegKey, RegValue};

const GENSHIN_REG_SUBKEY: &str = "Software\\miHoYo\\原神";
const GENSHIN_ADL_PREFIX: &str = "MIHOYOSDK_ADL_";
/// Logged-out empty stubs are 24-25 bytes (`MIHOYOSDK_ADL_0` / `MIHOYOSDK_ADL_PROD_CN_*`).
/// Real authenticated SDK blobs are significantly larger.
const MIN_LOGGED_IN_ADL_BYTES: usize = 64;

/// Return true only when at least one `MIHOYOSDK_ADL_*` entry looks like a real logged-in token
/// rather than a 24/25-byte logged-out placeholder stub.
pub fn is_logged_in_adl_snapshot(entries: &BTreeMap<String, Vec<u8>>) -> bool {
    entries
        .values()
        .any(|bytes| bytes.len() >= MIN_LOGGED_IN_ADL_BYTES)
}

/// Compute a short, deterministic, non-reversible SHA-256 fingerprint across all ADL entries.
pub fn adl_snapshot_fingerprint(entries: &BTreeMap<String, Vec<u8>>) -> String {
    let mut hasher = Sha256::new();
    for (name, bytes) in entries {
        hasher.update(name.as_bytes());
        hasher.update([0u8]);
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    }
    let digest = hex::encode(hasher.finalize());
    digest[..16].to_string()
}

/// Read all `REG_BINARY` `MIHOYOSDK_ADL_*` values from `HKCU\Software\miHoYo\原神`.
/// Returns `Ok(None)` when absent or when only logged-out empty stubs (< 64 B) are present.
pub fn read_current_game_adl_snapshot() -> Result<Option<BTreeMap<String, Vec<u8>>>, String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(key) = hkcu.open_subkey_with_flags(GENSHIN_REG_SUBKEY, KEY_READ) else {
        return Ok(None);
    };
    let mut entries = BTreeMap::new();
    for item in key.enum_values() {
        let Ok((name, val)) = item else {
            continue;
        };
        if name.starts_with(GENSHIN_ADL_PREFIX)
            && val.vtype == RegType::REG_BINARY
            && !val.bytes.is_empty()
        {
            entries.insert(name, val.bytes);
        }
    }
    if is_logged_in_adl_snapshot(&entries) {
        Ok(Some(entries))
    } else {
        Ok(None)
    }
}

/// Return the fingerprint of the current logged-in registry ADL snapshot, if valid.
pub fn current_game_adl_fingerprint() -> Option<String> {
    read_current_game_adl_snapshot()
        .ok()
        .flatten()
        .map(|m| adl_snapshot_fingerprint(&m))
}

/// Write a saved multi-key `MIHOYOSDK_ADL_*` snapshot to `HKCU\Software\miHoYo\原神`.
/// Refuses logged-out stubs and refuses to write while `YuanShen.exe` is running.
pub fn write_game_adl_snapshot(entries: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    if !is_logged_in_adl_snapshot(entries) {
        return Err("游戏登录态快照无效（为空或仅为已登出占位值）".to_string());
    }
    let running = crate::discovery::find_running_yuanshen();
    if !running.is_empty() {
        return Err(format!(
            "原神正在运行（PID {}），请先关闭游戏再切换登录态",
            running
                .iter()
                .map(|p| p.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey_with_flags(GENSHIN_REG_SUBKEY, KEY_READ | KEY_WRITE)
        .map_err(|e| format!("打开原神注册表项失败: {e}"))?;

    // Remove stale `MIHOYOSDK_ADL_*` entries not present in the target snapshot.
    let existing_keys: Vec<String> = key
        .enum_values()
        .filter_map(|item| item.ok().map(|(name, _)| name))
        .filter(|name| name.starts_with(GENSHIN_ADL_PREFIX) && !entries.contains_key(name))
        .collect();
    for stale in existing_keys {
        let _ = key.delete_value(&stale);
    }

    for (name, bytes) in entries {
        if !name.starts_with(GENSHIN_ADL_PREFIX) {
            continue;
        }
        let val = RegValue {
            bytes: bytes.clone(),
            vtype: RegType::REG_BINARY,
        };
        key.set_raw_value(name, &val)
            .map_err(|e| format!("写入原神注册表项 {name} 失败: {e}"))?;
    }
    Ok(())
}

/// Decode a miHoYo/Miyoushe game login QR code URL from an 8-bit grayscale image.
pub fn decode_qr_from_luma(width: usize, height: usize, luma: &[u8]) -> Option<String> {
    if width < 21 || height < 21 || luma.len() < width * height {
        return None;
    }
    let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| {
        luma[y * width + x]
    });
    for grid in prepared.detect_grids() {
        if let Ok((_meta, content)) = grid.decode() {
            let trimmed = content.trim();
            if parse_game_qr_url(trimmed).is_ok() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn downscale_luma_2x(width: usize, height: usize, src: &[u8]) -> (usize, usize, Vec<u8>) {
    let nw = width / 2;
    let nh = height / 2;
    let mut dst = Vec::with_capacity(nw * nh);
    for y in 0..nh {
        let sy = y * 2;
        for x in 0..nw {
            let sx = x * 2;
            let a = src[sy * width + sx] as u32;
            let b = src[sy * width + sx + 1] as u32;
            let c = src[(sy + 1) * width + sx] as u32;
            let d = src[(sy + 1) * width + sx + 1] as u32;
            dst.push(((a + b + c + d) / 4) as u8);
        }
    }
    (nw, nh, dst)
}

#[cfg(windows)]
mod screen_capture {
    use std::ptr;
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        SRCCOPY,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetSystemMetrics, GetWindowRect, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };

    struct FindWindowCtx {
        pids: Vec<u32>,
        best_rect: Option<(i32, i32, i32, i32)>,
        best_area: i64,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam as *mut FindWindowCtx);
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if !ctx.pids.contains(&pid) {
            return 1;
        }
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut r) == 0 {
            return 1;
        }
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        let area = (w as i64) * (h as i64);
        if w >= 200 && h >= 200 && area > ctx.best_area {
            ctx.best_area = area;
            ctx.best_rect = Some((r.left, r.top, w, h));
        }
        1
    }

    pub fn capture_rect_luma(
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Result<(usize, usize, Vec<u8>), String> {
        if width <= 0 || height <= 0 {
            return Err("无效截图区域".to_string());
        }
        unsafe {
            let hdc_screen = GetDC(ptr::null_mut());
            if hdc_screen.is_null() {
                return Err("GetDC 失败".to_string());
            }
            let hdc_mem = CreateCompatibleDC(hdc_screen);
            if hdc_mem.is_null() {
                ReleaseDC(ptr::null_mut(), hdc_screen);
                return Err("CreateCompatibleDC 失败".to_string());
            }
            let hbmp = CreateCompatibleBitmap(hdc_screen, width, height);
            if hbmp.is_null() {
                DeleteDC(hdc_mem);
                ReleaseDC(ptr::null_mut(), hdc_screen);
                return Err("CreateCompatibleBitmap 失败".to_string());
            }
            let old = SelectObject(hdc_mem, hbmp);
            let ok = BitBlt(hdc_mem, 0, 0, width, height, hdc_screen, x, y, SRCCOPY);
            if ok == 0 {
                SelectObject(hdc_mem, old);
                DeleteObject(hbmp);
                DeleteDC(hdc_mem);
                ReleaseDC(ptr::null_mut(), hdc_screen);
                return Err("BitBlt 屏幕截图失败".to_string());
            }

            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height, // top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [std::mem::zeroed(); 1],
            };

            let pixel_count = (width as usize) * (height as usize);
            let mut bgra = vec![0u8; pixel_count * 4];
            let rows = GetDIBits(
                hdc_mem,
                hbmp,
                0,
                height as u32,
                bgra.as_mut_ptr() as *mut _,
                &mut bmi,
                DIB_RGB_COLORS,
            );

            SelectObject(hdc_mem, old);
            DeleteObject(hbmp);
            DeleteDC(hdc_mem);
            ReleaseDC(ptr::null_mut(), hdc_screen);

            if rows == 0 {
                return Err("GetDIBits 读取像素失败".to_string());
            }

            let mut luma = Vec::with_capacity(pixel_count);
            for px in bgra.chunks_exact(4) {
                let b = px[0] as u32;
                let g = px[1] as u32;
                let r = px[2] as u32;
                luma.push(((r * 77 + g * 150 + b * 29) >> 8) as u8);
            }
            Ok((width as usize, height as usize, luma))
        }
    }

    pub fn genshin_window_rect(pids: &[u32]) -> Option<(i32, i32, i32, i32)> {
        if pids.is_empty() {
            return None;
        }
        let mut ctx = FindWindowCtx {
            pids: pids.to_vec(),
            best_rect: None,
            best_area: 0,
        };
        unsafe {
            EnumWindows(Some(enum_cb), (&mut ctx as *mut FindWindowCtx) as LPARAM);
        }
        ctx.best_rect
    }

    pub fn virtual_screen_rect() -> (i32, i32, i32, i32) {
        unsafe {
            let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
            (x, y, w, h)
        }
    }
}

/// Capture the Genshin window (or full desktop) once and attempt to decode a game login QR code.
pub fn capture_and_find_game_qr_once() -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        let mut rects = Vec::new();
        let pids = crate::discovery::find_running_yuanshen();
        if let Some(win_rect) = screen_capture::genshin_window_rect(&pids) {
            rects.push(win_rect);
        }
        let desk_rect = screen_capture::virtual_screen_rect();
        if !rects.contains(&desk_rect) {
            rects.push(desk_rect);
        }

        for (x, y, w, h) in rects {
            let Ok((uw, uh, luma)) = screen_capture::capture_rect_luma(x, y, w, h) else {
                continue;
            };
            if let Some(found) = decode_qr_from_luma(uw, uh, &luma) {
                return Ok(Some(found));
            }
            if uw >= 1600 && uh >= 900 {
                let (dw, dh, small) = downscale_luma_2x(uw, uh, &luma);
                if let Some(found) = decode_qr_from_luma(dw, dh, &small) {
                    return Ok(Some(found));
                }
            }
        }
        Ok(None)
    }
    #[cfg(not(windows))]
    {
        Err("当前平台不支持屏幕二维码识别".to_string())
    }
}

/// Poll the screen for up to `timeout_secs` until a valid miHoYo game login QR code appears.
pub async fn watch_screen_for_game_qr(timeout_secs: u64) -> Result<String, String> {
    let clamped = timeout_secs.clamp(2, 60);
    let deadline = Instant::now() + Duration::from_secs(clamped);
    loop {
        let found = tauri::async_runtime::spawn_blocking(capture_and_find_game_qr_once)
            .await
            .map_err(|e| format!("截图识别任务失败: {e}"))??;
        if let Some(url) = found {
            return Ok(url);
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "在 {clamped} 秒内未在屏幕上识别到原神登录二维码，请切到游戏二维码登录界面后重试，或手动粘贴二维码链接"
            ));
        }
        tokio::time::sleep(Duration::from_millis(600)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rasterize_svg_to_luma(svg: &str, scale: usize) -> (usize, usize, Vec<u8>) {
        // Parse viewBox="0 0 N N" and dark <rect x="X" y="Y" width="1" height="1" fill="#000000"/>
        let vb_marker = "viewBox=\"0 0 ";
        let vb_start = svg.find(vb_marker).expect("viewBox") + vb_marker.len();
        let vb_rest = &svg[vb_start..];
        let total: usize = vb_rest
            .split_whitespace()
            .next()
            .expect("total")
            .parse()
            .expect("parse total");
        let size = total * scale;
        let mut luma = vec![255u8; size * size];
        let mut cursor = 0usize;
        while let Some(rel) = svg[cursor..].find("<rect x=\"") {
            let start = cursor + rel + "<rect x=\"".len();
            let rest = &svg[start..];
            let x_end = rest.find('"').unwrap();
            let x: usize = rest[..x_end].parse().unwrap();
            let y_marker = "y=\"";
            let y_start = rest.find(y_marker).unwrap() + y_marker.len();
            let y_end = rest[y_start..].find('"').unwrap() + y_start;
            let y: usize = rest[y_start..y_end].parse().unwrap();
            for dy in 0..scale {
                for dx in 0..scale {
                    let px = x * scale + dx;
                    let py = y * scale + dy;
                    luma[py * size + px] = 0;
                }
            }
            cursor = start + x_end;
        }
        (size, size, luma)
    }

    #[test]
    fn rejects_logged_out_adl_stubs_and_hashes_multi_key_snapshots() {
        let mut stubs = BTreeMap::new();
        stubs.insert("MIHOYOSDK_ADL_0".to_string(), vec![b'A'; 24]);
        stubs.insert(
            "MIHOYOSDK_ADL_PROD_CN_h3123967166".to_string(),
            vec![b'B'; 25],
        );
        assert!(!is_logged_in_adl_snapshot(&stubs));

        let mut real = stubs.clone();
        real.insert("MIHOYOSDK_ADL_0".to_string(), vec![b'X'; 256]);
        assert!(is_logged_in_adl_snapshot(&real));

        let fp1 = adl_snapshot_fingerprint(&real);
        let fp2 = adl_snapshot_fingerprint(&real);
        assert_eq!(fp1.len(), 16);
        assert_eq!(fp1, fp2);

        real.insert("MIHOYOSDK_ADL_0".to_string(), vec![b'Y'; 256]);
        assert_ne!(fp1, adl_snapshot_fingerprint(&real));
    }

    #[test]
    fn decodes_rendered_mihoyo_qr_url_from_luma() {
        let url = "https://user.mihoyo.com/qr_code_in_game.html?app_id=4&biz_key=hk4e_cn&ticket=tkt_roundtrip_42";
        let svg = spindle_bridge_mys::render_qr_svg(url, 300).expect("render svg");
        let (w, h, luma) = rasterize_svg_to_luma(&svg, 6);
        let decoded = decode_qr_from_luma(w, h, &luma).expect("decoded url");
        assert_eq!(decoded, url);
    }

    #[test]
    fn ignores_non_mihoyo_qr_urls() {
        let svg = spindle_bridge_mys::render_qr_svg("https://example.com/not-mihoyo", 300)
            .expect("render svg");
        let (w, h, luma) = rasterize_svg_to_luma(&svg, 6);
        assert!(decode_qr_from_luma(w, h, &luma).is_none());
    }
}
