//! 鱼骨图结构、高级选择、视图过滤与侧边/主页资源面板命令（Module 8）：
//! `structure.fishbone`、`select.boundaries`、`select.equations`、`view.filter`、
//! `view.formatPanel.pitch`、`view.formatPanel.skeleton`、`view.stickerPanel`、
//! `view.illustrationPanel`、`home.templates`、`home.library`

use super::{Args, flag, format_panel, id_of, sheet, text, topic};
use crate::{CanvasSelection, CommandError, Session};
use mm_model::Op;
use serde_json::{Value, json};

const VIEW_FILTER_KEY: &str = "viewFilterState";

/// 1. `structure.fishbone`：鱼骨图（头向左/头向右）。
pub(super) fn structure_fishbone(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let (sheet_idx, key) = if let Some(k) = topic(session, args, "topic")? {
        let idx = session
            .doc()
            .sheet_of(k)
            .ok_or_else(|| CommandError::BadArgs("主题不在当前文档".into()))?;
        (idx, k)
    } else {
        let idx = sheet(session, args)?;
        (idx, session.doc().sheets()[idx].root)
    };
    let variant = text(args, "variant").unwrap_or("leftHeaded");
    let structure_id = match variant {
        "leftHeaded" | "left" => "org.xmind.ui.fishbone.leftHeaded",
        "rightHeaded" | "right" => "org.xmind.ui.fishbone.rightHeaded",
        other => {
            return Err(CommandError::BadArgs(format!(
                "fishbone 不支持变体 {other}，可用：leftHeaded、rightHeaded"
            )));
        }
    };
    let next = Some(structure_id.to_string());
    let changed = session.doc().topic(key).map(|t| &t.structure) != Some(&next);
    if changed {
        session.apply(Op::SetStructure {
            topic: key,
            structure: next,
        })?;
    }
    Ok(json!({
        "sheetIndex": sheet_idx,
        "topic": id_of(session, key),
        "family": "fishbone",
        "variant": variant,
        "structure": structure_id,
        "changed": changed,
    }))
}

/// 2. `select.boundaries`：选中画布内所有外框，并把宿主主题写入可操作画布选区状态。
pub(super) fn select_boundaries(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let doc = session.doc();
    let root = doc.sheets()[sheet_idx].root;
    let mut boundaries = Vec::new();
    let mut object_ids = Vec::new();
    let mut host_topics = Vec::new();
    for key in doc.walk(root) {
        let Some(t) = doc.topic(key) else {
            continue;
        };
        let Some(arr) = t.extra.get("boundaries").and_then(Value::as_array) else {
            continue;
        };
        for b in arr {
            let Some(bid) = b.get("id").and_then(Value::as_str) else {
                continue;
            };
            object_ids.push(bid.to_string());
            if !host_topics.contains(&t.id) {
                host_topics.push(t.id.clone());
            }
            boundaries.push(json!({
                "id": bid,
                "topic": t.id,
                "title": b.get("title").and_then(Value::as_str),
                "range": b.get("range").and_then(Value::as_str),
            }));
        }
    }
    session.view.canvas_selection = Some(CanvasSelection {
        kind: "boundaries".into(),
        sheet: sheet_idx,
        topics: host_topics.clone(),
        objects: object_ids,
    });
    Ok(json!({
        "sheetIndex": sheet_idx,
        "count": boundaries.len(),
        "topics": host_topics,
        "boundaries": boundaries,
    }))
}

/// 3. `select.equations`：选中画布内所有带数学方程的主题，并写入可操作画布选区状态。
pub(super) fn select_equations(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let doc = session.doc();
    let root = doc.sheets()[sheet_idx].root;
    let mut topics = Vec::new();
    for key in doc.walk(root) {
        let Some(t) = doc.topic(key) else {
            continue;
        };
        let has_eq_ext = t
            .extra
            .get("extensions")
            .and_then(Value::as_array)
            .is_some_and(|exts| {
                exts.iter().any(|e| {
                    e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.equation")
                })
            });
        let has_mathjax = t
            .extra
            .get("image")
            .and_then(|img| img.get("isMathJaxImage"))
            .and_then(Value::as_bool)
            == Some(true);
        if has_eq_ext || has_mathjax {
            topics.push(t.id.clone());
        }
    }
    session.view.canvas_selection = Some(CanvasSelection {
        kind: "equations".into(),
        sheet: sheet_idx,
        topics: topics.clone(),
        objects: topics.clone(),
    });
    Ok(json!({
        "sheetIndex": sheet_idx,
        "count": topics.len(),
        "topics": topics,
    }))
}

