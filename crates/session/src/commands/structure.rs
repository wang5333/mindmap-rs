//! 主题结构和导图分侧设置。坐标和分组由布局层决定。

use super::{
    Args,
    fields::{Owner, set_extension, unknown_shape},
    flag, required_topic,
    selection::visible_layout,
    sheet, text,
};
use crate::{CommandError, Session};
use mm_model::Op;
use serde_json::{Value, json};

const PREFIX: &str = "org.xmind.ui.";

/// 可以设置的结构，取自 docs/format/02 §3（去掉前缀）。旧值（logic-chart.*、
/// structure.spreadsheet.row 等）只读不写；鱼骨图的组合 ID 没有逐一列出，
/// 含义不明的 ice-cream-pancake 也不提供。
const STRUCTURES: &[&str] = &[
    "map",
    "map.clockwise",
    "map.anticlockwise",
    "map.unbalanced",
    "map.unbalanced.symmetric",
    "map.floating",
    "map.floating.clockwise",
    "map.floating.anticlockwise",
    "logic.right",
    "logic.left",
    "tree.right",
    "tree.left",
    "timeline.vertical",
    "tree.branch-aligned.left",
    "tree.branch-aligned.right",
    "tree.right.btt",
    "tree.left.btt",
    "timeline.vertical.btt",
    "tree.branch-aligned.left.btt",
    "tree.branch-aligned.right.btt",
    "treetable",
    "treetable.toptitle",
    "treetable.righttitle",
    "treetable.bottomtitle",
    "spreadsheet",
    "spreadsheet.column",
    "timeline.horizontal",
    "timeline.horizontal.rtl",
    "timeline.horizontal.up",
    "timeline.horizontal.down",
    "timeline.sided.horizontal",
    "timeline.sided.horizontal.rtl",
    "timeline.through.vertical",
    "timeline.through.vertical.btt",
    "timeline.through.symmetric.vertical",
    "timeline.through.symmetric.vertical.btt",
    "fishbone.leftHeaded",
    "fishbone.rightHeaded",
    "org-chart.down",
    "org-chart.up",
    "brace.right",
    "brace.left",
    "grid",
    "grid.brainstorming.root",
];

/// 设置主题结构。接受带或不带 `org.xmind.ui.` 前缀的写法，文件里写完整 ID。
pub(super) fn set(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let given = text(args, "structure").unwrap_or_default();
    let short = given.strip_prefix(PREFIX).unwrap_or(given);
    if !STRUCTURES.contains(&short) {
        return Err(CommandError::BadArgs(format!(
            "不认识的结构 {given}，可用：{}",
            STRUCTURES.join("、")
        )));
    }
    let structure = format!("{PREFIX}{short}");
    apply(session, key, Some(structure.clone()))?;
    Ok(json!({ "structure": structure }))
}

/// 继承上级节点结构：去掉主题自己的结构。中心主题没有上级，拒绝。
pub(super) fn follow_parent(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    if session
        .doc()
        .topic(key)
        .is_some_and(|t| t.parent().is_none())
    {
        return Err(CommandError::BadArgs(
            "中心主题没有上级，不能继承上级结构".into(),
        ));
    }
    apply(session, key, None)?;
    Ok(Value::Null)
}

fn apply(
    session: &mut Session,
    key: mm_model::TopicKey,
    structure: Option<String>,
) -> Result<(), CommandError> {
    if session.doc().topic(key).map(|t| &t.structure) != Some(&structure) {
        session.apply(Op::SetStructure {
            topic: key,
            structure,
        })?;
    }
    Ok(())
}

const MANUAL: &str = "org.xmind.ui.map.unbalanced";

/// 面板和命令按同一规则读状态。无法安全切换时隐藏开关。
pub fn auto_balance(topic: &mm_model::Topic) -> Option<bool> {
    balance_state(topic).ok().map(|(enabled, _)| enabled)
}

