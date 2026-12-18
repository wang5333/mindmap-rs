//! 网页链接的真实抓取管线（零新增第三方依赖）。
//!
//! - `http://` 用纯 `TcpStream` HTTP/1.1 GET（本地回环、内网与明文站点）；
//! - `https://` 经系统 `curl`（不经 shell）发起，避免引入 TLS 依赖；
//! - 最多跟随 5 次重定向，正文封顶（总量 1.5 MiB），超时与错误状态明确报错；
//! - HTML 元数据解析只认 `<title>`、`og:*`/`description` meta 与 `link[rel*=icon]`，
//!   oEmbed 仅限 JSON 端点（`type/title/thumbnail_url/html/width/height`）。

use crate::CommandError;
use serde_json::{Map, Value, json};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::{Command, Stdio};
use std::time::Duration;

const MAX_HTML_BYTES: usize = 1024 * 1024;
const MAX_BINARY_BYTES: usize = 512 * 1024;
const MAX_TOTAL_BYTES: usize = MAX_HTML_BYTES + MAX_BINARY_BYTES;
const MAX_REDIRECTS: usize = 5;

/// 一次真实 HTTP GET 的结果。
#[derive(Clone, Debug)]
pub(crate) struct HttpResponse {
    /// 最终（可能经重定向）请求的 URL。
    pub url: String,
    pub status: u16,
    /// 小写、去掉参数的 content-type。
    pub content_type: String,
    pub body: Vec<u8>,
    headers: Vec<(String, String)>,
}

impl HttpResponse {
    /// 正文按 UTF-8（容错替换）解码为文本。
    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

fn parse_url(url: &str) -> Result<(bool, String, u16, String), CommandError> {
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(CommandError::BadArgs(format!(
            "仅支持 http:// 或 https:// 网址，收到 {url}"
        )));
    };
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !h.contains(']') || authority.contains("]:") => {
            let port_num = p
                .parse::<u16>()
                .map_err(|_| CommandError::BadArgs(format!("无效端口号：{p}")))?;
            (h.trim_matches(['[', ']']).to_string(), port_num)
        }
        _ => (
            authority.trim_matches(['[', ']']).to_string(),
            if https { 443 } else { 80 },
        ),
    };
    if host.is_empty() {
        return Err(CommandError::BadArgs(format!("网址缺少主机：{url}")));
    }
    Ok((https, host, port, path.to_string()))
}

/// 真实 HTTP GET，最多跟随 `MAX_REDIRECTS` 次 3xx 重定向。
pub(crate) fn http_get(url: &str, timeout_ms: u64) -> Result<HttpResponse, CommandError> {
    let mut current = url.to_string();
    for redirect in 0..=MAX_REDIRECTS {
        let (https, host, port, path) = parse_url(&current)?;
        let mut resp = if https {
            https_get_curl(&current, timeout_ms)?
        } else {
            plain_http_get(&host, port, &path, &current, timeout_ms)?
        };
        if matches!(resp.status, 301 | 302 | 303 | 307 | 308)
            && let Some(loc) = resp.header("location")
        {
            if redirect == MAX_REDIRECTS {
                return Err(CommandError::Io(format!(
                    "抓取 {url} 重定向超过 {MAX_REDIRECTS} 次，已放弃"
                )));
            }
            current = resolve_url(&current, loc);
            continue;
        }
        resp.url = current;
        return Ok(resp);
    }
    Err(CommandError::Io(format!("抓取 {url} 重定向循环")))
}