/// 4. `view.filter`：按标签、标记或任务状态过滤/高亮画布主题。
pub(super) fn view_filter(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    if flag(args, "clear") == Some(true) {
        let cleared = json!({ "active": false, "criteria": {} });
        session.set_preference(VIEW_FILTER_KEY, cleared)?;
        return Ok(json!({
            "sheetIndex": sheet_idx,
            "active": false,
            "count": 0,
            "topics": [],
        }));
    }

    let label = text(args, "label");
    let marker = text(args, "marker");
    let task_status = text(args, "taskStatus");
    if let Some(status) = task_status
        && !matches!(status, "todo" | "done" | "cancelled" | "any")
    {
        return Err(CommandError::BadArgs(format!(
            "taskStatus 仅支持 todo/done/cancelled/any，收到 {status}"
        )));
    }
    let has_criteria = label.is_some() || marker.is_some() || task_status.is_some();

    let doc = session.doc();
    let root = doc.sheets()[sheet_idx].root;
    let mut matched = Vec::new();
    if has_criteria {
        for key in doc.walk(root) {
            let Some(t) = doc.topic(key) else {
                continue;
            };
            let label_ok = label.is_none_or(|wanted| {
                t.extra
                    .get("labels")
                    .and_then(Value::as_array)
                    .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some(wanted)))
            });
            let marker_ok = marker.is_none_or(|wanted| {
                t.extra
                    .get("markers")
                    .and_then(Value::as_array)
                    .is_some_and(|arr| {
                        arr.iter()
                            .any(|v| v.get("markerId").and_then(Value::as_str) == Some(wanted))
                    })
            });
            let task_ok = task_status.is_none_or(|wanted| {
                t.extra
                    .get("extensions")
                    .and_then(Value::as_array)
                    .and_then(|exts| {
                        exts.iter().find(|e| {
                            e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task")
                        })
                    })
                    .and_then(|e| e.pointer("/content/status").and_then(Value::as_str))
                    .is_some_and(|st| wanted == "any" || st == wanted)
            });
            if label_ok && marker_ok && task_ok {
                matched.push(t.id.clone());
            }
        }
    }

    let criteria = json!({
        "label": label,
        "marker": marker,
        "taskStatus": task_status,
    });
    session.set_preference(
        VIEW_FILTER_KEY,
        json!({ "active": has_criteria, "criteria": criteria }),
    )?;

    Ok(json!({
        "sheetIndex": sheet_idx,
        "active": has_criteria,
        "criteria": criteria,
        "count": matched.len(),
        "topics": matched,
    }))
}

/// 5. `view.formatPanel.pitch`
pub(super) fn format_panel_pitch(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    Ok(format_panel(session, args, "pitch"))
}

/// 6. `view.formatPanel.skeleton`
pub(super) fn format_panel_skeleton(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    Ok(format_panel(session, args, "skeleton"))
}

/// 7. `view.stickerPanel`
pub(super) fn sticker_panel(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    Ok(format_panel(session, args, "sticker"))
}

/// 8. `view.illustrationPanel`
pub(super) fn illustration_panel(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    Ok(format_panel(session, args, "illustration"))
}

fn filter_catalog(items: Vec<Value>, category: Option<&str>, query: Option<&str>) -> Vec<Value> {
    let q = query.map(str::to_lowercase);
    items
        .into_iter()
        .filter(|item| {
            let cat_ok = category.is_none_or(|c| {
                item.get("category")
                    .and_then(Value::as_str)
                    .is_some_and(|v| v == c)
            });
            let q_ok = q.as_deref().is_none_or(|needle| {
                if needle.is_empty() {
                    return true;
                }
                let id = item.get("id").and_then(Value::as_str).unwrap_or("");
                let title = item.get("title").and_then(Value::as_str).unwrap_or("");
                let cat = item.get("category").and_then(Value::as_str).unwrap_or("");
                format!("{id} {title} {cat}")
                    .to_lowercase()
                    .contains(needle)
            });
            cat_ok && q_ok
        })
        .collect()
}

/// 9. `home.templates`：浏览或筛选主页模板库。
pub(super) fn home_templates(_session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let items = filter_catalog(
        super::file_ops::template_catalog(),
        text(args, "category"),
        text(args, "query"),
    );
    Ok(json!({
        "count": items.len(),
        "templates": items,
    }))
}

/// 10. `home.library`：浏览或筛选主页图库。
pub(super) fn home_library(_session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let items = filter_catalog(
        super::file_ops::library_catalog(),
        text(args, "category"),
        text(args, "query"),
    );
    Ok(json!({
        "count": items.len(),
        "items": items,
    }))
}
