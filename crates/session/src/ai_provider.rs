//! 开放 AI 模型适配层（不绑定任何官方服务）。
//!
//! 支持用户自选：
//! - `openai-compat`：任意 OpenAI 兼容端点（本地 Ollama `/v1`、vLLM、LM Studio、DeepSeek、OpenRouter、OpenAI、自建网关等）
//! - `ollama`：原生本地 Ollama 服务（`/api/chat`，完全离线断网可用）
//! - `anthropic`：Anthropic Messages 协议端点（`/v1/messages`）
//! - `command`：本地可执行程序 / Agent（经结构化 JSON stdin/stdout 通信，绝不拼接 shell，带超时控制）
//!
//! 密钥安全：仅登记环境变量名称 `apiKeyEnv`，绝不将明文密钥写入文档、偏好或日志。

use crate::{CommandError, Session};
use serde_json::{Map, Value, json};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(crate) const AI_PROVIDER_PREF_KEY: &str = "ai.provider";

/// 已配置的开放 AI 提供方。
#[derive(Clone, Debug)]
pub(crate) struct AiProviderConfig {
    pub protocol: String,
    pub endpoint: Option<String>,
    pub model: Option<String>,
    pub image_endpoint: Option<String>,
    pub image_model: Option<String>,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub api_key_env: Option<String>,
    pub timeout_ms: u64,
}

/// 真实模型调用返回元信息（供调用方审计模型来源与可核实用量）。
#[derive(Clone, Debug)]
pub(crate) struct AiCallMeta {
    pub protocol: String,
    pub model: String,
    pub endpoint_or_cmd: String,
    pub usage: Value,
}