fn plain_http_get(
    host: &str,
    port: u16,
    path: &str,
    url: &str,
    timeout_ms: u64,
) -> Result<HttpResponse, CommandError> {
    let timeout = Duration::from_millis(timeout_ms.max(500));
    let addr = (host, port)
        .to_socket_addrs()
        .map_err(|e| CommandError::Io(format!("解析主机 {host}:{port} 失败：{e}")))?
        .next()
        .ok_or_else(|| CommandError::Io(format!("无法解析主机 {host}:{port}")))?;
    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| CommandError::Io(format!("连接 {host}:{port} 失败：{e}")))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let authority = if port == 80 {
        host.to_string()
    } else {
        format!("{host}:{port}")
    };
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {authority}\r\nUser-Agent: mindmap-rs/0.1\r\nAccept: text/html,application/json,image/*,*/*;q=0.5\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .and_then(|_| stream.flush())
        .map_err(|e| CommandError::Io(format!("发送 HTTP 请求失败：{e}")))?;

    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&buf[..n]);
                if raw.len() > MAX_TOTAL_BYTES {
                    return Err(CommandError::Io("HTTP 响应超过大小上限，已中止读取".into()));
                }
            }
            Err(e) => return Err(CommandError::Io(format!("读取 HTTP 响应失败：{e}"))),
        }
    }

    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| CommandError::Io("HTTP 响应缺少头部结束标记".into()))?;
    let header_text = String::from_utf8_lossy(&raw[..header_end]);
    let mut lines = header_text.lines();
    let status_line = lines.next().unwrap_or("");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| CommandError::Io(format!("无法解析 HTTP 状态行：{status_line}")))?;
    let mut headers = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    let payload_slice = &raw[header_end + 4..];
    let is_chunked = headers.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("transfer-encoding") && v.to_ascii_lowercase().contains("chunked")
    });
    let body = if is_chunked {
        decode_chunked(payload_slice)?
    } else if let Some(len) = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse::<usize>().ok())
    {
        payload_slice[..len.min(payload_slice.len())].to_vec()
    } else {
        payload_slice.to_vec()
    };
    let content_type = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| {
            v.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        })
        .unwrap_or_default();
    Ok(HttpResponse {
        url: url.to_string(),
        status,
        content_type,
        body,
        headers,
    })
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>, CommandError> {
    let mut out = Vec::new();
    while let Some(crlf) = data.windows(2).position(|w| w == b"\r\n") {
        let size_str = std::str::from_utf8(&data[..crlf])
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size = usize::from_str_radix(size_str, 16)
            .map_err(|_| CommandError::Io("无效 chunked 长度".into()))?;
        data = &data[crlf + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size {
            return Err(CommandError::Io("chunked 响应被截断".into()));
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    Ok(out)
}

/// HTTPS GET 经系统 curl（不经 shell）。正文与状态行用固定分隔标记切开。
fn https_get_curl(url: &str, timeout_ms: u64) -> Result<HttpResponse, CommandError> {
    const MARKER: &str = "\n__MM_HTTP_META__";
    let max_time_secs = timeout_ms.max(500).div_ceil(1000).max(1);
    let writeout = format!("{MARKER}%{{http_code}} %{{content_type}} %{{url_effective}}");
    let child = Command::new("curl")
        .args([
            "-sS",
            "--max-time",
            &max_time_secs.to_string(),
            "-w",
            &writeout,
            "--max-filesize",
            &MAX_TOTAL_BYTES.to_string(),
            url,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| CommandError::Io(format!("调用系统 curl 失败：{e}")))?;
    let output = child
        .wait_with_output()
        .map_err(|e| CommandError::Io(format!("等待 curl 响应失败：{e}")))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(CommandError::Io(format!("HTTPS 抓取失败：{err}")));
    }
    let stdout = output.stdout;
    let split = stdout
        .windows(MARKER.len())
        .rposition(|w| w == MARKER.as_bytes())
        .ok_or_else(|| CommandError::Io("curl 输出缺少状态标记".into()))?;
    let meta = String::from_utf8_lossy(&stdout[split + MARKER.len()..]).into_owned();
    let mut parts = meta.split_whitespace();
    let status = parts
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let content_type = parts
        .next()
        .map(|s| {
            s.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        })
        .unwrap_or_default();
    // curl 已自动解 chunked/gzip（未启用压缩时即为原始正文）。
    Ok(HttpResponse {
        url: url.to_string(),
        status,
        content_type,
        body: stdout[..split].to_vec(),
        headers: Vec::new(),
    })
}

/// 相对/绝对 URL 解析（覆盖绝对路径、协议相对与文档相对三种形态）。
pub(crate) fn resolve_url(base: &str, link: &str) -> String {
    let link = link.trim();
    if link.starts_with("http://") || link.starts_with("https://") {
        return link.to_string();
    }
    let Ok((https, host, port, path)) = parse_url(base) else {
        return link.to_string();
    };
    let scheme = if https { "https" } else { "http" };
    let default_port = if https { 443 } else { 80 };
    let authority = if port == default_port {
        host.clone()
    } else {
        format!("{host}:{port}")
    };
    if let Some(rest) = link.strip_prefix("//") {
        return format!("{scheme}://{rest}");
    }
    if let Some(abs) = link.strip_prefix('/') {
        return format!("{scheme}://{authority}/{abs}");
    }
    if link.starts_with('?') || link.starts_with('#') {
        return format!("{scheme}://{authority}{path}{link}");
    }
    let dir = match path.rfind('/') {
        Some(idx) => &path[..=idx],
        None => "/",
    };
    format!("{scheme}://{authority}{dir}{link}")
}

/// 解码常见 HTML 命名实体与数字实体。
fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '&' {
            out.push(ch);
            continue;
        }
        let mut entity = String::new();
        let mut terminated = false;
        for c in chars.by_ref() {
            if c == ';' {
                terminated = true;
                break;
            }
            if entity.len() > 10 || !(c.is_ascii_alphanumeric() || c == '#') {
                entity.push(c);
                break;
            }
            entity.push(c);
        }
        if !terminated {
            out.push('&');
            out.push_str(&entity);
            continue;
        }
        let decoded = match entity.as_str() {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => {
                entity[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };
        match decoded {
            Some(c) => out.push(c),
            None => {
                out.push('&');
                out.push_str(&entity);
                out.push(';');
            }
        }
    }
    out
}

fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    decode_entities(&out).trim().to_string()
}

/// 在 HTML 中提取第一个 `<title>` 文本。
fn extract_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let open_end = lower[start..].find('>')? + start + 1;
    let end = lower[open_end..].find("</title>")? + open_end;
    let text = strip_tags(&html[open_end..end]);
    (!text.is_empty()).then_some(text)
}

/// 解析标签内的 `name="value"` 属性表（宽容大小写与单引号）。
fn parse_attrs(tag: &str) -> Vec<(String, String)> {
    let mut attrs = Vec::new();
    let bytes = tag.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
            i += 1;
        }
        let name_start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'-' | b'_' | b':'))
        {
            i += 1;
        }
        if i == name_start {
            break;
        }
        let name = tag[name_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let quote = bytes[i];
        if quote == b'"' || quote == b'\'' {
            i += 1;
            let val_start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            attrs.push((name, decode_entities(&tag[val_start..i])));
            i += 1;
        } else {
            let val_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                i += 1;
            }
            attrs.push((name, decode_entities(&tag[val_start..i])));
        }
    }
    attrs
}

