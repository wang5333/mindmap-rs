use crate::Diagnostic;
use mm_model::{Document, Sheet, Slot, Topic, TopicKey};
use serde_json::{Map, Value};
use std::collections::{HashSet, VecDeque};

pub(crate) struct Built {
    pub doc: Document,
    /// 非空时文档只读。
    pub blockers: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Default)]
struct Stats {
    aux_topics: usize,
    order_locked: usize,
    opaque_children: usize,
    empty_groups: usize,
}

type Pending = (Map<String, Value>, TopicKey, Slot);

/// 把解析好的 `content.json` 转成文档。看不懂整体布局时返回原因。
pub(crate) fn build(root: Value) -> Result<Built, String> {
    let Value::Array(sheets) = root else {
        return Err("content.json 的最外层不是画布列表".into());
    };
    if sheets.is_empty() {
        return Err("文件里没有画布".into());
    }

    let mut doc = Document::new();
    let mut stats = Stats::default();
    let mut bad_topic_ids = 0usize;
    let mut sheet_ids = HashSet::new();
    let mut bad_sheet_ids = 0usize;

    for (i, sheet) in sheets.into_iter().enumerate() {
        let Value::Object(mut map) = sheet else {
            return Err(format!("第 {} 张画布不是对象", i + 1));
        };
        let Some(root_map) = take_object(&mut map, "rootTopic") else {
            return Err(format!("第 {} 张画布没有中心主题", i + 1));
        };
        let id = take_string(&mut map, "id").unwrap_or_default();
        let title = take_string(&mut map, "title");
        if id.is_empty() || !sheet_ids.insert(id.clone()) {
            bad_sheet_ids += 1;
        }
        let root = build_tree(&mut doc, root_map, &mut stats)?;
        let problems = doc
            .push_sheet(Sheet {
                id,
                title,
                root,
                extra: map,
            })
            .map_err(|e| e.to_string())?;
        bad_topic_ids += problems.len();
    }

    let pinned = pin_referenced(&mut doc)?;

    let mut blockers = Vec::new();
    if bad_topic_ids > 0 {
        blockers.push(format!("{bad_topic_ids} 个主题的 ID 重复或缺失"));
    }
    if bad_sheet_ids > 0 {
        blockers.push(format!("{bad_sheet_ids} 张画布的 ID 重复或缺失"));
    }

    let mut diagnostics = Vec::new();
    let mut note = |code: &'static str, count: usize, text: &str| {
        if count > 0 {
            diagnostics.push(Diagnostic {
                code,
                message: format!("{count} {text}"),
            });
        }
    };
    note(
        "pinned",
        pinned,
        "个主题被关系线、链接等数据引用，暂不能删除",
    );
    note(
        "order-locked",
        stats.order_locked,
        "个主题带有概要或外框，它们的子主题暂不能增删和调整顺序",
    );
    note(
        "aux-topics",
        stats.aux_topics,
        "个附属主题。画布可显示根下有有效坐标的自由分支，概要和标注暂不显示",
    );
    note(
        "opaque-children",
        stats.opaque_children,
        "个主题的子项结构无法识别，已原样保留",
    );
    note(
        "empty-groups",
        stats.empty_groups,
        "个空的子主题列表在重新保存时会被省略",
    );

    Ok(Built {
        doc,
        blockers,
        diagnostics,
    })
}

/// 逐层建树。用队列而不是递归，深树不会耗尽调用栈。
fn build_tree(
    doc: &mut Document,
    root_map: Map<String, Value>,
    stats: &mut Stats,
) -> Result<TopicKey, String> {
    let mut queue: VecDeque<Pending> = VecDeque::new();
    let root = alloc_topic(doc, root_map, &Slot::Attached, &mut queue, stats)?;
    while let Some((map, parent, slot)) = queue.pop_front() {
        let key = alloc_topic(doc, map, &slot, &mut queue, stats)?;
        doc.link(parent, slot, key).map_err(|e| e.to_string())?;
    }
    Ok(root)
}

