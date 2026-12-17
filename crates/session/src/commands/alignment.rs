//! 自由主题以中心为锚点，按主题自身的布局矩形对齐，保留坐标精度和扩展字段。
use super::{
    Args, CommandError, Session,
    fields::{Owner, set_field},
    topic_edit,
};
use mm_layout::{EstimateMeasurer, Metrics, Rect, SheetLayout, layout_sheet};
use mm_model::{Slot, TopicKey};
use serde_json::{Value, json};
use std::collections::HashMap;

pub(crate) enum Alignment {
    Right,
    Center,
    Left,
}
pub(crate) fn mode(id: &str) -> Option<Alignment> {
    match id {
        "topic.alignLeft" => Some(Alignment::Left),
        "topic.alignCenter" => Some(Alignment::Center),
        "topic.alignRight" => Some(Alignment::Right),
        _ => None,
    }
}

pub(crate) fn align(
    s: &mut Session,
    args: &Args,
    visible: Option<&SheetLayout>,
    mode: Alignment,
) -> Result<Value, CommandError> {
    let keys = topic_edit::targets(s, args)?;
    if keys.len() < 2 {
        return Err(CommandError::BadArgs("请选择至少两个自由主题".into()));
    }
    let page = s
        .doc()
        .sheet_of(keys[0])
        .ok_or(mm_model::ModelError::NoSuchSheet)?;
    let root = s.doc().sheets()[page].root;

    let owned;
    let layout =
        if let Some(l) = visible.filter(|l| l.nodes.first().is_some_and(|n| n.topic == root)) {
            l
        } else {
            owned = layout_sheet(s.doc(), page, &EstimateMeasurer, &Metrics::default())
                .ok_or(mm_model::ModelError::NoSuchSheet)?;
            &owned
        };

    let rects: HashMap<TopicKey, Rect> = layout.nodes.iter().map(|n| (n.topic, n.rect)).collect();

    let mut min = f64::MAX;
    let mut max = f64::MIN;
    let mut pending: Vec<(TopicKey, Value, f64, f64)> = Vec::new();

    for &key in &keys {
        let t = s
            .doc()
            .topic(key)
            .ok_or(mm_model::ModelError::NoSuchTopic)?;
        if t.parent() != Some(root) || !matches!(t.slot(), Slot::Aux(k) if k == "detached") {
            return Err(CommandError::BadArgs("只能对齐画布直属的自由主题".into()));
        }
        let pos = t
            .extra
            .get("position")
            .cloned()
            .ok_or_else(|| CommandError::BadArgs("自由主题缺少位置".into()))?;
        let x = pos["x"]
            .as_f64()
            .ok_or_else(|| CommandError::BadArgs("自由主题横坐标无效".into()))?;
        let y = pos["y"]
            .as_f64()
            .ok_or_else(|| CommandError::BadArgs("自由主题纵坐标无效".into()))?;
        if x.abs() > 1e7 || y.abs() > 1e7 {
            return Err(CommandError::BadArgs("自由主题位置超出范围".into()));
        }
        let rect = *rects
            .get(&key)
            .ok_or_else(|| CommandError::BadArgs("自由主题没有可用布局".into()))?;
        let half = f64::from(rect.w) / 2.0;
        min = min.min(x - half);
        max = max.max(x + half);
        pending.push((key, pos, x, half));
    }

    let mut changed = 0usize;
    for (key, mut pos, old_x, half) in pending {
        let new_x = match mode {
            Alignment::Left => min + half,
            Alignment::Right => max - half,
            Alignment::Center => (min + max) / 2.0,
        };
        if new_x.abs() > 1e7 {
            return Err(CommandError::BadArgs("对齐后的位置超出范围".into()));
        }
        if (new_x - old_x).abs() < 1e-8 {
            continue;
        }
        pos["x"] = json!(new_x);
        if set_field(s, Owner::Topic(key), "position", Some(pos))? {
            changed += 1;
        }
    }

    Ok(json!({"changed": changed}))
}