impl AiProviderConfig {
    pub(crate) fn from_session(session: &Session) -> Option<Self> {
        let obj = session.preference(AI_PROVIDER_PREF_KEY)?.as_object()?;
        let protocol = obj.get("protocol")?.as_str()?.trim().to_string();
        if protocol.is_empty() || protocol == "none" {
            return None;
        }
        let str_field = |k: &str| {
            obj.get(k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        let args = obj
            .get("args")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let timeout_ms = obj
            .get("timeoutMs")
            .and_then(Value::as_u64)
            .unwrap_or(30_000)
            .clamp(500, 300_000);
        Some(Self {
            protocol,
            endpoint: str_field("endpoint"),
            model: str_field("model"),
            image_endpoint: str_field("imageEndpoint"),
            image_model: str_field("imageModel"),
            command: str_field("command"),
            args,
            api_key_env: str_field("apiKeyEnv"),
            timeout_ms,
        })
    }

    pub(crate) fn capabilities(&self) -> Value {
        let has_text = match self.protocol.as_str() {
            "openai-compat" | "ollama" | "anthropic" => {
                self.endpoint.is_some() && self.model.is_some()
            }
            "command" => self.command.is_some(),
            _ => false,
        };
        let has_image = match self.protocol.as_str() {
            "openai-compat" => self.image_endpoint.is_some() || self.image_model.is_some(),
            "command" => self.command.is_some(),
            _ => false,
        };
        json!({
            "text": has_text,
            "structuredJson": has_text,
            "imageGenerate": has_image,
            "imageEdit": true, // 本地纯 Rust 像素级背景移除离线始终可用
            "tools": self.protocol == "command" || self.protocol == "openai-compat",
        })
    }

    pub(crate) fn to_status_json(&self) -> Value {
        let has_key = self
            .api_key_env
            .as_deref()
            .is_some_and(|env_name| std::env::var(env_name).is_ok_and(|v| !v.is_empty()));
        json!({
            "configured": true,
            "protocol": self.protocol,
            "endpoint": self.endpoint,
            "model": self.model,
            "imageEndpoint": self.image_endpoint,
            "imageModel": self.image_model,
            "command": self.command,
            "args": self.args,
            "apiKeyEnv": self.api_key_env,
            "apiKeyPresent": has_key,
            "timeoutMs": self.timeout_ms,
            "capabilities": self.capabilities(),
        })
    }

    fn resolve_api_key(&self) -> Result<Option<String>, CommandError> {
        let Some(env_name) = self.api_key_env.as_deref() else {
            return Ok(None);
        };
        match std::env::var(env_name) {
            Ok(v) if !v.trim().is_empty() => Ok(Some(v)),
            _ => Err(CommandError::BadArgs(format!(
                "未读取到已配置的密钥环境变量 {env_name}，请先在运行环境中设置该变量"
            ))),
        }
    }
}

/// 生成文本内容（严格返回真实模型结果，失败直接报错绝不伪造）。
pub(crate) fn generate_text(
    cfg: &AiProviderConfig,
    task: &str,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<(String, AiCallMeta), CommandError> {
    match cfg.protocol.as_str() {
        "openai-compat" => call_openai_chat(cfg, system_prompt, user_prompt),
        "ollama" => call_ollama_chat(cfg, system_prompt, user_prompt),
        "anthropic" => call_anthropic_messages(cfg, system_prompt, user_prompt),
        "command" => call_local_command_text(cfg, task, system_prompt, user_prompt),
        other => Err(CommandError::BadArgs(format!(
            "不支持的 AI 协议：{other}（支持 openai-compat/ollama/anthropic/command）"
        ))),
    }
}

/// 生成结构化条目列表（优先解析 JSON 数组或 `items` 字段，其次按非空行切分；空结果直接报错）。
pub(crate) fn generate_items(
    cfg: &AiProviderConfig,
    task: &str,
    system_prompt: &str,
    user_prompt: &str,
    limit: usize,
) -> Result<(Vec<String>, AiCallMeta), CommandError> {
    let (raw, meta) = generate_text(cfg, task, system_prompt, user_prompt)?;
    let items = parse_structured_items(&raw, limit);
    if items.is_empty() {
        return Err(CommandError::BadArgs(
            "模型返回内容为空或无法解析为有效分支列表，已拒绝写入".into(),
        ));
    }
    Ok((items, meta))
}

/// 调用用户自选图像模型生成真实图片字节（支持 OpenAI 兼容 Images API 或本地进程适配器）。
pub(crate) fn generate_image(
    cfg: &AiProviderConfig,
    prompt: &str,
    style: &str,
    width: usize,
    height: usize,
) -> Result<(Vec<u8>, AiCallMeta), CommandError> {
    match cfg.protocol.as_str() {
        "openai-compat" => call_openai_image(cfg, prompt, style, width, height),
        "command" => call_local_command_image(cfg, prompt, style, width, height),
        other => Err(CommandError::BadArgs(format!(
            "当前 AI 协议 {other} 未配置图像生成能力，请改用支持图像生成的 openai-compat 或 command 适配器"
        ))),
    }
}

// ---- 各协议适配器实现 ----

fn call_openai_chat(
    cfg: &AiProviderConfig,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<(String, AiCallMeta), CommandError> {
    let base = cfg
        .endpoint
        .as_deref()
        .ok_or_else(|| CommandError::BadArgs("openai-compat 缺少 endpoint 配置".into()))?;
    let model = cfg
        .model
        .as_deref()
        .ok_or_else(|| CommandError::BadArgs("openai-compat 缺少 model 配置".into()))?;
    let url = if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{}/chat/completions", base.trim_end_matches('/'))
    };
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    if let Some(key) = cfg.resolve_api_key()? {
        headers.push(("Authorization".to_string(), format!("Bearer {key}")));
    }
    let body = json!({
        "model": model,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": user_prompt }
        ],
        "temperature": 0.4,
    });
    let resp = http_post_json(&url, &headers, &body, cfg.timeout_ms)?;
    let text = resp
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            CommandError::BadArgs(
                "OpenAI 兼容接口未返回有效文本内容（响应缺少 choices[0].message.content）"
                    .to_string(),
            )
        })?
        .to_string();
    let usage = resp.get("usage").cloned().unwrap_or(Value::Null);
    Ok((
        text,
        AiCallMeta {
            protocol: cfg.protocol.clone(),
            model: model.to_string(),
            endpoint_or_cmd: url,
            usage,
        },
    ))
}

