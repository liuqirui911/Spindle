use prost::Message;
use std::io::Cursor;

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

pub fn decode_manifest_bytes(
    raw: &[u8],
    compressed: bool,
    expected_md5: &str,
) -> Result<ProtoManifest, String> {
    let decoded = if compressed {
        zstd::stream::decode_all(Cursor::new(raw))
            .map_err(|e| format!("Zstd 解压 manifest 失败: {e}"))?
    } else {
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
        .map_err(|e| format!("Protobuf 解析 manifest 失败: {e}"))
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
        assert_eq!(parsed.files[0].size, 5_000_000_000);
        assert_eq!(parsed.files[0].chunks[0].offset, 3_000_000_000);
        assert_eq!(parsed.files[0].chunks[0].id, "chunk_abc");

        let err = decode_manifest_bytes(&compressed, true, "deadbeef")
            .expect_err("wrong md5 should fail");
        assert!(err.contains("MD5"));
    }
}
