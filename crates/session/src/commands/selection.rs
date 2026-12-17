//! 引擎解析选区，窗口显示选中项。无窗口时可将 topics 传给接受多选的命令。
use super::{Args, CommandError, Session, id_of, sheet};
use mm_model::TopicKey;
use serde_json::{Value, json};

fn result(s: &Session, page: usize, keys: impl Iterator<Item = TopicKey>) -> Value {
    let topics: Vec<_> = keys.map(|k| id_of(s, k)).collect();
    json!({"sheetIndex":page,"topics":topics})
}
pub(super) fn all(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(s, args)?;
    Ok(result(s, page, s.doc().walk(s.doc().sheets()[page].root)))
}

fn anchor(s: &Session, args: &Args) -> Result<(usize, TopicKey), CommandError> {
    let key = super::required_topic(s, args, "topic")?;
    let page = s
        .doc()
        .sheet_of(key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    Ok((page, key))
}

pub(super) fn descendants(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let (page, key) = anchor(s, args)?;
    let mut stack = vec![key];
    let mut keys = Vec::new();
    while let Some(k) = stack.pop() {
        if key != k {
            keys.push(k);
        }
        if let Some(topic) = s.doc().topic(k) {
            stack.extend(topic.children().iter().rev().copied());
        }
    }
    Ok(result(s, page, keys.into_iter()))
}

pub(super) fn siblings(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let (page, key) = anchor(s, args)?;
    let doc = s.doc();
    let node = doc.topic(key).ok_or(mm_model::ModelError::NoSuchTopic)?;
    let Some(parent) = node.parent().and_then(|p| doc.topic(p)) else {
        return Err(CommandError::BadArgs("中心主题没有并列主题".into()));
    };
    if !parent.children().contains(&key) {
        return Err(mm_model::ModelError::NotAttached.into());
    }
    Ok(result(s, page, parent.children().iter().copied()))
}

pub(super) fn same_level(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let (page, key) = anchor(s, args)?;
    let doc = s.doc();
    let depth = doc.depth(key);
    let mut stack = vec![(doc.sheets()[page].root, 0)];
    let mut keys = Vec::new();
    while let Some((k, level)) = stack.pop() {
        if level == depth {
            keys.push(k);
        } else if let Some(node) = doc.topic(k) {
            stack.extend(
                node.children()
                    .iter()
                    .rev()
                    .map(|&child| (child, level + 1)),
            );
        }
    }
    if !keys.contains(&key) {
        return Err(mm_model::ModelError::NotAttached.into());
    }
    Ok(result(s, page, keys.into_iter()))
}

fn auxiliary(s: &Session, args: &Args, slot: &str) -> Result<Value, CommandError> {
    let page = sheet(s, args)?;
    let root = s.doc().sheets()[page].root;
    let keys = s.doc().walk(root).filter(|k| {
        s.doc()
            .topic(*k)
            .is_some_and(|t| matches!(t.slot(), mm_model::Slot::Aux(v) if v == slot))
    });
    Ok(result(s, page, keys))
}

pub(super) fn summaries(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    auxiliary(s, args, "summary")
}

pub(super) fn floating(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    auxiliary(s, args, "detached")
}

pub(super) fn callouts(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    auxiliary(s, args, "callout")
}

impl Session {
    /// 只列可见普通主题，供大纲显示、导航和连续多选共用。
    pub fn outline_rows(&self, page: usize) -> Vec<(TopicKey, usize)> {
        let doc = self.doc();
        let Some(sheet) = doc.sheets().get(page) else {
            return Vec::new();
        };
        let mut stack = vec![(sheet.root, 0)];
        let mut rows = Vec::new();
        while let Some((key, depth)) = stack.pop() {
            let Some(topic) = doc.topic(key) else {
                continue;
            };
            rows.push((key, depth));
            if !topic.folded {
                stack.extend(topic.children().iter().rev().map(|&k| (k, depth + 1)));
            }
        }
        rows
    }
}

pub(super) fn outline_extend(s: &Session, args: &Args, down: bool) -> Result<Value, CommandError> {
    let (page, start) = anchor(s, args)?;
    let focus = if args.contains_key("focus") {
        super::required_topic(s, args, "focus")?
    } else {
        start
    };
    let rows = s.outline_rows(page);
    let ti = rows
        .iter()
        .position(|(k, _)| *k == start)
        .ok_or_else(|| CommandError::BadArgs("起点不在大纲可见范围内".into()))?;
    let fi = rows
        .iter()
        .position(|(k, _)| *k == focus)
        .ok_or_else(|| CommandError::BadArgs("焦点不在同一画布的大纲可见范围内".into()))?;
    let new_fi = if down {
        (fi + 1).min(rows.len() - 1)
    } else {
        fi.saturating_sub(1)
    };
    let (lo, hi) = if ti <= new_fi {
        (ti, new_fi)
    } else {
        (new_fi, ti)
    };
    let sel = rows[lo..=hi].iter().map(|(k, _)| *k);
    let mut value = result(s, page, sel);
    value["focus"] = json!(id_of(s, rows[new_fi].0));
    Ok(value)
}
