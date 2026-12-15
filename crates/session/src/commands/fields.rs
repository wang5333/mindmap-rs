//! 读写主题和画布上的普通字段、样式键、扩展。所有修改都走 `Op::SetTopicField` /
//! `Op::SetSheetField`，改一个字段时同一对象里的其他键原样保留。

use crate::{CommandError, Session};
use mm_model::{Extra, Op, TopicKey};
use serde_json::Value;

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
