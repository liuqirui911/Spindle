use crate::manifest::ProtoFile;
use crate::model::PreviewChange;
use crate::net::{join_asset_url, validate_download_url, ManifestEntry};
use crate::scheme::ServerScheme;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct LoadedCategory {
    pub field: String,
    pub entry: ManifestEntry,
    pub files: Vec<ProtoFile>,
}

#[derive(Debug, Clone)]
pub struct ChunkJob {
    pub cache_key: String,
    pub chunk_id: String,
    pub md5: String,
    pub uncompressed_size: u64,
    pub compressed_size: u64,
    pub compressed: bool,
    pub url: String,
}

#[derive(Debug, Clone)]
pub enum ChunkPlan {
    Reuse {
        source_rel: String,
        source_offset: u64,
        offset: u64,
        size: u64,
        md5: String,
    },
    Cached {
        cache_key: String,
        offset: u64,
        size: u64,
        md5: String,
    },
}

#[derive(Debug, Clone)]
pub struct FilePlan {
    pub target_rel: String,
    pub target_size: u64,
    pub target_md5: String,
    pub kind: &'static str,
    pub chunks: Vec<ChunkPlan>,
    pub download_bytes: u64,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct RemovedFile {
    pub source_rel: String,
    pub target_rel: String,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct BranchPlan {
    pub source_scheme: ServerScheme,
    pub target_scheme: ServerScheme,
    pub files: Vec<FilePlan>,
    pub removed: Vec<RemovedFile>,
    pub unchanged_files: usize,
    pub total_target_files: usize,
    pub chunk_jobs: HashMap<String, ChunkJob>,
    pub download_bytes: u64,
    pub download_chunks: usize,
    pub reused_chunks: usize,
    pub reused_bytes: u64,
    pub stage_bytes: u64,
    pub preview_changes: Vec<PreviewChange>,
}

pub fn safe_relative_path(rel: &str) -> Result<std::path::PathBuf, String> {
    if rel.trim().is_empty() {
        return Err("相对路径为空".to_string());
    }
    if rel.contains('\0') {
        return Err("相对路径包含 NUL 字符".to_string());
    }
    let normalized = rel.replace('\\', "/");
    let mut out = std::path::PathBuf::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(format!("拒绝路径穿越：{rel}"));
        }
        if part.contains(':') {
            return Err(format!("拒绝带盘符或 ADS 的相对路径：{rel}"));
        }
        if part.ends_with(' ') || part.ends_with('.') {
            return Err(format!("拒绝异常的 Windows 路径段：{rel}"));
        }
        out.push(part);
    }
    if out.as_os_str().is_empty() {
        return Err(format!("相对路径无效：{rel}"));
    }
    Ok(out)
}

pub fn join_checked(base: &std::path::Path, rel: &str) -> Result<std::path::PathBuf, String> {
    Ok(base.join(safe_relative_path(rel)?))
}

pub fn content_key(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let lower = normalized.to_ascii_lowercase();
    for prefix in ["yuanshen_data/", "genshinimpact_data/"] {
        if lower.starts_with(prefix) {
            return lower[prefix.len()..].to_string();
        }
    }
    lower
}

fn map_removed_path(source_rel: &str, source_data: &str, target_data: &str) -> String {
    let normalized = source_rel.replace('\\', "/");
    let lower = normalized.to_ascii_lowercase();
    let source_prefix = format!("{}/", source_data.to_ascii_lowercase());
    if lower.starts_with(&source_prefix) {
        format!("{}/{}", target_data, &normalized[source_prefix.len()..])
    } else {
        normalized
    }
}

fn chunk_equal(a: &crate::manifest::ProtoChunk, b: &crate::manifest::ProtoChunk) -> bool {
    a.checksum.eq_ignore_ascii_case(&b.checksum) && a.uncompressed_size == b.uncompressed_size
}

fn file_same(source: &ProtoFile, target: &ProtoFile) -> bool {
    if source.size != target.size {
        return false;
    }
    let source_md5 = source.checksum.trim();
    let target_md5 = target.checksum.trim();
    if !source_md5.is_empty() && !target_md5.is_empty() {
        return source_md5.eq_ignore_ascii_case(target_md5);
    }
    source.chunks.len() == target.chunks.len()
        && source
            .chunks
            .iter()
            .zip(target.chunks.iter())
            .all(|(a, b)| chunk_equal(a, b))
}