fn alloc_topic(
    doc: &mut Document,
    mut map: Map<String, Value>,
    slot: &Slot,
    queue: &mut VecDeque<Pending>,
    stats: &mut Stats,
) -> Result<TopicKey, String> {
    let mut topic = Topic::new(
        take_string(&mut map, "id").unwrap_or_default(),
        take_string(&mut map, "title"),
    );
    topic.structure = take_string(&mut map, "structureClass");
    topic.folded = matches!(map.get("branch"), Some(Value::String(s)) if s == "folded");
    if topic.folded {
        map.shift_remove("branch");
    }
    // 概要和外框用「第几个到第几个子主题」表示范围，子主题一动范围就错位。
    topic.order_locked = ["summaries", "boundaries"]
        .iter()
        .any(|key| matches!(map.get(*key), Some(Value::Array(items)) if !items.is_empty()));

    let mut groups = Vec::new();
    match map.get("children") {
        None => {}
        Some(Value::Object(kinds)) if kinds.values().all(is_topic_list) => {
            if let Some(Value::Object(kinds)) = map.shift_remove("children") {
                groups.extend(kinds);
            }
        }
        Some(_) => {
            topic.order_locked = true;
            stats.opaque_children += 1;
        }
    }
    if topic.order_locked {
        stats.order_locked += 1;
    }
    if matches!(slot, Slot::Aux(_)) {
        stats.aux_topics += 1;
    }

    topic.extra = map;
    let key = doc.alloc(topic).map_err(|e| e.to_string())?;
    for (kind, list) in groups {
        let Value::Array(items) = list else { continue };
        if items.is_empty() {
            stats.empty_groups += 1;
        }
        let child_slot = match kind.as_str() {
            "attached" => Slot::Attached,
            _ => Slot::Aux(kind),
        };
        for item in items {
            if let Value::Object(child) = item {
                queue.push_back((child, key, child_slot.clone()));
            }
        }
    }
    Ok(key)
}

/// 找出所有被附加数据引用的主题并标记。
///
/// 做法是扫描附加数据里的全部字符串：只要某个字符串正好是一个主题的 ID
/// （或 `xmind:#ID` 形式的链接），就认为那个主题被引用了。这样不需要认识
/// 关系线、链接等每一种字段，将来出现新的引用方式也不会漏掉。
fn pin_referenced(doc: &mut Document) -> Result<usize, String> {
    let mut targets: HashSet<TopicKey> = HashSet::new();
    for sheet in doc.sheets() {
        for text in strings_in(&sheet.extra) {
            if let Some(target) = referenced(doc, text) {
                targets.insert(target);
            }
        }
        for holder in doc.walk(sheet.root) {
            let Some(topic) = doc.topic(holder) else {
                continue;
            };
            for text in strings_in(&topic.extra) {
                let Some(target) = referenced(doc, text) else {
                    continue;
                };
                // 主题引用自己的概要、标注时不算：这些子项不能单独删除，
                // 删除它们的祖先时引用方也一起删除了。
                let own_aux = doc.topic(target).is_some_and(|t| {
                    t.parent() == Some(holder) && matches!(t.slot(), Slot::Aux(_))
                });
                if target != holder && !own_aux {
                    targets.insert(target);
                }
            }
        }
    }
    for &key in &targets {
        doc.mark_pinned(key).map_err(|e| e.to_string())?;
    }
    Ok(targets.len())
}

fn referenced(doc: &Document, text: &str) -> Option<TopicKey> {
    doc.find(text.strip_prefix("xmind:#").unwrap_or(text))
}

fn strings_in(extra: &Map<String, Value>) -> Vec<&str> {
    let mut found = Vec::new();
    let mut stack: Vec<&Value> = extra.values().collect();
    while let Some(value) = stack.pop() {
        match value {
            Value::String(s) => found.push(s.as_str()),
            Value::Array(items) => stack.extend(items),
            Value::Object(map) => stack.extend(map.values()),
            _ => {}
        }
    }
    found
}

fn is_topic_list(value: &Value) -> bool {
    matches!(value, Value::Array(items) if items.iter().all(Value::is_object))
}

/// 只在值确实是字符串时取出。类型不对的值留在原处，照原样写回。
fn take_string(map: &mut Map<String, Value>, key: &str) -> Option<String> {
    if !map.get(key).is_some_and(Value::is_string) {
        return None;
    }
    match map.shift_remove(key) {
        Some(Value::String(s)) => Some(s),
        _ => None,
    }
}

fn take_object(map: &mut Map<String, Value>, key: &str) -> Option<Map<String, Value>> {
    if !map.get(key).is_some_and(Value::is_object) {
        return None;
    }
    match map.shift_remove(key) {
        Some(Value::Object(object)) => Some(object),
        _ => None,
    }
}
