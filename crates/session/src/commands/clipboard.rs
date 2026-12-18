//! 窗口内的主题与画布快照，不读写系统剪贴板。
use super::{Args, CommandError, Session};
use crate::TopicClipboard;
use mm_model::Op;
use mm_model::{Slot, Topic, TopicKey};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

fn snapshot(s: &Session, args: &Args) -> Result<TopicClipboard, CommandError> {
    snapshot_keys(s, super::topic_edit::targets(s, args)?)
}

fn snapshot_keys(s: &Session, targets: Vec<TopicKey>) -> Result<TopicClipboard, CommandError> {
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
    // 包含原始 ID 和 xmind:# 链接，跨文档不能凭同名 ID 猜测目标。
    let mut external = HashSet::new();
    for (_, t) in &nodes {
        for text in strings(t) {
            let id = text.strip_prefix("xmind:#").unwrap_or(text);
            if let Some(key) = doc.find(id) {
                if !seen.contains(&key) {
                    external.insert(id.to_owned());
                }
            } else if text.starts_with("xmind:#") {
                return Err(CommandError::BadArgs(format!("找不到链接目标 {id}")));
            }
        }
    }
    Ok(TopicClipboard {
        roots,
        nodes,
        source: s.document_token.clone(),
        external,
    })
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
    s.topic_clipboard = Some(Arc::new(clipboard));

    Ok(json!({
        "roots": root_ids,
        "count": count,
    }))
}

