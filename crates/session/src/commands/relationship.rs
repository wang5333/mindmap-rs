//! 联系（关系线）：插入一条连着两个主题的关系线。

use super::Args;
use crate::{CommandError, Session};
use mm_model::Op;
use serde_json::{Value, json};

/// 插入联系：`topic` 必须是恰好两个同一画布上的主题 ID，第一个是 end1，第二个是 end2。
pub(super) fn add(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let input = args
        .get("topic")
        .ok_or_else(|| CommandError::BadArgs("缺少主题".into()))?;
    let ids: Vec<&str> = match input {
        Value::Array(items) => items
            .iter()
            .map(|v| {
                v.as_str()
                    .ok_or_else(|| CommandError::BadArgs("需要主题 ID".into()))
            })
            .collect::<Result<_, _>>()?,
        Value::String(id) => vec![id.as_str()],
        _ => return Err(CommandError::BadArgs("需要主题 ID 或主题 ID 数组".into())),
    };
    if ids.len() != 2 {
        return Err(CommandError::BadArgs(
            "插入联系需要恰好两个主题：第一个是起点，第二个是终点".into(),
        ));
    }
    let doc = session.doc();
    let start = doc
        .find(ids[0])
        .ok_or_else(|| CommandError::BadArgs(format!("找不到主题 {}", ids[0])))?;
    let end = doc
        .find(ids[1])
        .ok_or_else(|| CommandError::BadArgs(format!("找不到主题 {}", ids[1])))?;
    if start == end {
        return Err(CommandError::BadArgs("起点和终点不能是同一个主题".into()));
    }
    if doc.sheet_of(start) != doc.sheet_of(end) {
        return Err(CommandError::BadArgs(
            "联系的两个主题必须在同一张画布上".into(),
        ));
    }
    let sheet = doc
        .sheet_of(start)
        .ok_or(mm_model::ModelError::NoSuchSheet)?;
    let mut list = match doc.sheets()[sheet].extra.get("relationships") {
        None => Vec::new(),
        Some(Value::Array(items)) => items.clone(),
        Some(_) => return Err(mm_model::ModelError::ReservedField("relationships".into()).into()),
    };
    let end1 = doc
        .topic(start)
        .ok_or(mm_model::ModelError::NoSuchTopic)?
        .id
        .clone();
    let end2 = doc
        .topic(end)
        .ok_or(mm_model::ModelError::NoSuchTopic)?
        .id
        .clone();
    let id = session.fresh_id();
    list.push(json!({ "id": id, "end1Id": end1, "end2Id": end2 }));
    session.apply(Op::SetRelationshipList {
        sheet,
        value: Some(Value::Array(list)),
    })?;
    // 被联系线引用的主题不能删（read 时 pin_referenced 会设这一位，这里新加的引用也要设）。
    for key in [start, end] {
        if !session.doc().topic(key).is_some_and(|t| t.pinned) {
            session.apply(Op::SetPinned {
                topic: key,
                pinned: true,
            })?;
        }
    }
    Ok(json!({ "id": id }))
}

const MAX_COORD: f64 = 10_000_000.0;

/// 拖动联系控制点：设置 controlPoints["0"] 或 controlPoints["1"] 为 {x, y}，保留另一端控制点。
pub(super) fn drag_control_point(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let sheet = super::sheet(session, args)?;
    let id = super::text(args, "relationship")
        .ok_or_else(|| CommandError::BadArgs("缺少联系 ID".into()))?;
    let point = match super::text(args, "point") {
        Some(p @ ("0" | "1")) => p,
        _ => {
            return Err(CommandError::BadArgs(
                "point 只能是 \"0\"（起点端）或 \"1\"（终点端）".into(),
            ));
        }
    };
    let coord = |name: &str| -> Result<f64, CommandError> {
        let v = args
            .get(name)
            .and_then(Value::as_f64)
            .ok_or_else(|| CommandError::BadArgs(format!("缺少数字参数 {name}")))?;
        if !v.is_finite() || v.abs() > MAX_COORD {
            return Err(CommandError::BadArgs(format!(
                "{name} 须为有限数且绝对值不超过 10000000"
            )));
        }
        Ok(v)
    };
    let x = coord("x")?;
    let y = coord("y")?;

    let obj = super::relationship(session, sheet, id)?;
    let old = obj.get("controlPoints").cloned();
    let mut pts = match &old {
        None => serde_json::Map::new(),
        Some(Value::Object(map)) => map.clone(),
        Some(_) => {
            return Err(CommandError::BadArgs(
                "现有 controlPoints 格式无法识别".into(),
            ));
        }
    };
    pts.insert(point.to_string(), json!({ "x": x, "y": y }));
    let next = Value::Object(pts);

    if old.as_ref() == Some(&next) {
        return Ok(json!({ "changed": false, "controlPoints": next }));
    }

    session.apply(Op::SetRelationshipPoints {
        sheet,
        id: id.into(),
        value: Some(next.clone()),
        position: None,
    })?;
    Ok(json!({ "changed": true, "controlPoints": next }))
}
