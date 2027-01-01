use crate::error::AgentError;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::Client;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const MIYOUSHE_BBS_SEARCH_BASE: &str = "https://bbs-api.miyoushe.com";
pub const MIYOUSHE_OBC_SEARCH_BASE: &str = "https://api-takumi-static.mihoyo.com";

const SKIP_DIRS: &[&str] = &[
    "research",
    ".git",
    "target",
    "node_modules",
    "build",
    "dist",
    "out",
    ".vscode",
];
const MAX_FILE_BYTES: u64 = 512 * 1024;
const MAX_DEPTH: usize = 5;

const QUERY_ENCODE: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

fn is_allowed_knowledge_host(url: &str) -> bool {
    let Some((_, rest)) = url.split_once("://") else {
        return false;
    };
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host_port
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        host.as_str(),
        "api-takumi-static.mihoyo.com"
            | "api-static.mihoyo.com"
            | "bbs-api.miyoushe.com"
            | "bbs-api-static.miyoushe.com"
            | "127.0.0.1"
            | "localhost"
    )
}

/// Strip HTML tags and decode common entities into compact plain text.
pub fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'");
    decoded
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn collect_doc_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH || !dir.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if path.is_dir() {
            if SKIP_DIRS.iter().any(|s| *s == name) {
                continue;
            }
            collect_doc_files(&path, depth + 1, out);
        } else if path.is_file() {
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if matches!(ext.as_str(), "md" | "txt") {
                if fs::metadata(&path)
                    .map(|m| m.len() <= MAX_FILE_BYTES)
                    .unwrap_or(false)
                {
                    out.push(path);
                }
            }
        }
    }
}

fn path_contains_forbidden_dir(path: &Path) -> bool {
    path.components().any(|c| {
        let s = c.as_os_str().to_string_lossy().to_ascii_lowercase();
        s == "research" || s == ".git"
    })
}

/// Search Markdown/TXT files under `dirs` while strictly excluding `research/` and build outputs.
pub fn search_local_docs(dirs: &[PathBuf], query: &str, limit: usize) -> Value {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if tokens.is_empty() {
        return json!({
            "query": query,
            "matches": [],
            "note": "关键词为空"
        });
    }

    let mut files = Vec::new();
    for dir in dirs {
        if path_contains_forbidden_dir(dir) {
            continue;
        }
        collect_doc_files(dir, 0, &mut files);
    }

    let mut scored: Vec<(usize, Value)> = Vec::new();
    for file in files {
        if path_contains_forbidden_dir(&file) {
            continue;
        }
        let Ok(content) = fs::read_to_string(&file) else {
            continue;
        };
        let lines: Vec<&str> = content.lines().collect();
        let file_name_lower = file
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let mut best_line: Option<(usize, usize)> = None;
        let mut total_hits = 0usize;

        for (idx, line) in lines.iter().enumerate() {
            let lower = line.to_ascii_lowercase();
            let line_hits = tokens.iter().filter(|t| lower.contains(t.as_str())).count();
            if line_hits > 0 {
                total_hits += line_hits;
                if best_line.is_none_or(|(_, best)| line_hits > best) {
                    best_line = Some((idx, line_hits));
                }
            }
        }
        let name_hits = tokens
            .iter()
            .filter(|t| file_name_lower.contains(t.as_str()))
            .count();
        let score = total_hits + name_hits * 3;
        if score == 0 {
            continue;
        }

        let center = best_line.map(|(i, _)| i).unwrap_or(0);
        let start = center.saturating_sub(2);
        let end = (center + 3).min(lines.len());
        let excerpt: String = lines[start..end].join("\n").chars().take(420).collect();

        scored.push((
            score,
            json!({
                "path": file.to_string_lossy().to_string(),
                "startLine": start + 1,
                "endLine": end,
                "score": score,
                "excerpt": excerpt,
            }),
        ));
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0));
    let matches: Vec<Value> = scored
        .into_iter()
        .take(limit.clamp(1, 12))
        .map(|(_, v)| v)
        .collect();

    json!({
        "query": query,
        "searchedDirs": dirs.len(),
        "matches": matches,
    })
}

