//! 智能体运维与 AI 内容生成 10 项引擎命令：
//! `ai.agent.attachments`、`ai.agent.sessions`、`ai.agent.connectors`、`ai.agent.review`、
//! `ai.createWithAI`、`ai.workBreakdown`、`ai.growIdeas`、`ai.todo`、`ai.explain`、
//! `ai.generateContent`。
//!
//! 真实性约束（本文件全部命令遵守）：
//! - 未配置 provider 一律明确报错，绝不模板拼接冒充 AI 结果；
//! - 抓取类来源（link/youtube）走连接器真实 HTTP 管线，失败即报错；
//! - 写入导图一律走命令事务（可撤销），讨论模式在执行层硬拒绝。

use mm_model::{Op, TopicKey};
use serde_json::{Map, Value, json};

use super::cloud_ai_ext::{load_ai_state, reject_if_discussion_mode, save_ai_state};
use super::fields::{Owner, set_extension, set_field};
use super::{flag, index, required_topic, text};
use crate::{Args, CommandError, Session};
use std::path::{Path, PathBuf};

pub(crate) const MAX_ATTACHMENTS: usize = 5;
const MAX_SESSIONS_PER_FILE: usize = 50;
const CONNECTORS: &[&str] = &["notion", "webSearch", "webRead"];
/// 单个附件落盘读取上限（字节）。
const ATTACH_MAX_BYTES: usize = 512 * 1024;
/// 文本附件进入模型上下文的字符上限。
const ATTACH_TEXT_CHARS: usize = 8000;
/// 每个会话持久化的消息上限。
const SESSION_MESSAGE_CAP: usize = 200;

fn attach_children(
    session: &mut Session,
    parent: TopicKey,
    titles: &[String],
) -> Result<Vec<(TopicKey, String)>, CommandError> {
    let mut created = Vec::with_capacity(titles.len());
    let base_idx = session
        .doc()
        .topic(parent)
        .map_or(0, |t| t.children().len());
    for (offset, title) in titles.iter().enumerate() {
        let (key, id) = session.new_topic(title.clone())?;
        session.apply(Op::Attach {
            topic: key,
            parent,
            index: base_idx + offset,
        })?;
        created.push((key, id));
    }
    Ok(created)
}

// ---- 智能体会话持久化（按文件隔离，真实落盘跨重启） ----

/// 按打开文件路径派生隔离键；未落盘的内存文档不持久化（诚实标注 ephemeral）。
pub(crate) fn chat_file_key(session: &Session) -> String {
    match session.path() {
        Some(p) => {
            let canon = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
            let raw = canon.display().to_string();
            format!("f{}", &mm_format_xmind::sha256_hex(raw.as_bytes())[..16])
        }
        None => "scratch".to_string(),
    }
}

fn sessions_root(store_dir: &Path, file_key: &str) -> PathBuf {
    store_dir.join("ai-sessions").join(file_key)
}

fn session_index_path(store_dir: &Path, file_key: &str) -> PathBuf {
    sessions_root(store_dir, file_key).join("index.json")
}

fn session_messages_path(store_dir: &Path, file_key: &str, session_id: &str) -> PathBuf {
    sessions_root(store_dir, file_key).join(format!("{session_id}.json"))
}