pub fn sanitize_cache_key(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(96)
        .collect();
    if cleaned.is_empty() {
        "chunk".to_string()
    } else {
        cleaned
    }
}

fn chunk_cache_key(chunk: &crate::manifest::ProtoChunk) -> String {
    let md5 = chunk.checksum.trim().to_ascii_lowercase();
    if md5.len() == 32 && md5.bytes().all(|b| b.is_ascii_hexdigit()) {
        md5
    } else {
        format!("id-{}", sanitize_cache_key(&chunk.id))
    }
}

pub fn build_branch_plan(
    source_scheme: ServerScheme,
    target_scheme: ServerScheme,
    source_categories: &[LoadedCategory],
    target_categories: &[LoadedCategory],
    metadata_download_bytes: u64,
) -> Result<BranchPlan, String> {
    let source_data = source_scheme.data_dir();
    let target_data = target_scheme.data_dir();
    let mut source_map: HashMap<String, &ProtoFile> = HashMap::new();
    for category in source_categories {
        for file in &category.files {
            if file.is_folder {
                continue;
            }
            let key = content_key(&file.path);
            if source_map.insert(key.clone(), file).is_some() {
                return Err(format!("源 manifest 存在重复路径：{}", file.path));
            }
        }
    }

    let mut target_keys: HashSet<String> = HashSet::new();
    let mut files: Vec<FilePlan> = Vec::new();
    let mut chunk_jobs: HashMap<String, ChunkJob> = HashMap::new();
    let mut download_bytes = 0u64;
    let mut reused_chunks = 0usize;
    let mut reused_bytes = 0u64;
    let mut stage_bytes = 0u64;
    let mut unchanged_files = 0usize;
    let mut total_target_files = 0usize;
    let mut warnings = Vec::new();

    for category in target_categories {
        let source = &category.entry;
        for target_file in &category.files {
            if target_file.is_folder {
                continue;
            }
            total_target_files += 1;
            let key = content_key(&target_file.path);
            if !target_keys.insert(key.clone()) {
                return Err(format!("目标 manifest 存在重复路径：{}", target_file.path));
            }
            let Some(&source_file) = source_map.get(&key) else {
                // Added file: download every chunk.
                let mut plans = Vec::new();
                let mut file_download = 0u64;
                for chunk in &target_file.chunks {
                    if chunk.id.trim().is_empty() {
                        return Err(format!("文件 {} 缺少 chunk id", target_file.path));
                    }
                    let url = join_asset_url(&source.chunk_prefix, &source.chunk_suffix, &chunk.id);
                    validate_download_url(&url)?;
                    let cache_key = chunk_cache_key(chunk);
                    let compressed_size = if chunk.compressed_size > 0 {
                        chunk.compressed_size
                    } else {
                        chunk.uncompressed_size
                    };
                    if !chunk_jobs.contains_key(&cache_key) {
                        chunk_jobs.insert(
                            cache_key.clone(),
                            ChunkJob {
                                cache_key: cache_key.clone(),
                                chunk_id: chunk.id.clone(),
                                md5: chunk.checksum.trim().to_ascii_lowercase(),
                                uncompressed_size: chunk.uncompressed_size,
                                compressed_size,
                                compressed: source.chunk_compression == 1,
                                url,
                            },
                        );
                        download_bytes += compressed_size;
                    }
                    file_download += compressed_size;
                    plans.push(ChunkPlan::Cached {
                        cache_key,
                        offset: chunk.offset,
                        size: chunk.uncompressed_size,
                        md5: chunk.checksum.trim().to_ascii_lowercase(),
                    });
                }
                stage_bytes += target_file.size;
                files.push(FilePlan {
                    target_rel: target_file.path.replace('\\', "/"),
                    target_size: target_file.size,
                    target_md5: target_file.checksum.trim().to_ascii_lowercase(),
                    kind: "added",
                    chunks: plans,
                    download_bytes: file_download,
                });
                continue;
            };

            if file_same(source_file, target_file) {
                unchanged_files += 1;
                continue;
            }

            // Changed file: reuse chunks by decompressed MD5, download the rest.
            let mut old_by_hash: HashMap<String, &crate::manifest::ProtoChunk> = HashMap::new();
            for chunk in &source_file.chunks {
                let hash = chunk.checksum.trim().to_ascii_lowercase();
                if !hash.is_empty() {
                    old_by_hash.entry(hash).or_insert(chunk);
                }
            }
            let mut plans = Vec::new();
            let mut file_download = 0u64;
            for chunk in &target_file.chunks {
                let hash = chunk.checksum.trim().to_ascii_lowercase();
                if let Some(old) = old_by_hash.get(&hash) {
                    if old.uncompressed_size == chunk.uncompressed_size {
                        reused_chunks += 1;
                        reused_bytes += chunk.uncompressed_size;
                        plans.push(ChunkPlan::Reuse {
                            source_rel: source_file.path.replace('\\', "/"),
                            source_offset: old.offset,
                            offset: chunk.offset,
                            size: chunk.uncompressed_size,
                            md5: hash,
                        });
                        continue;
                    }
                }
                if chunk.id.trim().is_empty() {
                    return Err(format!("文件 {} 缺少 chunk id", target_file.path));
                }
                let url = join_asset_url(&source.chunk_prefix, &source.chunk_suffix, &chunk.id);
                validate_download_url(&url)?;
                let cache_key = chunk_cache_key(chunk);
                let compressed_size = if chunk.compressed_size > 0 {
                    chunk.compressed_size
                } else {
                    chunk.uncompressed_size
                };
                if !chunk_jobs.contains_key(&cache_key) {
                    chunk_jobs.insert(
                        cache_key.clone(),
                        ChunkJob {
                            cache_key: cache_key.clone(),
                            chunk_id: chunk.id.clone(),
                            md5: hash.clone(),
                            uncompressed_size: chunk.uncompressed_size,
                            compressed_size,
                            compressed: source.chunk_compression == 1,
                            url,
                        },
                    );
                    download_bytes += compressed_size;
                }
                file_download += compressed_size;
                plans.push(ChunkPlan::Cached {
                    cache_key,
                    offset: chunk.offset,
                    size: chunk.uncompressed_size,
                    md5: hash,
                });
            }
            stage_bytes += target_file.size;
            files.push(FilePlan {
                target_rel: target_file.path.replace('\\', "/"),
                target_size: target_file.size,
                target_md5: target_file.checksum.trim().to_ascii_lowercase(),
                kind: "changed",
                chunks: plans,
                download_bytes: file_download,
            });
        }
    }

    let mut removed = Vec::new();
    for (key, file) in &source_map {
        if !target_keys.contains(key) {
            removed.push(RemovedFile {
                source_rel: file.path.replace('\\', "/"),
                target_rel: map_removed_path(&file.path, source_data, target_data),
            });
        }
    }

    let mut preview_changes: Vec<PreviewChange> = files
        .iter()
        .map(|f| PreviewChange {
            path: f.target_rel.clone(),
            kind: f.kind.to_string(),
            size: f.target_size,
            download_bytes: f.download_bytes,
        })
        .collect();
    preview_changes.sort_by(|a, b| {
        b.download_bytes
            .cmp(&a.download_bytes)
            .then_with(|| b.size.cmp(&a.size))
    });
    preview_changes.truncate(12);

    if metadata_download_bytes > 0 {
        warnings.push(format!(
            "清单下载约 {:.1} MiB，未计入资源下载量",
            metadata_download_bytes as f64 / (1024.0 * 1024.0)
        ));
    }

    Ok(BranchPlan {
        source_scheme,
        target_scheme,
        files,
        removed,
        unchanged_files,
        total_target_files,
        download_chunks: chunk_jobs.len(),
        chunk_jobs,
        download_bytes,
        reused_chunks,
        reused_bytes,
        stage_bytes,
        preview_changes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{ProtoChunk, ProtoFile};
    use crate::net::ManifestEntry;

    fn entry(field: &str) -> ManifestEntry {
        ManifestEntry {
            matching_field: field.to_string(),
            manifest_id: "m".to_string(),
            manifest_checksum: String::new(),
            manifest_compressed_size: 0,
            manifest_compression: 1,
            manifest_url: "https://autopatchcn.yuanshen.com/m".to_string(),
            chunk_prefix: "https://autopatchcn.yuanshen.com/c".to_string(),
            chunk_suffix: String::new(),
            chunk_compression: 1,
            stats_files: 0,
            stats_chunks: 0,
            stats_compressed_size: 0,
        }
    }

    fn file(path: &str, size: u64, md5: &str, chunks: Vec<ProtoChunk>) -> ProtoFile {
        ProtoFile {
            path: path.to_string(),
            chunks,
            is_folder: false,
            size,
            checksum: md5.to_string(),
        }
    }

    fn chunk(id: &str, md5: &str, offset: u64, usize_: u64) -> ProtoChunk {
        ProtoChunk {
            id: id.to_string(),
            checksum: md5.to_string(),
            offset,
            compressed_size: usize_ - 10,
            uncompressed_size: usize_,
            unknown: 0,
        }
    }

    #[test]
    fn normalizes_data_prefix_and_maps_removed_paths() {
        assert_eq!(
            content_key("YuanShen_Data/Managed/Metadata/global-metadata.dat"),
            "managed/metadata/global-metadata.dat"
        );
        assert_eq!(
            content_key("GenshinImpact_Data/Managed/Metadata/global-metadata.dat"),
            "managed/metadata/global-metadata.dat"
        );
        assert_eq!(content_key("YuanShen.exe"), "yuanshen.exe");
        assert_eq!(
            map_removed_path(
                "YuanShen_Data/Plugins/old.dll",
                "YuanShen_Data",
                "GenshinImpact_Data"
            ),
            "GenshinImpact_Data/Plugins/old.dll"
        );
        assert_eq!(
            map_removed_path("YuanShen.exe", "YuanShen_Data", "GenshinImpact_Data"),
            "YuanShen.exe"
        );
    }

    #[test]
    fn rejects_path_traversal_and_absolute_paths() {
        assert!(safe_relative_path("../evil").is_err());
        assert!(safe_relative_path("a/../../b").is_err());
        assert!(safe_relative_path("C:/Windows/x").is_err());
        assert!(safe_relative_path("a/b.txt").is_ok());
    }

    #[test]
    fn plans_reused_chunks_and_downloads_only_new_ones() {
        let c1 = chunk("aaaa_1111", "11111111111111111111111111111111", 0, 100);
        let c2 = chunk("bbbb_2222", "22222222222222222222222222222222", 100, 50);
        let source = LoadedCategory {
            field: "game".to_string(),
            entry: entry("game"),
            files: vec![
                file(
                    "YuanShen_Data/Data/shared.bin",
                    150,
                    "old",
                    vec![c1.clone(), c2.clone()],
                ),
                file("YuanShen_Data/Old.dll", 10, "old2", vec![]),
            ],
        };
        let target = LoadedCategory {
            field: "game".to_string(),
            entry: entry("game"),
            files: vec![
                file(
                    "GenshinImpact_Data/Data/shared.bin",
                    175,
                    "new",
                    vec![
                        c1.clone(),
                        chunk("cccc_3333", "33333333333333333333333333333333", 150, 25),
                    ],
                ),
                file(
                    "GenshinImpact.exe",
                    30,
                    "exe",
                    vec![chunk(
                        "dddd_4444",
                        "44444444444444444444444444444444",
                        0,
                        30,
                    )],
                ),
            ],
        };
        let plan = build_branch_plan(
            ServerScheme::CnOfficial,
            ServerScheme::Global,
            &[source],
            &[target],
            0,
        )
        .unwrap();
        assert_eq!(plan.total_target_files, 2);
        assert_eq!(plan.unchanged_files, 0);
        assert_eq!(plan.files.len(), 2);
        assert_eq!(plan.removed.len(), 1);
        assert_eq!(plan.removed[0].target_rel, "GenshinImpact_Data/Old.dll");
        assert_eq!(plan.download_chunks, 2);
        assert_eq!(plan.reused_chunks, 1);
        assert_eq!(plan.reused_bytes, 100);
        let shared = plan
            .files
            .iter()
            .find(|f| f.target_rel.ends_with("shared.bin"))
            .unwrap();
        assert!(shared
            .chunks
            .iter()
            .any(|c| matches!(c, ChunkPlan::Reuse { .. })));
    }

    #[test]
    fn skips_identical_files_even_with_different_data_dirs() {
        let c = chunk("aaaa_1111", "11111111111111111111111111111111", 0, 100);
        let source = LoadedCategory {
            field: "game".to_string(),
            entry: entry("game"),
            files: vec![file("YuanShen_Data/A.bin", 100, "same", vec![c.clone()])],
        };
        let target = LoadedCategory {
            field: "game".to_string(),
            entry: entry("game"),
            files: vec![file("GenshinImpact_Data/A.bin", 100, "same", vec![c])],
        };
        let plan = build_branch_plan(
            ServerScheme::CnOfficial,
            ServerScheme::Global,
            &[source],
            &[target],
            0,
        )
        .unwrap();
        assert_eq!(plan.unchanged_files, 1);
        assert!(plan.files.is_empty());
        assert!(plan.removed.is_empty());
    }
}
