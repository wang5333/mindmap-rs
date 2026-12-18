//! 引擎解析选区，窗口显示选中项。无窗口时可将 topics 传给接受多选的命令。
use super::{Args, CommandError, EstimateMeasurer, Metrics, Session, id_of, sheet};
use mm_layout::{Placed, SheetLayout};
use mm_model::TopicKey;
use serde_json::{Value, json};

fn result(s: &Session, page: usize, keys: impl Iterator<Item = TopicKey>) -> Value {
    let topics: Vec<_> = keys.map(|k| id_of(s, k)).collect();
    json!({"sheetIndex":page,"topics":topics})
}
pub(super) fn all(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(s, args)?;
    Ok(result(
        s,
        page,
        s.doc()
            .walk(s.branch_root(page).unwrap_or(s.doc().sheets()[page].root)),
    ))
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
    Ok(result(s, page, descendant_keys(s, key).into_iter()))
}

pub(super) fn descendant_keys(s: &Session, key: TopicKey) -> Vec<TopicKey> {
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
    keys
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
    Ok(result(s, page, level_keys(s, key)?.into_iter()))
}

pub(super) fn level_keys(s: &Session, key: TopicKey) -> Result<Vec<TopicKey>, CommandError> {
    let doc = s.doc();
    let page = doc.sheet_of(key).ok_or(mm_model::ModelError::NoSuchTopic)?;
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
    Ok(keys)
}

fn auxiliary(s: &Session, args: &Args, slot: &str) -> Result<Value, CommandError> {
    let page = sheet(s, args)?;
    let root = s.branch_root(page).unwrap_or(s.doc().sheets()[page].root);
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
        let mut stack = vec![(self.branch_root(page).unwrap_or(sheet.root), 0)];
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

#[derive(Clone, Copy, Debug, PartialEq)]
enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// 方向键移动选中项。先在同一层、同一侧的主题里找那个方向上最近的，
/// 找不到再看父主题和子主题里有没有在那个方向上的。按画面位置判断，所以各种结构通用。
fn neighbour(layout: &SheetLayout, index: usize, direction: Direction) -> Option<usize> {
    let node = layout.nodes.get(index)?;
    // 对方整个在本主题的那个方向之外时，返回隔了多远。
    let beyond = |other: &Placed| {
        let gap = match direction {
            Direction::Right => other.rect.x - node.rect.right(),
            Direction::Left => node.rect.x - other.rect.right(),
            Direction::Down => other.rect.y - node.rect.bottom(),
            Direction::Up => node.rect.y - other.rect.bottom(),
        };
        (gap >= 0.0).then_some(gap)
    };
    let same_level = layout
        .nodes
        .iter()
        .enumerate()
        .filter(|(i, n)| *i != index && n.depth == node.depth && n.side == node.side)
        .filter_map(|(i, n)| beyond(n).map(|gap| (i, gap)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i);
    if same_level.is_some() {
        return same_level;
    }
    if let Some(parent) = node.parent
        && layout.nodes.get(parent).and_then(beyond).is_some()
    {
        return Some(parent);
    }
    layout
        .nodes
        .iter()
        .position(|n| n.parent == Some(index) && beyond(n).is_some())
}

pub(super) fn navigate(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    navigate_in(s, args, None)
}

pub(super) fn navigate_in(
    s: &Session,
    args: &Args,
    visible: Option<&SheetLayout>,
) -> Result<Value, CommandError> {
    let (page, target) = navigate_target(s, args, visible)?;
    let id = id_of(s, target);
    Ok(json!({"sheetIndex": page, "focus": id, "topics": [id]}))
}

fn navigate_target(
    s: &Session,
    args: &Args,
    visible: Option<&SheetLayout>,
) -> Result<(usize, TopicKey), CommandError> {
    let dir_str = super::text(args, "direction")
        .ok_or_else(|| CommandError::BadArgs("缺少 direction 参数".into()))?;
    let direction = match dir_str {
        "up" => Direction::Up,
        "down" => Direction::Down,
        "left" => Direction::Left,
        "right" => Direction::Right,
        other => return Err(CommandError::BadArgs(format!("无效方向 {other}"))),
    };

    let (page, start) = if args.contains_key("topic") {
        let (page, key) = anchor(s, args)?;
        if args.contains_key("sheet") && sheet(s, args)? != page {
            return Err(CommandError::BadArgs("主题不在指定画布".into()));
        }
        (page, Some(key))
    } else {
        (sheet(s, args)?, None)
    };
    let root = s.branch_root(page).unwrap_or(s.doc().sheets()[page].root);
    let layout = visible_layout(s, page, visible)?;
    let target = start
        .and_then(|key| layout.nodes.iter().position(|n| n.topic == key))
        .map(|i| layout.nodes[neighbour(&layout, i, direction).unwrap_or(i)].topic)
        .unwrap_or(root);
    Ok((page, target))
}

pub(super) fn extend(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    extend_in(s, args, None)
}

pub(super) fn extend_in(
    s: &Session,
    args: &Args,
    visible: Option<&SheetLayout>,
) -> Result<Value, CommandError> {
    let ids: &[Value] = match args.get("topic") {
        Some(Value::Array(v)) => v,
        Some(v) => std::slice::from_ref(v),
        None => &[],
    };
    let mut step = args.clone();
    if let Some(last) = ids.last() {
        step.insert("topic".into(), last.clone());
    }
    let (page, target) = navigate_target(s, &step, visible)?;
    let mut seen = std::collections::HashSet::new();
    let mut keys = Vec::new();
    for v in ids {
        let key = v
            .as_str()
            .and_then(|id| s.doc().find(id))
            .filter(|k| s.doc().sheet_of(*k) == Some(page))
            .ok_or_else(|| CommandError::BadArgs("选区含无效或跨页主题".into()))?;
        if key != target && seen.insert(key) {
            keys.push(key);
        }
    }
    keys.push(target);
    let mut out = result(s, page, keys.into_iter());
    out["focus"] = json!(id_of(s, target));
    Ok(out)
}

pub(super) fn visible_layout<'a>(
    s: &Session,
    page: usize,
    visible: Option<&'a SheetLayout>,
) -> Result<std::borrow::Cow<'a, SheetLayout>, CommandError> {
    if let Some(layout) = visible
        && layout
            .nodes
            .first()
            .is_some_and(|n| n.topic == s.branch_root(page).unwrap_or(s.doc().sheets()[page].root))
    {
        return Ok(std::borrow::Cow::Borrowed(layout));
    }
    mm_layout::layout_branch(
        s.doc(),
        page,
        s.branch_root(page),
        &EstimateMeasurer,
        &Metrics::default(),
    )
    .map(std::borrow::Cow::Owned)
    .ok_or_else(|| CommandError::Internal("排版失败".into()))
}