pub(crate) fn load_session_index(
    store_dir: &Path,
    file_key: &str,
) -> Result<Map<String, Value>, CommandError> {
    let path = session_index_path(store_dir, file_key);
    match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .ok_or_else(|| CommandError::Io(format!("智能体会话索引损坏：{}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn save_session_index(
    store_dir: &Path,
    file_key: &str,
    index_obj: &Map<String, Value>,
) -> Result<(), CommandError> {
    let root = sessions_root(store_dir, file_key);
    std::fs::create_dir_all(&root)?;
    let bytes = serde_json::to_vec_pretty(&Value::Object(index_obj.clone()))
        .map_err(|e| CommandError::Internal(format!("序列化会话索引失败：{e}")))?;
    crate::store::write_atomic(&session_index_path(store_dir, file_key), &bytes)?;
    Ok(())
}

pub(crate) fn load_session_messages(
    store_dir: &Path,
    file_key: &str,
    session_id: &str,
) -> Result<Vec<Value>, CommandError> {
    let path = session_messages_path(store_dir, file_key, session_id);
    match std::fs::read(&path) {
        Ok(bytes) => {
            let v: Value = serde_json::from_slice(&bytes)
                .map_err(|e| CommandError::Io(format!("智能体消息文件损坏：{e}")))?;
            Ok(v.as_array().cloned().unwrap_or_default())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn save_session_messages(
    store_dir: &Path,
    file_key: &str,
    session_id: &str,
    messages: &[Value],
) -> Result<(), CommandError> {
    let root = sessions_root(store_dir, file_key);
    std::fs::create_dir_all(&root)?;
    let capped: Vec<Value> = messages
        .iter()
        .rev()
        .take(SESSION_MESSAGE_CAP)
        .rev()
        .cloned()
        .collect();
    let bytes = serde_json::to_vec_pretty(&Value::Array(capped))
        .map_err(|e| CommandError::Internal(format!("序列化会话消息失败：{e}")))?;
    crate::store::write_atomic(
        &session_messages_path(store_dir, file_key, session_id),
        &bytes,
    )?;
    Ok(())
}

/// 导图大纲（含主题 ID）文本，供智能体系统提示引用真实目标。
pub(crate) fn outline_with_ids(session: &Session, max_rows: usize) -> String {
    let mut rows: Vec<String> = Vec::new();
    for (sheet_idx, sheet) in session.doc().sheets().iter().enumerate() {
        let mut stack: Vec<(TopicKey, usize)> = vec![(sheet.root, 0)];
        while let Some((key, depth)) = stack.pop() {
            if rows.len() >= max_rows {
                rows.push("……（大纲过长已截断）".into());
                return rows.join("\n");
            }
            let Some(topic) = session.doc().topic(key) else {
                continue;
            };
            rows.push(format!(
                "{}[{}] {}",
                "  ".repeat(depth),
                topic.id,
                topic.title_str()
            ));
            let children = topic.children().to_vec();
            for child in children.into_iter().rev() {
                stack.push((child, depth + 1));
            }
        }
        if sheet_idx + 1 < session.doc().sheets().len() {
            rows.push(format!("--- 画布 {} ---", sheet_idx + 2));
        }
    }
    rows.join("\n")
}

// ---- 智能体提案：校验 + 命令事务执行 ----

/// 智能体提案允许调用的命令白名单判定：
/// 只读查询一律允许；写命令仅限导图编辑族（topic./insert./sheet./style./text./structure./doc. 等），
/// 明确禁止文件/云/账号/工具/应用级副作用与撤销重做。
fn proposal_command_allowed(id: &str, effect: crate::Effect) -> bool {
    if effect != crate::Effect::Edit {
        return matches!(effect, crate::Effect::Query | crate::Effect::View);
    }
    const ALLOWED_WRITE_PREFIXES: &[&str] = &[
        "topic.",
        "insert.",
        "sheet.",
        "style.",
        "text.",
        "structure.",
        "doc.",
        "attachment.",
        "image.",
        "relationship.",
        "summary.",
        "boundary.",
        "callout.",
        "note.",
        "marker.",
        "label.",
        "comment.",
        "task.",
        "map.",
        "find.",
    ];
    ALLOWED_WRITE_PREFIXES.iter().any(|p| id.starts_with(p))
}

/// 校验并执行一组智能体提案：每条走独立命令事务（可撤销、记入 AI 审阅）。
/// 校验阶段（未知命令/越权命令/参数形状）失败时整组拒绝、不写入任何内容；
/// 执行阶段遇错停止并报告（已执行部分保留可撤销）。返回 `(成功条数, 逐条结果)`。
pub(crate) fn execute_proposals(
    session: &mut Session,
    proposals: &[Value],
) -> Result<(usize, Vec<Value>), CommandError> {
    if proposals.is_empty() {
        return Err(CommandError::BadArgs("proposals 为空，无可执行提案".into()));
    }
    if proposals.len() > 20 {
        return Err(CommandError::BadArgs(format!(
            "单次最多执行 20 条提案，收到 {} 条",
            proposals.len()
        )));
    }
    // 校验阶段：任何一条不合法整组拒绝
    let mut validated: Vec<(String, Args)> = Vec::with_capacity(proposals.len());
    for (i, p) in proposals.iter().enumerate() {
        let command = p
            .get("command")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                CommandError::BadArgs(format!("第 {} 条提案缺少 command 字段", i + 1))
            })?;
        let spec = crate::commands::find(command).ok_or_else(|| {
            CommandError::BadArgs(format!("第 {} 条提案命令不存在：{command}", i + 1))
        })?;
        if !proposal_command_allowed(command, spec.effect) {
            return Err(CommandError::BadArgs(format!(
                "提案命令 {command} 不在智能体许可范围（禁止 file./cloud./account./tools./app./edit. 等副作用命令），已整组拒绝"
            )));
        }
        let args = match p.get("args") {
            None | Some(Value::Null) => Args::new(),
            Some(Value::Object(map)) => map.clone(),
            Some(_) => {
                return Err(CommandError::BadArgs(format!(
                    "第 {} 条提案 args 必须是 JSON 对象",
                    i + 1
                )));
            }
        };
        spec.check_args(&args)?;
        validated.push((command.to_string(), args));
    }
    // 执行阶段：讨论模式在执行层已由 lib.rs 硬拒绝 ai.* 与 run_as_agent，
    // 这里每条命令都是真实命令事务（可撤销、记入 ai.agent.review）。
    let mut results: Vec<Value> = Vec::new();
    let mut succeeded = 0usize;
    for (pos, (command, cmd_args)) in validated.into_iter().enumerate() {
        match session.run(&command, &cmd_args) {
            Ok(v) => {
                succeeded += 1;
                results.push(json!({ "command": command, "ok": true, "result": v }));
            }
            Err(e) => {
                results.push(json!({
                    "command": command,
                    "ok": false,
                    "error": { "code": e.code(), "message": e.to_string() },
                }));
                return Err(CommandError::BadArgs(format!(
                    "第 {} 条提案 {command} 执行失败：{e}（此前已成功 {succeeded} 条，可逐一撤销）",
                    pos + 1
                )));
            }
        }
    }
    Ok((succeeded, results))
}

// ---- 附件：读取用户授权的真实文件内容 ----

fn guess_mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        Some("md" | "markdown") => "text/markdown",
        Some("json") => "application/json",
        Some("xmind") => "application/octet-stream",
        Some("pdf") => "application/pdf",
        _ => "text/plain",
    }
}

/// 附件装载结果：mime、文本摘要、二进制字节、原始字节数、是否截断。
type AttachmentLoad = (&'static str, Option<String>, Option<Vec<u8>>, usize, bool);

/// 读取一个附件的真实内容（上限 512KB）。
fn read_attachment_content(path: &Path) -> Result<AttachmentLoad, CommandError> {
    let meta = std::fs::metadata(path)
        .map_err(|e| CommandError::BadArgs(format!("无法读取附件 {}：{e}", path.display())))?;
    if meta.len() > ATTACH_MAX_BYTES as u64 {
        return Err(CommandError::BadArgs(format!(
            "附件 {} 超过 {} KB 上限（实际 {} 字节）",
            path.display(),
            ATTACH_MAX_BYTES / 1024,
            meta.len()
        )));
    }
    if !meta.is_file() {
        return Err(CommandError::BadArgs(format!(
            "附件 {} 不是普通文件",
            path.display()
        )));
    }
    let bytes = std::fs::read(path)?;
    let total = bytes.len();
    let mime = guess_mime(path);
    if mime.starts_with("image/") {
        return Ok((mime, None, Some(bytes), total, false));
    }
    if mime == "application/octet-stream" || mime == "application/pdf" {
        return Err(CommandError::BadArgs(format!(
            "附件 {} 类型（{mime}）暂不支持送入模型上下文；支持文本与图片",
            path.display()
        )));
    }
    let text_full = String::from_utf8_lossy(&bytes).to_string();
    let char_count = text_full.chars().count();
    if char_count > ATTACH_TEXT_CHARS {
        let truncated: String = text_full.chars().take(ATTACH_TEXT_CHARS).collect();
        Ok((mime, Some(truncated), None, total, true))
    } else {
        Ok((mime, Some(text_full), None, total, false))
    }
}

/// 为一次对话装载全部附件的真实内容（授权文件重新读取；丢失/超限明确报错）。
pub(crate) fn load_attachments_for_chat(
    session: &Session,
) -> Result<Vec<crate::ai_provider::ChatAttachment>, CommandError> {
    let state = load_ai_state(session);
    let items = state
        .get("attachments")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::with_capacity(items.len());
    for item in &items {
        let path_str = item
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| CommandError::BadArgs("附件记录缺少 path 字段".into()))?;
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("attachment")
            .to_string();
        let (mime, text_body, bytes, _total, truncated) =
            read_attachment_content(Path::new(path_str))?;
        out.push(crate::ai_provider::ChatAttachment {
            name,
            mime: mime.to_string(),
            text: text_body,
            bytes,
            truncated,
        });
    }
    Ok(out)
}

// ---- 真实思考/工具轨迹（供 ai.thinking 展示，绝不用固定步骤冒充） ----

/// 追加一条真实 AI 调用轨迹到 ai.state.traceEvents（保留最近 40 条）。
pub(crate) fn record_trace(session: &mut Session, task: &str, detail: &Value) {
    let mut state = load_ai_state(session);
    let mut events: Vec<Value> = state
        .get("traceEvents")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    events.push(json!({
        "task": task,
        "atMs": crate::cloud_store::now_ms(),
        "detail": detail,
    }));
    if events.len() > 40 {
        let skip = events.len() - 40;
        events = events.split_off(skip);
    }
    state.insert("traceEvents".into(), json!(events));
    let _ = save_ai_state(session, state);
}

/// 1. `ai.agent.attachments`：智能体附件管理（最多 5 个，add 时真实读取授权文件并记录真实字节数）。
pub(super) fn ai_agent_attachments(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    let mut state = load_ai_state(session);
    let mut items: Vec<Value> = state
        .get("attachments")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    match action {
        "list" => Ok(json!({
            "action": "list",
            "attachments": items,
            "count": items.len(),
            "max": MAX_ATTACHMENTS,
        })),
        "add" => {
            if items.len() >= MAX_ATTACHMENTS {
                return Err(CommandError::BadArgs(format!(
                    "智能体附件最多允许 {MAX_ATTACHMENTS} 个"
                )));
            }
            let raw_path = text(args, "path")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    CommandError::BadArgs(
                        "add 需要 path 参数（用户授权的本地文件；内容将真实读取并送入模型）".into(),
                    )
                })?;
            let path = Path::new(raw_path);
            // 真实读取验证：不存在/超限/不支持类型都明确报错，绝不收录
            let (mime, text_body, bytes, total, truncated) = read_attachment_content(path)?;
            let sent_bytes = text_body
                .as_ref()
                .map(|t| t.len())
                .or_else(|| bytes.as_ref().map(Vec::len))
                .unwrap_or(0);
            let name = text(args, "name")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .map(str::to_string)
                })
                .ok_or_else(|| CommandError::BadArgs("无法确定附件名称".into()))?;
            let kind = text(args, "kind").map(str::to_string).unwrap_or_else(|| {
                if mime.starts_with("image/") {
                    "image".into()
                } else {
                    "file".into()
                }
            });
            let id = format!(
                "att-{}",
                &mm_format_xmind::sha256_hex(
                    format!("{raw_path}:{}", crate::cloud_store::now_ms()).as_bytes()
                )[..10]
            );
            let entry = json!({
                "id": id,
                "name": name,
                "kind": kind,
                "path": raw_path,
                "mime": mime,
                "bytes": total,
                "sentBytes": sent_bytes,
                "truncated": truncated,
            });
            items.push(entry.clone());
            state.insert("attachments".into(), json!(items));
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "add",
                "attachment": entry,
                "count": items.len(),
                "max": MAX_ATTACHMENTS,
            }))
        }
        "remove" => {
            let id = text(args, "id")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("remove 需要 id 参数".into()))?;
            let before = items.len();
            items.retain(|a| a.get("id").and_then(Value::as_str) != Some(id));
            if items.len() == before {
                return Err(CommandError::BadArgs(format!("未找到附件 {id}")));
            }
            state.insert("attachments".into(), json!(items));
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "remove",
                "id": id,
                "count": items.len(),
            }))
        }
        "clear" => {
            let cleared = items.len();
            state.insert("attachments".into(), json!([]));
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "clear",
                "cleared": cleared,
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 list/add/remove/clear，收到 {other}"
        ))),
    }
}

