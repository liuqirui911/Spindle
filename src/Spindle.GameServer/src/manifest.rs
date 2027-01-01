use crate::net::{HttpClient, ManifestEntry};
use prost::Message;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const MAX_MANIFEST_COMPRESSED: u64 = 64 * 1024 * 1024;
const MAX_MANIFEST_RAW: u64 = 512 * 1024 * 1024;

#[derive(Clone, PartialEq, Message)]
pub struct ProtoChunk {
    #[prost(string, tag = "1")]
    pub id: String,
    #[prost(string, tag = "2")]
    pub checksum: String,
    #[prost(uint64, tag = "3")]
    pub offset: u64,
    #[prost(uint64, tag = "4")]
    pub compressed_size: u64,
    #[prost(uint64, tag = "5")]
    pub uncompressed_size: u64,
    #[prost(uint64, tag = "6")]
    pub unknown: u64,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoFile {
    #[prost(string, tag = "1")]
    pub path: String,
    #[prost(message, repeated, tag = "2")]
    pub chunks: Vec<ProtoChunk>,
    #[prost(bool, tag = "3")]
    pub is_folder: bool,
    #[prost(uint64, tag = "4")]
    pub size: u64,
    #[prost(string, tag = "5")]
    pub checksum: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoManifest {
    #[prost(message, repeated, tag = "1")]
    pub files: Vec<ProtoFile>,
}

fn decompress_limited(raw: &[u8], limit: u64) -> Result<Vec<u8>, String> {
    let decoder = zstd::stream::read::Decoder::new(Cursor::new(raw))
        .map_err(|e| format!("Zstd 解码器初始化失败：{e}"))?;
    let mut limited = decoder.take(limit + 1);
    let mut out = Vec::new();
    limited
        .read_to_end(&mut out)
        .map_err(|e| format!("Zstd 解压 manifest 失败：{e}"))?;
    if out.len() as u64 > limit {
        return Err(format!("manifest 解压后超过 {limit} 字节上限"));
    }
    Ok(out)
}

pub fn decode_manifest_bytes(
    raw: &[u8],
    compressed: bool,
    expected_md5: &str,
) -> Result<ProtoManifest, String> {
    if raw.len() as u64 > MAX_MANIFEST_COMPRESSED {
        return Err("manifest 压缩数据过大".to_string());
    }
    let decoded = if compressed {
        decompress_limited(raw, MAX_MANIFEST_RAW)?
    } else {
        if raw.len() as u64 > MAX_MANIFEST_RAW {
            return Err("manifest 数据过大".to_string());
        }
        raw.to_vec()
    };
    let expected = expected_md5.trim();
    if !expected.is_empty() {
        let actual = format!("{:x}", md5::compute(&decoded));
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(format!(
                "manifest MD5 校验失败：期望 {expected}，实际 {actual}"
            ));
        }
    }
    ProtoManifest::decode(decoded.as_slice())
        .map_err(|e| format!("Protobuf 解析 manifest 失败：{e}"))
}

fn cache_file(cache_dir: &Path, entry: &ManifestEntry) -> PathBuf {
    let id: String = entry
        .manifest_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    cache_dir.join("manifests").join(format!(
        "{id}.{}",
        if entry.manifest_compression == 1 {
            "zst"
        } else {
            "bin"
        }
    ))
}

pub fn load_manifest(
    client: &HttpClient,
    entry: &ManifestEntry,
    cache_dir: &Path,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<ProtoFile>, String> {
    let cache_path = cache_file(cache_dir, entry);
    if cache_path.is_file() {
        if let Ok(raw) = fs::read(&cache_path) {
            let size_ok = entry.manifest_compressed_size == 0
                || raw.len() as u64 == entry.manifest_compressed_size;
            if size_ok {
                if let Ok(parsed) = decode_manifest_bytes(
                    &raw,
                    entry.manifest_compression == 1,
                    &entry.manifest_checksum,
                ) {
                    return Ok(parsed.files);
                }
            }
        }
    }
    let raw = client.get_bytes(&entry.manifest_url, MAX_MANIFEST_COMPRESSED, cancel)?;
    if entry.manifest_compressed_size > 0 && raw.len() as u64 != entry.manifest_compressed_size {
        return Err(format!(
            "manifest 压缩大小不符：期望 {}，实际 {}",
            entry.manifest_compressed_size,
            raw.len()
        ));
    }
    let parsed = decode_manifest_bytes(
        &raw,
        entry.manifest_compression == 1,
        &entry.manifest_checksum,
    )?;
    if let Some(parent) = cache_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = cache_path.with_extension(format!(
        "{}.{}.tmp",
        cache_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("bin"),
        std::process::id()
    ));
    if fs::write(&tmp, &raw).is_ok() {
        if cache_path.exists() {
            let _ = fs::remove_file(&cache_path);
        }
        let _ = fs::rename(&tmp, &cache_path);
    }
    Ok(parsed.files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_zstd_protobuf_manifest_and_verifies_md5() {
        let manifest = ProtoManifest {
            files: vec![ProtoFile {
                path: "YuanShen_Data/StreamingAssets/large.pck".to_string(),
                is_folder: false,
                size: 5_000_000_000,
                checksum: "d41d8cd98f00b204e9800998ecf8427e".to_string(),
                chunks: vec![ProtoChunk {
                    id: "chunk_abc".to_string(),
                    checksum: "0123456789abcdef0123456789abcdef".to_string(),
                    offset: 3_000_000_000,
                    compressed_size: 1_000_000,
                    uncompressed_size: 2_000_000,
                    unknown: 0,
                }],
            }],
        };
        let encoded = manifest.encode_to_vec();
        let expected_md5 = format!("{:x}", md5::compute(&encoded));
        let compressed = zstd::stream::encode_all(Cursor::new(&encoded), 3).expect("zstd encode");
        let parsed = decode_manifest_bytes(&compressed, true, &expected_md5).expect("decode ok");
        assert_eq!(parsed.files.len(), 1);
        assert_eq!(parsed.files[0].chunks[0].id, "chunk_abc");
        assert!(decode_manifest_bytes(&compressed, true, "deadbeef").is_err());
    }
}
