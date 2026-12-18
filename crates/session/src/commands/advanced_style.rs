//! 高级样式引擎命令（Module C）：
//! - 画布与文字：`map.showRelTitle`、`text.colorFollowBranch`
//! - 分支线样式：`style.branchWidth`、`style.branchColored`
//! - 概要样式：`style.summary.shape`、`style.summary.line`
//! - 专区样式：`style.zone.fill`、`style.zone.border`
//! - 网格样式：`style.grid.columns`、`style.grid.cellAlign`

use super::fields::{
    Owner, extension, field, own_style, set_extension, set_field, set_style, unknown_shape,
};
use super::palette::PALETTES;
use super::{Args, flag, index, required_topic, sheet, text};
use crate::{CommandError, Session};
use mm_model::Op;
use serde_json::{Map, Value, json};

const EXTENDED_STYLE_PROVIDER: &str = "org.xmind.ui.extended-style";

const SUMMARY_SHAPES: &[&str] = &[
    "angle", "square", "round", "straight", "curly", "sharp", "fold", "bracket",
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

const GRID_CELL_ALIGNS: &[&str] = &[
    "top-left",
    "top-center",
    "top-right",
    "center-left",
    "center",
    "center-right",
    "bottom-left",
    "bottom-center",
    "bottom-right",
];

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
        Err(CommandError::BadArgs(format!(
            "{value} 不是有效的颜色（#RRGGBB、#RRGGBBAA 或 none）"
        )))
    }
}

fn length(value: &str) -> Result<String, CommandError> {
    let number = value.strip_suffix("pt").unwrap_or(value);
    let well_formed = !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit() || c == '.')
        && number.matches('.').count() <= 1
        && !number.starts_with('.')
        && !number.ends_with('.');
    if well_formed && number.parse::<f64>().is_ok() {
        Ok(value.to_string())
    } else {
        Err(CommandError::BadArgs(format!(
            "{value} 不是有效的长度（如 2、1.5、2pt）"
        )))
    }
}

fn branch_width(raw: &str) -> Result<String, CommandError> {
    match raw {
        "extra-thin" => return Ok("0.5pt".into()),
        "thin" => return Ok("1pt".into()),
        "medium" => return Ok("2pt".into()),
        "thick" => return Ok("4pt".into()),
        "extra-thick" => return Ok("6pt".into()),
        _ => {}
    }
    let num_str = raw.strip_suffix("pt").unwrap_or(raw);
    let n: f64 = num_str
        .parse()
        .map_err(|_| CommandError::BadArgs(format!("线宽 {raw} 格式无效")))?;
    if !n.is_finite() || n <= 0.0 || n > 100.0 {
        return Err(CommandError::BadArgs(format!(
            "线宽 {raw} 必须是 0 到 100 之间的正数"
        )));
    }
    if raw.ends_with("pt") {
        Ok(raw.to_string())
    } else {
        Ok(format!("{num_str}pt"))
    }
}

fn opacity_str(value: &str) -> Result<String, CommandError> {
    match value.parse::<f64>() {
        Ok(n) if n.is_finite() && (0.0..=1.0).contains(&n) => Ok(value.to_string()),
        _ => Err(CommandError::BadArgs(format!(
            "{value} 不是有效的不透明度（0 到 1）"
        ))),
    }
}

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

/// 1. `map.showRelTitle`：切换是否显示联系标题（`showRelationshipTitle`，默认显示）。
pub(super) fn map_show_rel_title(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let owner = Owner::Sheet(sheet_idx);
    let current = field(session, owner, "showRelationshipTitle")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let enabled = flag(args, "enabled").unwrap_or(!current);
    let changed = if enabled != current {
        let next = if enabled {
            None
        } else {
            Some(Value::Bool(false))
        };
        set_field(session, owner, "showRelationshipTitle", next)?
    } else {
        false
    };
    Ok(json!({ "sheetIndex": sheet_idx, "enabled": enabled, "changed": changed }))
}