/// 2. `ai.agent.sessions`：智能体会话管理——按文件隔离真实消息与上下文，持久化跨重启，每文件 50 上限。
pub(super) fn ai_agent_sessions(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    let file_key = chat_file_key(session);
    let store_dir = crate::cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
    let mut index_obj = load_session_index(&store_dir, &file_key)?;
    let mut sessions: Vec<Value> = index_obj
        .get("sessions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let with_counts = |arr: &[Value]| -> Vec<Value> {
        arr.iter()
            .map(|s| {
                let mut s = s.clone();
                if let Some(id) = s.get("id").and_then(Value::as_str)
                    && let Ok(msgs) = load_session_messages(&store_dir, &file_key, id)
                {
                    s["messageCount"] = json!(msgs.len());
                }
                s
            })
            .collect()
    };

    match action {
        "list" => Ok(json!({
            "action": "list",
            "fileKey": file_key,
            "persistent": session.path().is_some(),
            "activeSessionId": index_obj.get("activeSessionId").cloned().unwrap_or(Value::Null),
            "sessions": with_counts(&sessions),
            "count": sessions.len(),
            "max": MAX_SESSIONS_PER_FILE,
        })),
        "messages" => {
            let id = text(args, "id")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| index_obj.get("activeSessionId").and_then(Value::as_str))
                .ok_or_else(|| {
                    CommandError::BadArgs("messages 需要 id 参数（或先创建会话）".into())
                })?;
            let messages = load_session_messages(&store_dir, &file_key, id)?;
            Ok(json!({
                "action": "messages",
                "sessionId": id,
                "messages": messages,
                "count": messages.len(),
            }))
        }
        "create" => {
            if sessions.len() >= MAX_SESSIONS_PER_FILE {
                return Err(CommandError::BadArgs(format!(
                    "每个文件最多支持 {MAX_SESSIONS_PER_FILE} 个智能体会话（当前已 {} 个）",
                    sessions.len()
                )));
            }
            let seq = index_obj.get("seq").and_then(Value::as_u64).unwrap_or(0) + 1;
            index_obj.insert("seq".into(), json!(seq));
            let id = format!("ai-sess-{seq}");
            let title = text(args, "title")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map_or_else(|| format!("会话 {seq}"), str::to_string);
            let entry = json!({
                "id": id,
                "title": title,
                "createdAtMs": crate::cloud_store::now_ms(),
            });
            sessions.push(entry.clone());
            index_obj.insert("sessions".into(), json!(sessions));
            index_obj.insert("activeSessionId".into(), json!(id));
            save_session_index(&store_dir, &file_key, &index_obj)?;
            Ok(json!({
                "action": "create",
                "session": entry,
                "activeSessionId": id,
                "count": sessions.len(),
                "persistent": session.path().is_some(),
            }))
        }
        "switch" => {
            let id = text(args, "id")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("switch 需要 id 参数".into()))?;
            let exists = sessions
                .iter()
                .any(|s| s.get("id").and_then(Value::as_str) == Some(id));
            if !exists {
                return Err(CommandError::BadArgs(format!("未找到会话 {id}")));
            }
            index_obj.insert("activeSessionId".into(), json!(id));
            save_session_index(&store_dir, &file_key, &index_obj)?;
            Ok(json!({
                "action": "switch",
                "activeSessionId": id,
            }))
        }
        "delete" => {
            let id = text(args, "id")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("delete 需要 id 参数".into()))?;
            let before = sessions.len();
            sessions.retain(|s| s.get("id").and_then(Value::as_str) != Some(id));
            if sessions.len() == before {
                return Err(CommandError::BadArgs(format!("未找到会话 {id}")));
            }
            if index_obj.get("activeSessionId").and_then(Value::as_str) == Some(id) {
                let next_active = sessions
                    .last()
                    .and_then(|s| s.get("id"))
                    .cloned()
                    .unwrap_or(Value::Null);
                index_obj.insert("activeSessionId".into(), next_active);
            }
            index_obj.insert("sessions".into(), json!(sessions));
            save_session_index(&store_dir, &file_key, &index_obj)?;
            // 真实删除消息文件（会话上下文不残留）
            let msg_path = session_messages_path(&store_dir, &file_key, id);
            if msg_path.exists() {
                std::fs::remove_file(&msg_path)?;
            }
            Ok(json!({
                "action": "delete",
                "id": id,
                "count": sessions.len(),
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 list/create/switch/delete/messages，收到 {other}"
        ))),
    }
}

// ---- 连接器真实调用管线 ----

