//! 窗口内的主题与画布快照，不读写系统剪贴板。
//!
//! 跨文档粘贴策略（P1 #123/#351 审计要求）：
//! - 快照在拷贝时捕获全部 `xap:` 包内资源的真实字节；跨文档粘贴时字节真实迁移进目标包，
//!   资源条目按内容哈希重新落名并改写引用，绝不留下指向不存在字节的悬空 `xap:` 引用。
//! - 指向选区外的主题引用（`external`）：同文档粘贴要求目标仍存在；跨文档粘贴明确拒绝，
//!   报错中列出引用 ID。拷贝时 `xmind:#` 悬空链接直接拒绝拷贝。
use super::{Args, CommandError, Session};
use crate::TopicClipboard;
use mm_model::Op;
use mm_model::{Slot, Topic, TopicKey};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

fn snapshot(s: &Session, args: &Args) -> Result<TopicClipboard, CommandError> {
    snapshot_keys(s, super::topic_edit::targets(s, args)?, false)
}

/// 收集选区主题快照。`whole_sheet` 为 true 时拷贝整张画布：外框/概要的范围按下标记录，
/// 整树原样复制后下标关系保持不变，因此不再拒绝 `order_locked` 主题。
fn snapshot_keys(
    s: &Session,
    targets: Vec<TopicKey>,
    whole_sheet: bool,
) -> Result<TopicClipboard, CommandError> {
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
        if topic.order_locked && !whole_sheet {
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
    let mut clip = TopicClipboard {
        roots,
        nodes,
        source: s.document_token.clone(),
        external,
        resources: HashMap::new(),
        missing: Vec::new(),
    };
    for (_, t) in clip.nodes.clone() {
        capture_xap_strings(s, &t.extra, &mut clip)?;
    }
    Ok(clip)
}

/// 把 `extra` 里全部 `xap:` 引用的真实字节捕获进快照；包内缺失的条目录入缺失清单，
/// 粘贴时按清单明确报错，绝不静默丢引用。
fn capture_xap_strings(
    s: &Session,
    extra: &mm_model::Extra,
    clip: &mut TopicClipboard,
) -> Result<(), CommandError> {
    let mut paths: Vec<String> = Vec::new();
    for text in extra_strings(extra) {
        if let Some(path) = text.strip_prefix("xap:")
            && !paths.iter().any(|p| p == path)
        {
            paths.push(path.to_string());
        }
    }
    for path in paths {
        if clip.resources.contains_key(&path) || clip.missing.iter().any(|m| m == &path) {
            continue;
        }
        match s.package().entry_bytes(&path)? {
            Some(bytes) => {
                clip.resources.insert(path, bytes);
            }
            None => clip.missing.push(path),
        }
    }
    Ok(())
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

pub(crate) fn extra_strings(extra: &mm_model::Extra) -> impl Iterator<Item = &str> {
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

/// 粘贴前校验：选区外引用在同文档必须存活、跨文档明确拒绝；快照记录的缺失资源明确报错。
fn validate(s: &Session, clip: &TopicClipboard) -> Result<(), CommandError> {
    let same = Arc::ptr_eq(&s.document_token, &clip.source);
    for id in &clip.external {
        if !same || s.doc().find(id).is_none() {
            return Err(CommandError::BadArgs(format!(
                "选区外的引用 {id} 在目标文档中不可用"
            )));
        }
    }
    if let Some(first) = clip.missing.first() {
        return Err(CommandError::BadArgs(format!("缺少包内资源 {first}")));
    }
    Ok(())
}

/// 跨文档粘贴前把快照捕获的资源字节真实迁移进目标包。
/// 目标包已有同名同内容条目时直接沿用；否则按内容哈希重新落名，返回 `xap:` URI 改写表。
fn stage_clip_resources(
    s: &mut Session,
    clip: &TopicClipboard,
) -> Result<HashMap<String, String>, CommandError> {
    let mut uri_map = HashMap::new();
    for (path, bytes) in &clip.resources {
        if matches!(s.package().entry_bytes(path)?, Some(existing) if existing == *bytes) {
            continue;
        }
        let name = path.strip_prefix("resources/").unwrap_or(path);
        let (entry, _uri) = s.package.stage_resource(bytes.clone(), Some(name));
        uri_map.insert(format!("xap:{path}"), format!("xap:{entry}"));
    }
    Ok(uri_map)
}

/// 递归改写 JSON 值里的 `xap:` 资源 URI。只改写与快照精确匹配的完整字符串，
/// 普通文本里碰巧出现的片段不动。
pub(crate) fn rewrite_xap_uris(value: &mut Value, uri_map: &HashMap<String, String>) {
    match value {
        Value::String(text) => {
            if let Some(new) = uri_map.get(text.as_str()) {
                *text = new.clone();
            }
        }
        Value::Array(items) => {
            for item in items {
                rewrite_xap_uris(item, uri_map);
            }
        }
        Value::Object(map) => {
            for (_, item) in map.iter_mut() {
                rewrite_xap_uris(item, uri_map);
            }
        }
        _ => {}
    }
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
    let cross = !Arc::ptr_eq(&s.document_token, &clip.source);
    let uri_map = if cross {
        stage_clip_resources(s, &clip)?
    } else {
        HashMap::new()
    };
    let (ids, _renamed) = materialize(s, &clip, &uri_map)?;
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

/// 把快照物化为未接入文档的主题副本。返回根主题键与「旧 ID → 新 ID」重映射表
/// （含主题、外框与概要条目 ID），供画布级引用（关系线、专区、层序）整体改写。
fn materialize(
    s: &mut Session,
    clip: &TopicClipboard,
    uri_map: &HashMap<String, String>,
) -> Result<(Vec<TopicKey>, HashMap<String, String>), CommandError> {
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
        let aux_renames = crate::copy_properties(topic, &mut copy, &renamed, &mut s.ids, &s.doc);
        // 外框/概要条目 ID 也并入总重映射表：关系线端点可以指向外框。
        for (old, new) in aux_renames {
            renamed.insert(old, new);
        }
        if !uri_map.is_empty() {
            for (_, value) in copy.extra.iter_mut() {
                rewrite_xap_uris(value, uri_map);
            }
        }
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
    Ok((result, renamed))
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

/// 画布级字符串里的主题引用检查：画布内部的引用复制后重映射，选区外的记入 external
/// 沿用「同文档存活、跨文档拒绝」策略，`xmind:#` 悬空链接直接拒绝拷贝。
fn collect_sheet_external(
    s: &Session,
    sheet: &mm_model::Sheet,
    inside: &HashSet<String>,
    clip: &mut TopicClipboard,
) -> Result<(), CommandError> {
    for text in extra_strings(&sheet.extra) {
        let id = text.strip_prefix("xmind:#").unwrap_or(text);
        if inside.contains(id) {
            continue;
        }
        if s.doc().find(id).is_some() {
            clip.external.insert(id.to_owned());
        } else if text.starts_with("xmind:#") {
            return Err(CommandError::BadArgs(format!("找不到画布级链接目标 {id}")));
        }
    }
    Ok(())
}

/// 改写画布附加数据里的引用：关系线端点与自身 ID、专区 items 与自身 ID、
/// 层序数组条目，以及全部 `xap:` 资源 URI。返回改写的关系线数量。
fn rewrite_sheet_references(
    s: &mut Session,
    extra: &mut mm_model::Extra,
    renamed: &HashMap<String, String>,
    uri_map: &HashMap<String, String>,
) -> Result<(), CommandError> {
    // 1. 关系线：自身 id 换新，end1Id/end2Id 按总重映射表改写（端点可以是主题或外框）。
    if let Some(Value::Array(rels)) = extra.get_mut("relationships") {
        for rel in rels.iter_mut() {
            let Some(obj) = rel.as_object_mut() else {
                continue;
            };
            obj.insert("id".into(), Value::String(s.fresh_id()));
            for end in ["end1Id", "end2Id"] {
                if let Some(Value::String(old)) = obj.get_mut(end)
                    && let Some(new) = renamed.get(old.as_str())
                {
                    *old = new.clone();
                }
            }
        }
    }
    // 2. 专区：自身 id 换新并记录，items 里的主题 ID 重映射。
    let mut zone_renames: HashMap<String, String> = HashMap::new();
    if let Some(Value::Array(zones)) = extra.get_mut("zones") {
        for zone in zones.iter_mut() {
            let Some(obj) = zone.as_object_mut() else {
                continue;
            };
            if let Some(Value::String(old_id)) = obj.get_mut("id") {
                let new_id = s.fresh_id();
                zone_renames.insert(std::mem::replace(old_id, new_id.clone()), new_id);
            }
            if let Some(Value::Array(items)) = obj.get_mut("items") {
                for item in items.iter_mut() {
                    if let Value::String(old) = item
                        && let Some(new) = renamed.get(old.as_str())
                    {
                        *old = new.clone();
                    }
                }
            }
        }
    }
    // 3. 层序数组：根主题、专区、自由主题的 ID 全部重映射；未知条目原样保留。
    if let Some(Value::Array(order)) = extra.get_mut("arrangeableLayerOrder") {
        for item in order.iter_mut() {
            if let Value::String(old) = item {
                if let Some(new) = renamed.get(old.as_str()) {
                    *old = new.clone();
                } else if let Some(new) = zone_renames.get(old.as_str()) {
                    *old = new.clone();
                }
            }
        }
    }
    // 4. 资源 URI 整树改写（关系线/专区内部也可能引用包内资源）。
    if !uri_map.is_empty() {
        for (_, value) in extra.iter_mut() {
            rewrite_xap_uris(value, uri_map);
        }
    }
    Ok(())
}

/// 对新插入的画布重建 pinned 引用保护：扫描画布与主题字符串，凡是解析到
/// 文档内主题的引用（关系线端点、xmind:# 链接等）都给目标补上 pinned。
/// 与格式层 pin_referenced 同一约定：主题引用自己的概要、标注除外。
fn pin_references_in_sheet(s: &mut Session, sheet_index: usize) -> Result<(), CommandError> {
    let mut targets: Vec<TopicKey> = Vec::new();
    {
        let doc = s.doc();
        let Some(sheet) = doc.sheets().get(sheet_index) else {
            return Ok(());
        };
        let mut consider = |target: Option<TopicKey>, holder: Option<TopicKey>| {
            let Some(target) = target else { return };
            if Some(target) == holder {
                return;
            }
            let Some(t) = doc.topic(target) else { return };
            if t.pinned {
                return;
            }
            let own_aux = holder.is_some_and(|h| {
                t.parent() == Some(h) && matches!(t.slot(), mm_model::Slot::Aux(_))
            });
            if !own_aux && !targets.contains(&target) {
                targets.push(target);
            }
        };
        for text in extra_strings(&sheet.extra) {
            let id = text.strip_prefix("xmind:#").unwrap_or(text);
            consider(doc.find(id), None);
        }
        let keys: Vec<TopicKey> = doc.walk(sheet.root).collect();
        for key in keys {
            let Some(topic) = doc.topic(key) else {
                continue;
            };
            for text in extra_strings(&topic.extra) {
                let id = text.strip_prefix("xmind:#").unwrap_or(text);
                consider(doc.find(id), Some(key));
            }
        }
    }
    for target in targets {
        s.apply(Op::SetPinned {
            topic: target,
            pinned: true,
        })?;
    }
    Ok(())
}

/// 整张画布快照落进文档的共用管线：校验、迁移资源、物化主题、改写画布级引用、
/// 换新 ID、插入并重建 pinned 保护。`sheet.paste` 与 `sheet.duplicate` 共用。
pub(super) fn clone_sheet_snapshot(
    s: &mut Session,
    clip_sheet: &mm_model::Sheet,
    topics: &TopicClipboard,
    insert_index: usize,
    title_override: Option<String>,
) -> Result<Value, CommandError> {
    let cross = !Arc::ptr_eq(&s.document_token, &topics.source);
    for id in &topics.external {
        if cross || s.doc().find(id).is_none() {
            return Err(CommandError::BadArgs(format!(
                "选区外的引用 {id} 在目标文档中不可用"
            )));
        }
    }
    // 缺失资源只有跨文档迁移时才是硬错误：同文档引用逐字节保留，与源画布同样有效。
    if cross && let Some(first) = topics.missing.first() {
        return Err(CommandError::BadArgs(format!("缺少包内资源 {first}")));
    }
    let uri_map = if cross {
        stage_clip_resources(s, topics)?
    } else {
        HashMap::new()
    };
    let (roots, renamed) = materialize(s, topics, &uri_map)?;
    let [root] = roots.as_slice() else {
        return Err(CommandError::Internal("画布快照应只有一个中心主题".into()));
    };
    let mut sheet = clip_sheet.clone();
    sheet.root = *root;
    rewrite_sheet_references(s, &mut sheet.extra, &renamed, &uri_map)?;
    super::sheet_fields::renew_sheet_ids(s, &mut sheet);
    if let Some(title) = title_override {
        sheet.title = Some(title);
    }
    let result = json!({
        "id": sheet.id,
        "rootTopic": super::id_of(s, sheet.root),
        "sourceIndex": insert_index.saturating_sub(1),
        "sheetIndex": insert_index,
    });
    s.apply(Op::InsertSheet {
        index: insert_index,
        sheet: Box::new(sheet),
    })?;
    pin_references_in_sheet(s, insert_index)?;
    Ok(result)
}

/// 整张画布的快照采集：宽容模式收集主题树、捕获画布级 `xap:` 资源字节、
/// 登记画布级选区外引用。`sheet.copy` 与 `sheet.duplicate` 共用。
/// `check_missing` 为 true 时包内缺失资源直接拒绝（拷贝必须可粘贴）；
/// `sheet.duplicate` 传 false：同包复制引用逐字节保留，与源画布同样有效，
/// 不需要字节存在（与原行为一致）。
pub(super) fn whole_sheet_clipboard(
    s: &Session,
    sheet: &mm_model::Sheet,
    check_missing: bool,
) -> Result<TopicClipboard, CommandError> {
    let mut topics = snapshot_keys(s, vec![sheet.root], true)?;
    capture_xap_strings(s, &sheet.extra, &mut topics)?;
    let inside: HashSet<String> = topics.nodes.iter().map(|(_, t)| t.id.clone()).collect();
    collect_sheet_external(s, sheet, &inside, &mut topics)?;
    // 选区外引用在采集时就校验：画布级复制重映射不了其他画布的主题，
    // 沿用「同文档存活、跨文档拒绝」策略，目标在采集当下必须存在。
    for id in &topics.external {
        if s.doc().find(id).is_none() {
            return Err(CommandError::BadArgs(format!(
                "选区外的引用 {id} 在目标文档中不可用"
            )));
        }
    }
    if check_missing && let Some(first) = topics.missing.first() {
        return Err(CommandError::BadArgs(format!("缺少包内资源 {first}")));
    }
    Ok(topics)
}

pub(super) fn copy_sheet(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = super::sheet(s, args)?;
    let sheet = s.doc().sheets()[index].clone();
    let topics = whole_sheet_clipboard(s, &sheet, true)?;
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
    clone_sheet_snapshot(s, &clip.sheet, &clip.topics, index + 1, None)
}