/// 2. `text.colorFollowBranch`：开关主题文字颜色跟随分支（`fo:color = "follow-branch"`）。
pub(super) fn text_color_follow_branch(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let owner = Owner::Topic(key);
    let current = own_style(session, owner, "fo:color")?.as_deref() == Some("follow-branch");
    let enabled = flag(args, "enabled").unwrap_or(!current);
    let changed = if enabled {
        set_style(session, owner, "fo:color", Some("follow-branch".into()))?
    } else if current {
        set_style(session, owner, "fo:color", None)?
    } else {
        false
    };
    Ok(json!({ "enabled": enabled, "changed": changed }))
}

/// 3. `style.branchWidth`：设置或清除主题分支线粗细与渐细开关。
pub(super) fn style_branch_width(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let owner = Owner::Topic(key);
    let raw_value = text(args, "value");
    let tapered = flag(args, "tapered");

    let mut changed = false;
    let width_out = if args.contains_key("value") {
        let next = match raw_value {
            Some(v) if !v.trim().is_empty() => Some(branch_width(v.trim())?),
            _ => None,
        };
        if set_style(session, owner, "line-width", next.clone())? {
            changed = true;
        }
        next
    } else if tapered.is_none() {
        if set_style(session, owner, "line-width", None)? {
            changed = true;
        }
        None
    } else {
        own_style(session, owner, "line-width")?
    };

    if let Some(on) = tapered {
        let val = if on {
            Some("tapered".to_string())
        } else {
            Some("none".to_string())
        };
        if set_style(session, owner, "line-tapered", val)? {
            changed = true;
        }
    }

    Ok(json!({
        "width": width_out,
        "tapered": tapered,
        "changed": changed,
    }))
}

/// 4. `style.branchColored`：设置或清除主题彩虹分支配色（`multi-line-colors`）。
pub(super) fn style_branch_colored(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let owner = Owner::Topic(key);
    let (palette_name, next) = match text(args, "value") {
        None | Some("") => (None, None),
        Some("none") => (Some("none"), Some("none".to_string())),
        Some(name) => {
            let p = PALETTES
                .iter()
                .find(|p| p.id == name)
                .ok_or_else(|| CommandError::BadArgs(format!("未知分支配色 {name}")))?;
            (Some(p.id), Some(p.lines.to_string()))
        }
    };
    let changed = set_style(session, owner, "multi-line-colors", next.clone())?;
    Ok(json!({
        "palette": palette_name,
        "colors": next,
        "changed": changed,
    }))
}