/// Search public Miyoushe Genshin Impact posts (`gids = 2`).
pub async fn search_miyoushe_posts(
    http: &Client,
    base_url: &str,
    query: &str,
    limit: usize,
) -> Result<Value, AgentError> {
    let base = base_url.trim().trim_end_matches('/');
    if !is_allowed_knowledge_host(base) {
        return Err(AgentError::InvalidConfig(
            "米游社检索目标域名不在允许白名单内".to_string(),
        ));
    }
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err(AgentError::InvalidConfig("搜索关键词不能为空".to_string()));
    }
    let size = limit.clamp(1, 10);
    let encoded_q = utf8_percent_encode(trimmed, QUERY_ENCODE).to_string();
    let url = format!("{base}/post/wapi/searchPosts?gids=2&keyword={encoded_q}&size={size}");

    let resp = http
        .get(&url)
        .header("Referer", "https://www.miyoushe.com/")
        .header("x-rpc-client_type", "4")
        .header(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36",
        )
        .send()
        .await
        .map_err(|e| AgentError::Http(format!("搜索米游社帖子失败: {e}")))?;

    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| AgentError::Http(format!("读取米游社搜索响应失败: {e}")))?;
    if !status.is_success() {
        return Err(AgentError::HttpStatus {
            status: status.as_u16(),
            body: text,
        });
    }
    let root: Value = serde_json::from_str(&text).map_err(|e| AgentError::Json(e.to_string()))?;
    let retcode = root.get("retcode").and_then(Value::as_i64).unwrap_or(-1);
    if retcode != 0 {
        let msg = root
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        return Err(AgentError::Tool(format!("米游社搜索错误 ({retcode}): {msg}")));
    }

    let posts = root
        .pointer("/data/posts")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut results = Vec::new();
    for entry in posts.into_iter().take(size) {
        let post = entry.get("post").unwrap_or(&Value::Null);
        let post_id = match post.get("post_id") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => continue,
        };
        let subject = post
            .get("subject")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let raw_content = post.get("content").and_then(Value::as_str).unwrap_or("");
        let snippet: String = strip_html_tags(raw_content).chars().take(240).collect();
        let author = entry
            .pointer("/user/nickname")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        results.push(json!({
            "postId": post_id,
            "subject": subject,
            "author": author,
            "snippet": snippet,
            "url": format!("https://www.miyoushe.com/ys/article/{post_id}"),
        }));
    }

    Ok(json!({
        "query": trimmed,
        "results": results,
    }))
}