fn connector_entry(state: &Map<String, Value>, name: &str) -> Map<String, Value> {
    state
        .get("connectors")
        .and_then(Value::as_object)
        .and_then(|m| m.get(name))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn connector_enabled(state: &Map<String, Value>, name: &str) -> bool {
    let entry = connector_entry(state, name);
    if entry.is_empty() {
        // 默认状态：webRead/webSearch 允许（抓取公网内容由用户显式调用），notion 需显式授权
        return matches!(name, "webSearch" | "webRead");
    }
    entry
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// 用 webRead 连接器真实抓取一个 URL 并抽取正文（HTML 去脚本/样式）。
/// 这是 `ai.createWithAI` link/youtube 来源与连接器 call 共用的真实管线。
pub(crate) fn connector_web_read(
    session: &Session,
    url: &str,
    max_chars: usize,
) -> Result<Value, CommandError> {
    let state = load_ai_state(session);
    if !connector_enabled(&state, "webRead") {
        return Err(CommandError::BadArgs(
            "webRead 连接器未启用/未授权：请先用 ai.agent.connectors 启用后重试".into(),
        ));
    }
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(CommandError::BadArgs(format!(
            "webRead 需要 http:// 或 https:// 链接，收到：{url}"
        )));
    }
    let (status, ctype, bytes) = crate::ai_provider::http_get(url, &[], 15_000, 2 * 1024 * 1024)?;
    if !(200..300).contains(&status) {
        return Err(CommandError::BadArgs(format!(
            "抓取 {url} 失败：HTTP {status}"
        )));
    }
    let body = String::from_utf8_lossy(&bytes).to_string();
    let text_out = if ctype.contains("html") || ctype.is_empty() {
        crate::ai_provider::html_to_text(&body, max_chars)
    } else {
        body.chars().take(max_chars).collect()
    };
    if text_out.trim().is_empty() {
        return Err(CommandError::BadArgs(format!(
            "抓取 {url} 成功（HTTP {status}）但正文为空，拒绝伪造来源内容"
        )));
    }
    Ok(json!({
        "url": url,
        "status": status,
        "contentType": ctype,
        "text": text_out,
        "chars": text_out.chars().count(),
    }))
}

fn connector_web_search(session: &Session, query: &str) -> Result<Value, CommandError> {
    let state = load_ai_state(session);
    if !connector_enabled(&state, "webSearch") {
        return Err(CommandError::BadArgs(
            "webSearch 连接器未启用/未授权".into(),
        ));
    }
    let entry = connector_entry(&state, "webSearch");
    let endpoint = entry
        .get("endpoint")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            CommandError::BadArgs(
                "webSearch 未配置搜索端点：请用 ai.agent.connectors action=configure endpoint=<自托管搜索服务地址> 配置；未配置时不会编造搜索结果".into(),
            )
        })?;
    let joiner = if endpoint.contains('?') { "&" } else { "?" };
    let url = format!(
        "{endpoint}{joiner}q={}&format=json",
        crate::ai_provider::url_encode(query)
    );
    let (status, _ctype, bytes) = crate::ai_provider::http_get(&url, &[], 15_000, 1024 * 1024)?;
    if !(200..300).contains(&status) {
        return Err(CommandError::BadArgs(format!("搜索服务返回 HTTP {status}")));
    }
    let v: Value = serde_json::from_slice(&bytes)
        .map_err(|e| CommandError::BadArgs(format!("搜索服务响应不是合法 JSON：{e}")))?;
    let results: Vec<Value> = v
        .get("results")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| v.as_array().cloned().unwrap_or_default());
    let trimmed: Vec<Value> = results
        .into_iter()
        .take(10)
        .map(|r| {
            json!({
                "title": r.get("title").and_then(Value::as_str).unwrap_or(""),
                "url": r.get("url").and_then(Value::as_str).unwrap_or(""),
                "content": r.get("content").or_else(|| r.get("snippet")).and_then(Value::as_str).unwrap_or(""),
            })
        })
        .collect();
    Ok(json!({
        "query": query,
        "count": trimmed.len(),
        "results": trimmed,
    }))
}

fn connector_notion(session: &Session, args: &Args) -> Result<Value, CommandError> {
    let state = load_ai_state(session);
    if !connector_enabled(&state, "notion") {
        return Err(CommandError::BadArgs(
            "notion 连接器未授权：请先用 ai.agent.connectors 显式启用".into(),
        ));
    }
    let entry = connector_entry(&state, "notion");
    let endpoint = entry
        .get("endpoint")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            CommandError::BadArgs("notion 未配置 endpoint（Notion API 或自托管兼容服务）".into())
        })?;
    let token_env = entry
        .get("tokenEnv")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            CommandError::BadArgs("notion 未配置 tokenEnv（令牌环境变量名，绝不存明文令牌）".into())
        })?;
    let token = std::env::var(token_env)
        .ok()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            CommandError::BadArgs(format!(
                "未读取到 notion 令牌环境变量 {token_env}，请先在运行环境中设置"
            ))
        })?;
    let mode = text(args, "mode").unwrap_or("read");
    let base = endpoint.trim_end_matches('/');
    let headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("Authorization".to_string(), format!("Bearer {token}")),
        ("Notion-Version".to_string(), "2022-06-28".to_string()),
    ];
    match mode {
        "write" => {
            let title = text(args, "title")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("notion write 需要 title 参数".into()))?;
            let content = text(args, "content").unwrap_or("");
            let body = json!({
                "parent": { "page_id": text(args, "parentId").unwrap_or("root") },
                "properties": {
                    "title": { "title": [{ "text": { "content": title } }] }
                },
                "children": [{
                    "object": "block",
                    "type": "paragraph",
                    "paragraph": { "rich_text": [{ "text": { "content": content } }] }
                }],
            });
            let resp = crate::ai_provider::http_post_json(
                &format!("{base}/pages"),
                &headers,
                &body,
                15_000,
            )?;
            Ok(json!({
                "mode": "write",
                "pageId": resp.get("id").and_then(Value::as_str).unwrap_or(""),
                "url": resp.get("url").cloned().unwrap_or(Value::Null),
            }))
        }
        "read" => {
            let page_id = text(args, "pageId")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("notion read 需要 pageId 参数".into()))?;
            let url = format!("{base}/blocks/{page_id}/children?page_size=100");
            let (status, _ctype, bytes) =
                crate::ai_provider::http_get(&url, &headers, 15_000, 1024 * 1024)?;
            if !(200..300).contains(&status) {
                return Err(CommandError::BadArgs(format!(
                    "读取 notion 页面失败：HTTP {status}"
                )));
            }
            let v: Value = serde_json::from_slice(&bytes)
                .map_err(|e| CommandError::BadArgs(format!("notion 响应不是合法 JSON：{e}")))?;
            let mut parts: Vec<String> = Vec::new();
            if let Some(results) = v.get("results").and_then(Value::as_array) {
                for block in results {
                    let btype = block.get("type").and_then(Value::as_str).unwrap_or("");
                    if let Some(rich) = block
                        .get(btype)
                        .and_then(|b| b.get("rich_text"))
                        .and_then(Value::as_array)
                    {
                        let line: String = rich
                            .iter()
                            .filter_map(|t| t.get("plain_text").and_then(Value::as_str))
                            .collect();
                        if !line.is_empty() {
                            parts.push(line);
                        }
                    }
                }
            }
            Ok(json!({
                "mode": "read",
                "pageId": page_id,
                "text": parts.join("\n"),
                "blockCount": v.get("results").and_then(Value::as_array).map_or(0, Vec::len),
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "notion mode 仅支持 read/write，收到 {other}"
        ))),
    }
}

