//! 联系样式、外框样式，以及画布紧凑布局和背景纹理（docs/format/02 §1、§13，docs/format/03 §2–§3）。

use super::fields::{Owner, extension, field, set_extension, set_field, unknown_shape};
use super::{Args, flag, required_topic, sheet, text};
use crate::{CommandError, Session};
use mm_model::{Op, TopicKey};
use serde_json::{Map, Value, json};

const REL_SHAPES: &[&str] = &[
    "curved",
    "straight",
    "angled",
    "zigzag",
    "flexible.curved",
    "threePoint.curved",
    "flexible.angled",
    "flexible.zigzag",
    "quad",
];

const BOUNDARY_SHAPES: &[&str] = &[
    "rect",
    "roundedRect",
    "scallops",
    "cross",
    "roundedPolygon",
    "polygon",
    "focus",
    "waves",
    "tension",
    "newboundary1",
    "newboundary2",
    "newboundary3",
];

const ARROWS: &[&str] = &[
    "none",
    "spearhead",
    "dot",
    "triangle",
    "square",
    "diamond",
    "antiTriangle",
    "attached",
    "doublearrow",
    "herringbone",
    "hook",
];

const LINE_PATTERNS: &[&str] = &[
    "none",
    "solid",
    "dash",
    "dot",
    "dash-dot",
    "dash-dot-dot",
    "round-dot",
    "handdrawn-solid",
    "handdrawn-dash",
];

const FILL_PATTERNS: &[&str] = &[
    "none",
    "solid",
    "solid-hand-drawn",
    "hachure",
    "hachure-left-hand",
    "hachure-thin",
    "crossing",
    "crossing-thin",
];

const TEXT_DECORATIONS: &[&str] = &[
    "none",
    "underline",
    "line-through",
    "line-through underline",
];

const TEXTURE_PROVIDER: &str = "org.xmind.ui.background-texture";

fn bad(what: &str, value: &str) -> CommandError {
    CommandError::BadArgs(format!("{value} 不是有效的{what}"))
}

fn one_of(value: &str, choices: &[&str], what: &str) -> Result<String, CommandError> {
    if choices.contains(&value) {
        Ok(value.to_string())
    } else {
        Err(CommandError::BadArgs(format!(
            "{value} 不是有效的{what}，可用：{}",
            choices.join("、")
        )))
    }
}

fn color_or_none(value: &str) -> Result<String, CommandError> {
    let hex = value.strip_prefix('#').unwrap_or("");
    if value == "none"
        || ((hex.len() == 6 || hex.len() == 8) && hex.chars().all(|c| c.is_ascii_hexdigit()))
    {
        Ok(value.to_string())
    } else {
        Err(bad("颜色（#RRGGBB、#RRGGBBAA 或 none）", value))
    }
}

fn hex_color(value: &str) -> Result<String, CommandError> {
    match color_or_none(value) {
        Ok(v) if v != "none" => Ok(v),
        _ => Err(bad("颜色（#RRGGBB 或 #RRGGBBAA）", value)),
    }
}

fn length_value(value: &str) -> Option<f64> {
    let number = value.strip_suffix("pt").unwrap_or(value);
    let well_formed = !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit() || c == '.')
        && number.matches('.').count() <= 1
        && !number.starts_with('.')
        && !number.ends_with('.');
    well_formed.then(|| number.parse().ok()).flatten()
}

fn length(value: &str) -> Result<String, CommandError> {
    length_value(value)
        .map(|_| value.to_string())
        .ok_or_else(|| bad("长度（如 2、1.5、14pt）", value))
}

fn positive_length(value: &str) -> Result<String, CommandError> {
    match length_value(value) {
        Some(n) if n > 0.0 => Ok(value.to_string()),
        _ => Err(bad("大于 0 的长度（如 14、14pt）", value)),
    }
}

fn opacity_str(value: &str) -> Result<String, CommandError> {
    match value.parse::<f64>() {
        Ok(n) if n.is_finite() && (0.0..=1.0).contains(&n) => Ok(value.to_string()),
        _ => Err(bad("不透明度（0 到 1）", value)),
    }
}

fn weight(value: &str) -> Result<String, CommandError> {
    let numeric = value.parse::<u32>().is_ok_and(|n| (1..=1000).contains(&n));
    if value == "normal" || value == "bold" || numeric {
        Ok(value.to_string())
    } else {
        Err(bad("字重（normal、bold 或 1–1000）", value))
    }
}

fn rel_shape_id(value: &str) -> Result<String, CommandError> {
    let short = value
        .strip_prefix("org.xmind.relationshipShape.")
        .unwrap_or(value);
    let canonical = match short {
        "z" => "zigzag",
        "flexibleCurved" => "flexible.curved",
        "flexibleAngled" => "flexible.angled",
        "flexibleZ" => "flexible.zigzag",
        other => other,
    };
    one_of(canonical, REL_SHAPES, "联系形状").map(|s| format!("org.xmind.relationshipShape.{s}"))
}