pub(super) fn cut(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let clip = snapshot(s, args)?;
    validate(s, &clip)?;

    let first = clip
        .roots
        .first()
        .copied()
        .ok_or_else(|| CommandError::BadArgs("空选区".into()))?;
    let topic = s
        .doc()
        .topic(first)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;

    let parent_key = topic
        .parent()
        .ok_or_else(|| CommandError::BadArgs("中心主题不可剪切".into()))?;
    let parent = s
        .doc()
        .topic(parent_key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    let siblings = parent.children();
    let first_pos = siblings
        .iter()
        .position(|k| *k == first)
        .ok_or_else(|| CommandError::BadArgs("只支持剪切普通分支".into()))?;
    let root_set: HashSet<TopicKey> = clip.roots.iter().copied().collect();
    let next = siblings[first_pos + 1..]
        .iter()
        .chain(siblings[..first_pos].iter().rev())
        .copied()
        .find(|k| !root_set.contains(k))
        .unwrap_or(parent_key);
    let next_id = super::id_of(s, next);

    let orig_ids: Vec<String> = clip.roots.iter().map(|key| super::id_of(s, *key)).collect();

    for key in clip.roots.iter().rev() {
        s.apply(Op::Detach { topic: *key })?;
    }

    let count = clip.nodes.len();
    s.topic_clipboard = Some(Arc::new(clip));

    Ok(json!({ "roots": orig_ids, "count": count, "next": next_id }))
}

fn strings(t: &Topic) -> impl Iterator<Item = &str> {
    extra_strings(&t.extra)
}

fn extra_strings(extra: &mm_model::Extra) -> impl Iterator<Item = &str> {
    let mut stack: Vec<_> = extra.values().collect();
    std::iter::from_fn(move || {
        while let Some(v) = stack.pop() {
            match v {
                Value::String(txt) => return Some(txt.as_str()),
                Value::Object(map) => stack.extend(map.values()),
                Value::Array(list) => stack.extend(list),
                _ => {}
            }
        }
        None
    })
}

fn validate(s: &Session, clip: &TopicClipboard) -> Result<(), CommandError> {
    validate_with_extra(s, clip, None)
}

fn validate_with_extra(
    s: &Session,
    clip: &TopicClipboard,
    extra: Option<&mm_model::Extra>,
) -> Result<(), CommandError> {
    let same = Arc::ptr_eq(&s.document_token, &clip.source);
    for id in &clip.external {
        if !same || s.doc().find(id).is_none() {
            return Err(CommandError::BadArgs(format!(
                "选区外的引用 {id} 在目标文档中不可用"
            )));
        }
    }
    let mut checked = HashSet::new();
    for path in clip
        .nodes
        .iter()
        .flat_map(|(_, t)| strings(t))
        .chain(extra.into_iter().flat_map(extra_strings))
        .filter_map(|v| v.strip_prefix("xap:"))
    {
        if !same {
            return Err(CommandError::BadArgs(
                "含包内资源的主题只能在原文档内粘贴".into(),
            ));
        }
        if checked.insert(path) && s.package().entry_bytes(path)?.is_none() {
            return Err(CommandError::BadArgs(format!("缺少包内资源 {path}")));
        }
    }
    Ok(())
}
pub(super) fn paste(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let parent = super::required_topic(s, args, "topic")?;
    let t = s
        .doc()
        .topic(parent)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    if t.order_locked {
        return Err(CommandError::BadArgs(
            "目标主题带有外框、概要或未知结构，无法粘贴".into(),
        ));
    }
    if matches!(t.slot(),Slot::Aux(k) if k!="detached") {
        return Err(CommandError::BadArgs("不能向该附属主题粘贴".into()));
    }
    let orig_len = t.children().len();
    let was_folded = t.folded;
    let clip = s
        .topic_clipboard
        .clone()
        .ok_or_else(|| CommandError::BadArgs("请先拷贝主题".into()))?;
    validate(s, &clip)?;
    let ids = materialize(s, &clip)?;
    if was_folded {
        s.apply(Op::SetFolded {
            topic: parent,
            folded: false,
        })?;
    }
    for (i, key) in ids.iter().enumerate() {
        s.apply(Op::Attach {
            topic: *key,
            parent,
            index: orig_len + i,
        })?;
    }
    let json_ids: Vec<String> = ids.iter().map(|k| super::id_of(s, *k)).collect();
    Ok(json!({"ids": json_ids}))
}

fn materialize(s: &mut Session, clip: &TopicClipboard) -> Result<Vec<TopicKey>, CommandError> {
    // 第一遍：为所有源 ID 生成新 ID，避开全部源 ID 及已生成 ID
    let mut used: HashSet<String> = clip.nodes.iter().map(|(_, t)| t.id.clone()).collect();
    let mut renamed: HashMap<String, String> = HashMap::new();
    for (_, topic) in &clip.nodes {
        loop {
            let candidate = s.fresh_id();
            if used.insert(candidate.clone()) {
                renamed.insert(topic.id.clone(), candidate);
                break;
            }
        }
    }

    // 第二遍：构建 Topic 副本并创建节点
    let mut key_map: HashMap<TopicKey, TopicKey> = HashMap::new();
    let roots: HashSet<_> = clip.roots.iter().copied().collect();
    let mut result = Vec::new();

    for (orig_key, topic) in &clip.nodes {
        let new_id = renamed
            .get(&topic.id)
            .cloned()
            .ok_or_else(|| CommandError::Internal(format!("未分配新主题 ID：{}", topic.id)))?;
        let mut copy = Topic::new(new_id, topic.title.clone());
        crate::copy_properties(topic, &mut copy, &renamed, &mut s.ids, &s.doc);
        let key = s.doc.create(copy)?;
        key_map.insert(*orig_key, key);
        if roots.contains(orig_key) {
            result.push(key);
        } else {
            let parent = topic
                .parent()
                .and_then(|k| key_map.get(&k).copied())
                .ok_or_else(|| CommandError::Internal("快照缺少父主题".into()))?;
            s.doc.link(parent, topic.slot().clone(), key)?;
        }
    }
    Ok(result)
}

// 新粘贴的引用还没有读入时设置的 pinned 标志。按整个事务的最终状态检查。
pub(crate) fn check_removed(s: &Session, inverses: &[Op]) -> Result<(), CommandError> {
    let mut removed_ids: HashSet<&str> = HashSet::new();

    for inv in inverses {
        let root = match inv {
            Op::Attach { topic, .. } | Op::AttachCallout { topic, .. } => *topic,
            Op::InsertSheet { sheet, .. } => sheet.root,
            _ => continue,
        };
        for key in s.doc().walk(root) {
            if !s.doc().is_live(key)
                && let Some(t) = s.doc().topic(key)
            {
                removed_ids.insert(t.id.as_str());
            }
        }
    }
    if removed_ids.is_empty() {
        return Ok(());
    }

    for page in s.doc().sheets() {
        for key in s.doc().walk(page.root) {
            if let Some(t) = s.doc().topic(key) {
                for text in strings(t) {
                    let id = text.strip_prefix("xmind:#").unwrap_or(text);
                    if removed_ids.contains(id) {
                        return Err(CommandError::BadArgs(format!("仍有主题引用 {}", id)));
                    }
                }
            }
        }
    }

    Ok(())
}

fn check_sheet(s: &Session, sheet: &mm_model::Sheet) -> Result<(), CommandError> {
    super::sheet_fields::check_copyable(sheet)?;

    for text in extra_strings(&sheet.extra) {
        if text.starts_with("xmind:#") || s.doc().find(text).is_some() {
            return Err(CommandError::BadArgs(format!(
                "暂不支持画布级引用 {}",
                text
            )));
        }
    }

    Ok(())
}

pub(super) fn copy_sheet(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = super::sheet(s, args)?;
    let sheet = s.doc().sheets()[index].clone();
    check_sheet(s, &sheet)?;
    let topics = snapshot_keys(s, vec![sheet.root])?;
    validate_with_extra(s, &topics, Some(&sheet.extra))?;
    let clip = Arc::new(crate::SheetClipboard { sheet, topics });
    let val = json!({
        "id": clip.sheet.id,
        "title": clip.sheet.title,
        "count": clip.topics.nodes.len(),
    });
    s.sheet_clipboard = Some(clip);
    Ok(val)
}

pub(super) fn paste_sheet(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = super::sheet(s, args)?;
    let clip = s
        .sheet_clipboard
        .clone()
        .ok_or_else(|| CommandError::BadArgs("请先拷贝画布".into()))?;
    let mut sheet = clip.sheet.clone();
    validate_with_extra(s, &clip.topics, Some(&sheet.extra))?;
    let roots = materialize(s, &clip.topics)?;
    let [root] = roots.as_slice() else {
        return Err(CommandError::Internal("画布快照应只有一个中心主题".into()));
    };
    sheet.root = *root;
    super::sheet_fields::renew_sheet_ids(s, &mut sheet);
    let result = json!({
        "id": sheet.id,
        "rootTopic": super::id_of(s, sheet.root),
        "sourceIndex": index,
        "sheetIndex": index + 1
    });
    s.apply(Op::InsertSheet {
        index: index + 1,
        sheet: Box::new(sheet),
    })?;
    Ok(result)
}
