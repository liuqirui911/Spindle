use crate::scheme::ServerScheme;
use reqwest::blocking::Client;
use reqwest::redirect::Policy;
use serde_json::Value;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Clone)]
pub struct HttpClient {
    client: Client,
}

impl HttpClient {
    pub fn new() -> Result<Self, String> {
        let client = Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(300))
            .redirect(Policy::limited(5))
            .build()
            .map_err(|e| format!("创建 HTTP 客户端失败：{e}"))?;
        Ok(Self { client })
    }

    pub fn get_json(&self, url: &str) -> Result<Value, String> {
        let parsed = reqwest::Url::parse(url).map_err(|e| format!("无效 URL：{e}"))?;
        if parsed.scheme() != "https" {
            return Err(format!("仅允许 HTTPS 请求：{url}"));
        }
        let mut last_err = String::new();
        for attempt in 1..=3 {
            match self.client.get(parsed.clone()).send() {
                Ok(resp) => {
                    if !resp.status().is_success() {
                        last_err = format!("HTTP {}", resp.status().as_u16());
                    } else {
                        match resp.json::<Value>() {
                            Ok(v) => return Ok(v),
                            Err(e) => last_err = format!("解析 JSON 失败：{e}"),
                        }
                    }
                }
                Err(e) => last_err = format!("请求失败：{e}"),
            }
            if attempt < 3 {
                std::thread::sleep(Duration::from_millis(300 * attempt as u64));
            }
        }
        Err(format!("请求 {url} 失败：{last_err}"))
    }

    pub fn get_bytes(
        &self,
        url: &str,
        max_bytes: u64,
        cancel: Option<&AtomicBool>,
    ) -> Result<Vec<u8>, String> {
        validate_download_url(url)?;
        let mut last_err = String::new();
        for attempt in 1..=4 {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return Err("已取消操作".to_string());
            }
            match self.get_bytes_once(url, max_bytes, cancel) {
                Ok(bytes) => return Ok(bytes),
                Err(err) => last_err = err,
            }
            if attempt < 4 {
                std::thread::sleep(Duration::from_millis(250 * attempt as u64));
            }
        }
        Err(format!("下载 {url} 失败：{last_err}"))
    }

    fn get_bytes_once(
        &self,
        url: &str,
        max_bytes: u64,
        cancel: Option<&AtomicBool>,
    ) -> Result<Vec<u8>, String> {
        let resp = self
            .client
            .get(url)
            .send()
            .map_err(|e| format!("请求失败：{e}"))?;
        if !resp.status().is_success() {
            return Err(format!("HTTP {}", resp.status().as_u16()));
        }
        if let Some(len) = resp.content_length() {
            if len > max_bytes {
                return Err(format!("响应过大：{len} 超过 {max_bytes} 字节"));
            }
        }
        let mut raw = Vec::new();
        let mut reader = resp;
        let mut buf = [0u8; 64 * 1024];
        loop {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return Err("已取消操作".to_string());
            }
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("读取响应失败：{e}"))?;
            if n == 0 {
                break;
            }
            if raw.len() as u64 + n as u64 > max_bytes {
                return Err(format!("响应超过 {max_bytes} 字节上限"));
            }
            raw.extend_from_slice(&buf[..n]);
        }
        Ok(raw)
    }

    pub fn download_file<F>(
        &self,
        url: &str,
        dest: &Path,
        max_bytes: u64,
        cancel: Option<&AtomicBool>,
        mut on_bytes: F,
    ) -> Result<u64, String>
    where
        F: FnMut(u64),
    {
        validate_download_url(url)?;
        let parent = dest.parent().ok_or_else(|| "无效下载目标".to_string())?;
        fs::create_dir_all(parent).map_err(|e| format!("创建缓存目录失败：{e}"))?;
        let tmp = dest.with_extension(format!(
            "{}.{}.part",
            dest.extension().and_then(|e| e.to_str()).unwrap_or("bin"),
            std::process::id()
        ));
        let mut last_err = String::new();
        for attempt in 1..=4 {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return Err("已取消操作".to_string());
            }
            let result = (|| -> Result<u64, String> {
                let resp = self
                    .client
                    .get(url)
                    .send()
                    .map_err(|e| format!("请求失败：{e}"))?;
                if !resp.status().is_success() {
                    return Err(format!("HTTP {}", resp.status().as_u16()));
                }
                let mut file = File::create(&tmp).map_err(|e| format!("创建临时文件失败：{e}"))?;
                let mut reader = resp;
                let mut buf = [0u8; 64 * 1024];
                let mut total = 0u64;
                loop {
                    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                        return Err("已取消操作".to_string());
                    }
                    let n = reader
                        .read(&mut buf)
                        .map_err(|e| format!("读取下载流失败：{e}"))?;
                    if n == 0 {
                        break;
                    }
                    total += n as u64;
                    if total > max_bytes {
                        return Err(format!("下载超过 {max_bytes} 字节上限"));
                    }
                    file.write_all(&buf[..n])
                        .map_err(|e| format!("写入下载文件失败：{e}"))?;
                    on_bytes(n as u64);
                }
                file.flush().map_err(|e| format!("刷新下载文件失败：{e}"))?;
                Ok(total)
            })();
            match result {
                Ok(total) => {
                    if dest.exists() {
                        let _ = fs::remove_file(dest);
                    }
                    fs::rename(&tmp, dest).map_err(|e| {
                        let _ = fs::remove_file(&tmp);
                        format!("保存下载文件失败：{e}")
                    })?;
                    return Ok(total);
                }
                Err(err) => {
                    last_err = err;
                    let _ = fs::remove_file(&tmp);
                    if attempt < 4 {
                        std::thread::sleep(Duration::from_millis(300 * attempt as u64));
                    }
                }
            }
        }
        Err(format!("下载 {url} 失败：{last_err}"))
    }
}