/// 3. `ai.agent.connectors`：连接器配置与真实调用（notion/webSearch/webRead）。
pub(super) fn ai_agent_connectors(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    let mut state = load_ai_state(session);

    match action {
        "list" => {
            let mut out = Map::new();
            for name in CONNECTORS {
                let entry = connector_entry(&state, name);
                let enabled = connector_enabled(&state, name);
                let mut info = json!({
                    "enabled": enabled,
                    "configured": !entry.is_empty(),
                });
                if let Some(ep) = entry.get("endpoint").and_then(Value::as_str) {
                    info["endpoint"] = json!(ep);
                }
                info["tokenConfigured"] =
                    json!(entry.get("tokenEnv").and_then(Value::as_str).is_some());
                out.insert((*name).into(), info);
            }
            Ok(json!({
                "action": "list",
                "connectors": out,
            }))
        }
        "configure" => {
            let name = text(args, "connector")
                .ok_or_else(|| CommandError::BadArgs("configure 需要 connector 参数".into()))?;
            if !CONNECTORS.contains(&name) {
                return Err(CommandError::BadArgs(format!(
                    "connector 仅支持 {}，收到 {name}",
                    CONNECTORS.join("/")
                )));
            }
            let mut connectors = state
                .get("connectors")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            let mut entry = connectors
                .get(name)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            if let Some(en) = flag(args, "enabled") {
                entry.insert("enabled".into(), json!(en));
            } else if !entry.contains_key("enabled") {
                entry.insert("enabled".into(), json!(true));
            }
            for key in ["endpoint", "tokenEnv"] {
                if let Some(v) = text(args, key).map(str::trim).filter(|s| !s.is_empty()) {
                    entry.insert(key.into(), json!(v));
                }
            }
            connectors.insert(name.into(), Value::Object(entry.clone()));
            state.insert("connectors".into(), Value::Object(connectors));
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "configure",
                "connector": name,
                "enabled": entry.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                "endpoint": entry.get("endpoint").cloned().unwrap_or(Value::Null),
            }))
        }
        "call" => {
            let name = text(args, "connector")
                .ok_or_else(|| CommandError::BadArgs("call 需要 connector 参数".into()))?;
            match name {
                "webRead" => {
                    let url = text(args, "url")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            CommandError::BadArgs("webRead call 需要 url 参数".into())
                        })?;
                    let max = index(args, "maxChars").unwrap_or(12000).clamp(200, 60000);
                    let mut out = connector_web_read(session, url, max)?;
                    out["action"] = json!("call");
                    out["connector"] = json!("webRead");
                    Ok(out)
                }
                "webSearch" => {
                    let query = text(args, "query")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            CommandError::BadArgs("webSearch call 需要 query 参数".into())
                        })?;
                    let mut out = connector_web_search(session, query)?;
                    out["action"] = json!("call");
                    out["connector"] = json!("webSearch");
                    Ok(out)
                }
                "notion" => {
                    let mut out = connector_notion(session, args)?;
                    out["action"] = json!("call");
                    out["connector"] = json!("notion");
                    Ok(out)
                }
                other => Err(CommandError::BadArgs(format!(
                    "connector 仅支持 {}，收到 {other}",
                    CONNECTORS.join("/")
                ))),
            }
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 list/configure/call，收到 {other}"
        ))),
    }
}

/// 4. `ai.agent.review`：按 AI 事务标识预览、确认、安全撤回智能体改动与反馈评分。
pub(super) fn ai_agent_review(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("accept");
    let txn_id = text(args, "txnId").map(str::trim).filter(|s| !s.is_empty());
    let expected_state = index(args, "expectedState").map(|v| v as u64);

    match action {
        "preview" => {
            let entries = session.ai_review_entries();
            let pending_count = entries.iter().filter(|e| e.status == "pending").count();
            let serialized: Vec<Value> = entries.iter().map(ai_txn_to_json).collect();
            let latest_pending = entries
                .iter()
                .rev()
                .find(|e| e.status == "pending")
                .map(ai_txn_to_json)
                .unwrap_or(Value::Null);
            Ok(json!({
                "action": "preview",
                "currentState": session.doc_state(),
                "pendingCount": pending_count,
                "totalAiTransactions": serialized.len(),
                "latestPending": latest_pending,
                "transactions": serialized,
            }))
        }
        "accept" => {
            let feedback = text(args, "feedback").unwrap_or("");
            let accepted = session.accept_ai_txn(txn_id)?;
            let accepted_id = accepted.as_ref().map(|e| e.txn_id.clone());
            let mut state = load_ai_state(session);
            state.insert(
                "lastReview".into(),
                json!({
                    "decision": "accepted",
                    "txnId": accepted_id,
                    "feedback": feedback,
                }),
            );
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "accept",
                "decision": "accepted",
                "undone": false,
                "txnId": accepted.as_ref().map(|e| e.txn_id.as_str()),
                "commandId": accepted.as_ref().map(|e| e.command_id),
                "currentState": session.doc_state(),
            }))
        }
        "revert" => {
            let summary = session.revert_ai_txn(txn_id, expected_state)?;
            let mut state = load_ai_state(session);
            state.insert(
                "lastReview".into(),
                json!({
                    "decision": "reverted",
                    "txnId": summary.txn_id,
                    "commandId": summary.command_id,
                    "revertedCommand": summary.label,
                }),
            );
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "revert",
                "decision": "reverted",
                "undone": true,
                "txnId": summary.txn_id,
                "serial": summary.serial,
                "commandId": summary.command_id,
                "revertedCommand": summary.label,
                "baseState": summary.base_state,
                "currentState": session.doc_state(),
                "opCount": summary.op_count,
            }))
        }
        "feedback" => {
            let rating = text(args, "rating").unwrap_or("up");
            if rating != "up" && rating != "down" {
                return Err(CommandError::BadArgs(format!(
                    "rating 仅支持 up/down，收到 {rating}"
                )));
            }
            let comment = text(args, "comment").unwrap_or("");
            let mut state = load_ai_state(session);
            let mut feedbacks: Vec<Value> = state
                .get("feedbacks")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            feedbacks.push(json!({
                "rating": rating,
                "comment": comment,
                "txnId": txn_id,
            }));
            state.insert("feedbacks".into(), json!(feedbacks));
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "feedback",
                "rating": rating,
                "txnId": txn_id,
                "totalFeedbacks": feedbacks.len(),
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 preview/accept/revert/feedback，收到 {other}"
        ))),
    }
}