fn apply_summary_style(
    session: &mut Session,
    args: &Args,
    updates: &[(&str, Option<String>)],
) -> Result<Value, CommandError> {
    let summary_topic = required_topic(session, args, "topic")?;
    let (parent, idx, _, _) = session.doc().summary_range(summary_topic)?;
    let existing = session
        .doc()
        .topic(parent)
        .and_then(|t| t.extra.get("summaries"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.get(idx))
        .and_then(|item| item.get("style"))
        .cloned();
    let fresh = session.fresh_id();
    let (next_style, changed) = update_style_object(existing.as_ref(), || fresh, updates)?;
    if changed {
        session.apply(Op::SetSummaryField {
            topic: parent,
            index: idx,
            key: "style".into(),
            value: next_style,
            position: None,
        })?;
    }
    let props = session
        .doc()
        .topic(parent)
        .and_then(|t| t.extra.get("summaries"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.get(idx))
        .and_then(|item| item.get("style"))
        .and_then(|s| s.get("properties"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    Ok(json!({
        "changed": changed,
        "properties": props,
    }))
}

/// 5. `style.summary.shape`：设置或清除概要括号形状（`org.xmind.summaryShape.*`）。
pub(super) fn summary_shape(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let value = match text(args, "value") {
        None | Some("") => None,
        Some(raw) => {
            let short = raw.strip_prefix("org.xmind.summaryShape.").unwrap_or(raw);
            let valid = one_of(short, SUMMARY_SHAPES, "概要形状")?;
            Some(format!("org.xmind.summaryShape.{valid}"))
        }
    };
    apply_summary_style(session, args, &[("shape-class", value)])
}

/// 6. `style.summary.line`：设置或清除概要线条颜色、粗细与线型。
pub(super) fn summary_line(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let updates = collect_line_updates(args)?;
    apply_summary_style(session, args, &updates)
}

fn apply_zone_style(
    session: &mut Session,
    args: &Args,
    updates: &[(&str, Option<String>)],
) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let zone_id = text(args, "zone")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::BadArgs("缺少专区 ID".into()))?;
    let mut zones = match field(session, Owner::Sheet(sheet_idx), "zones") {
        Some(Value::Array(arr)) => arr.clone(),
        None => return Err(CommandError::BadArgs("画布没有专区".into())),
        Some(_) => return Err(unknown_shape("zones")),
    };
    let pos = zones
        .iter()
        .position(|z| z.get("id").and_then(Value::as_str) == Some(zone_id))
        .ok_or_else(|| CommandError::BadArgs(format!("找不到专区 {zone_id}")))?;
    let fresh = session.fresh_id();
    let Some(obj) = zones.get_mut(pos).and_then(Value::as_object_mut) else {
        return Err(unknown_shape("zones"));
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
        set_field(
            session,
            Owner::Sheet(sheet_idx),
            "zones",
            Some(Value::Array(zones)),
        )?;
    }
    let props = field(session, Owner::Sheet(sheet_idx), "zones")
        .and_then(Value::as_array)
        .and_then(|arr| arr.get(pos))
        .and_then(|z| z.get("style"))
        .and_then(|s| s.get("properties"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    Ok(json!({
        "zone": zone_id,
        "changed": changed,
        "properties": props,
    }))
}

/// 7. `style.zone.fill`：设置专区填充颜色、不透明度与填充方式。
pub(super) fn zone_fill(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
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
    apply_zone_style(session, args, &updates)
}

/// 8. `style.zone.border`：设置专区边框颜色、粗细与线型。
pub(super) fn zone_border(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let updates = collect_line_updates(args)?;
    apply_zone_style(session, args, &updates)
}

fn update_extended_style(
    session: &mut Session,
    owner: Owner,
    key: &str,
    value: Option<Value>,
) -> Result<(bool, Value), CommandError> {
    let mut map = match extension(session, owner, EXTENDED_STYLE_PROVIDER)? {
        None => Map::new(),
        Some((_, Value::Object(m))) => m,
        Some(_) => return Err(unknown_shape(EXTENDED_STYLE_PROVIDER)),
    };
    let prev = map.clone();
    match value {
        Some(v) => {
            map.insert(key.into(), v);
        }
        None => {
            map.shift_remove(key);
        }
    }
    if map == prev {
        return Ok((false, Value::Object(map)));
    }
    let next_ext = (!map.is_empty()).then(|| Value::Object(map.clone()));
    let changed = set_extension(session, owner, EXTENDED_STYLE_PROVIDER, next_ext)?;
    Ok((changed, Value::Object(map)))
}

/// 9. `style.grid.columns`：设置或清除网格列数（`grid-number-of-columns`，1–999）。
pub(super) fn grid_columns(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let cols = match index(args, "columns") {
        None => None,
        Some(n @ 1..=999) => Some(json!(n)),
        Some(other) => {
            return Err(CommandError::BadArgs(format!(
                "网格列数必须在 1 到 999 之间，收到 {other}"
            )));
        }
    };
    let (changed, content) = update_extended_style(
        session,
        Owner::Topic(key),
        "grid-number-of-columns",
        cols.clone(),
    )?;
    Ok(json!({
        "columns": cols,
        "changed": changed,
        "content": content,
    }))
}

/// 10. `style.grid.cellAlign`：设置或清除网格单元格内容对齐（`grid-cell-content-align`）。
pub(super) fn grid_cell_align(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let align = match text(args, "align") {
        None | Some("") => None,
        Some(raw) => Some(Value::String(one_of(
            raw,
            GRID_CELL_ALIGNS,
            "网格单元格对齐方式",
        )?)),
    };
    let (changed, content) = update_extended_style(
        session,
        Owner::Topic(key),
        "grid-cell-content-align",
        align.clone(),
    )?;
    Ok(json!({
        "align": align,
        "changed": changed,
        "content": content,
    }))
}