/// Search public Miyoushe OBC Genshin Wiki entries with strict host allowlisting (anti-SSRF).
pub async fn fetch_wiki_summary(
    http: &Client,
    base_url: &str,
    query: &str,
    limit: usize,
) -> Result<Value, AgentError> {
    let base = base_url.trim().trim_end_matches('/');
    if !is_allowed_knowledge_host(base) {
        return Err(AgentError::InvalidConfig(
            "观测枢百科域名不在允许白名单内".to_string(),
        ));
    }
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err(AgentError::InvalidConfig("查询词不能为空".to_string()));
    }
    let size = limit.clamp(1, 8);
    let encoded_q = utf8_percent_encode(trimmed, QUERY_ENCODE).to_string();
    let url = format!(
        "{base}/common/blackboard/ys_obc/v1/search/content?app_sn=ys_obc&keyword={encoded_q}&page=1&size={size}"
    );

    let resp = http
        .get(&url)
        .header("Referer", "https://bbs.mihoyo.com/")
        .header(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36",
        )
        .send()
        .await
        .map_err(|e| AgentError::Http(format!("查询观测枢百科失败: {e}")))?;
    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| AgentError::Http(format!("读取百科响应失败: {e}")))?;
    if !status.is_success() {
        return Err(AgentError::HttpStatus {
            status: status.as_u16(),
            body: text,
        });
    }
    let root: Value = serde_json::from_str(&text).map_err(|e| AgentError::Json(e.to_string()))?;
    let retcode = root.get("retcode").and_then(Value::as_i64).unwrap_or(-1);
    if retcode != 0 {
        let msg = root
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        return Err(AgentError::Tool(format!("百科查询错误 ({retcode}): {msg}")));
    }

    let list = root
        .pointer("/data/list")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut results = Vec::new();
    for item in list.into_iter().take(size) {
        let id = match item.get("id") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => continue,
        };
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let summary = strip_html_tags(item.get("summary").and_then(Value::as_str).unwrap_or(""));
        results.push(json!({
            "id": id,
            "title": title,
            "summary": summary,
            "url": format!("https://bbs.mihoyo.com/ys/obc/content/{id}/detail"),
        }));
    }

    Ok(json!({
        "query": trimmed,
        "results": results,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::{build_http_client, spawn_mock_sse_server};

    #[test]
    fn local_doc_search_excludes_research_dir() {
        let root = std::env::temp_dir().join(format!("spindle-agent-docs-{}", uuid::Uuid::new_v4()));
        let docs_dir = root.join("docs");
        let research_dir = root.join("research");
        fs::create_dir_all(&docs_dir).expect("docs");
        fs::create_dir_all(&research_dir).expect("research");
        fs::write(docs_dir.join("guide.md"), "# 芙宁娜配队\n推荐万叶与班尼特").expect("w1");
        fs::write(research_dir.join("secret.md"), "# 芙宁娜\n私有研究资料").expect("w2");

        let res = search_local_docs(&[root.clone()], "芙宁娜", 5);
        let matches = res["matches"].as_array().expect("matches");
        assert_eq!(matches.len(), 1);
        assert!(matches[0]["path"].as_str().unwrap().contains("guide.md"));
        assert!(!matches[0]["path"].as_str().unwrap().contains("research"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn strips_html_tags_and_entities() {
        assert_eq!(
            strip_html_tags("<p>你好&nbsp;<b>芙宁娜</b>&amp;旅行者</p>"),
            "你好 芙宁娜 &旅行者"
        );
    }

    #[tokio::test]
    async fn searches_miyoushe_posts_and_blocks_ssrf() {
        let http = build_http_client().expect("http");
        let err = fetch_wiki_summary(&http, "https://evil.example.com", "芙宁娜", 3)
            .await
            .expect_err("must block");
        assert!(matches!(err, AgentError::InvalidConfig(_)));

        let body = r#"{"retcode":0,"message":"OK","data":{"posts":[{"post":{"post_id":"79143912","subject":"芙宁娜攻略","content":"<p>荒芒切换说明</p>"},"user":{"nickname":"攻略组"}}]}}"#.to_string();
        let (base, handle) = spawn_mock_sse_server(vec![body], "application/json").await;
        let res = search_miyoushe_posts(&http, &base, "芙宁娜", 3)
            .await
            .expect("ok");
        let _ = handle.await;
        assert_eq!(res["results"][0]["postId"], "79143912");
        assert_eq!(res["results"][0]["snippet"], "荒芒切换说明");
    }

    #[tokio::test]
    async fn fetches_obc_wiki_summaries() {
        let http = build_http_client().expect("http");
        let body = r#"{"retcode":0,"message":"OK","data":{"list":[{"id":501394,"title":"芙宁娜","summary":"<p>水元素单手剑角色</p>"}]}}"#.to_string();
        let (base, handle) = spawn_mock_sse_server(vec![body], "application/json").await;
        let res = fetch_wiki_summary(&http, &base, "芙宁娜", 3)
            .await
            .expect("ok");
        let _ = handle.await;
        assert_eq!(res["results"][0]["id"], "501394");
        assert_eq!(res["results"][0]["summary"], "水元素单手剑角色");
    }
}
