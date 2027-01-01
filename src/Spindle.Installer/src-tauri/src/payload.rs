use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const TRAILER_MAGIC: &[u8; 8] = b"SPNDLINS";
pub const TRAILER_VERSION: u32 = 1;
pub const TRAILER_SIZE: u64 = 88; // 8 magic + 4 ver + 8 off + 8 len + 32 sha256 + 28 version

#[derive(Debug, Clone)]
pub struct EmbeddedPayloadMeta {
    pub payload_offset: u64,
    pub payload_len: u64,
    pub payload_sha256: [u8; 32],
    pub version: String,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn parse_trailer(trailer: &[u8; TRAILER_SIZE as usize], file_len: u64) -> Option<EmbeddedPayloadMeta> {
    if &trailer[0..8] != TRAILER_MAGIC {
        return None;
    }
    let ver = u32::from_le_bytes(trailer[8..12].try_into().ok()?);
    if ver != TRAILER_VERSION {
        return None;
    }
    let payload_offset = u64::from_le_bytes(trailer[12..20].try_into().ok()?);
    let payload_len = u64::from_le_bytes(trailer[20..28].try_into().ok()?);
    let expected_end = payload_offset
        .checked_add(payload_len)?
        .checked_add(TRAILER_SIZE)?;
    if payload_len == 0 || expected_end != file_len {
        return None;
    }
    let mut payload_sha256 = [0u8; 32];
    payload_sha256.copy_from_slice(&trailer[28..60]);
    let ver_raw = &trailer[60..88];
    let ver_end = ver_raw.iter().position(|&b| b == 0).unwrap_or(ver_raw.len());
    let version = String::from_utf8_lossy(&ver_raw[..ver_end]).trim().to_string();

    Some(EmbeddedPayloadMeta {
        payload_offset,
        payload_len,
        payload_sha256,
        version,
    })
}

pub fn inspect_embedded_payload(exe_path: &Path) -> Option<EmbeddedPayloadMeta> {
    let mut file = File::open(exe_path).ok()?;
    let file_len = file.metadata().ok()?.len();
    if file_len < TRAILER_SIZE {
        return None;
    }
    file.seek(SeekFrom::End(-(TRAILER_SIZE as i64))).ok()?;
    let mut trailer = [0u8; TRAILER_SIZE as usize];
    file.read_exact(&mut trailer).ok()?;
    parse_trailer(&trailer, file_len)
}

pub fn extract_embedded_payload_to_temp(
    exe_path: &Path,
) -> Result<(PathBuf, EmbeddedPayloadMeta), String> {
    let meta = inspect_embedded_payload(exe_path)
        .ok_or_else(|| "安装程序缺少内置离线包，请重新从 GitHub Releases 下载完整安装包。".to_string())?;
    let mut src = File::open(exe_path).map_err(|e| format!("打开安装程序失败: {e}"))?;
    src.seek(SeekFrom::Start(meta.payload_offset))
        .map_err(|e| format!("定位内置离线包失败: {e}"))?;

    let out_path = std::env::temp_dir().join(format!("spindle-payload-{}.zip", now_ms()));
    let mut dst = File::create(&out_path).map_err(|e| format!("创建临时文件失败: {e}"))?;

    let mut hasher = Sha256::new();
    let mut remaining = meta.payload_len;
    let mut buf = [0u8; 64 * 1024];
    while remaining > 0 {
        let to_read = (remaining as usize).min(buf.len());
        let n = src
            .read(&mut buf[..to_read])
            .map_err(|e| format!("读取内置离线包失败: {e}"))?;
        if n == 0 {
            let _ = fs::remove_file(&out_path);
            return Err("内置离线包已截断或损坏。".to_string());
        }
        dst.write_all(&buf[..n])
            .map_err(|e| format!("写入临时离线包失败: {e}"))?;
        hasher.update(&buf[..n]);
        remaining -= n as u64;
    }
    dst.flush().map_err(|e| format!("刷新临时离线包失败: {e}"))?;
    drop(dst);

    let actual_sha: [u8; 32] = hasher.finalize().into();
    if actual_sha != meta.payload_sha256 {
        let _ = fs::remove_file(&out_path);
        return Err(format!(
            "内置离线包 SHA-256 校验失败：期望 {}，实际 {}",
            hex::encode(meta.payload_sha256),
            hex::encode(actual_sha)
        ));
    }

    Ok((out_path, meta))
}

/// Copies only the bare installer executable stub (stripping any appended payload)
/// so `<install_dir>\SpindleUninstall.exe` stays small and never duplicates the archive.
pub fn write_bare_uninstaller(self_exe: &Path, dst_exe: &Path) -> Result<(), String> {
    if let Some(meta) = inspect_embedded_payload(self_exe) {
        let mut src = File::open(self_exe).map_err(|e| format!("读取安装程序失败: {e}"))?;
        let mut dst = File::create(dst_exe).map_err(|e| format!("创建卸载程序失败: {e}"))?;
        let mut remaining = meta.payload_offset;
        let mut buf = [0u8; 64 * 1024];
        while remaining > 0 {
            let to_read = (remaining as usize).min(buf.len());
            let n = src
                .read(&mut buf[..to_read])
                .map_err(|e| format!("复制卸载程序失败: {e}"))?;
            if n == 0 {
                break;
            }
            dst.write_all(&buf[..n])
                .map_err(|e| format!("写入卸载程序失败: {e}"))?;
            remaining -= n as u64;
        }
        dst.flush().map_err(|e| format!("刷新卸载程序失败: {e}"))?;
        Ok(())
    } else {
        fs::copy(self_exe, dst_exe)
            .map(|_| ())
            .map_err(|e| format!("复制卸载程序失败: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_packed_fixture(name: &str, stub: &[u8], payload: &[u8], version: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("spindle_payload_{name}_{}.exe", now_ms()));
        let mut f = File::create(&path).unwrap();
        f.write_all(stub).unwrap();
        f.write_all(payload).unwrap();

        let digest: [u8; 32] = Sha256::digest(payload).into();
        let mut trailer = [0u8; TRAILER_SIZE as usize];
        trailer[0..8].copy_from_slice(TRAILER_MAGIC);
        trailer[8..12].copy_from_slice(&TRAILER_VERSION.to_le_bytes());
        trailer[12..20].copy_from_slice(&(stub.len() as u64).to_le_bytes());
        trailer[20..28].copy_from_slice(&(payload.len() as u64).to_le_bytes());
        trailer[28..60].copy_from_slice(&digest);
        let vb = version.as_bytes();
        let n = vb.len().min(28);
        trailer[60..60 + n].copy_from_slice(&vb[..n]);
        f.write_all(&trailer).unwrap();
        f.flush().unwrap();
        path
    }

    #[test]
    fn roundtrips_embedded_payload_and_strips_uninstaller() {
        let stub = b"MZ-FAKE-STUB-BYTES-1234";
        let payload = b"PK\x03\x04fake-launcher-zip-contents";
        let packed = build_packed_fixture("roundtrip", stub, payload, "0.1.0");

        let meta = inspect_embedded_payload(&packed).expect("meta");
        assert_eq!(meta.version, "0.1.0");
        assert_eq!(meta.payload_offset, stub.len() as u64);
        assert_eq!(meta.payload_len, payload.len() as u64);

        let (extracted, _) = extract_embedded_payload_to_temp(&packed).expect("extract");
        assert_eq!(fs::read(&extracted).unwrap(), payload);

        let uninst = packed.with_extension("uninst.exe");
        write_bare_uninstaller(&packed, &uninst).expect("strip");
        assert_eq!(fs::read(&uninst).unwrap(), stub);

        let _ = fs::remove_file(&packed);
        let _ = fs::remove_file(&extracted);
        let _ = fs::remove_file(&uninst);
    }

    #[test]
    fn rejects_corrupted_payload_sha256() {
        let packed = build_packed_fixture("corrupt", b"STUB", b"ORIGINAL-DATA", "0.1.0");
        let mut bytes = fs::read(&packed).unwrap();
        bytes[4] ^= 0xFF; // corrupt first payload byte
        fs::write(&packed, &bytes).unwrap();

        assert!(extract_embedded_payload_to_temp(&packed).is_err());
        let _ = fs::remove_file(&packed);
    }
}