pub(super) fn box_select(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    box_select_in(s, args, None)
}

pub(super) fn box_select_in(
    s: &Session,
    args: &Args,
    visible: Option<&SheetLayout>,
) -> Result<Value, CommandError> {
    fn num(args: &Args, key: &str) -> Result<f32, CommandError> {
        args.get(key)
            .and_then(|v| v.as_f64())
            .map(|v| v as f32)
            .filter(|v| v.is_finite())
            .ok_or_else(|| CommandError::BadArgs(format!("{key} 需要有限数值")))
    }

    let x1 = num(args, "x1")?;
    let y1 = num(args, "y1")?;
    let x2 = num(args, "x2")?;
    let y2 = num(args, "y2")?;

    let left = x1.min(x2);
    let right = x1.max(x2);
    let top = y1.min(y2);
    let bottom = y1.max(y2);

    if right <= left || bottom <= top {
        return Err(CommandError::BadArgs("选框宽高必须大于零".into()));
    }

    let page = sheet(s, args)?;
    let layout = visible_layout(s, page, visible)?;
    let selected = layout
        .nodes
        .iter()
        .filter(|node| {
            let r = node.rect;
            r.x < right && r.right() > left && r.y < bottom && r.bottom() > top
        })
        .map(|node| node.topic);
    Ok(result(s, page, selected))
}

pub(super) fn images(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(s, args)?;
    let keys = s
        .doc()
        .walk(s.branch_root(page).unwrap_or(s.doc().sheets()[page].root))
        .filter(|k| {
            s.doc().topic(*k).is_some_and(|t| {
                t.extra
                    .get("image")
                    .and_then(|v| v.get("src"))
                    .and_then(|v| v.as_str())
                    .is_some_and(|src| {
                        !src.trim().is_empty()
                            && t.extra
                                .get("image")
                                .and_then(|v| v.get("isMathJaxImage"))
                                .and_then(|v| v.as_bool())
                                != Some(true)
                    })
            })
        });
    Ok(result(s, page, keys))
}

pub(super) fn relationships(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let page = sheet(s, args)?;
    let raw = s.doc().sheets()[page].extra.get("relationships");
    let ids: Vec<String> = match raw {
        None => Vec::new(),
        Some(v) => {
            let arr = v
                .as_array()
                .ok_or_else(|| CommandError::BadArgs("relationships 不是数组".into()))?;
            let mut seen = std::collections::HashSet::new();
            arr.iter()
                .map(|item| {
                    let id = item["id"]
                        .as_str()
                        .ok_or_else(|| CommandError::BadArgs("联系缺少有效 ID".into()))?;
                    if id.is_empty() {
                        return Err(CommandError::BadArgs("关系 id 为空".into()));
                    }
                    if !seen.insert(id) {
                        return Err(CommandError::BadArgs(format!("重复 id: {}", id)));
                    }
                    Ok(id.to_string())
                })
                .collect::<Result<Vec<_>, _>>()?
        }
    };
    Ok(json!({"sheetIndex": page, "relationships": ids}))
}
