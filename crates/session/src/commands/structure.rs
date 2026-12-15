//! 结构：只负责把 structureClass 写到主题上，怎么排版由布局层决定。

use super::{Args, required_topic, text};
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