fn ai_txn_to_json(summary: &crate::AiTxnSummary) -> Value {
    json!({
        "txnId": summary.txn_id,
        "serial": summary.serial,
        "commandId": summary.command_id,
        "label": summary.label,
        "status": summary.status,
        "baseState": summary.base_state,
        "opCount": summary.op_count,
        "canRevertSafely": summary.can_revert_safely,
        "conflictReason": summary.conflict_reason,
    })
}

/// 5. `ai.createWithAI`：一键生成导图（接入开放 AI 适配层，校验来源与讨论模式，支持撤销/重做与只读拒绝）。
pub(super) fn ai_create_with_ai(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    reject_if_discussion_mode(session)?;
    let source = text(args, "source").unwrap_or("text");
    if !["text", "file", "link", "youtube"].contains(&source) {
        return Err(CommandError::BadArgs(format!(
            "source 仅支持 text/file/link/youtube，收到 {source}"
        )));
    }
    let prompt = text(args, "prompt")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::BadArgs("prompt 不能为空".into()))?;

    // 校验并真实读取非文本来源：链接/YouTube 走连接器真实抓取管线，失败即明确报错，绝不伪造默认大纲
    let mut fetch_evidence: Option<Value> = None;
    let effective_input = match source {
        "link" | "youtube" => {
            if !(prompt.starts_with("http://") || prompt.starts_with("https://")) {
                return Err(CommandError::BadArgs(format!(
                    "source={source} 必须提供有效的 http:// 或 https:// 链接，收到：{prompt}"
                )));
            }
            if source == "youtube" {
                // YouTube：真实抓取观看页并从 captionTracks 提取字幕轨；无字幕/抓取失败明确报错
                let (captions, page_url) = fetch_youtube_captions(session, prompt)?;
                fetch_evidence = Some(json!({
                    "kind": "youtube-captions",
                    "pageUrl": page_url,
                    "captionChars": captions.chars().count(),
                }));
                captions
            } else {
                let page = connector_web_read(session, prompt, 12000)?;
                fetch_evidence = Some(json!({
                    "kind": "web-page",
                    "url": prompt,
                    "status": page["status"],
                    "chars": page["chars"],
                }));
                page["text"].as_str().unwrap_or_default().to_string()
            }
        }
        "file" => {
            let path = std::path::Path::new(prompt);
            if !path.is_file() {
                return Err(CommandError::BadArgs(format!(
                    "source=file 指定的本地文件不存在：{prompt}"
                )));
            }
            let raw = std::fs::read(path)?;
            let preview: String = String::from_utf8_lossy(&raw).chars().take(4000).collect();
            if preview.trim().is_empty() {
                return Err(CommandError::BadArgs("输入文件内容为空".into()));
            }
            fetch_evidence = Some(json!({
                "kind": "local-file",
                "path": prompt,
                "bytes": raw.len(),
            }));
            preview
        }
        _ => prompt.to_string(),
    };

    let language = text(args, "language").unwrap_or("zh-CN");
    let structure = text(args, "structure").unwrap_or("org.xmind.ui.map.clockwise");
    let sheet_title = text(args, "title")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(prompt);

    // 必须配置真实模型提供方；未配置时明确报错，绝不模板拼接冒充生成结果
    let cfg = crate::ai_provider::require_provider(session)?;
    let sys = format!(
        "你是思维导图大纲生成专家。请根据用户输入（语言 {language}）返回 JSON 字符串数组，包含 3 到 6 个一级分支标题，不要返回其他多余说明。"
    );
    let (branches, meta) =
        crate::ai_provider::generate_items(&cfg, "ai.createWithAI", &sys, &effective_input, 6)?;
    let provider_meta =
        json!({ "protocol": meta.protocol, "model": meta.model, "usage": meta.usage });
    record_trace(
        session,
        "ai.createWithAI",
        &json!({
            "model": meta.model,
            "usage": meta.usage,
            "source": source,
            "branchCount": branches.len(),
        }),
    );

    let new_sheet = session.new_sheet(sheet_title.to_string())?;
    let sheet_id = new_sheet.id.clone();
    let root_key = new_sheet.root;
    let insert_idx = session.doc().sheets().len();
    session.apply(Op::InsertSheet {
        index: insert_idx,
        sheet: Box::new(new_sheet),
    })?;
    session.apply(Op::SetTitle {
        topic: root_key,
        title: Some(sheet_title.to_string()),
    })?;
    session.apply(Op::SetStructure {
        topic: root_key,
        structure: Some(structure.to_string()),
    })?;

    let created = attach_children(session, root_key, &branches)?;
    let child_ids: Vec<String> = created.into_iter().map(|(_, id)| id).collect();

    Ok(json!({
        "sheetId": sheet_id,
        "sheetIndex": insert_idx,
        "source": source,
        "language": language,
        "structure": structure,
        "modelUsed": true,
        "provider": provider_meta,
        "fetch": fetch_evidence,
        "branchCount": child_ids.len(),
        "branchIds": child_ids,
    }))
}

/// 真实抓取 YouTube 观看页并提取字幕文本（captionTracks → 字幕轨 XML）。
/// 无字幕轨、页面抓取失败、字幕下载失败均明确报错，绝不返回伪造内容。
fn fetch_youtube_captions(session: &Session, url: &str) -> Result<(String, String), CommandError> {
    if !(url.contains("/watch") || url.contains("youtu.be/") || url.contains("/shorts/")) {
        return Err(CommandError::BadArgs(format!(
            "source=youtube 需要 YouTube 观看页链接（包含 /watch 或 youtu.be/），收到：{url}"
        )));
    }
    let state = load_ai_state(session);
    if !connector_enabled(&state, "webRead") {
        return Err(CommandError::BadArgs(
            "webRead 连接器未启用/未授权，无法抓取 YouTube 字幕页".into(),
        ));
    }
    let (status, _ctype, bytes) = crate::ai_provider::http_get(url, &[], 15_000, 3 * 1024 * 1024)?;
    if !(200..300).contains(&status) {
        return Err(CommandError::BadArgs(format!(
            "抓取 YouTube 页面失败：HTTP {status}"
        )));
    }
    let page = String::from_utf8_lossy(&bytes);
    // 从 captionTracks JSON 片段提取第一条字幕轨 baseUrl（按真实页面结构扫描，不猜测固定格式）
    let Some(marker_pos) = page.find("captionTracks") else {
        return Err(CommandError::BadArgs(
            "该 YouTube 页面没有可用字幕轨（captionTracks 缺失），拒绝伪造大纲".into(),
        ));
    };
    let after = &page[marker_pos..];
    let mut caption_url: Option<String> = None;
    let mut rest = after;
    while let Some(pos) = rest.find("\"baseUrl\":\"") {
        let start = pos + "\"baseUrl\":\"".len();
        let tail = &rest[start..];
        if let Some(end) = tail.find('"') {
            let raw = &tail[..end];
            if !raw.is_empty() {
                caption_url = Some(raw.replace("\\u0026", "&").replace("\\/", "/"));
                break;
            }
        }
        rest = &tail[1..];
    }
    let caption_url = caption_url.ok_or_else(|| {
        CommandError::BadArgs("未能从 YouTube 页面解析字幕轨地址（baseUrl 缺失）".into())
    })?;
    let (cstatus, _ct, cbytes) =
        crate::ai_provider::http_get(&caption_url, &[], 15_000, 1024 * 1024)?;
    if !(200..300).contains(&cstatus) {
        return Err(CommandError::BadArgs(format!(
            "下载 YouTube 字幕失败：HTTP {cstatus}"
        )));
    }
    let xml = String::from_utf8_lossy(&cbytes).to_string();
    let text_out = crate::ai_provider::html_to_text(&xml, 12000);
    if text_out.trim().is_empty() {
        return Err(CommandError::BadArgs(
            "YouTube 字幕内容为空，拒绝伪造大纲".into(),
        ));
    }
    Ok((text_out, url.to_string()))
}