fn boundary_shape_id(value: &str) -> Result<String, CommandError> {
    let short = value
        .strip_prefix("org.xmind.boundaryShape.")
        .unwrap_or(value);
    let canonical = match short {
        "scallop" => "scallops",
        "wave" => "waves",
        other => other,
    };
    one_of(canonical, BOUNDARY_SHAPES, "外框形状").map(|s| format!("org.xmind.boundaryShape.{s}"))
}

fn arrow_id(value: &str) -> Result<String, CommandError> {
    let short = value.strip_prefix("org.xmind.arrowShape.").unwrap_or(value);
    one_of(short, ARROWS, "箭头").map(|s| format!("org.xmind.arrowShape.{s}"))
}

/// 解析可选样式参数：未传返回 None，空字符串表示清除 `Some(None)`，否则校验后返回 `Some(Some(val))`。
fn opt_prop(
    args: &Args,
    name: &str,
    check: fn(&str) -> Result<String, CommandError>,
) -> Result<Option<Option<String>>, CommandError> {
    match text(args, name) {
        None => Ok(None),
        Some("") => Ok(Some(None)),
        Some(raw) => Ok(Some(Some(check(raw)?))),
    }
}

fn update_style_object(
    existing: Option<&Value>,
    fresh_id: impl FnOnce() -> String,
    updates: &[(&str, Option<String>)],
) -> Result<(Option<Value>, bool), CommandError> {
    let mut style = match existing {
        None => {
            if updates.iter().all(|(_, v)| v.is_none()) {
                return Ok((None, false));
            }
            let mut m = Map::new();
            m.insert("id".into(), Value::String(fresh_id()));
            m
        }
        Some(Value::Object(map)) => map.clone(),
        Some(_) => return Err(unknown_shape("style")),
    };
    let mut props = match style.get("properties") {
        None => Map::new(),
        Some(Value::Object(map)) => map.clone(),
        Some(_) => return Err(unknown_shape("style.properties")),
    };
    let mut changed = false;
    for (key, value) in updates {
        match value {
            Some(v) => {
                if props.get(*key).and_then(Value::as_str) != Some(v.as_str()) {
                    props.insert((*key).to_string(), Value::String(v.clone()));
                    changed = true;
                }
            }
            None => {
                if props.shift_remove(*key).is_some() {
                    changed = true;
                }
            }
        }
    }
    if !changed {
        return Ok((existing.cloned(), false));
    }
    let only_bookkeeping = style.keys().all(|k| k == "id" || k == "properties");
    if props.is_empty() && only_bookkeeping {
        return Ok((None, true));
    }
    style.insert("properties".into(), Value::Object(props));
    Ok((Some(Value::Object(style)), true))
}

