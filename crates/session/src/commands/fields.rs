//! 读写主题和画布上的普通字段、样式键、扩展。所有修改都走 `Op::SetTopicField` /
//! `Op::SetSheetField`，改一个字段时同一对象里的其他键原样保留。

use crate::{CommandError, Session};
use mm_model::{Extra, Op, Slot, TopicKey};
use serde_json::{Map, Value, json};

/// 字段挂在谁身上。
#[derive(Clone, Copy)]
pub(super) enum Owner {
    Topic(TopicKey),
    Sheet(usize),
}

fn extra_of(session: &Session, owner: Owner) -> Result<&Extra, CommandError> {
    match owner {
        Owner::Topic(key) => session
            .doc()
            .topic(key)
            .map(|t| &t.extra)
            .ok_or_else(|| mm_model::ModelError::NoSuchTopic.into()),
        Owner::Sheet(index) => session
            .doc()
            .sheets()
            .get(index)
            .map(|s| &s.extra)
            .ok_or_else(|| mm_model::ModelError::NoSuchSheet.into()),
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
        Owner::Sheet(sheet) => Op::SetSheetField {
            sheet,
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

// ---- 样式 style.properties ----

/// 对象自身 `style.properties` 里的一个键。
pub(super) fn own_style(
    session: &Session,
    owner: Owner,
    prop: &str,
) -> Result<Option<String>, CommandError> {
    let Some(style) = object_field(session, owner, "style")? else {
        return Ok(None);
    };
    match style.get("properties") {
        None => Ok(None),
        Some(Value::Object(props)) => Ok(props.get(prop).map(as_text)),
        Some(_) => Err(unknown_shape("style.properties")),
    }
}

fn as_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// 设置或清除对象自身样式里的一个键。
///
/// 没有 `style` 时新建 `{id, properties}`（docs/format/03 §1）；清掉最后一个键、
/// 样式对象里又没有别的东西时，整个 `style` 字段一起删掉。
pub(super) fn set_style(
    session: &mut Session,
    owner: Owner,
    prop: &str,
    value: Option<String>,
) -> Result<bool, CommandError> {
    let existing = object_field(session, owner, "style")?;
    if existing.is_none() && value.is_none() {
        return Ok(false);
    }
    let mut style = match existing {
        Some(style) => style,
        None => {
            let mut style = Map::new();
            style.insert("id".into(), Value::String(session.fresh_id()));
            style
        }
    };
    let mut props = match style.get("properties") {
        None => Map::new(),
        Some(Value::Object(props)) => props.clone(),
        Some(_) => return Err(unknown_shape("style.properties")),
    };
    match value {
        Some(value) => {
            props.insert(prop.to_string(), Value::String(value));
        }
        None => {
            props.shift_remove(prop);
        }
    }
    let only_bookkeeping = style.keys().all(|k| k == "id" || k == "properties");
    if props.is_empty() && only_bookkeeping {
        return set_field(session, owner, "style", None);
    }
    style.insert("properties".into(), Value::Object(props));
    set_field(session, owner, "style", Some(Value::Object(style)))
}

/// 主题的默认类别（docs/format/02 §2.1）。认不出的子项类别返回 `None`。
pub(super) fn primary_class(session: &Session, key: TopicKey) -> Option<&'static str> {
    let doc = session.doc();
    let topic = doc.topic(key)?;
    let Some(parent) = topic.parent() else {
        return Some("centralTopic");
    };
    match topic.slot() {
        Slot::Attached if doc.topic(parent)?.parent().is_none() => Some("mainTopic"),
        Slot::Attached => Some("subTopic"),
        Slot::Aux(kind) => match kind.as_str() {
            "detached" => Some("floatingTopic"),
            "summary" => Some("summaryTopic"),
            "callout" => Some("calloutTopic"),
            _ => None,
        },
    }
}

/// `class` 里除 `topic` 以外的用户类别，按出现顺序。
pub(super) fn user_classes(session: &Session, key: TopicKey) -> Vec<String> {
    match field(session, Owner::Topic(key), "class") {
        Some(Value::String(class)) => class
            .split_whitespace()
            .filter(|c| *c != "topic")
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

/// 不看主题自身样式时，这个键从画布风格里取到的值。按 docs/format/03 §5.2 的顺序：
/// `theme.global` → 用户类别 → `levelN` → 默认类别。多分支颜色这类派生值不在这里算，
/// 只用于文字类样式的开关判断。没有取到返回 `None`（即内置默认值）。
pub(super) fn themed_style(session: &Session, key: TopicKey, prop: &str) -> Option<String> {
    let doc = session.doc();
    let sheet = doc.sheet_of(key)?;
    let theme = match doc.sheets().get(sheet)?.extra.get("theme") {
        Some(Value::Object(theme)) => theme,
        _ => return None,
    };
    let lookup = |class: &str| -> Option<String> {
        theme.get(class)?.get("properties")?.get(prop).map(as_text)
    };
    let mut classes: Vec<String> = vec!["global".into()];
    classes.extend(user_classes(session, key));
    let primary = primary_class(session, key);
    if primary == Some("subTopic") {
        // 根的深度记为 1（docs/format/02 §2.1）。
        let level = format!("level{}", doc.depth(key) + 1);
        if theme.contains_key(&level) {
            classes.push(level);
        }
    }
    if let Some(primary) = primary {
        classes.push(primary.into());
    }
    classes.iter().find_map(|class| lookup(class))
}

/// 主题某个样式键的当前有效值：自身样式优先，其次画布风格。
pub(super) fn effective_style(
    session: &Session,
    key: TopicKey,
    prop: &str,
) -> Result<Option<String>, CommandError> {
    Ok(own_style(session, Owner::Topic(key), prop)?.or_else(|| themed_style(session, key, prop)))
}

/// 把主题的某个样式键调到「想要的效果」：如果去掉自身设置后风格给出的值已经满足，
/// 就只去掉自身设置，不多写一个键；否则写入 `value`。
pub(super) fn style_toward(
    session: &mut Session,
    key: TopicKey,
    prop: &str,
    value: String,
    satisfied: impl Fn(Option<&str>) -> bool,
) -> Result<bool, CommandError> {
    if satisfied(themed_style(session, key, prop).as_deref()) {
        set_style(session, Owner::Topic(key), prop, None)
    } else {
        set_style(session, Owner::Topic(key), prop, Some(value))
    }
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

/// 设置某个 provider 扩展的 `content` 并同时写入原版标准的 `resourceRefs` 数组
///（供 `org.xmind.ui.audionotes` 等关联包内资源的扩展使用）。
pub(super) fn set_extension_with_refs(
    session: &mut Session,
    owner: Owner,
    provider: &str,
    content: Value,
    resource_refs: Vec<String>,
) -> Result<bool, CommandError> {
    let mut items = array_field(session, owner, "extensions")?;
    let found = items
        .iter()
        .position(|item| item.get("provider").and_then(Value::as_str) == Some(provider));
    let refs_val = Value::Array(resource_refs.into_iter().map(Value::String).collect());
    match found {
        Some(i) => match items.get_mut(i) {
            Some(Value::Object(item)) => {
                item.insert("content".into(), content);
                item.insert("resourceRefs".into(), refs_val);
            }
            _ => return Err(unknown_shape("extensions")),
        },
        None => {
            items.push(json!({
                "provider": provider,
                "content": content,
                "resourceRefs": refs_val,
            }));
        }
    }
    set_array(session, owner, "extensions", items)
}
