//! 窗口内的主题快照，不读写系统剪贴板。
use super::{Args, CommandError, Session};
use crate::TopicClipboard;
use mm_model::{Slot, Topic, TopicKey};
use serde_json::{Value, json};
use std::collections::HashSet;

fn snapshot(s: &Session, args: &Args) -> Result<TopicClipboard, CommandError> {
    let targets = super::topic_edit::targets(s, args)?;
    if targets.is_empty() {
        return Err(CommandError::BadArgs(String::from("请先选择主题")));
    }
    let doc = s.doc();
    let page = doc
        .sheet_of(targets[0])
        .ok_or(mm_model::ModelError::NoSuchSheet)?;
    let target_set: HashSet<TopicKey> = targets.into_iter().collect();
    let mut seen: HashSet<TopicKey> = HashSet::new();
    let mut roots: Vec<TopicKey> = Vec::new();
    let mut nodes: Vec<(TopicKey, Topic)> = Vec::new();
    for k in doc.walk(doc.sheets()[page].root) {
        let topic = doc.topic(k).ok_or(mm_model::ModelError::NoSuchTopic)?;
        let parent_collected = topic.parent().is_some_and(|p| seen.contains(&p));
        if !parent_collected && !target_set.contains(&k) {
            continue;
        }
        if !parent_collected {
            if matches!(topic.slot(), Slot::Aux(kind) if kind != "detached") {
                return Err(CommandError::BadArgs(format!(
                    "请随宿主一起拷贝附属主题 {}",
                    topic.id
                )));
            }
            roots.push(k);
        }
        if topic.order_locked {
            return Err(CommandError::BadArgs(format!(
                "主题 {} 带有外框、概要或未知结构，暂不能拷贝",
                topic.id
            )));
        }
        seen.insert(k);
        nodes.push((k, topic.clone()));
    }
    Ok(TopicClipboard { roots, nodes })
}

pub(super) fn copy(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let clipboard = snapshot(s, args)?;

    let root_ids: Vec<String> = clipboard
        .roots
        .iter()
        .map(|k| super::id_of(s, *k))
        .collect();

    let count = clipboard.nodes.len();

    // 仅成功时覆盖剪贴板
    s.topic_clipboard = Some(clipboard);

    Ok(json!({
        "roots": root_ids,
        "count": count,
    }))
}
