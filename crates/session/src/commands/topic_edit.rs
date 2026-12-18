//! 主题的结构编辑：插入上级、复制、删除单个、调整顺序和层级、折叠、宽度和位置。

use super::fields::{Owner, set_field};
use super::{Args, flag, id_of, index, required_topic, sheet, text, topic};
use crate::{CommandError, Session};
use mm_model::{Op, Slot, Topic, TopicKey};
use serde_json::{Value, json};
use std::collections::HashSet;

/// 普通子主题在父主题里的位置。中心主题和自由主题、概要、标注这类子项没有。
fn place(session: &Session, key: TopicKey, what: &str) -> Result<(TopicKey, usize), CommandError> {
    let node = session
        .doc()
        .topic(key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    let Some(parent) = node.parent() else {
        return Err(CommandError::BadArgs(format!("中心主题不能{what}")));
    };
    if node.slot() != &Slot::Attached {
        return Err(CommandError::BadArgs(format!(
            "自由主题、概要、标注不能{what}"
        )));
    }
    let at = super::position(session, parent, key)
        .ok_or_else(|| CommandError::Internal("主题不在父主题的子项里".into()))?;
    Ok((parent, at))
}

fn children_len(session: &Session, key: TopicKey) -> usize {
    session.doc().topic(key).map_or(0, |t| t.children().len())
}

fn unfold(session: &mut Session, key: TopicKey) -> Result<(), CommandError> {
    if session.doc().topic(key).is_some_and(|t| t.folded) {
        session.apply(Op::SetFolded {
            topic: key,
            folded: false,
        })?;
    }
    Ok(())
}

/// 插入上级主题：新主题占住原位置，原主题成为它唯一的子主题。
pub(super) fn add_parent(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let (parent, at) = place(session, key, "插入上级主题")?;
    let (new, id) = session.new_topic(text(args, "title").unwrap_or_default().to_string())?;
    session.apply(Op::Attach {
        topic: new,
        parent,
        index: at,
    })?;
    session.apply(Op::Move {
        topic: key,
        parent: new,
        index: 0,
    })?;
    Ok(json!({ "id": id }))
}

/// 树型表格和网格不能插入标注（docs/format/05 §10、§11）。
/// 沿普通分支向上找最近的显式结构，独立的附属主题不继承宿主结构。
fn check_callout_structure(session: &Session, mut key: TopicKey) -> Result<(), CommandError> {
    while let Some(node) = session.doc().topic(key) {
        if let Some(structure) = &node.structure {
            if matches!(
                structure
                    .strip_prefix("org.xmind.ui.")
                    .and_then(|s| s.split('.').next()),
                Some("grid" | "treetable")
            ) {
                return Err(CommandError::BadArgs("网格和树型表格不支持标注".into()));
            }
            break;
        }
        let Some(parent) = node.parent().filter(|_| node.slot() == &Slot::Attached) else {
            break;
        };
        key = parent;
    }
    Ok(())
}

/// 接受单个主题或同一画布内的多选，保持输入顺序。
pub(super) fn targets(session: &Session, args: &Args) -> Result<Vec<TopicKey>, CommandError> {
    let input = args
        .get("topic")
        .ok_or_else(|| CommandError::BadArgs("缺少主题".into()))?;
    let targets = match input {
        Value::Array(ids) => ids.as_slice(),
        id => std::slice::from_ref(id),
    };
    let doc = session.doc();
    let mut seen = HashSet::new();
    let mut sheet = None;
    let mut keys = Vec::new();
    for target in targets {
        let id = target
            .as_str()
            .ok_or_else(|| CommandError::BadArgs("需要主题 ID".into()))?;
        let key = doc
            .find(id)
            .ok_or_else(|| CommandError::BadArgs(format!("找不到主题 {id}")))?;
        if !seen.insert(key) {
            return Err(CommandError::BadArgs(format!("重复选择了主题 {id}")));
        }
        let current = doc.sheet_of(key).ok_or(mm_model::ModelError::NoSuchSheet)?;
        if sheet
            .replace(current)
            .is_some_and(|previous| previous != current)
        {
            return Err(CommandError::BadArgs("多选主题必须在同一张画布上".into()));
        }
        keys.push(key);
    }
    Ok(keys)
}

/// 标注是独立的附属主题。先检查整组选区，再分配 ID，避免失败时留下无用的主题。
pub(super) fn add_callout(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let doc = session.doc();
    let mut parents = Vec::new();
    for key in targets(session, args)? {
        let node = doc.topic(key).ok_or(mm_model::ModelError::NoSuchTopic)?;
        // docs/inventory/01 插入菜单：标注自身不能再插入标注。
        if matches!(node.slot(), Slot::Aux(kind) if !matches!(kind.as_str(), "detached" | "summary"))
        {
            return Err(CommandError::BadArgs(format!(
                "主题 {} 的类别不支持插入标注",
                node.id
            )));
        }
        check_callout_structure(session, key)?;
        parents.push((key, doc.callout_insert_index(key)?));
    }

    let mut ids = Vec::with_capacity(parents.len());
    for (parent, group) in parents {
        // docs/observed/01 §1.2、03 §4。样本只存 id 和标题，默认标题标志来自实测记录。
        let mut callout = Topic::new("", Some("标注".into()));
        callout
            .extra
            .insert("titleUnedited".into(), Value::Bool(true));
        let topic = session.new_detached(callout)?;
        session.apply(Op::AttachCallout {
            topic,
            parent,
            group,
        })?;
        ids.push(id_of(session, topic));
    }
    Ok(json!({ "ids": ids, "warning": "标注已写入文档，当前画布暂不显示标注" }))
}

/// 改过的标注不再是默认标题。去掉标志的写法未经原版确认，未知取值原样保留。
pub(super) fn clear_callout_placeholder(
    session: &mut Session,
    key: TopicKey,
) -> Result<(), CommandError> {
    if session.doc().topic(key).is_some_and(|node| {
        matches!(node.slot(), Slot::Aux(kind) if kind == "callout")
            && node.extra.get("titleUnedited") == Some(&Value::Bool(true))
    }) {
        set_field(session, Owner::Topic(key), "titleUnedited", None)?;
    }
    Ok(())
}

/// 原地复制主题（连同子树），副本紧跟在原主题之后。
pub(super) fn duplicate(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let (parent, at) = place(session, key, "复制")?;
    let copy = session.copy_subtree(key)?;
    session.apply(Op::Attach {
        topic: copy,
        parent,
        index: at + 1,
    })?;
    Ok(json!({ "id": id_of(session, copy) }))
}

/// 删除单个主题：它的子主题按原顺序上提到它的位置。主题自己的标注随它一起删除。
pub(super) fn delete_single(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let (parent, at) = place(session, key, "删除")?;
    let children: Vec<TopicKey> = session
        .doc()
        .topic(key)
        .map(|t| t.children().to_vec())
        .unwrap_or_default();
    for (offset, &child) in children.iter().enumerate() {
        session.apply(Op::Move {
            topic: child,
            parent,
            index: at + 1 + offset,
        })?;
    }
    session.apply(Op::Detach { topic: key })?;
    Ok(json!({ "liftedChildren": children.len() }))
}

/// 清空文本：标题变为空，富文本标题一并去掉。
pub(super) fn clear_text(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    if session.doc().topic(key).and_then(|t| t.title.as_deref()) != Some("") {
        session.apply(Op::SetTitle {
            topic: key,
            title: Some(String::new()),
        })?;
    }
    clear_callout_placeholder(session, key)?;
    set_field(session, Owner::Topic(key), "attributedTitle", None)?;
    Ok(Value::Null)
}

/// 在同级之间移动到 `target`（取走之后的位置）。已经在那里时不产生修改。
fn reorder(
    session: &mut Session,
    args: &Args,
    target: impl Fn(usize, usize) -> usize,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let (parent, at) = place(session, key, "调整顺序")?;
    let last = children_len(session, parent).saturating_sub(1);
    let to = target(at, last).min(last);
    if to != at {
        session.apply(Op::Move {
            topic: key,
            parent,
            index: to,
        })?;
    }
    Ok(json!({ "index": to, "moved": to != at }))
}

/// 和前一个同级主题交换。已经是第一个时不动（未经原版确认：原版是否循环到末尾）。
pub(super) fn move_up(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    reorder(session, args, |at, _| at.saturating_sub(1))
}

pub(super) fn move_down(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    reorder(session, args, |at, _| at + 1)
}

pub(super) fn move_left(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    move_horizontal(session, args, mm_layout::Side::Left)
}

pub(super) fn move_right(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    move_horizontal(session, args, mm_layout::Side::Right)
}

fn move_horizontal(
    session: &mut Session,
    args: &Args,
    direction: mm_layout::Side,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let (parent, _) = place(session, key, "横向移动")?;

    let page = session
        .doc()
        .sheet_of(key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    let layout = super::selection::visible_layout(session, page, None)?;

    if layout.unsupported_structure.is_some() {
        return Err(CommandError::BadArgs(
            "画布含有未支持的结构，无法判断排列方向".into(),
        ));
    }

    let parent_order = layout
        .nodes
        .iter()
        .find(|n| n.topic == key)
        .and_then(|n| n.parent)
        .and_then(|i| layout.nodes.get(i))
        .filter(|n| n.topic == parent)
        .ok_or_else(|| CommandError::BadArgs("只能移动可见的普通子主题".into()))?
        .horizontal_order
        .ok_or_else(|| CommandError::BadArgs("同级主题未沿横轴排列".into()))?;

    let increasing = parent_order == direction;

    reorder(session, args, |current, _| {
        if increasing {
            current + 1
        } else {
            current.saturating_sub(1)
        }
    })
}

pub(super) fn move_to_first(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    reorder(session, args, |_, _| 0)
}

pub(super) fn move_to_last(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    reorder(session, args, |_, last| last)
}

/// 画布的层序数组：根主题、区域和自由主题的 id（docs/format/02 §1）。
/// 数组里缺的对象按 根 → 区域 → 自由主题 的顺序补到末尾。
///
/// 这里约定数组末尾是最上层。原版实测暂缺（docs/observed/README 把这一组标为暂缓），
/// 数组哪一端算最上层未经原版确认。
fn layer_order(session: &Session, page: usize) -> Vec<String> {
    let doc = session.doc();
    let Some(sheet) = doc.sheets().get(page) else {
        return Vec::new();
    };
    let mut order: Vec<String> = sheet
        .extra
        .get("arrangeableLayerOrder")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let mut known = Vec::new();
    if let Some(root) = doc.topic(sheet.root) {
        known.push(root.id.clone());
        for group in root.aux() {
            if group.kind == "detached" {
                known.extend(
                    group
                        .items
                        .iter()
                        .filter_map(|&key| doc.topic(key).map(|t| t.id.clone())),
                );
            }
        }
    }
    if let Some(zones) = sheet.extra.get("zones").and_then(Value::as_array) {
        known.extend(
            zones
                .iter()
                .filter_map(|zone| zone.get("id").and_then(Value::as_str).map(str::to_string)),
        );
    }
    for id in known {
        if !order.contains(&id) {
            order.push(id);
        }
    }
    order
}

#[derive(Clone, Copy)]
enum Arrange {
    Front,
    Back,
    Forward,
    Backward,
}

pub(super) fn arrange_front(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    arrange(session, args, Arrange::Front)
}

pub(super) fn arrange_back(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    arrange(session, args, Arrange::Back)
}

pub(super) fn arrange_forward(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    arrange(session, args, Arrange::Forward)
}

pub(super) fn arrange_backward(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    arrange(session, args, Arrange::Backward)
}

fn arrange(session: &mut Session, args: &Args, mode: Arrange) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let node = session
        .doc()
        .topic(key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    if !matches!(node.slot(), Slot::Aux(kind) if kind == "detached") {
        return Err(CommandError::BadArgs(
            "只能调整自由主题的层级；普通主题请用 topic.moveToFirst / topic.moveToLast".into(),
        ));
    }
    let id = node.id.clone();
    let page = session
        .doc()
        .sheet_of(key)
        .ok_or(mm_model::ModelError::NoSuchSheet)?;
    let mut order = layer_order(session, page);
    let at = order
        .iter()
        .position(|item| *item == id)
        .ok_or_else(|| CommandError::Internal("自由主题不在层序里".into()))?;
    let last = order.len().saturating_sub(1);
    let to = match mode {
        Arrange::Front => last,
        Arrange::Back => 0,
        Arrange::Forward => (at + 1).min(last),
        Arrange::Backward => at.saturating_sub(1),
    };
    if to != at {
        let moved = order.remove(at);
        order.insert(to, moved);
        session.apply(Op::SetSheetField {
            sheet: page,
            key: "arrangeableLayerOrder".into(),
            value: Some(Value::Array(order.into_iter().map(Value::String).collect())),
            position: None,
        })?;
    }
    Ok(json!({ "index": to, "moved": to != at }))
}

/// 从主题新建画布：把主题和它的子树复制成新画布的中心主题，插在原画布之后。
/// 原版没有可靠实测（docs/observed/README 把这一组列在暂缓），按复制子树的约定实现。
pub(super) fn new_sheet_from_topic(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let page = session
        .doc()
        .sheet_of(key)
        .ok_or(mm_model::ModelError::NoSuchSheet)?;
    let title = match text(args, "title") {
        Some(title) => title.to_string(),
        None => session
            .doc()
            .topic(key)
            .map(|t| t.title_str().to_string())
            .unwrap_or_default(),
    };
    let copy = session.copy_subtree(key)?;
    let id = session.fresh_id();
    let sheet = mm_model::Sheet {
        id: id.clone(),
        title: Some(title),
        root: copy,
        extra: mm_format_xmind::sheet_extra(),
    };
    let index = page + 1;
    session.apply(Op::InsertSheet {
        index,
        sheet: Box::new(sheet),
    })?;
    Ok(json!({ "id": id, "sheetIndex": index, "rootTopic": id_of(session, copy) }))
}

/// 插入概要：在 `topic`（父主题）的普通子主题上新建一个概要主题并加一条 summaries 项。
/// 新概要主题默认标题「概要」并带 `titleUnedited: true`（docs/observed/01 §1.2）。
/// 范围默认覆盖全部子主题；`summaries` 项的 `range` 写法按文件样本（docs/format/02 §6）。
pub(super) fn add_summary(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let parent = required_topic(session, args, "topic")?;
    let len = session
        .doc()
        .topic(parent)
        .map_or(0, |t| t.children().len());
    if len == 0 {
        return Err(CommandError::BadArgs(
            "所选主题没有子主题，不能插入概要".into(),
        ));
    }
    let start = index(args, "start").unwrap_or(0);
    let end = index(args, "end").unwrap_or(len - 1);
    if start > end || end >= len {
        return Err(CommandError::BadArgs(format!(
            "概要范围要满足 start <= end 且 end < {len}"
        )));
    }
    let (title, default_title) = match text(args, "title") {
        Some(title) => (title.to_string(), false),
        None => ("概要".to_string(), true),
    };
    let mut node = Topic::new("", Some(title));
    if default_title {
        node.extra.insert("titleUnedited".into(), Value::Bool(true));
    }
    let summary = session.new_detached(node)?;
    let entry_id = session.fresh_id();
    session.apply(Op::AttachSummary {
        topic: summary,
        parent,
        entry_id: entry_id.clone(),
        start,
        end,
    })?;
    Ok(json!({
        "id": id_of(session, summary),
        "summaryId": entry_id,
        "rangeStart": start,
        "rangeEnd": end,
    }))
}

/// 主题标题的富文本：`attributedTitle` 是分段数组，每段 `{text, fo:* 样式}`（docs/format/02 §2）。
/// `runs` 里的文字连起来就是标题；空数组清除富文本；单段纯文本等于标题时按约定省略字段。
pub(super) fn rich_text(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let items = args
        .get("runs")
        .and_then(Value::as_array)
        .ok_or_else(|| CommandError::BadArgs("runs 必须是数组".into()))?;
    let mut text = String::new();
    let mut runs = Vec::with_capacity(items.len());
    for item in items {
        let Some(object) = item.as_object() else {
            return Err(CommandError::BadArgs("runs 的每项必须是对象".into()));
        };
        let Some(Value::String(part)) = object.get("text") else {
            return Err(CommandError::BadArgs("runs 的每项都要有字符串 text".into()));
        };
        for (name, value) in object {
            if name == "text" {
                continue;
            }
            if !name.starts_with("fo:") {
                return Err(CommandError::BadArgs(format!(
                    "富文本样式键只支持 fo: 开头：{name}"
                )));
            }
            if !value.is_string() {
                return Err(CommandError::BadArgs(format!(
                    "fo: 样式值必须是字符串：{name}"
                )));
            }
        }
        text.push_str(part);
        runs.push(Value::Object(object.clone()));
    }
    let plain = runs.len() == 1 && runs[0].as_object().is_some_and(|object| object.len() == 1);
    let value = if runs.is_empty() || plain {
        None
    } else {
        Some(Value::Array(runs))
    };
    let current = session
        .doc()
        .topic(key)
        .map(|topic| topic.title_str().to_string())
        .unwrap_or_default();
    let mut changed = false;
    if !items.is_empty() && text != current {
        session.apply(Op::SetTitle {
            topic: key,
            title: Some(text.clone()),
        })?;
        changed = true;
    }
    if set_field(session, Owner::Topic(key), "attributedTitle", value)? {
        changed = true;
    }
    if changed {
        clear_callout_placeholder(session, key)?;
    }
    Ok(json!({ "changed": changed, "title": text }))
}

/// 缩进：成为前一个同级主题的最后一个子主题；那个主题折叠着就展开它。
/// 按常见大纲软件的做法实现，未经原版确认。
pub(super) fn indent(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let (parent, at) = place(session, key, "缩进")?;
    let Some(previous) = at.checked_sub(1).and_then(|i| {
        session
            .doc()
            .topic(parent)
            .and_then(|t| t.children().get(i).copied())
    }) else {
        return Err(CommandError::BadArgs(
            "第一个同级主题前面没有主题，不能缩进".into(),
        ));
    };
    let len = children_len(session, previous);
    session.apply(Op::Move {
        topic: key,
        parent: previous,
        index: len,
    })?;
    unfold(session, previous)?;
    Ok(json!({ "parent": id_of(session, previous) }))
}

/// 减少缩进：成为原父主题之后的同级主题。后面的同级主题仍留在原父主题下。
/// 按常见大纲软件的做法实现，未经原版确认。
pub(super) fn outdent(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let (parent, _) = place(session, key, "减少缩进")?;
    let (grand, at) = place(session, parent, "再有上一级").map_err(|_| {
        CommandError::BadArgs("中心主题和自由主题的直接子主题不能再减少缩进".into())
    })?;
    session.apply(Op::Move {
        topic: key,
        parent: grand,
        index: at + 1,
    })?;
    Ok(json!({ "parent": id_of(session, grand) }))
}

/// 起点：指定的主题，否则指定画布（默认第一张）的中心主题。
fn start(session: &Session, args: &Args) -> Result<TopicKey, CommandError> {
    match topic(session, args, "topic")? {
        Some(key) => Ok(key),
        None => {
            let index = sheet(session, args)?;
            session
                .doc()
                .sheets()
                .get(index)
                .map(|s| s.root)
                .ok_or_else(|| CommandError::BadArgs("找不到这张画布".into()))
        }
    }
}

fn has_children(session: &Session, key: TopicKey) -> bool {
    children_len(session, key) > 0
}

fn set_folded(session: &mut Session, key: TopicKey, folded: bool) -> Result<bool, CommandError> {
    let current = session.doc().topic(key).is_some_and(|t| t.folded);
    if current != folded {
        session.apply(Op::SetFolded { topic: key, folded })?;
    }
    Ok(current != folded)
}

/// 折叠或展开所有次级分支：起点下面所有带子主题的主题一起折叠；展开时连起点一起展开。
/// 不填 folded 时，只要还有展开着的次级分支就折叠，否则展开。
pub(super) fn toggle_fold_all(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let from = start(session, args)?;
    let branches: Vec<TopicKey> = session
        .doc()
        .walk(from)
        .skip(1)
        .filter(|&k| has_children(session, k))
        .collect();
    let folded = flag(args, "folded").unwrap_or_else(|| {
        branches
            .iter()
            .any(|&k| session.doc().topic(k).is_some_and(|t| !t.folded))
    });
    let mut changed = 0;
    if !folded {
        changed += usize::from(set_folded(session, from, false)?);
    }
    for key in branches {
        changed += usize::from(set_folded(session, key, folded)?);
    }
    Ok(json!({ "folded": folded, "changed": changed }))
}

/// 折叠或展开到第 N 级：中心主题为第 0 级，第 N 级以内的分支展开，第 N 级的分支折叠，
/// 更深的保持原样。以画布为范围，未经原版确认。
pub(super) fn fold_to_level(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let level = index(args, "level").unwrap_or(0);
    if !(1..=9).contains(&level) {
        return Err(CommandError::BadArgs("level 取 1 到 9".into()));
    }
    let root = start(session, args)?;
    let mut stack = vec![(root, 0usize)];
    let mut plan = Vec::new();
    while let Some((key, depth)) = stack.pop() {
        let Some(node) = session.doc().topic(key) else {
            continue;
        };
        if !node.children().is_empty() {
            plan.push((key, depth >= level));
        }
        if depth < level {
            for group in node.aux() {
                stack.extend(group.items.iter().map(|&k| (k, depth + 1)));
            }
            stack.extend(node.children().iter().map(|&k| (k, depth + 1)));
        }
    }
    let mut changed = 0;
    for (key, folded) in plan {
        changed += usize::from(set_folded(session, key, folded)?);
    }
    Ok(json!({ "level": level, "changed": changed }))
}

/// 自定义宽度：填 width 设为固定文本宽度，不填则回到适应文本（删除 customWidth）。
pub(super) fn width(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let value = match index(args, "width") {
        Some(0) => return Err(CommandError::BadArgs("宽度必须大于 0".into())),
        Some(w) => Some(json!(w)),
        None => None,
    };
    set_field(session, Owner::Topic(key), "customWidth", value)?;
    Ok(Value::Null)
}

/// 重设位置：去掉手动拖动留下的 position。自由主题必须有位置（docs/format/05 §1），拒绝。
pub(super) fn reset_position(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    if session
        .doc()
        .topic(key)
        .is_some_and(|t| matches!(t.slot(), Slot::Aux(kind) if kind == "detached"))
    {
        return Err(CommandError::BadArgs("自由主题必须有位置，不能重设".into()));
    }
    let changed = set_field(session, Owner::Topic(key), "position", None)?;
    Ok(json!({ "changed": changed }))
}

pub(super) fn add_floating(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(session, args)?;
    let parent = session.doc().sheets()[page].root;

    let root = session
        .doc()
        .topic(parent)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    if root.order_locked {
        return Err(mm_model::ModelError::OrderLocked(root.id.clone()).into());
    }
    let aux = root.aux();

    let (group, index) = match aux.iter().position(|g| g.kind == "detached") {
        Some(gi) => (gi, aux[gi].items.len()),
        None => (aux.len(), 0),
    };

    for key in ["x", "y"] {
        if !args
            .get(key)
            .and_then(Value::as_f64)
            .is_some_and(|n| n.abs() <= 1e7)
        {
            return Err(CommandError::BadArgs(format!(
                "{key} 需要绝对值不超过一千万的坐标"
            )));
        }
    }
    // corpus/real 的三个样本均将锚点写入 position，保留原数字精度。
    let title = text(args, "title").unwrap_or("自由主题").to_owned();
    let mut node = Topic::new("", Some(title));
    node.extra
        .insert("position".into(), json!({"x":args["x"],"y":args["y"]}));
    let topic = session.new_detached(node)?;
    session.apply(Op::AttachFloating {
        topic,
        parent,
        group,
        index,
    })?;

    Ok(json!({ "id": id_of(session, topic) }))
}

pub(super) fn move_floating(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let page = session
        .doc()
        .sheet_of(key)
        .ok_or_else(|| CommandError::BadArgs("找不到画布".into()))?;
    let root = session.doc().sheets()[page].root;
    let topic = session
        .doc()
        .topic(key)
        .ok_or_else(|| CommandError::BadArgs("找不到主题".into()))?;
    if topic.parent() != Some(root) || !matches!(topic.slot(), Slot::Aux(k) if k == "detached") {
        return Err(CommandError::BadArgs("只能移动画布直属的自由主题".into()));
    }
    let mut pos = topic
        .extra
        .get("position")
        .cloned()
        .ok_or_else(|| CommandError::BadArgs("自由主题缺少坐标".into()))?;
    for (axis, delta) in [("x", "dx"), ("y", "dy")] {
        let d = args
            .get(delta)
            .and_then(Value::as_f64)
            .ok_or_else(|| CommandError::BadArgs(format!("{delta} 需要数值")))?;
        let old = pos[axis]
            .as_f64()
            .ok_or_else(|| CommandError::BadArgs(format!("{axis} 坐标无效")))?;
        let new = old + d;
        if old.abs() > 1e7 || new.abs() > 1e7 {
            return Err(CommandError::BadArgs(format!("{axis} 坐标超出范围")));
        }
        if d != 0.0 {
            pos[axis] = json!(new);
        }
    }
    let changed = set_field(session, Owner::Topic(key), "position", Some(pos.clone()))?;
    Ok(json!({ "changed": changed,"position":pos }))
}