/// 6. `ai.workBreakdown`：AI 工作分解（接入开放 AI 适配层，可撤销）。
pub(super) fn ai_work_breakdown(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    reject_if_discussion_mode(session)?;
    let target = required_topic(session, args, "topic")?;
    let prompt = text(args, "prompt").unwrap_or("");
    let count = index(args, "count").unwrap_or(4).clamp(1, 10);
    let base = session
        .doc()
        .topic(target)
        .map(|t| t.title_str().to_string())
        .unwrap_or_default();
    let seed = if prompt.trim().is_empty() {
        base.as_str()
    } else {
        prompt.trim()
    };
    // 按目标和约束调用真实模型；未配置明确报错，绝不拆词伪造
    let cfg = crate::ai_provider::require_provider(session)?;
    let sys = format!("将主题「{base}」拆解为 {count} 个可执行子任务，仅返回 JSON 字符串数组。");
    let (steps, meta) =
        crate::ai_provider::generate_items(&cfg, "ai.workBreakdown", &sys, seed, count)?;
    let steps = validate_generated_items(&steps, count)?;
    let provider_meta =
        json!({ "protocol": meta.protocol, "model": meta.model, "usage": meta.usage });
    record_trace(
        session,
        "ai.workBreakdown",
        &json!({
            "model": meta.model,
            "usage": meta.usage,
            "itemCount": steps.len(),
        }),
    );
    let created = attach_children(session, target, &steps)?;
    let ids: Vec<String> = created.into_iter().map(|(_, id)| id).collect();
    Ok(json!({
        "createdCount": ids.len(),
        "topicIds": ids,
        "modelUsed": true,
        "provider": provider_meta,
    }))
}

/// 校验模型生成条目的结构化约束：非空、长度上限、去重；不合格即明确报错拒绝写入。
fn validate_generated_items(items: &[String], max: usize) -> Result<Vec<String>, CommandError> {
    if items.is_empty() {
        return Err(CommandError::BadArgs(
            "模型返回的条目列表为空，已拒绝写入".into(),
        ));
    }
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.chars().count() > 200 {
            return Err(CommandError::BadArgs(format!(
                "模型返回超长条目（{} 字符）：{}…，已拒绝写入",
                trimmed.chars().count(),
                trimmed.chars().take(40).collect::<String>()
            )));
        }
        if !out.iter().any(|x: &String| x == trimmed) {
            out.push(trimmed.to_string());
        }
    }
    if out.is_empty() {
        return Err(CommandError::BadArgs(
            "模型返回的条目全部为空或重复，已拒绝写入".into(),
        ));
    }
    out.truncate(max);
    Ok(out)
}

/// 7. `ai.growIdeas`：AI 扩展想法（接入开放 AI 适配层，可撤销）。
pub(super) fn ai_grow_ideas(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    reject_if_discussion_mode(session)?;
    let target = required_topic(session, args, "topic")?;
    let prompt = text(args, "prompt").unwrap_or("");
    let count = index(args, "count").unwrap_or(3).clamp(1, 10);
    let base = session
        .doc()
        .topic(target)
        .map(|t| t.title_str().to_string())
        .unwrap_or_default();
    let seed = if prompt.trim().is_empty() {
        base.as_str()
    } else {
        prompt.trim()
    };
    // 对选中子树调用真实模型生成候选；未配置明确报错
    let cfg = crate::ai_provider::require_provider(session)?;
    let sys = format!("围绕主题「{base}」发散 {count} 个创意方向，仅返回 JSON 字符串数组。");
    let (ideas, meta) =
        crate::ai_provider::generate_items(&cfg, "ai.growIdeas", &sys, seed, count)?;
    let ideas = validate_generated_items(&ideas, count)?;
    let provider_meta =
        json!({ "protocol": meta.protocol, "model": meta.model, "usage": meta.usage });
    record_trace(
        session,
        "ai.growIdeas",
        &json!({
            "model": meta.model,
            "usage": meta.usage,
            "itemCount": ideas.len(),
        }),
    );
    let created = attach_children(session, target, &ideas)?;
    let ids: Vec<String> = created.into_iter().map(|(_, id)| id).collect();
    Ok(json!({
        "createdCount": ids.len(),
        "topicIds": ids,
        "modelUsed": true,
        "provider": provider_meta,
    }))
}

