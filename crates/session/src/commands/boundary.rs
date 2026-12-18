//! 外框：插入、改标题、调整范围。

use super::{Args, required_topic, text};
use crate::{CommandError, Session};
use mm_model::{Op, Slot, TopicKey};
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

/// 在主题的外框列表里按 ID 找下标。
fn boundary_index(session: &Session, topic: TopicKey, id: &str) -> Result<usize, CommandError> {
    let items = session
        .doc()
        .topic(topic)
        .and_then(|t| t.extra.get("boundaries"))
        .and_then(Value::as_array)
        .ok_or_else(|| CommandError::BadArgs("这个主题没有外框".into()))?;
    items
        .iter()
        .position(|item| item.get("id").and_then(Value::as_str) == Some(id))
        .ok_or_else(|| CommandError::BadArgs(format!("找不到外框 {id}")))
}

/// 改外框标题。和 rel.editTitle 一样：有富文本时拒绝覆盖，改完清掉默认标题标记。
pub(super) fn edit_title(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let owner = required_topic(session, args, "topic")?;
    let id = text(args, "boundary").ok_or_else(|| CommandError::BadArgs("boundary".into()))?;
    let title = text(args, "title").ok_or_else(|| CommandError::BadArgs("title".into()))?;
    let index = boundary_index(session, owner, id)?;
    let obj = session
        .doc()
        .topic(owner)
        .and_then(|t| t.extra.get("boundaries"))
        .and_then(Value::as_array)
        .and_then(|items| items.get(index))
        .cloned()
        .ok_or_else(|| CommandError::BadArgs(format!("找不到外框 {id}")))?;
    if obj.get("attributedTitle").is_some() {
        return Err(CommandError::BadArgs("外框含富文本，不能覆盖".into()));
    }
    let placeholder = obj.get("titleUnedited").is_some();
    if obj.get("title").and_then(Value::as_str) == Some(title) && !placeholder {
        return Ok(json!({"changed": false}));
    }
    session.apply(Op::SetBoundaryField {
        topic: owner,
        index,
        key: "title".into(),
        value: Some(json!(title)),
        position: None,
    })?;
    if placeholder {
        session.apply(Op::SetBoundaryField {
            topic: owner,
            index,
            key: "titleUnedited".into(),
            value: None,
            position: None,
        })?;
    }
    Ok(json!({"changed": true}))
}

/// 读外框现在的范围（子主题下标，含两端）。`master` 外框没有数字范围，返回错误。
fn boundary_range(
    session: &Session,
    topic: TopicKey,
    index: usize,
) -> Result<(usize, usize), CommandError> {
    let obj = session
        .doc()
        .topic(topic)
        .and_then(|t| t.extra.get("boundaries"))
        .and_then(Value::as_array)
        .and_then(|items| items.get(index))
        .ok_or_else(|| CommandError::BadArgs("找不到外框".into()))?;
    if obj.get("range").and_then(Value::as_str) == Some("master") {
        return Err(CommandError::BadArgs(
            "master 外框覆盖整个父主题，不能调整范围".into(),
        ));
    }
    if let (Some(start), Some(end)) = (
        obj.get("rangeStart").and_then(Value::as_u64),
        obj.get("rangeEnd").and_then(Value::as_u64),
    ) {
        return Ok((start as usize, end as usize));
    }
    obj.get("range")
        .and_then(Value::as_str)
        .and_then(|text| text.strip_prefix('(')?.strip_suffix(')')?.split_once(','))
        .and_then(|(s, e)| Some((s.trim().parse().ok()?, e.trim().parse().ok()?)))
        .ok_or_else(|| CommandError::BadArgs("外框没有可读的范围".into()))
}

/// 调整外框覆盖的子主题范围：start、end 都是含两端的下标。
pub(super) fn resize(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let owner = required_topic(session, args, "topic")?;
    let id = text(args, "boundary").ok_or_else(|| CommandError::BadArgs("boundary".into()))?;
    let start = super::index(args, "start").ok_or_else(|| CommandError::BadArgs("start".into()))?;
    let end = super::index(args, "end").ok_or_else(|| CommandError::BadArgs("end".into()))?;
    let at = boundary_index(session, owner, id)?;
    let current = boundary_range(session, owner, at)?;
    let len = session.doc().topic(owner).map_or(0, |t| t.children().len());
    if start > end || end >= len {
        return Err(CommandError::BadArgs(
            "外框范围要从 0 起、起点不大于终点且不超出同级子主题数".into(),
        ));
    }
    if current == (start, end) {
        return Ok(json!({"changed": false}));
    }
    for (key, value) in [
        ("rangeStart", json!(start)),
        ("rangeEnd", json!(end)),
        ("range", json!(format!("({start},{end})"))),
    ] {
        session.apply(Op::SetBoundaryField {
            topic: owner,
            index: at,
            key: key.into(),
            value: Some(value),
            position: None,
        })?;
    }
    Ok(json!({"changed": true}))
}
