//! 外框：插入、改标题、调整范围。

use super::Args;
use crate::{CommandError, Session};
use mm_model::{Op, Slot};
use serde_json::{Value, json};

/// 外框记在父主题的 `boundaries` 数组里，范围是被围住子主题在 `children()` 里的下标。
pub(super) fn add(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let keys = super::topic_edit::targets(session, args)?;
    let first = *keys
        .first()
        .ok_or_else(|| CommandError::BadArgs("缺少主题".into()))?;
    let doc = session.doc();
    let node = doc.topic(first).ok_or(mm_model::ModelError::NoSuchTopic)?;
    let parent = node
        .parent()
        .ok_or_else(|| CommandError::BadArgs("中心主题没有父主题，不能加外框".into()))?;
    if node.slot() != &Slot::Attached {
        return Err(CommandError::BadArgs("只有普通子主题可以加外框".into()));
    }
    let parent_topic = doc.topic(parent).ok_or(mm_model::ModelError::NoSuchTopic)?;
    let children = parent_topic.children();
    let mut start = usize::MAX;
    let mut end = 0usize;
    for key in &keys {
        let item = doc.topic(*key).ok_or(mm_model::ModelError::NoSuchTopic)?;
        if item.parent() != Some(parent) || item.slot() != &Slot::Attached {
            return Err(CommandError::BadArgs(
                "外框只能围住同一个父主题下的普通子主题".into(),
            ));
        }
        let at = children
            .iter()
            .position(|child| child == key)
            .ok_or_else(|| CommandError::Internal("主题不在父主题的子项里".into()))?;
        start = start.min(at);
        end = end.max(at);
    }
    let mut list = match doc.topic(parent).and_then(|t| t.extra.get("boundaries")) {
        None => Vec::new(),
        Some(Value::Array(items)) => items.clone(),
        Some(_) => return Err(mm_model::ModelError::ReservedField("boundaries".into()).into()),
    };
    let id = session.fresh_id();
    // 实测记录里原版运行时的外框是 {id, type, rangeType, rangeStart, rangeEnd}；
    // 文件里用的是 range 字符串（docs/format/02 §5）。两套字段都写，读取时以 range 为准。
    let boundary = json!({
        "id": id,
        "type": "boundary",
        "rangeType": "children",
        "rangeStart": start,
        "rangeEnd": end,
        "range": format!("({start},{end})"),
    });
    list.push(boundary);
    session.apply(Op::SetBoundaryList {
        topic: parent,
        value: Some(Value::Array(list)),
    })?;
    if !session.doc().topic(parent).is_some_and(|t| t.order_locked) {
        session.apply(Op::SetOrderLocked {
            topic: parent,
            locked: true,
        })?;
    }
    Ok(json!({ "id": id }))
}
