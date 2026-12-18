//! 智能体运维与 AI 内容生成 10 项引擎命令：
//! `ai.agent.attachments`、`ai.agent.sessions`、`ai.agent.connectors`、`ai.agent.review`、
//! `ai.createWithAI`、`ai.workBreakdown`、`ai.growIdeas`、`ai.todo`、`ai.explain`、
//! `ai.generateContent`。

use mm_model::{Op, TopicKey};
use serde_json::{Value, json};

use super::cloud_ai_ext::{load_ai_state, save_ai_state};
use super::fields::{Owner, set_extension, set_field};
use super::{flag, index, required_topic, text};
use crate::{Args, CommandError, Session};

const MAX_ATTACHMENTS: usize = 5;
const MAX_SESSIONS_PER_FILE: usize = 50;
const CONNECTORS: &[&str] = &["notion", "webSearch", "webRead"];

fn split_prompt_items(prompt: &str, defaults: &[&str], limit: usize) -> Vec<String> {
    let parts: Vec<String> = prompt
        .split(['\n', '；', ';', '、', ','])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(limit)
        .map(str::to_string)
        .collect();
    if parts.len() >= 2 {
        parts
    } else {
        let seed = prompt.trim();
        defaults
            .iter()
            .take(limit)
            .map(|d| {
                if seed.is_empty() {
                    (*d).to_string()
                } else {
                    format!("{seed} - {d}")
                }
            })
            .collect()
    }
}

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

/// 1. `ai.agent.attachments`：智能体附件管理（最多 5 个：list/add/remove/clear）。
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
            let name = text(args, "name")
                .or_else(|| text(args, "path"))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("add 需要 name 或 path 参数".into()))?;
            let id = format!("att-{}", items.len() + 1);
            let entry = json!({
                "id": id,
                "name": name,
                "kind": text(args, "kind").unwrap_or("file"),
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

/// 2. `ai.agent.sessions`：智能体会话管理（list/create/switch/delete，每文件最多 50 个）。
pub(super) fn ai_agent_sessions(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("list");
    let mut state = load_ai_state(session);
    let mut sessions: Vec<Value> = state
        .get("sessions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    match action {
        "list" => Ok(json!({
            "action": "list",
            "activeSessionId": state.get("activeSessionId").cloned().unwrap_or(Value::Null),
            "sessions": sessions,
            "count": sessions.len(),
            "max": MAX_SESSIONS_PER_FILE,
        })),
        "create" => {
            if sessions.len() >= MAX_SESSIONS_PER_FILE {
                return Err(CommandError::BadArgs(format!(
                    "每个文件最多支持 {MAX_SESSIONS_PER_FILE} 个智能体会话"
                )));
            }
            let seq = state.get("sessionSeq").and_then(Value::as_u64).unwrap_or(0) + 1;
            state.insert("sessionSeq".into(), json!(seq));
            let id = format!("ai-sess-{seq}");
            let title = text(args, "title")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map_or_else(|| format!("会话 {seq}"), str::to_string);
            let entry = json!({
                "id": id,
                "title": title,
            });
            sessions.push(entry.clone());
            state.insert("sessions".into(), json!(sessions));
            state.insert("activeSessionId".into(), json!(id));
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "create",
                "session": entry,
                "activeSessionId": id,
                "count": sessions.len(),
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
            state.insert("activeSessionId".into(), json!(id));
            save_ai_state(session, state)?;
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
            if state.get("activeSessionId").and_then(Value::as_str) == Some(id) {
                let next_active = sessions
                    .last()
                    .and_then(|s| s.get("id"))
                    .cloned()
                    .unwrap_or(Value::Null);
                state.insert("activeSessionId".into(), next_active);
            }
            state.insert("sessions".into(), json!(sessions));
            save_ai_state(session, state)?;
            Ok(json!({
                "action": "delete",
                "id": id,
                "count": sessions.len(),
            }))
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 list/create/switch/delete，收到 {other}"
        ))),
    }
}