/// 从 HTML 提取真实链接元数据：标题、描述、站点名、缩略图、favicon、oEmbed 端点、嵌入地址。
pub(crate) fn parse_html_metadata(html: &str, page_url: &str) -> Value {
    let mut meta = Map::new();
    if let Some(title) = extract_title(html) {
        meta.insert("title".into(), json!(title));
    }

    let lower = html.to_ascii_lowercase();
    let mut og: Map<String, Value> = Map::new();
    let mut favicon: Option<String> = None;
    let mut oembed_json: Option<String> = None;
    let mut scan = 0usize;
    while scan + 5 < lower.len() {
        let next_meta = lower[scan..].find("<meta").map(|i| i + scan);
        let next_link = lower[scan..].find("<link").map(|i| i + scan);
        let start = match (next_meta, next_link) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => break,
        };
        let Some(end) = lower[start..].find('>').map(|e| e + start) else {
            break;
        };
        let tag = &html[start..=end];
        let is_meta = lower[start..].starts_with("<meta");
        let attrs = parse_attrs(tag);
        let get = |key: &str| attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
        if is_meta {
            if let Some(prop) = get("property").or_else(|| get("name")) {
                let content = get("content").unwrap_or_default();
                match prop.as_str() {
                    "og:title" => {
                        og.insert("title".into(), json!(content));
                    }
                    "og:description" | "description" => {
                        og.insert("description".into(), json!(content));
                    }
                    "og:site_name" => {
                        og.insert("siteName".into(), json!(content));
                    }
                    "og:image" => {
                        og.insert("image".into(), json!(resolve_url(page_url, &content)));
                    }
                    "og:video" | "og:video:url" | "og:video:secure_url" => {
                        if !content.is_empty() && !og.contains_key("video") {
                            og.insert("video".into(), json!(resolve_url(page_url, &content)));
                        }
                    }
                    "og:type" => {
                        og.insert("type".into(), json!(content));
                    }
                    _ => {}
                }
            }
        } else {
            let rel = get("rel").unwrap_or_default().to_ascii_lowercase();
            if rel.contains("icon")
                && favicon.is_none()
                && let Some(href) = get("href")
                && !href.is_empty()
            {
                favicon = Some(resolve_url(page_url, &href));
            }
            // oEmbed 发现规范：<link rel="alternate" type="application/json+oembed" href="...">
            if rel.contains("alternate")
                && let Some(href) = get("href")
            {
                let ty = get("type").unwrap_or_default();
                if ty.contains("oembed") && ty.contains("json") && oembed_json.is_none() {
                    oembed_json = Some(resolve_url(page_url, &href));
                }
            }
        }
        scan = end + 1;
    }

    // 扫描 iframe 嵌入播放器地址（src 含 embed/player 的第一个）。
    let mut embed_src: Option<String> = None;
    let mut iscan = 0usize;
    while let Some(pos) = lower[iscan..].find("<iframe").map(|i| i + iscan) {
        let Some(end) = lower[pos..].find('>').map(|e| e + pos) else {
            break;
        };
        let attrs = parse_attrs(&html[pos..=end]);
        if let Some((_, src)) = attrs.iter().find(|(k, _)| k == "src") {
            let lower_src = src.to_ascii_lowercase();
            if lower_src.contains("embed") || lower_src.contains("player") {
                embed_src = Some(resolve_url(page_url, src));
                break;
            }
        }
        iscan = end + 1;
    }

    // 汇总：og 字段优先于 <title>。
    if let Some(t) = og.get("title").and_then(Value::as_str)
        && !t.is_empty()
    {
        meta.insert("title".into(), json!(t));
    }
    for (src, dst) in [
        ("description", "description"),
        ("siteName", "siteName"),
        ("image", "imageUrl"),
        ("type", "ogType"),
    ] {
        if let Some(v) = og.get(src).cloned() {
            meta.insert(dst.into(), v);
        }
    }
    if let Some(v) = og.get("video").cloned() {
        meta.insert("embedUrl".into(), v);
    }
    if let Some(f) = favicon {
        meta.insert("faviconUrl".into(), json!(f));
    }
    if let Some(o) = oembed_json {
        meta.insert("oembedEndpoint".into(), json!(o));
    }
    if let Some(e) = embed_src {
        meta.insert("embedUrl".into(), json!(e));
    }
    Value::Object(meta)
}

