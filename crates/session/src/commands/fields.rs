//! 读写主题和画布上的普通字段、样式键、扩展。所有修改都走 `Op::SetTopicField` /
//! `Op::SetSheetField`，改一个字段时同一对象里的其他键原样保留。

use crate::{CommandError, Session};
use mm_model::{Extra, Op, TopicKey};
use serde_json::{Map, Value, json};

/// 字段挂在谁身上。
#[derive(Clone, Copy)]
pub(super) enum Owner {
    Topic(TopicKey),
}

fn extra_of(session: &Session, owner: Owner) -> Result<&Extra, CommandError> {
    match owner {
        Owner::Topic(key) => session
            .doc()
            .topic(key)
            .map(|t| &t.extra)
            .ok_or_else(|| mm_model::ModelError::NoSuchTopic.into()),
    }
}

pub(super) fn field<'a>(session: &'a Session, owner: Owner, name: &str) -> Option<&'a Value> {
    extra_of(session, owner).ok()?.get(name)
}

/// 设置或删除一个字段。值没有变化时什么也不做，返回是否真的改了。
pub(super) fn set_field(
    session: &mut Session,
    owner: Owner,
    name: &str,
    value: Option<Value>,
) -> Result<bool, CommandError> {
    if extra_of(session, owner)?.get(name) == value.as_ref() {
        return Ok(false);
    }
    let key = name.to_string();
    session.apply(match owner {
        Owner::Topic(topic) => Op::SetTopicField {
            topic,
            key,
            value,
            position: None,
        },
    })?;
    Ok(true)
}

/// 字段要么不存在，要么是对象；别的形状说明是本软件不认识的写法，不去改它。
pub(super) fn object_field(
    session: &Session,
    owner: Owner,
    name: &str,
) -> Result<Option<Map<String, Value>>, CommandError> {
    match field(session, owner, name) {
        None => Ok(None),
        Some(Value::Object(map)) => Ok(Some(map.clone())),
        Some(_) => Err(unknown_shape(name)),
    }
}

/// 字段要么不存在，要么是数组。
pub(super) fn array_field(
    session: &Session,
    owner: Owner,
    name: &str,
) -> Result<Vec<Value>, CommandError> {
    match field(session, owner, name) {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => Ok(items.clone()),
        Some(_) => Err(unknown_shape(name)),
    }
}

pub(super) fn unknown_shape(name: &str) -> CommandError {
    CommandError::BadArgs(format!(
        "字段 {name} 的写法本软件不认识，为免损坏数据不修改它"
    ))
}

/// 写回一个数组字段，空数组时删除字段（原版只在非默认时写字段，docs/format/02）。
pub(super) fn set_array(
    session: &mut Session,
    owner: Owner,
    name: &str,
    items: Vec<Value>,
) -> Result<bool, CommandError> {
    let value = (!items.is_empty()).then_some(Value::Array(items));
    set_field(session, owner, name, value)
}

// ---- 扩展 extensions ----

/// 找某个 provider 的扩展，返回它在数组里的位置和 content。
pub(super) fn extension(
    session: &Session,
    owner: Owner,
    provider: &str,
) -> Result<Option<(usize, Value)>, CommandError> {
    let items = array_field(session, owner, "extensions")?;
    Ok(items.iter().enumerate().find_map(|(i, item)| {
        (item.get("provider").and_then(Value::as_str) == Some(provider))
            .then(|| (i, item.get("content").cloned().unwrap_or(Value::Null)))
    }))
}

/// 设置或删除某个 provider 的扩展的 content。扩展对象里的其他键（如 resourceRefs）
/// 和别的扩展都原样保留。
pub(super) fn set_extension(
    session: &mut Session,
    owner: Owner,
    provider: &str,
    content: Option<Value>,
) -> Result<bool, CommandError> {
    let mut items = array_field(session, owner, "extensions")?;
    let found = items
        .iter()
        .position(|item| item.get("provider").and_then(Value::as_str) == Some(provider));
    match (found, content) {
        (None, None) => return Ok(false),
        (Some(i), None) => {
            items.remove(i);
        }
        (Some(i), Some(content)) => match items.get_mut(i) {
            Some(Value::Object(item)) => {
                item.insert("content".into(), content);
            }
            _ => return Err(unknown_shape("extensions")),
        },
        (None, Some(content)) => {
            items.push(json!({ "provider": provider, "content": content }));
        }
    }
    set_array(session, owner, "extensions", items)
}