fn call_ollama_chat(
    cfg: &AiProviderConfig,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<(String, AiCallMeta), CommandError> {
    let base = cfg.endpoint.as_deref().unwrap_or("http://127.0.0.1:11434");
    let model = cfg
        .model
        .as_deref()
        .ok_or_else(|| CommandError::BadArgs("ollama 缺少 model 配置".into()))?;
    let url = if base.ends_with("/api/chat") {
        base.to_string()
    } else {
        format!("{}/api/chat", base.trim_end_matches('/'))
    };
    let headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    let body = json!({
        "model": model,
        "stream": false,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": user_prompt }
        ],
    });
    let resp = http_post_json(&url, &headers, &body, cfg.timeout_ms)?;
    let text = resp
        .pointer("/message/content")
        .or_else(|| resp.get("response"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::BadArgs("Ollama 未返回有效文本内容".into()))?
        .to_string();
    let usage = json!({
        "promptEvalCount": resp.get("prompt_eval_count").cloned().unwrap_or(Value::Null),
        "evalCount": resp.get("eval_count").cloned().unwrap_or(Value::Null),
    });
    Ok((
        text,
        AiCallMeta {
            protocol: cfg.protocol.clone(),
            model: model.to_string(),
            endpoint_or_cmd: url,
            usage,
        },
    ))
}

fn call_anthropic_messages(
    cfg: &AiProviderConfig,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<(String, AiCallMeta), CommandError> {
    let base = cfg
        .endpoint
        .as_deref()
        .ok_or_else(|| CommandError::BadArgs("anthropic 缺少 endpoint 配置".into()))?;
    let model = cfg
        .model
        .as_deref()
        .ok_or_else(|| CommandError::BadArgs("anthropic 缺少 model 配置".into()))?;
    let url = if base.ends_with("/v1/messages") {
        base.to_string()
    } else {
        format!("{}/v1/messages", base.trim_end_matches('/'))
    };
    let mut headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("anthropic-version".to_string(), "2023-06-01".to_string()),
    ];
    if let Some(key) = cfg.resolve_api_key()? {
        headers.push(("x-api-key".to_string(), key));
    }
    let body = json!({
        "model": model,
        "max_tokens": 1024,
        "system": system_prompt,
        "messages": [
            { "role": "user", "content": user_prompt }
        ],
    });
    let resp = http_post_json(&url, &headers, &body, cfg.timeout_ms)?;
    let text = resp
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::BadArgs("Anthropic 接口未返回有效文本内容".into()))?
        .to_string();
    let usage = resp.get("usage").cloned().unwrap_or(Value::Null);
    Ok((
        text,
        AiCallMeta {
            protocol: cfg.protocol.clone(),
            model: model.to_string(),
            endpoint_or_cmd: url,
            usage,
        },
    ))
}

fn call_openai_image(
    cfg: &AiProviderConfig,
    prompt: &str,
    style: &str,
    width: usize,
    height: usize,
) -> Result<(Vec<u8>, AiCallMeta), CommandError> {
    let base = cfg
        .image_endpoint
        .as_deref()
        .or(cfg.endpoint.as_deref())
        .ok_or_else(|| CommandError::BadArgs("缺少图像生成端点 imageEndpoint/endpoint".into()))?;
    let model = cfg
        .image_model
        .as_deref()
        .or(cfg.model.as_deref())
        .ok_or_else(|| CommandError::BadArgs("缺少图像模型名 imageModel/model".into()))?;
    let url = if base.ends_with("/images/generations") {
        base.to_string()
    } else {
        format!("{}/images/generations", base.trim_end_matches('/'))
    };
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    if let Some(key) = cfg.resolve_api_key()? {
        headers.push(("Authorization".to_string(), format!("Bearer {key}")));
    }
    let body = json!({
        "model": model,
        "prompt": format!("[{style}] {prompt}"),
        "size": format!("{width}x{height}"),
        "response_format": "b64_json",
    });
    let resp = http_post_json(&url, &headers, &body, cfg.timeout_ms)?;
    let b64 = resp
        .pointer("/data/0/b64_json")
        .or_else(|| resp.get("pngBase64"))
        .and_then(Value::as_str)
        .ok_or_else(|| CommandError::BadArgs("图像模型响应缺少 data[0].b64_json 字段".into()))?;
    let bytes = base64_decode(b64)?;
    Ok((
        bytes,
        AiCallMeta {
            protocol: cfg.protocol.clone(),
            model: model.to_string(),
            endpoint_or_cmd: url,
            usage: resp.get("usage").cloned().unwrap_or(Value::Null),
        },
    ))
}