/// 8. `ai.todo`：从真实上下文提取待办任务，经用户确认后写入（预览-确认-事务管线）。
///
/// - 提取上下文：目标主题标题 + 笔记正文 + 子树大纲（真实文档内容，非规则拼装）；
/// - 默认 `confirm=false`：只返回候选清单供预览，绝不落笔；
/// - `confirm=true`（或 autoConfirm）：提取结果经结构化校验后经命令事务写入，可撤销。
pub(super) fn ai_todo(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    reject_if_discussion_mode(session)?;
    let target = required_topic(session, args, "topic")?;
    let prompt = text(args, "prompt").unwrap_or("");
    let count = index(args, "count").unwrap_or(3).clamp(1, 10);
    let confirm = flag(args, "confirm") == Some(true) || flag(args, "autoConfirm") == Some(true);

    let base = session
        .doc()
        .topic(target)
        .map(|t| t.title_str().to_string())
        .unwrap_or_default();
    // 真实上下文：标题 + 笔记 + 子树大纲
    let notes = session
        .doc()
        .topic(target)
        .and_then(|t| t.extra.get("notes"))
        .and_then(|n| n.pointer("/plain/content"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .take(1200)
        .collect::<String>();
    let mut subtree: Vec<String> = Vec::new();
    for key in session.doc().walk(target) {
        if let Some(t) = session.doc().topic(key) {
            subtree.push(t.title_str().to_string());
        }
        if subtree.len() >= 30 {
            break;
        }
    }
    let context = format!(
        "主题：{base}\n笔记：{}\n子树大纲：\n{}",
        if notes.is_empty() {
            "（无）"
        } else {
            notes.as_str()
        },
        subtree.join("\n"),
    );

    let cfg = crate::ai_provider::require_provider(session)?;
    let sys = format!(
        "你是任务提取助手。根据给定的思维导图真实上下文，提取 {count} 条具体可执行的待办任务。{}仅返回 JSON 字符串数组，每条是一个完整动作句。",
        if prompt.trim().is_empty() {
            String::new()
        } else {
            format!("用户补充要求：{}。", prompt.trim())
        }
    );
    let (todos, meta) = crate::ai_provider::generate_items(&cfg, "ai.todo", &sys, &context, count)?;
    let todos = validate_generated_items(&todos, count)?;
    let provider_meta =
        json!({ "protocol": meta.protocol, "model": meta.model, "usage": meta.usage });
    record_trace(
        session,
        "ai.todo",
        &json!({
            "model": meta.model,
            "usage": meta.usage,
            "itemCount": todos.len(),
            "confirmed": confirm,
        }),
    );

    if !confirm {
        // 预览模式：只给候选，绝不写入
        return Ok(json!({
            "mode": "preview",
            "confirmed": false,
            "candidates": todos,
            "count": todos.len(),
            "targetTopic": base,
            "modelUsed": true,
            "provider": provider_meta,
            "hint": "确认无误后用 confirm=true 重新调用即可写入；写入走命令事务可撤销",
        }));
    }

    let created = attach_children(session, target, &todos)?;
    let mut ids = Vec::with_capacity(created.len());
    for (key, id) in created {
        set_extension(
            session,
            Owner::Topic(key),
            "org.xmind.ui.task",
            Some(json!({"status": "todo"})),
        )?;
        ids.push(id);
    }
    Ok(json!({
        "mode": "confirmed",
        "confirmed": true,
        "createdCount": ids.len(),
        "todoIds": ids,
        "modelUsed": true,
        "provider": provider_meta,
    }))
}

/// 9. `ai.explain`：为主题生成解释（接入开放 AI 适配层，写入笔记或子主题，可撤销）。
pub(super) fn ai_explain(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    reject_if_discussion_mode(session)?;
    let target = required_topic(session, args, "topic")?;
    let style = text(args, "style").unwrap_or("concise");
    if !["concise", "detailed", "eli5"].contains(&style) {
        return Err(CommandError::BadArgs(format!(
            "style 仅支持 concise/detailed/eli5，收到 {style}"
        )));
    }
    let destination = text(args, "destination").unwrap_or("note");
    if destination != "note" && destination != "child" {
        return Err(CommandError::BadArgs(format!(
            "destination 仅支持 note/child，收到 {destination}"
        )));
    }
    let title = session
        .doc()
        .topic(target)
        .map(|t| t.title_str().to_string())
        .unwrap_or_default();
    // 调用真实模型生成解释；未配置明确报错，绝不按格式拼接
    let cfg = crate::ai_provider::require_provider(session)?;
    let sys = format!("请按 {style} 风格解释该思维导图主题，输出简洁准确的中文说明。");
    let (explanation, meta) = crate::ai_provider::generate_text(&cfg, "ai.explain", &sys, &title)?;
    if explanation.trim().is_empty() {
        return Err(CommandError::BadArgs(
            "模型返回的解释为空，已拒绝写入".into(),
        ));
    }
    let provider_meta =
        json!({ "protocol": meta.protocol, "model": meta.model, "usage": meta.usage });

    // 写入笔记前预览确认：默认只预览不写入；confirm/autoConfirm 或 interactive=false 才落笔
    let confirm = flag(args, "confirm") == Some(true) || flag(args, "autoConfirm") == Some(true);
    if !confirm {
        record_trace(
            session,
            "ai.explain",
            &json!({
                "model": meta.model,
                "usage": meta.usage,
                "previewOnly": true,
            }),
        );
        return Ok(json!({
            "mode": "preview",
            "confirmed": false,
            "destination": destination,
            "style": style,
            "targetTopic": title,
            "explanation": explanation,
            "modelUsed": true,
            "provider": provider_meta,
            "hint": "确认后用 confirm=true 重新调用即可写入笔记/子主题；写入走命令事务可撤销",
        }));
    }

    record_trace(
        session,
        "ai.explain",
        &json!({
            "model": meta.model,
            "usage": meta.usage,
            "previewOnly": false,
        }),
    );
    if destination == "child" {
        let created = attach_children(session, target, std::slice::from_ref(&explanation))?;
        let child_id = created.into_iter().next().map(|(_, id)| id);
        return Ok(json!({
            "mode": "confirmed",
            "confirmed": true,
            "destination": "child",
            "style": style,
            "explanation": explanation,
            "topicId": child_id,
            "modelUsed": true,
            "provider": provider_meta,
        }));
    }

    set_field(
        session,
        Owner::Topic(target),
        "notes",
        Some(json!({ "plain": { "content": explanation } })),
    )?;
    Ok(json!({
        "mode": "confirmed",
        "confirmed": true,
        "destination": "note",
        "style": style,
        "explanation": explanation,
        "modelUsed": true,
        "provider": provider_meta,
    }))
}

/// 10. `ai.generateContent`：使用 AI 生成结构化内容（接入开放 AI 适配层，可撤销）。
pub(super) fn ai_generate_content(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    reject_if_discussion_mode(session)?;
    let target = required_topic(session, args, "topic")?;
    let prompt = text(args, "prompt")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::BadArgs("prompt 不能为空".into()))?;
    let mode = text(args, "mode").unwrap_or("children");
    if mode != "children" && mode != "note" {
        return Err(CommandError::BadArgs(format!(
            "mode 仅支持 children/note，收到 {mode}"
        )));
    }

    // 结构化生成：必须真实模型；校验目标存在与条目结构（非空/长度/去重），不合格拒绝写入
    let cfg = crate::ai_provider::require_provider(session)?;

    if mode == "note" {
        let (content, meta) = crate::ai_provider::generate_text(
            &cfg,
            "ai.generateContent",
            "请为该思维导图主题生成结构化笔记正文。",
            prompt,
        )?;
        if content.trim().is_empty() {
            return Err(CommandError::BadArgs("模型返回内容为空，已拒绝写入".into()));
        }
        let provider_meta =
            json!({ "protocol": meta.protocol, "model": meta.model, "usage": meta.usage });
        record_trace(
            session,
            "ai.generateContent",
            &json!({
                "model": meta.model,
                "usage": meta.usage,
                "mode": "note",
            }),
        );
        set_field(
            session,
            Owner::Topic(target),
            "notes",
            Some(json!({ "plain": { "content": content } })),
        )?;
        return Ok(json!({
            "mode": "note",
            "content": content,
            "modelUsed": true,
            "provider": provider_meta,
        }));
    }

    let count = index(args, "count").unwrap_or(3).clamp(1, 10);
    let sys = format!("请根据提示生成 {count} 个子主题标题，仅返回 JSON 字符串数组。");
    let (gen_items, meta) =
        crate::ai_provider::generate_items(&cfg, "ai.generateContent", &sys, prompt, count)?;
    let items = validate_generated_items(&gen_items, count)?;
    let provider_meta =
        json!({ "protocol": meta.protocol, "model": meta.model, "usage": meta.usage });
    record_trace(
        session,
        "ai.generateContent",
        &json!({
            "model": meta.model,
            "usage": meta.usage,
            "mode": "children",
            "itemCount": items.len(),
        }),
    );
    let created = attach_children(session, target, &items)?;
    let ids: Vec<String> = created.into_iter().map(|(_, id)| id).collect();
    Ok(json!({
        "mode": "children",
        "createdCount": ids.len(),
        "topicIds": ids,
        "modelUsed": true,
        "provider": provider_meta,
    }))
}
