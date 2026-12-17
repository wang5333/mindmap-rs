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
    DistributeV,
    DistributeH,
    Bottom,
    Middle,
    Top,
    Right,
    Center,
    Left,
}
pub(crate) fn mode(id: &str) -> Option<Alignment> {
    match id {
        "topic.alignLeft" => Some(Alignment::Left),
        "topic.alignCenter" => Some(Alignment::Center),
        "topic.alignRight" => Some(Alignment::Right),
        "topic.alignTop" => Some(Alignment::Top),
        "topic.alignMiddle" => Some(Alignment::Middle),
        "topic.alignBottom" => Some(Alignment::Bottom),
        "topic.distributeH" => Some(Alignment::DistributeH),
        "topic.distributeV" => Some(Alignment::DistributeV),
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
    let distribute = matches!(mode, Alignment::DistributeH | Alignment::DistributeV);
    if distribute && keys.len() < 3 {
        return Err(CommandError::BadArgs("等距分布至少需要三个自由主题".into()));
    }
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
            return Err(CommandError::BadArgs(
                "对齐和分布仅适用于画布直属的自由主题".into(),
            ));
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
        let (center, half) = match mode {
            Alignment::Top | Alignment::Middle | Alignment::Bottom | Alignment::DistributeV => {
                (y, f64::from(rect.h) / 2.0)
            }
            Alignment::Left | Alignment::Center | Alignment::Right | Alignment::DistributeH => {
                (x, f64::from(rect.w) / 2.0)
            }
        };
        min = min.min(center - half);
        max = max.max(center + half);
        pending.push((key, pos, center, half));
    }

    let gap = if distribute {
        distribution_gap(&mut pending, min, max)
    } else {
        0.0
    };
    let mut cursor = min;
    let mut changed = 0usize;
    for (key, mut pos, old_center, half) in pending {
        let (axis, new_center) = match mode {
            Alignment::DistributeH | Alignment::DistributeV => {
                let axis = if matches!(mode, Alignment::DistributeV) {
                    "y"
                } else {
                    "x"
                };
                let center = cursor + half;
                cursor = center + half + gap;
                (axis, center)
            }
            Alignment::Left => ("x", min + half),
            Alignment::Top => ("y", min + half),
            Alignment::Right => ("x", max - half),
            Alignment::Bottom => ("y", max - half),
            Alignment::Center => ("x", (min + max) / 2.0),
            Alignment::Middle => ("y", (min + max) / 2.0),
        };
        if new_center.abs() > 1e7 {
            return Err(CommandError::BadArgs("调整后的位置超出范围".into()));
        }
        if (new_center - old_center).abs() < 1e-8 {
            continue;
        }
        pos[axis] = json!(new_center);
        if set_field(s, Owner::Topic(key), "position", Some(pos))? {
            changed += 1;
        }
    }

    Ok(json!({"changed": changed}))
}

fn distribution_gap(items: &mut [(TopicKey, Value, f64, f64)], min: f64, max: f64) -> f64 {
    items.sort_by(|a, b| a.2.total_cmp(&b.2).then_with(|| a.0.cmp(&b.0)));
    let span = max - min;
    let total_size: f64 = items.iter().map(|it| it.3 * 2.0).sum();
    let gaps = items.len() - 1;
    let gap = (span - total_size) / gaps as f64;
    gap.max(0.0)
}