fn apply_rel_style(
    session: &mut Session,
    args: &Args,
    updates: &[(&str, Option<String>)],
) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let id = text(args, "relationship")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::BadArgs("缺少联系 ID".into()))?;
    let mut list = match session.doc().sheets()[sheet_idx].extra.get("relationships") {
        Some(Value::Array(items)) => items.clone(),
        None => return Err(CommandError::BadArgs("画布没有联系".into())),
        Some(_) => return Err(unknown_shape("relationships")),
    };
    let mut matches = list
        .iter()
        .enumerate()
        .filter(|(_, v)| v.get("id").and_then(Value::as_str) == Some(id));
    let (pos, _) = matches
        .next()
        .ok_or_else(|| CommandError::BadArgs(format!("找不到联系 {id}")))?;
    if matches.next().is_some() {
        return Err(CommandError::BadArgs("联系 ID 重复".into()));
    }
    let fresh = session.fresh_id();
    let Some(obj) = list.get_mut(pos).and_then(Value::as_object_mut) else {
        return Err(unknown_shape("relationships"));
    };
    let (next_style, changed) = update_style_object(obj.get("style"), || fresh, updates)?;
    if changed {
        match next_style {
            Some(v) => {
                obj.insert("style".into(), v);
            }
            None => {
                obj.shift_remove("style");
            }
        }
        session.apply(Op::SetRelationshipList {
            sheet: sheet_idx,
            value: Some(Value::Array(list)),
        })?;
    }
    let props = session.doc().sheets()[sheet_idx]
        .extra
        .get("relationships")
        .and_then(Value::as_array)
        .and_then(|arr| arr.get(pos))
        .and_then(|r| r.get("style"))
        .and_then(|s| s.get("properties"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    Ok(json!({
        "relationship": id,
        "changed": changed,
        "properties": props,
    }))
}

fn boundary_pos(session: &Session, topic: TopicKey, id: &str) -> Result<usize, CommandError> {
    let items = session
        .doc()
        .topic(topic)
        .and_then(|t| t.extra.get("boundaries"))
        .and_then(Value::as_array)
        .ok_or_else(|| CommandError::BadArgs("这个主题没有外框".into()))?;
    items
        .iter()
        .position(|item| item.get("id").and_then(Value::as_str) == Some(id))
        .ok_or_else(|| CommandError::BadArgs(format!("找不到外框 {id}")))
}

fn apply_boundary_style(
    session: &mut Session,
    args: &Args,
    updates: &[(&str, Option<String>)],
) -> Result<Value, CommandError> {
    let owner = required_topic(session, args, "topic")?;
    let id = text(args, "boundary")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::BadArgs("缺少外框 ID".into()))?;
    let index = boundary_pos(session, owner, id)?;
    let existing = session
        .doc()
        .topic(owner)
        .and_then(|t| t.extra.get("boundaries"))
        .and_then(Value::as_array)
        .and_then(|items| items.get(index))
        .and_then(|item| item.get("style"))
        .cloned();
    let fresh = session.fresh_id();
    let (next_style, changed) = update_style_object(existing.as_ref(), || fresh, updates)?;
    if changed {
        session.apply(Op::SetBoundaryField {
            topic: owner,
            index,
            key: "style".into(),
            value: next_style,
            position: None,
        })?;
    }
    let props = session
        .doc()
        .topic(owner)
        .and_then(|t| t.extra.get("boundaries"))
        .and_then(Value::as_array)
        .and_then(|items| items.get(index))
        .and_then(|item| item.get("style"))
        .and_then(|s| s.get("properties"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    Ok(json!({
        "boundary": id,
        "changed": changed,
        "properties": props,
    }))
}

fn collect_line_updates(args: &Args) -> Result<Vec<(&'static str, Option<String>)>, CommandError> {
    let mut updates = Vec::new();
    if let Some(v) = opt_prop(args, "color", color_or_none)? {
        updates.push(("line-color", v));
    }
    if let Some(v) = opt_prop(args, "width", length)? {
        updates.push(("line-width", v));
    }
    if let Some(v) = opt_prop(args, "pattern", |s| one_of(s, LINE_PATTERNS, "线型"))? {
        updates.push(("line-pattern", v));
    }
    if updates.is_empty() {
        return Err(CommandError::BadArgs(
            "color、width、pattern 至少提供一个".into(),
        ));
    }
    Ok(updates)
}

fn collect_text_updates(args: &Args) -> Result<Vec<(&'static str, Option<String>)>, CommandError> {
    let mut updates = Vec::new();
    if let Some(v) = opt_prop(args, "fontFamily", |s| {
        if s.trim().is_empty() {
            Err(bad("字体名", s))
        } else {
            Ok(s.to_string())
        }
    })? {
        updates.push(("fo:font-family", v));
    }
    if let Some(v) = opt_prop(args, "fontSize", positive_length)? {
        updates.push(("fo:font-size", v));
    }
    if let Some(v) = opt_prop(args, "fontWeight", weight)? {
        updates.push(("fo:font-weight", v));
    }
    if let Some(v) = opt_prop(args, "fontStyle", |s| {
        one_of(s, &["normal", "italic"], "字体样式")
    })? {
        updates.push(("fo:font-style", v));
    }
    if let Some(v) = opt_prop(args, "color", hex_color)? {
        updates.push(("fo:color", v));
    }
    if let Some(v) = opt_prop(args, "align", |s| {
        one_of(s, &["left", "center", "right"], "对齐方式")
    })? {
        updates.push(("fo:text-align", v));
    }
    if let Some(v) = opt_prop(args, "decoration", |s| {
        one_of(s, TEXT_DECORATIONS, "文字修饰")
    })? {
        updates.push(("fo:text-decoration", v));
    }
    if updates.is_empty() {
        return Err(CommandError::BadArgs(
            "至少提供一个文字样式参数（fontFamily/fontSize/fontWeight/fontStyle/color/align/decoration）"
                .into(),
        ));
    }
    Ok(updates)
}

// ---- 联系样式 4 项 ----

pub(super) fn rel_shape(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let value = match text(args, "value") {
        None | Some("") => None,
        Some(raw) => Some(rel_shape_id(raw)?),
    };
    apply_rel_style(session, args, &[("shape-class", value)])
}

pub(super) fn rel_line(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let updates = collect_line_updates(args)?;
    apply_rel_style(session, args, &updates)
}

pub(super) fn rel_arrows(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut updates = Vec::new();
    if let Some(v) = opt_prop(args, "begin", arrow_id)? {
        updates.push(("arrow-begin-class", v));
    }
    if let Some(v) = opt_prop(args, "end", arrow_id)? {
        updates.push(("arrow-end-class", v));
    }
    if updates.is_empty() {
        return Err(CommandError::BadArgs("begin 和 end 至少提供一个".into()));
    }
    apply_rel_style(session, args, &updates)
}

pub(super) fn rel_text(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let updates = collect_text_updates(args)?;
    apply_rel_style(session, args, &updates)
}

// ---- 外框样式 4 项 ----

pub(super) fn boundary_shape(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let value = match text(args, "value") {
        None | Some("") => None,
        Some(raw) => Some(boundary_shape_id(raw)?),
    };
    apply_boundary_style(session, args, &[("shape-class", value)])
}

pub(super) fn boundary_fill(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut updates = Vec::new();
    if let Some(v) = opt_prop(args, "color", color_or_none)? {
        updates.push(("svg:fill", v));
    }
    if let Some(v) = opt_prop(args, "opacity", opacity_str)? {
        updates.push(("svg:opacity", v));
    }
    if let Some(v) = opt_prop(args, "pattern", |s| one_of(s, FILL_PATTERNS, "填充方式"))? {
        updates.push(("fill-pattern", v));
    }
    if updates.is_empty() {
        return Err(CommandError::BadArgs(
            "color、opacity、pattern 至少提供一个".into(),
        ));
    }
    apply_boundary_style(session, args, &updates)
}

pub(super) fn boundary_border(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let updates = collect_line_updates(args)?;
    apply_boundary_style(session, args, &updates)
}

pub(super) fn boundary_text(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let updates = collect_text_updates(args)?;
    apply_boundary_style(session, args, &updates)
}

// ---- 画布紧凑布局与背景纹理 2 项 ----

/// 紧凑布局：docs/format/05 §173 仅 `"Second"` 触发紧凑布局，关闭时清除字段（回到默认 `"Third"`）。
pub(super) fn map_compact(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let owner = Owner::Sheet(sheet_idx);
    let current =
        field(session, owner, "compactLayoutModeLevel").and_then(Value::as_str) == Some("Second");
    let enabled = flag(args, "enabled").unwrap_or(!current);
    let next = enabled.then(|| json!("Second"));
    let changed = if enabled != current
        || (!enabled && field(session, owner, "compactLayoutModeLevel").is_some())
    {
        set_field(session, owner, "compactLayoutModeLevel", next)?
    } else {
        false
    };
    Ok(json!({
        "enabled": enabled,
        "level": if enabled { "Second" } else { "Third" },
        "changed": changed,
    }))
}

/// 画布背景纹理：写入画布扩展 `org.xmind.ui.background-texture`（docs/format/02 §13）。
/// `style` 为 `"none"` 时移除纹理扩展。
pub(super) fn map_texture(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let owner = Owner::Sheet(sheet_idx);
    let style_arg = text(args, "style");
    let color_arg = text(args, "color");
    let opacity_arg = args.get("opacity").and_then(Value::as_f64);
    let density_arg = text(args, "density");

    if style_arg.is_none() && color_arg.is_none() && opacity_arg.is_none() && density_arg.is_none()
    {
        return Err(CommandError::BadArgs(
            "style、color、opacity、density 至少提供一个".into(),
        ));
    }

    if style_arg == Some("none") {
        let changed = set_extension(session, owner, TEXTURE_PROVIDER, None)?;
        return Ok(json!({
            "enabled": false,
            "changed": changed,
            "texture": null,
        }));
    }

    let mut content = match extension(session, owner, TEXTURE_PROVIDER)? {
        Some((_, Value::Object(map))) => map,
        Some((_, _)) => return Err(unknown_shape("background-texture")),
        None => Map::new(),
    };

    if let Some(raw_style) = style_arg {
        let valid = one_of(raw_style, &["grid", "dots"], "背景纹理样式")?;
        content.insert("style".into(), Value::String(valid));
    } else if !content.contains_key("style") {
        content.insert("style".into(), Value::String("grid".into()));
    }

    if let Some(raw_color) = color_arg {
        let valid = hex_color(raw_color)?;
        content.insert("color".into(), Value::String(valid));
    }

    if let Some(op) = opacity_arg {
        if !op.is_finite() || !(0.0..=1.0).contains(&op) {
            return Err(CommandError::BadArgs("opacity 必须在 0 到 1 之间".into()));
        }
        content.insert("opacity".into(), json!(op));
    }

    if let Some(raw_density) = density_arg {
        let valid = one_of(raw_density, &["sparse", "normal", "dense"], "纹理密度")?;
        content.insert("density".into(), Value::String(valid));
    }

    let next = Value::Object(content);
    let changed = set_extension(session, owner, TEXTURE_PROVIDER, Some(next.clone()))?;
    Ok(json!({
        "enabled": true,
        "changed": changed,
        "texture": next,
    }))
}