/// 抓取并解析 oEmbed JSON 端点；端点不可达或不是合法 JSON 时明确报错。
pub(crate) fn fetch_oembed(endpoint: &str, timeout_ms: u64) -> Result<Value, CommandError> {
    let resp = http_get(endpoint, timeout_ms)?;
    if !(200..300).contains(&resp.status) {
        return Err(CommandError::Io(format!(
            "oEmbed 端点返回 HTTP {}",
            resp.status
        )));
    }
    serde_json::from_slice::<Value>(&resp.body)
        .map_err(|e| CommandError::BadArgs(format!("oEmbed 响应不是合法 JSON：{e}")))
}

/// 抓取真实链接预览元数据。目标不可达、非 2xx 或正文不是 HTML 时明确报错。
pub(crate) fn fetch_link_metadata(url: &str, timeout_ms: u64) -> Result<Value, CommandError> {
    let resp = http_get(url, timeout_ms)?;
    if !(200..300).contains(&resp.status) {
        return Err(CommandError::Io(format!(
            "抓取 {url} 返回 HTTP {}，无法读取链接元数据",
            resp.status
        )));
    }
    let is_html = resp.content_type.contains("text/html") || resp.content_type.is_empty();
    if !is_html {
        return Err(CommandError::Io(format!(
            "抓取 {url} 返回的内容类型 {} 不是网页，无法解析链接元数据",
            resp.content_type
        )));
    }
    if resp.body.len() > MAX_HTML_BYTES {
        return Err(CommandError::Io("网页超过 1 MiB 上限，已拒绝解析".into()));
    }
    let html = resp.text();
    let mut meta = parse_html_metadata(&html, &resp.url);
    if let Some(obj) = meta.as_object_mut() {
        obj.insert("finalUrl".into(), json!(resp.url));
        obj.insert("httpStatus".into(), json!(resp.status));
    }
    Ok(meta)
}