fn balance_state(topic: &mm_model::Topic) -> Result<(bool, &[Value]), CommandError> {
    let manual = match topic.structure.as_deref() {
        None
        | Some(
            "org.xmind.ui.map" | "org.xmind.ui.map.clockwise" | "org.xmind.ui.map.anticlockwise",
        ) => false,
        Some(MANUAL | "org.xmind.ui.map.unbalanced.symmetric") => true,
        _ => return Err(CommandError::BadArgs("只有思维导图支持自动左右平衡".into())),
    };
    let Some(exts) = topic.extra.get("extensions") else {
        return Ok((true, &[]));
    };
    let mut providers = exts
        .as_array()
        .ok_or_else(|| unknown_shape("extensions"))?
        .iter()
        .filter(|e| e.get("provider").and_then(Value::as_str) == Some(MANUAL));
    let Some(ext) = providers.next() else {
        return Ok((true, &[]));
    };
    if providers.next().is_some() {
        return Err(unknown_shape(MANUAL));
    }
    let content = ext
        .get("content")
        .and_then(Value::as_array)
        .ok_or_else(|| unknown_shape(MANUAL))?;
    let mut counts = content
        .iter()
        .filter(|c| c.get("name").and_then(Value::as_str) == Some("right-number"));
    let Some(count) = counts.next() else {
        return Ok((true, content));
    };
    if counts.next().is_some()
        || count
            .get("content")
            .and_then(Value::as_str)
            .and_then(|v| v.parse::<i64>().ok())
            .is_none_or(|n| n < 0)
    {
        return Err(unknown_shape("right-number"));
    }
    Ok((!manual, content))
}

pub(super) fn balance(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    balance_in(s, args, None)
}

pub(crate) fn balance_in(
    s: &mut Session,
    args: &Args,
    visible: Option<&mm_layout::SheetLayout>,
) -> Result<Value, CommandError> {
    let page = sheet(s, args)?;
    let root = s.doc().sheets()[page].root;
    let topic = s
        .doc()
        .topic(root)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;

    let (current, manual) = balance_state(topic)?;

    let target = flag(args, "enabled").unwrap_or(!current);

    if target == current {
        return Ok(json!({
            "enabled": target,
            "sheetIndex": page,
        }));
    }

    // 未经原版确认：打开时保留手动分侧扩展，关闭时优先恢复旧值。
    if target {
        apply(s, root, Some("org.xmind.ui.map.clockwise".into()))?;
    } else {
        let has_right = manual
            .iter()
            .any(|v| v.get("name").and_then(Value::as_str) == Some("right-number"));

        let symmetric = topic.structure.as_deref() == Some("org.xmind.ui.map.unbalanced.symmetric");
        if !has_right {
            if topic.folded && !topic.children().is_empty() {
                return Err(CommandError::BadArgs(
                    "请先展开中心主题再固定左右分支".into(),
                ));
            }
            let layout = visible_layout(s, page, visible)?;
            let right_count = layout
                .nodes
                .iter()
                .filter(|n| n.parent == Some(0) && n.side == mm_layout::Side::Right)
                .count();

            let mut arr = manual.to_vec();
            arr.push(json!({
                "name": "right-number",
                "content": right_count.to_string(),
            }));
            set_extension(s, Owner::Topic(root), MANUAL, Some(Value::Array(arr)))?;
        }
        if !symmetric {
            apply(s, root, Some(MANUAL.into()))?;
        }
    }
    Ok(json!({"enabled":target,"sheetIndex":page}))
}

pub(super) fn set_right_count(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(s, args)?;
    let root = s.doc().sheets()[page].root;
    let topic = s
        .doc()
        .topic(root)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    if topic.folded {
        return Err(CommandError::BadArgs("请先展开中心主题".into()));
    }
    let (_, manual) = balance_state(topic)?;
    let idx = super::index(args, "count")
        .ok_or_else(|| CommandError::BadArgs("需要右侧主分支数".into()))?;
    let cuts = mm_layout::map_cuts(topic);
    if !cuts.contains(&idx) {
        return Err(CommandError::BadArgs(
            "右侧数超出主分支范围，或会拆开外框、概要".into(),
        ));
    }
    let symmetric = topic.structure.as_deref() == Some("org.xmind.ui.map.unbalanced.symmetric");
    let mut arr = manual.to_vec();
    let name = "right-number";
    let content = idx.to_string();
    if let Some(item) = arr
        .iter_mut()
        .find(|v| v.get("name").and_then(Value::as_str) == Some(name))
    {
        item["content"] = Value::String(content);
    } else {
        arr.push(json!({"name": name, "content": content}));
    }
    set_extension(s, Owner::Topic(root), MANUAL, Some(Value::Array(arr)))?;
    if !symmetric {
        apply(s, root, Some(MANUAL.into()))?;
    }
    Ok(json!({"sheetIndex": page, "count": idx}))
}