fn call_local_command_text(
    cfg: &AiProviderConfig,
    task: &str,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<(String, AiCallMeta), CommandError> {
    let req = json!({
        "kind": "text",
        "task": task,
        "model": cfg.model,
        "system": system_prompt,
        "prompt": user_prompt,
    });
    let resp = invoke_local_process(cfg, &req)?;
    let text = if let Some(items) = resp.get("items").and_then(Value::as_array) {
        serde_json::to_string(items).unwrap_or_default()
    } else {
        resp.get("text")
            .or_else(|| resp.get("content"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    if text.is_empty() {
        return Err(CommandError::BadArgs(
            "本地进程适配器未返回非空 text/items 字段".into(),
        ));
    }
    Ok((
        text,
        AiCallMeta {
            protocol: "command".into(),
            model: cfg
                .model
                .clone()
                .unwrap_or_else(|| "local-command".to_string()),
            endpoint_or_cmd: cfg.command.clone().unwrap_or_default(),
            usage: resp.get("usage").cloned().unwrap_or(Value::Null),
        },
    ))
}

fn call_local_command_image(
    cfg: &AiProviderConfig,
    prompt: &str,
    style: &str,
    width: usize,
    height: usize,
) -> Result<(Vec<u8>, AiCallMeta), CommandError> {
    let req = json!({
        "kind": "image",
        "model": cfg.image_model.as_deref().or(cfg.model.as_deref()),
        "prompt": prompt,
        "style": style,
        "width": width,
        "height": height,
    });
    let resp = invoke_local_process(cfg, &req)?;
    let bytes = if let Some(b64) = resp
        .get("imageBase64")
        .or_else(|| resp.get("pngBase64"))
        .or_else(|| resp.get("b64_json"))
        .and_then(Value::as_str)
    {
        base64_decode(b64)?
    } else if let Some(path) = resp.get("imagePath").and_then(Value::as_str) {
        std::fs::read(path)?
    } else {
        return Err(CommandError::BadArgs(
            "本地图像进程未返回 imageBase64/pngBase64/imagePath".into(),
        ));
    };
    Ok((
        bytes,
        AiCallMeta {
            protocol: "command".into(),
            model: cfg
                .image_model
                .clone()
                .or_else(|| cfg.model.clone())
                .unwrap_or_else(|| "local-command".to_string()),
            endpoint_or_cmd: cfg.command.clone().unwrap_or_default(),
            usage: resp.get("usage").cloned().unwrap_or(Value::Null),
        },
    ))
}

/// 直接以参数数组启动用户指定的可执行程序（绝不拼接 shell），通过标准输入输出交换 JSON 并强制超时。
fn invoke_local_process(cfg: &AiProviderConfig, request: &Value) -> Result<Value, CommandError> {
    let bin = cfg
        .command
        .as_deref()
        .ok_or_else(|| CommandError::BadArgs("command 协议缺少可执行程序路径 command".into()))?;
    let mut child = Command::new(bin)
        .args(&cfg.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| CommandError::Io(format!("启动本地 AI 进程 {bin} 失败：{e}")))?;

    let payload = serde_json::to_vec(request)
        .map_err(|e| CommandError::Internal(format!("序列化请求失败：{e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(&payload);
        let _ = stdin.write_all(b"\n");
    }

    let deadline = Instant::now() + Duration::from_millis(cfg.timeout_ms);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stdout = Vec::new();
                if let Some(mut out) = child.stdout.take() {
                    let _ = out.read_to_end(&mut stdout);
                }
                let mut stderr = Vec::new();
                if let Some(mut err) = child.stderr.take() {
                    let _ = err.read_to_end(&mut stderr);
                }
                if !status.success() {
                    let err_msg = String::from_utf8_lossy(&stderr).trim().to_string();
                    return Err(CommandError::BadArgs(format!(
                        "本地 AI 进程退出失败（状态 {:?}）：{err_msg}",
                        status.code()
                    )));
                }
                return serde_json::from_slice::<Value>(&stdout).map_err(|e| {
                    CommandError::BadArgs(format!("本地 AI 进程输出不是合法 JSON：{e}"))
                });
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(CommandError::Io(format!(
                        "本地 AI 进程超时（超过 {} ms），已终止并保留原文档",
                        cfg.timeout_ms
                    )));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(CommandError::Io(format!("等待本地 AI 进程失败：{e}")));
            }
        }
    }
}

// ---- 零额外依赖 HTTP / HTTPS POST 客户端 ----

pub(crate) fn http_post_json(
    url: &str,
    headers: &[(String, String)],
    body: &Value,
    timeout_ms: u64,
) -> Result<Value, CommandError> {
    let body_bytes = serde_json::to_vec(body)
        .map_err(|e| CommandError::Internal(format!("序列化 JSON 失败：{e}")))?;

    if let Some(rest) = url.strip_prefix("http://") {
        return http_plain_post_json(rest, headers, &body_bytes, timeout_ms);
    }
    if url.starts_with("https://") {
        return https_curl_post_json(url, headers, &body_bytes, timeout_ms);
    }
    Err(CommandError::BadArgs(format!(
        "仅支持 http:// 或 https:// 端点，收到：{url}"
    )))
}

/// 纯 Rust `TcpStream` HTTP/1.1 POST（用于本地 Ollama / 回环 / 自建网关，跨平台零外部依赖）。
fn http_plain_post_json(
    without_scheme: &str,
    headers: &[(String, String)],
    body: &[u8],
    timeout_ms: u64,
) -> Result<Value, CommandError> {
    let (authority, path) = match without_scheme.find('/') {
        Some(idx) => (&without_scheme[..idx], &without_scheme[idx..]),
        None => (without_scheme, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !h.contains(']') || authority.contains("]:") => {
            let port_num = p
                .parse::<u16>()
                .map_err(|_| CommandError::BadArgs(format!("无效端口号：{p}")))?;
            (h.trim_matches(['[', ']']), port_num)
        }
        _ => (authority.trim_matches(['[', ']']), 80u16),
    };
    let timeout = Duration::from_millis(timeout_ms);
    let addr = (host, port)
        .to_socket_addrs()
        .map_err(|e| CommandError::Io(format!("解析 AI 端点地址 {host}:{port} 失败：{e}")))?
        .next()
        .ok_or_else(|| CommandError::Io(format!("无法解析 AI 端点地址 {host}:{port}")))?;

    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| CommandError::Io(format!("连接 AI 服务 {host}:{port} 失败：{e}")))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let mut req = format!(
        "POST {path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        let clean_v = v.replace(['\r', '\n'], "");
        req.push_str(&format!("{k}: {clean_v}\r\n"));
    }
    req.push_str("\r\n");
    let mut packet = Vec::with_capacity(req.len() + body.len());
    packet.extend_from_slice(req.as_bytes());
    packet.extend_from_slice(body);
    stream
        .write_all(&packet)
        .and_then(|_| stream.flush())
        .map_err(|e| CommandError::Io(format!("发送 AI 请求失败：{e}")))?;

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| CommandError::Io(format!("读取 AI 响应失败：{e}")))?;

    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| CommandError::Io("AI 服务返回了无效 HTTP 响应".into()))?;
    let header_text = String::from_utf8_lossy(&raw[..header_end]);
    let status_line = header_text.lines().next().unwrap_or("");
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let is_chunked = header_text.lines().any(|line| {
        line.to_ascii_lowercase().starts_with("transfer-encoding:")
            && line.to_ascii_lowercase().contains("chunked")
    });
    let payload_slice = &raw[header_end + 4..];
    let payload = if is_chunked {
        decode_chunked(payload_slice)?
    } else {
        payload_slice.to_vec()
    };

    if !(200..300).contains(&status_code) {
        let snippet: String = String::from_utf8_lossy(&payload)
            .chars()
            .take(300)
            .collect();
        return Err(CommandError::BadArgs(format!(
            "AI 服务返回 HTTP {status_code}：{snippet}"
        )));
    }
    serde_json::from_slice::<Value>(&payload)
        .map_err(|e| CommandError::BadArgs(format!("AI 服务响应不是合法 JSON：{e}")))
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

/// HTTPS 端点通过系统 `curl` 发起请求（不经过 shell；认证头经 stdin `-K -` 传入，不暴露于进程命令行）。
fn https_curl_post_json(
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
    timeout_ms: u64,
) -> Result<Value, CommandError> {
    let max_time_secs = timeout_ms.div_ceil(1000).max(1);
    let mut config = format!(
        "url = \"{}\"\nmax-time = {}\nsilent\nshow-error\nwrite-out = \"\\n%{{http_code}}\"\n",
        escape_curl_cfg(url),
        max_time_secs
    );
    for (k, v) in headers {
        let clean_v = v.replace(['\r', '\n'], "");
        config.push_str(&format!(
            "header = \"{}: {}\"\n",
            escape_curl_cfg(k),
            escape_curl_cfg(&clean_v)
        ));
    }
    let body_str = String::from_utf8_lossy(body);
    config.push_str(&format!("data-raw = \"{}\"\n", escape_curl_cfg(&body_str)));

    let mut child = Command::new("curl")
        .args(["-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| CommandError::Io(format!("调用系统 curl 访问 HTTPS 模型端点失败：{e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(config.as_bytes());
    }
    let output = child
        .wait_with_output()
        .map_err(|e| CommandError::Io(format!("等待 HTTPS 模型响应失败：{e}")))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(CommandError::Io(format!("HTTPS 模型请求失败：{err}")));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let (resp_body, code_str) = text.rsplit_once('\n').unwrap_or((&text, "0"));
    let code = code_str.trim().parse::<u16>().unwrap_or(0);
    if !(200..300).contains(&code) {
        let snippet: String = resp_body.chars().take(300).collect();
        return Err(CommandError::BadArgs(format!(
            "AI 服务返回 HTTP {code}：{snippet}"
        )));
    }
    serde_json::from_str::<Value>(resp_body)
        .map_err(|e| CommandError::BadArgs(format!("AI 服务响应不是合法 JSON：{e}")))
}

fn escape_curl_cfg(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

fn parse_structured_items(raw: &str, limit: usize) -> Vec<String> {
    let trimmed = raw.trim();
    // 尝试提取 JSON 数组（支持 ```json ... ``` 包裹）
    let unwrapped = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|s| s.trim().strip_suffix("```").unwrap_or(s).trim())
        .unwrap_or(trimmed);
    if let Ok(val) = serde_json::from_str::<Value>(unwrapped) {
        let arr = val
            .as_array()
            .or_else(|| val.get("items").and_then(Value::as_array))
            .or_else(|| val.get("branches").and_then(Value::as_array));
        if let Some(items) = arr {
            let parsed: Vec<String> = items
                .iter()
                .filter_map(|v| {
                    v.as_str()
                        .or_else(|| v.get("title").and_then(Value::as_str))
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                })
                .take(limit)
                .collect();
            if !parsed.is_empty() {
                return parsed;
            }
        }
    }
    trimmed
        .lines()
        .map(|line| {
            let l = line.trim();
            let l = l
                .trim_start_matches(['-', '*', '•', '·'])
                .trim_start_matches(|c: char| c.is_ascii_digit())
                .trim_start_matches(['.', '、', ')', '）'])
                .trim();
            l.to_string()
        })
        .filter(|s| !s.is_empty())
        .take(limit)
        .collect()
}

fn base64_decode(input: &str) -> Result<Vec<u8>, CommandError> {
    let clean_raw = input
        .find("base64,")
        .map_or(input, |i| &input[i + "base64,".len()..]);
    let clean: Vec<u8> = clean_raw
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if !clean.len().is_multiple_of(4) {
        return Err(CommandError::BadArgs("图像 Base64 长度不合法".into()));
    }
    let val = |b: u8| -> Result<u8, CommandError> {
        match b {
            b'A'..=b'Z' => Ok(b - b'A'),
            b'a'..=b'z' => Ok(b - b'a' + 26),
            b'0'..=b'9' => Ok(b - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err(CommandError::BadArgs("图像 Base64 包含非法字符".into())),
        }
    };
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for chunk in clean.as_chunks::<4>().0 {
        let v0 = u32::from(val(chunk[0])?);
        let v1 = u32::from(val(chunk[1])?);
        let pad2 = chunk[2] == b'=';
        let pad3 = chunk[3] == b'=';
        let v2 = if pad2 { 0 } else { u32::from(val(chunk[2])?) };
        let v3 = if pad3 { 0 } else { u32::from(val(chunk[3])?) };
        let n = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push(((n >> 16) & 0xff) as u8);
        if !pad2 {
            out.push(((n >> 8) & 0xff) as u8);
        }
        if !pad3 {
            out.push((n & 0xff) as u8);
        }
    }
    Ok(out)
}

/// 渲染未配置模型时的离线兼容矢量 PNG（明确标记 unconfigured，绝不假冒远程模型）。
pub(crate) fn render_offline_card_png(
    style: &str,
    prompt: &str,
    width: usize,
    height: usize,
) -> Result<Vec<u8>, CommandError> {
    let w = width.clamp(64, 1024);
    let h = height.clamp(64, 1024);
    let (bg, fg, accent) = match style {
        "3d" => ("#e0f2fe", "#0c4a6e", "#0284c7"),
        "handDrawn" => ("#fef3c7", "#78350f", "#d97706"),
        "minimal" => ("#f8fafc", "#0f172a", "#475569"),
        "watercolor" => ("#fce7f3", "#831843", "#db2777"),
        _ => ("#eef2ff", "#1e1b4b", "#4f46e5"),
    };
    let escaped = prompt
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><rect width="{w}" height="{h}" fill="{bg}"/><circle cx="{cx}" cy="{cy}" r="{r}" fill="{accent}"/><text x="{cx}" y="{ty}" text-anchor="middle" font-size="16" fill="{fg}">{escaped}</text></svg>"##,
        cx = w / 2,
        cy = h / 2 - 12,
        r = (w.min(h) / 4).max(16),
        ty = h.saturating_sub(24),
    );
    let (png, _, _) = mm_export::svg_to_raster(&svg, mm_export::RasterFormat::Png)
        .map_err(CommandError::BadArgs)?;
    Ok(png)
}

/// `ai.provider` 命令实现：配置、查询或清除用户自选的本地/云端/自定义 API/进程 AI 适配器。
pub(crate) fn command_ai_provider(
    session: &mut Session,
    args: &crate::Args,
) -> Result<Value, CommandError> {
    let arg_str = |key: &str| args.get(key).and_then(Value::as_str);
    let action = arg_str("action").unwrap_or("status");
    match action {
        "status" => match AiProviderConfig::from_session(session) {
            Some(cfg) => Ok(cfg.to_status_json()),
            None => Ok(json!({
                "configured": false,
                "protocol": "none",
                "capabilities": {
                    "text": false,
                    "structuredJson": false,
                    "imageGenerate": false,
                    "imageEdit": true,
                    "tools": false,
                },
            })),
        },
        "configure" => {
            let protocol = arg_str("protocol")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    CommandError::BadArgs(
                        "configure 需要 protocol（openai-compat/ollama/anthropic/command）".into(),
                    )
                })?;
            if !matches!(
                protocol,
                "openai-compat" | "ollama" | "anthropic" | "command"
            ) {
                return Err(CommandError::BadArgs(format!(
                    "不支持的 protocol：{protocol}，可选 openai-compat/ollama/anthropic/command"
                )));
            }
            if args.contains_key("apiKey") {
                return Err(CommandError::BadArgs(
                    "禁止直接传入明文 apiKey；请改用 apiKeyEnv 指定环境变量名".into(),
                ));
            }
            let mut obj = Map::new();
            obj.insert("protocol".into(), json!(protocol));
            for key in [
                "endpoint",
                "model",
                "imageEndpoint",
                "imageModel",
                "command",
                "apiKeyEnv",
            ] {
                if let Some(v) = arg_str(key).map(str::trim).filter(|s| !s.is_empty()) {
                    obj.insert(key.into(), json!(v));
                }
            }
            if let Some(arr) = args.get("args").and_then(Value::as_array) {
                let strings: Vec<Value> = arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|s| json!(s))
                    .collect();
                obj.insert("args".into(), Value::Array(strings));
            }
            if let Some(ms) = args.get("timeoutMs").and_then(Value::as_u64) {
                obj.insert("timeoutMs".into(), json!(ms.clamp(500, 300_000)));
            }
            if protocol == "command" && !obj.contains_key("command") {
                return Err(CommandError::BadArgs(
                    "protocol=command 时必须指定可执行程序 command".into(),
                ));
            }
            if matches!(protocol, "openai-compat" | "anthropic") && !obj.contains_key("endpoint") {
                return Err(CommandError::BadArgs(format!(
                    "protocol={protocol} 时必须指定 endpoint"
                )));
            }
            session.set_preference(AI_PROVIDER_PREF_KEY, Value::Object(obj))?;
            let cfg = AiProviderConfig::from_session(session)
                .ok_or_else(|| CommandError::Internal("保存 AI 提供方配置失败".into()))?;
            Ok(cfg.to_status_json())
        }
        "clear" => {
            session.set_preference(AI_PROVIDER_PREF_KEY, json!({ "protocol": "none" }))?;
            Ok(json!({ "configured": false, "protocol": "none", "cleared": true }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 status/configure/clear，收到 {other}"
        ))),
    }
}