/// 抓取二进制资源（缩略图/favicon）。非 2xx、空内容或超过上限时报错。
pub(crate) fn fetch_binary(
    url: &str,
    timeout_ms: u64,
    kind: &str,
) -> Result<(Vec<u8>, String), CommandError> {
    let resp = http_get(url, timeout_ms)?;
    if !(200..300).contains(&resp.status) {
        return Err(CommandError::Io(format!(
            "抓取{kind} {url} 返回 HTTP {}",
            resp.status
        )));
    }
    if resp.body.len() > MAX_BINARY_BYTES {
        return Err(CommandError::Io(format!(
            "{kind}超过 {MAX_BINARY_BYTES} 字节上限，已拒绝打包"
        )));
    }
    if resp.body.is_empty() {
        return Err(CommandError::Io(format!("{kind} {url} 内容为空")));
    }
    Ok((resp.body, resp.content_type.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_url_handles_absolute_and_relative() {
        let base = "http://example.com/dir/page.html";
        assert_eq!(resolve_url(base, "/a.png"), "http://example.com/a.png");
        assert_eq!(
            resolve_url(base, "img/b.png"),
            "http://example.com/dir/img/b.png"
        );
        assert_eq!(
            resolve_url(base, "//cdn.example.com/x.png"),
            "http://cdn.example.com/x.png"
        );
        assert_eq!(
            resolve_url(base, "https://other.com/y.png"),
            "https://other.com/y.png"
        );
    }

    #[test]
    fn parse_metadata_extracts_og_and_icons() {
        let html = r#"<html><head>
            <title>页面标题 &amp; 副题</title>
            <meta property="og:title" content="OG 标题"/>
            <meta property="og:description" content="描述文本"/>
            <meta property="og:image" content="/img/cover.png"/>
            <meta property="og:video" content="https://player.example.com/embed/abc"/>
            <link rel="icon" href="/favicon.ico"/>
            <link rel="alternate" type="application/json+oembed" href="/oembed.json"/>
            </head><body><iframe src="https://player.example.com/embed/abc"></iframe></body></html>"#;
        let meta = parse_html_metadata(html, "http://example.com/watch/1");
        assert_eq!(meta["title"], "OG 标题");
        assert_eq!(meta["description"], "描述文本");
        assert_eq!(meta["imageUrl"], "http://example.com/img/cover.png");
        assert_eq!(meta["faviconUrl"], "http://example.com/favicon.ico");
        assert_eq!(meta["oembedEndpoint"], "http://example.com/oembed.json");
        assert_eq!(meta["embedUrl"], "https://player.example.com/embed/abc");
    }

    #[test]
    fn entities_decode_named_and_numeric() {
        assert_eq!(decode_entities("a &amp; b &#65; &#x42;"), "a & b A B");
        assert_eq!(decode_entities("无实体"), "无实体");
    }
}