pub fn validate_download_url(url: &str) -> Result<(), String> {
    let parsed = reqwest::Url::parse(url).map_err(|e| format!("无效下载 URL：{e}"))?;
    if parsed.scheme() != "https" {
        return Err(format!("拒绝非 HTTPS 下载地址：{url}"));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| format!("下载地址缺少主机名：{url}"))?
        .to_ascii_lowercase();
    let allowed = host == "launcher-webstatic.mihoyo.com"
        || host.ends_with(".mihoyo.com")
        || host.ends_with(".hoyoverse.com")
        || host.ends_with(".yuanshen.com");
    if !allowed {
        return Err(format!("下载域名不在官方白名单内：{host}"));
    }
    Ok(())
}

fn value_str(v: &Value, key: &str) -> Option<String> {
    match v.get(key) {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

fn value_u64(v: &Value, key: &str) -> u64 {
    match v.get(key) {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse::<u64>().unwrap_or(0),
        _ => 0,
    }
}

fn check_envelope(v: &Value, what: &str) -> Result<(), String> {
    let retcode = v.get("retcode").and_then(|x| x.as_i64()).unwrap_or(-1);
    if retcode != 0 {
        let message = v.get("message").and_then(|x| x.as_str()).unwrap_or("");
        return Err(format!("{what} 接口错误（retcode={retcode}）：{message}"));
    }
    Ok(())
}

fn api_query_url(
    base: &str,
    method: &str,
    scheme: ServerScheme,
    include_channel: bool,
) -> Result<reqwest::Url, String> {
    let mut url = reqwest::Url::parse(&format!("{base}/{method}"))
        .map_err(|e| format!("构造接口 URL 失败：{e}"))?;
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("launcher_id", scheme.launcher_id());
        qp.append_pair("game_ids[]", scheme.game_id());
        if include_channel {
            qp.append_pair("channel", &scheme.channel().to_string());
            qp.append_pair("sub_channel", &scheme.sub_channel().to_string());
        }
    }
    Ok(url)
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct BranchInfo {
    pub scheme: ServerScheme,
    pub tag: String,
    pub package_id: String,
    pub password: String,
    pub branch: String,
    pub categories: Vec<String>,
}

pub fn fetch_branch(client: &HttpClient, scheme: ServerScheme) -> Result<BranchInfo, String> {
    let url = api_query_url(scheme.hyp_base(), "getGameBranches", scheme, false)?;
    let root = client.get_json(url.as_str())?;
    check_envelope(&root, "getGameBranches")?;
    let main = root
        .pointer("/data/game_branches/0/main")
        .ok_or_else(|| "getGameBranches 缺少主分支信息".to_string())?;
    let tag = value_str(main, "tag").ok_or_else(|| "getGameBranches 缺少版本 tag".to_string())?;
    let package_id = value_str(main, "package_id")
        .ok_or_else(|| "getGameBranches 缺少 package_id".to_string())?;
    let password = value_str(main, "password").unwrap_or_default();
    let branch = value_str(main, "branch").unwrap_or_else(|| "main".to_string());
    let categories = main
        .get("categories")
        .and_then(|c| c.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|c| value_str(c, "matching_field"))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if categories.is_empty() {
        return Err("getGameBranches 缺少资源分类列表".to_string());
    }
    Ok(BranchInfo {
        scheme,
        tag,
        package_id,
        password,
        branch,
        categories,
    })
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ManifestEntry {
    pub matching_field: String,
    pub manifest_id: String,
    pub manifest_checksum: String,
    pub manifest_compressed_size: u64,
    pub manifest_compression: i64,
    pub manifest_url: String,
    pub chunk_prefix: String,
    pub chunk_suffix: String,
    pub chunk_compression: i64,
    pub stats_files: u64,
    pub stats_chunks: u64,
    pub stats_compressed_size: u64,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct BuildInfo {
    pub tag: String,
    pub build_id: String,
    pub manifests: Vec<ManifestEntry>,
}

pub fn join_asset_url(prefix: &str, suffix: &str, id: &str) -> String {
    let base = format!(
        "{}/{}",
        prefix.trim_end_matches('/'),
        id.trim_start_matches('/')
    );
    let s = suffix.trim();
    if s.is_empty() {
        base
    } else if s.starts_with('?') || s.starts_with('&') || s.starts_with('/') {
        format!("{base}{s}")
    } else {
        format!("{base}?{s}")
    }
}

pub fn fetch_build(client: &HttpClient, branch: &BranchInfo) -> Result<BuildInfo, String> {
    let mut url = reqwest::Url::parse(&format!("{}/getBuild", branch.scheme.sophon_base()))
        .map_err(|e| format!("构造 getBuild URL 失败：{e}"))?;
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("branch", &branch.branch);
        qp.append_pair("package_id", &branch.package_id);
        qp.append_pair("password", &branch.password);
        qp.append_pair("tag", &branch.tag);
    }
    let root = client.get_json(url.as_str())?;
    check_envelope(&root, "getBuild")?;
    let data = root
        .get("data")
        .ok_or_else(|| "getBuild 缺少 data".to_string())?;
    let tag = value_str(data, "tag").unwrap_or_else(|| branch.tag.clone());
    let build_id = value_str(data, "build_id").unwrap_or_default();
    let mut manifests = Vec::new();
    for m in data
        .get("manifests")
        .and_then(|m| m.as_array())
        .ok_or_else(|| "getBuild 缺少 manifests".to_string())?
    {
        let matching_field = value_str(m, "matching_field").unwrap_or_default();
        let manifest = m
            .get("manifest")
            .ok_or_else(|| format!("{matching_field} 缺少 manifest"))?;
        let manifest_id = value_str(manifest, "id").unwrap_or_default();
        let manifest_checksum = value_str(manifest, "checksum").unwrap_or_default();
        let manifest_compressed_size = value_u64(manifest, "compressed_size");
        if manifest_id.is_empty() {
            return Err(format!("{matching_field} manifest 缺少 id"));
        }
        let md = m
            .get("manifest_download")
            .ok_or_else(|| format!("{matching_field} 缺少 manifest_download"))?;
        let manifest_prefix = value_str(md, "url_prefix").unwrap_or_default();
        let manifest_suffix = value_str(md, "url_suffix").unwrap_or_default();
        let manifest_compression = md.get("compression").and_then(|v| v.as_i64()).unwrap_or(0);
        let manifest_url = join_asset_url(&manifest_prefix, &manifest_suffix, &manifest_id);
        validate_download_url(&manifest_url)?;
        let cd = m
            .get("chunk_download")
            .ok_or_else(|| format!("{matching_field} 缺少 chunk_download"))?;
        let chunk_prefix = value_str(cd, "url_prefix").unwrap_or_default();
        let chunk_suffix = value_str(cd, "url_suffix").unwrap_or_default();
        let chunk_compression = cd.get("compression").and_then(|v| v.as_i64()).unwrap_or(0);
        let stats = m.get("stats");
        manifests.push(ManifestEntry {
            matching_field,
            manifest_id,
            manifest_checksum,
            manifest_compressed_size,
            manifest_compression,
            manifest_url,
            chunk_prefix,
            chunk_suffix,
            chunk_compression,
            stats_files: stats.map(|s| value_u64(s, "file_count")).unwrap_or(0),
            stats_chunks: stats.map(|s| value_u64(s, "chunk_count")).unwrap_or(0),
            stats_compressed_size: stats.map(|s| value_u64(s, "compressed_size")).unwrap_or(0),
        });
    }
    Ok(BuildInfo {
        tag,
        build_id,
        manifests,
    })
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct SdkPackage {
    pub version: String,
    pub url: String,
    pub md5: String,
    pub size: u64,
    pub decompressed_size: u64,
    pub manifest_name: String,
    pub game_id: String,
}

fn is_md5_hex(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn fetch_channel_sdk(
    client: &HttpClient,
    scheme: ServerScheme,
) -> Result<Option<SdkPackage>, String> {
    if !scheme.extra_sdk() {
        return Ok(None);
    }
    let url = api_query_url(scheme.hyp_base(), "getGameChannelSDKs", scheme, true)?;
    let root = client.get_json(url.as_str())?;
    check_envelope(&root, "getGameChannelSDKs")?;
    let items = root
        .pointer("/data/game_channel_sdks")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "getGameChannelSDKs 缺少渠道包列表".to_string())?;
    if items.len() != 1 {
        return Err(format!("B 服渠道包数量异常：{}", items.len()));
    }
    let item = &items[0];
    let game_id = item
        .pointer("/game/id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if game_id != scheme.game_id() {
        return Err(format!("渠道包 game_id 不匹配：{game_id}"));
    }
    let manifest_name = value_str(item, "pkg_version_file_name").unwrap_or_default();
    if manifest_name != "sdk_pkg_version" {
        return Err(format!("未知的渠道清单文件名：{manifest_name}"));
    }
    let pkg = item
        .get("channel_sdk_pkg")
        .ok_or_else(|| "渠道包缺少 channel_sdk_pkg".to_string())?;
    let url = value_str(pkg, "url").ok_or_else(|| "渠道包缺少 url".to_string())?;
    validate_download_url(&url)?;
    let md5 = value_str(pkg, "md5")
        .ok_or_else(|| "渠道包缺少 md5".to_string())?
        .to_ascii_lowercase();
    if !is_md5_hex(&md5) {
        return Err("渠道包 md5 非法".to_string());
    }
    let size = value_u64(pkg, "size");
    if size == 0 || size > 256 * 1024 * 1024 {
        return Err(format!("渠道包大小异常：{size}"));
    }
    Ok(Some(SdkPackage {
        version: value_str(item, "version").unwrap_or_default(),
        url,
        md5,
        size,
        decompressed_size: value_u64(pkg, "decompressed_size"),
        manifest_name,
        game_id,
    }))
}

pub fn fetch_deprecated_files(
    client: &HttpClient,
    scheme: ServerScheme,
) -> Result<Vec<String>, String> {
    let url = api_query_url(
        scheme.hyp_base(),
        "getGameDeprecatedFileConfigs",
        scheme,
        true,
    )?;
    let root = client.get_json(url.as_str())?;
    check_envelope(&root, "getGameDeprecatedFileConfigs")?;
    let mut out = Vec::new();
    if let Some(items) = root
        .pointer("/data/deprecated_file_configs")
        .and_then(|v| v.as_array())
    {
        for item in items {
            if let Some(files) = item.get("deprecated_files").and_then(|v| v.as_array()) {
                for f in files {
                    if let Some(name) = value_str(f, "name") {
                        out.push(name.replace('\\', "/"));
                    }
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_download_host_allowlist() {
        assert!(validate_download_url("https://autopatchcn.yuanshen.com/client_app/a").is_ok());
        assert!(validate_download_url("https://sg-hyp-api.hoyoverse.com/x").is_ok());
        assert!(validate_download_url("https://launcher-webstatic.mihoyo.com/x").is_ok());
        assert!(validate_download_url("http://autopatchcn.yuanshen.com/x").is_err());
        assert!(validate_download_url("https://evil.example/x").is_err());
        assert!(validate_download_url("https://evil-yuanshen.com/x").is_err());
    }

    #[test]
    fn joins_asset_suffixes() {
        assert_eq!(join_asset_url("https://a/b/", "", "id"), "https://a/b/id");
        assert_eq!(
            join_asset_url("https://a/b", "?x=1", "id"),
            "https://a/b/id?x=1"
        );
        assert_eq!(
            join_asset_url("https://a/b", "/c", "id"),
            "https://a/b/id/c"
        );
    }
}