/// 3. `ai.agent.connectors`：连接器管理（notion/webSearch/webRead）。
pub(super) fn ai_agent_connectors(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let mut state = load_ai_state(session);
    let mut connectors = state
        .get("connectors")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(|| {
            let mut m = serde_json::Map::new();
            m.insert("notion".into(), json!(false));
            m.insert("webSearch".into(), json!(true));
            m.insert("webRead".into(), json!(true));
            m
        });

    if let Some(name) = text(args, "connector") {
        if !CONNECTORS.contains(&name) {
            return Err(CommandError::BadArgs(format!(
                "connector 仅支持 {}，收到 {name}",
                CONNECTORS.join("/")
            )));
        }
        let cur = connectors
            .get(name)
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let enabled = flag(args, "enabled").unwrap_or(!cur);
        connectors.insert(name.into(), json!(enabled));
        state.insert("connectors".into(), Value::Object(connectors.clone()));
        save_ai_state(session, state)?;
        return Ok(json!({
            "connector": name,
            "enabled": enabled,
            "connectors": connectors,
        }));
    }

    Ok(json!({
        "connectors": connectors,
    }))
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

/// 5. `ai.createWithAI`：一键生成导图（新建画布与结构化分支，支持撤销/重做与只读拒绝）。
pub(super) fn ai_create_with_ai(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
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
    let language = text(args, "language").unwrap_or("zh-CN");
    let structure = text(args, "structure").unwrap_or("org.xmind.ui.map.clockwise");
    let sheet_title = text(args, "title")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(prompt);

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

    let branches = split_prompt_items(
        prompt,
        &["核心目标", "关键路径", "执行计划", "风险与对策"],
        6,
    );
    let created = attach_children(session, root_key, &branches)?;
    let child_ids: Vec<String> = created.into_iter().map(|(_, id)| id).collect();

    Ok(json!({
        "sheetId": sheet_id,
        "sheetIndex": insert_idx,
        "source": source,
        "language": language,
        "structure": structure,
        "branchCount": child_ids.len(),
        "branchIds": child_ids,
    }))
}

/// 6. `ai.workBreakdown`：AI 工作分解（在目标主题下追加结构化子任务，可撤销）。
pub(super) fn ai_work_breakdown(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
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
    let steps = split_prompt_items(
        seed,
        &["需求梳理", "方案设计", "研发实现", "测试验收", "发布复盘"],
        count,
    );
    let created = attach_children(session, target, &steps)?;
    let ids: Vec<String> = created.into_iter().map(|(_, id)| id).collect();
    Ok(json!({
        "createdCount": ids.len(),
        "topicIds": ids,
    }))
}

/// 7. `ai.growIdeas`：AI 扩展想法（在目标主题下追加灵感子主题，可撤销）。
pub(super) fn ai_grow_ideas(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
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
    let ideas = split_prompt_items(
        seed,
        &["反向视角", "场景延伸", "跨界结合", "极简方案", "长期演进"],
        count,
    );
    let created = attach_children(session, target, &ideas)?;
    let ids: Vec<String> = created.into_iter().map(|(_, id)| id).collect();
    Ok(json!({
        "createdCount": ids.len(),
        "topicIds": ids,
    }))
}

/// 8. `ai.todo`：AI 生成待办清单（新建子主题并写入 `org.xmind.ui.task` 待办扩展，可撤销）。
pub(super) fn ai_todo(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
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
    let todos = split_prompt_items(
        seed,
        &[
            "明确交付标准",
            "确认负责人与截止时间",
            "完成首轮评审",
            "归档结果",
        ],
        count,
    );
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
        "createdCount": ids.len(),
        "todoIds": ids,
    }))
}

/// 9. `ai.explain`：为主题生成解释（写入主题笔记或子主题，可撤销）。
pub(super) fn ai_explain(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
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
    let explanation = match style {
        "detailed" => {
            format!("「{title}」详细解释：涵盖核心定义、典型应用场景、关键约束与验证方法。")
        }
        "eli5" => format!("「{title}」通俗解释：用最直观的方式理解该概念的作用与日常类比。"),
        _ => format!("「{title}」要点解释：概述核心含义与在当前导图中的作用。"),
    };

    if destination == "child" {
        let created = attach_children(session, target, std::slice::from_ref(&explanation))?;
        let child_id = created.into_iter().next().map(|(_, id)| id);
        return Ok(json!({
            "destination": "child",
            "style": style,
            "explanation": explanation,
            "topicId": child_id,
        }));
    }

    set_field(
        session,
        Owner::Topic(target),
        "notes",
        Some(json!({ "plain": { "content": explanation } })),
    )?;
    Ok(json!({
        "destination": "note",
        "style": style,
        "explanation": explanation,
    }))
}

/// 10. `ai.generateContent`：使用 AI 生成结构化内容（子主题或笔记，可撤销）。
pub(super) fn ai_generate_content(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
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

    if mode == "note" {
        let content = format!("AI 生成内容：{prompt}");
        set_field(
            session,
            Owner::Topic(target),
            "notes",
            Some(json!({ "plain": { "content": content } })),
        )?;
        return Ok(json!({
            "mode": "note",
            "content": content,
        }));
    }

    let count = index(args, "count").unwrap_or(3).clamp(1, 10);
    let items = split_prompt_items(prompt, &["背景与目标", "核心方案", "落地清单"], count);
    let created = attach_children(session, target, &items)?;
    let ids: Vec<String> = created.into_iter().map(|(_, id)| id).collect();
    Ok(json!({
        "mode": "children",
        "createdCount": ids.len(),
        "topicIds": ids,
    }))
}
