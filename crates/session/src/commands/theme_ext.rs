//! 快捷输入、骨架、配色方案、智能配色与自定义风格编辑器命令。

use super::{
    Args,
    fields::{Owner, set_field},
    flag, id_of, sheet, text, topic,
};
use crate::{CommandError, Session};
use mm_model::Op;
use serde_json::{Map, Value, json};

const CUSTOM_COLOR_THEMES_KEY: &str = "customColorThemes";
const FAVORITE_COLORS_KEY: &str = "favoriteColorThemes";
const CUSTOM_THEMES_KEY: &str = "customThemes";
const THEME_EDITOR_PREVIEW_KEY: &str = "themeEditorPreview";

// ---- 1. tools.quickEntry ----

pub(super) fn quick_entry(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let content = text(args, "text")
        .ok_or_else(|| CommandError::BadArgs("缺少快捷输入内容 text".into()))?
        .trim();
    if content.is_empty() {
        return Err(CommandError::BadArgs("快捷输入内容不能为空".into()));
    }
    let sheet_idx = sheet(session, args)?;
    let parent = match topic(session, args, "parent")? {
        Some(k) => k,
        None => session.doc().sheets()[sheet_idx].root,
    };
    let lines: Vec<&str> = content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let base_idx = session
        .doc()
        .topic(parent)
        .map_or(0, |t| t.children().len());
    let mut ids = Vec::with_capacity(lines.len());
    for (offset, line) in lines.into_iter().enumerate() {
        let (k, id) = session.new_topic(line.to_string())?;
        session.apply(Op::Attach {
            topic: k,
            parent,
            index: base_idx + offset,
        })?;
        ids.push(id);
    }

    Ok(json!({
        "sheetIndex": sheet_idx,
        "parent": id_of(session, parent),
        "count": ids.len(),
        "ids": ids,
    }))
}

// ---- 2. theme.skeleton ----

pub(super) fn theme_skeleton(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let root = session.doc().sheets()[sheet_idx].root;
    let skeleton = text(args, "skeleton")
        .ok_or_else(|| CommandError::BadArgs("缺少骨架名称 skeleton".into()))?;
    let (structure_id, hand_drawn) = match skeleton {
        "mindMap-classic" | "mindMap" => ("org.xmind.ui.map.clockwise", false),
        "mindMap-handDrawn" => ("org.xmind.ui.map.clockwise", true),
        "logic-right" | "logic" => ("org.xmind.ui.logic.right", false),
        "brace-right" | "brace" => ("org.xmind.ui.brace.right", false),
        "org-down" | "org" => ("org.xmind.ui.org-chart.down", false),
        "tree-right" | "tree" => ("org.xmind.ui.tree.right", false),
        "timeline-horizontal" | "timeline" => ("org.xmind.ui.timeline.horizontal", false),
        "fishbone-left" | "fishbone" => ("org.xmind.ui.fishbone.leftHeaded", false),
        "treeTable" => ("org.xmind.ui.treetable", false),
        "matrix" => ("org.xmind.ui.spreadsheet", false),
        "grid" => ("org.xmind.ui.grid", false),
        other => {
            return Err(CommandError::BadArgs(format!("未知骨架 {other}")));
        }
    };

    session.apply(Op::SetStructure {
        topic: root,
        structure: Some(structure_id.into()),
    })?;

    let mut theme = session.doc().sheets()[sheet_idx]
        .extra
        .get("theme")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    theme.insert("skeletonId".into(), json!(skeleton));
    if hand_drawn {
        let mut map_obj = theme
            .get("map")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut props = map_obj
            .get("properties")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        props.insert("line-tapered".into(), json!("none"));
        props.insert("border-line-pattern".into(), json!("handdrawn-solid"));
        map_obj.insert("properties".into(), Value::Object(props));
        theme.insert("map".into(), Value::Object(map_obj));
    }
    set_field(
        session,
        Owner::Sheet(sheet_idx),
        "theme",
        Some(Value::Object(theme)),
    )?;

    Ok(json!({
        "sheetIndex": sheet_idx,
        "skeleton": skeleton,
        "structure": structure_id,
        "handDrawn": hand_drawn,
    }))
}

// ---- 3. theme.colorTheme ----

pub(super) fn theme_color_theme(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let theme_id =
        text(args, "id").ok_or_else(|| CommandError::BadArgs("缺少配色方案 id".into()))?;

    let resolved = if let Some(p) = super::PALETTES.iter().find(|p| p.id == theme_id) {
        Some((p.paper.to_string(), p.lines.to_string(), p.ink.to_string()))
    } else {
        session
            .preference(CUSTOM_COLOR_THEMES_KEY)
            .and_then(Value::as_array)
            .and_then(|arr| {
                arr.iter()
                    .find(|item| item.get("id").and_then(Value::as_str) == Some(theme_id))
            })
            .and_then(|item| {
                let colors = item.get("colors")?.as_array()?;
                let bg = colors.first()?.as_str()?.to_string();
                let ink = colors.get(1)?.as_str()?.to_string();
                let branches: Vec<&str> = colors.iter().skip(2).filter_map(Value::as_str).collect();
                Some((bg, branches.join(" "), ink))
            })
    };

    let (paper, lines, ink) =
        resolved.ok_or_else(|| CommandError::BadArgs(format!("找不到配色方案 {theme_id}")))?;

    apply_color_palette_to_sheet(session, sheet_idx, theme_id, &paper, &lines, &ink)?;

    Ok(json!({
        "sheetIndex": sheet_idx,
        "id": theme_id,
        "background": paper,
        "lines": lines,
        "ink": ink,
    }))
}

// ---- 4. theme.smartColorTheme ----

pub(super) fn theme_smart_color_theme(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let seed = text(args, "seed").unwrap_or("#2563EB");
    let (r, g, b) = parse_hex_rgb(seed)
        .ok_or_else(|| CommandError::BadArgs(format!("seed 须为 #RRGGBB 颜色，收到 {seed}")))?;

    let paper = format!(
        "#{:02X}{:02X}{:02X}",
        ((u16::from(r) + 255 * 7) / 8) as u8,
        ((u16::from(g) + 255 * 7) / 8) as u8,
        ((u16::from(b) + 255 * 7) / 8) as u8
    );
    let c1 = format!("#{r:02X}{g:02X}{b:02X}");
    let c2 = format!("#{g:02X}{b:02X}{r:02X}");
    let c3 = format!("#{b:02X}{r:02X}{g:02X}");
    let c4 = format!("#{:02X}{:02X}{:02X}", r / 2, g / 2, b / 2);
    let lines = format!("{c1} {c2} {c3} {c4}");
    let ink = "#111827";

    apply_color_palette_to_sheet(session, sheet_idx, "smart", &paper, &lines, ink)?;

    Ok(json!({
        "sheetIndex": sheet_idx,
        "seed": seed,
        "background": paper,
        "colors": [c1, c2, c3, c4],
    }))
}

// ---- 5. theme.createColorTheme ----

pub(super) fn theme_create_color_theme(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let name = text(args, "name")
        .ok_or_else(|| CommandError::BadArgs("缺少配色方案名称 name".into()))?
        .trim();
    if name.is_empty() {
        return Err(CommandError::BadArgs("配色方案名称不能为空".into()));
    }
    let colors_val = args
        .get("colors")
        .and_then(Value::as_array)
        .ok_or_else(|| CommandError::BadArgs("colors 必须为 6 个 #RRGGBB 颜色数组".into()))?;
    if colors_val.len() != 6 {
        return Err(CommandError::BadArgs("colors 必须恰好包含 6 个颜色".into()));
    }
    let mut colors = Vec::with_capacity(6);
    for c in colors_val {
        let s = c
            .as_str()
            .ok_or_else(|| CommandError::BadArgs("颜色项必须是字符串".into()))?;
        if parse_hex_rgb(s).is_none() {
            return Err(CommandError::BadArgs(format!("非法颜色值 {s}")));
        }
        colors.push(s.to_string());
    }

    let id = text(args, "id")
        .map(str::to_string)
        .unwrap_or_else(|| format!("color-{}", session.fresh_id()));

    let mut list = session
        .preference(CUSTOM_COLOR_THEMES_KEY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let entry = json!({
        "id": id,
        "name": name,
        "colors": colors,
    });
    if let Some(pos) = list
        .iter()
        .position(|item| item.get("id").and_then(Value::as_str) == Some(id.as_str()))
    {
        list[pos] = entry.clone();
    } else {
        list.push(entry.clone());
    }
    session.set_preference(CUSTOM_COLOR_THEMES_KEY, Value::Array(list.clone()))?;

    Ok(json!({
        "theme": entry,
        "count": list.len(),
    }))
}

// ---- 6. theme.favoriteColor ----

pub(super) fn theme_favorite_color(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let color_id = text(args, "id")
        .ok_or_else(|| CommandError::BadArgs("缺少配色方案 id".into()))?
        .trim();
    if color_id.is_empty() {
        return Err(CommandError::BadArgs("配色方案 id 不能为空".into()));
    }
    let mut favs = session
        .preference(FAVORITE_COLORS_KEY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let exists = favs.iter().any(|v| v.as_str() == Some(color_id));
    let favorited = flag(args, "enabled").unwrap_or(!exists);

    if favorited && !exists {
        favs.push(json!(color_id));
    } else if !favorited {
        favs.retain(|v| v.as_str() != Some(color_id));
    }
    session.set_preference(FAVORITE_COLORS_KEY, Value::Array(favs.clone()))?;

    Ok(json!({
        "id": color_id,
        "favorited": favorited,
        "favorites": favs,
    }))
}

// ---- 7. theme.customTheme ----

pub(super) fn theme_custom_theme(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let name = text(args, "name")
        .ok_or_else(|| CommandError::BadArgs("缺少自定义风格名称 name".into()))?
        .trim();
    if name.is_empty() {
        return Err(CommandError::BadArgs("风格名称不能为空".into()));
    }
    let sheet_idx = sheet(session, args)?;
    let apply = flag(args, "apply").unwrap_or(true);
    let background = text(args, "background").unwrap_or("#FFFFFF");
    let primary = text(args, "primaryColor").unwrap_or("#2563EB");
    let id = text(args, "id")
        .map(str::to_string)
        .unwrap_or_else(|| format!("theme-{}", session.fresh_id()));

    let theme_obj = json!({
        "id": id,
        "title": name,
        "map": {
            "properties": {
                "svg:fill": background,
                "multi-line-colors": primary,
            }
        },
        "centralTopic": {
            "properties": {
                "svg:fill": primary,
                "fo:color": "#FFFFFF",
            }
        },
    });

    let mut saved = session
        .preference(CUSTOM_THEMES_KEY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if let Some(pos) = saved
        .iter()
        .position(|t| t.get("id").and_then(Value::as_str) == Some(id.as_str()))
    {
        saved[pos] = theme_obj.clone();
    } else {
        saved.push(theme_obj.clone());
    }
    session.set_preference(CUSTOM_THEMES_KEY, Value::Array(saved.clone()))?;

    if apply {
        set_field(
            session,
            Owner::Sheet(sheet_idx),
            "theme",
            Some(theme_obj.clone()),
        )?;
    }

    Ok(json!({
        "id": id,
        "name": name,
        "applied": apply,
        "count": saved.len(),
    }))
}

// ---- 8. theme.createFromCurrent ----

pub(super) fn theme_create_from_current(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let name = text(args, "name")
        .unwrap_or("基于当前画布的风格")
        .trim()
        .to_string();
    if name.is_empty() {
        return Err(CommandError::BadArgs("风格名称不能为空".into()));
    }

    let id = format!("theme-{}", session.fresh_id());
    let mut snapshot = session.doc().sheets()[sheet_idx]
        .extra
        .get("theme")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    snapshot.insert("id".into(), json!(id));
    snapshot.insert("title".into(), json!(name));
    let entry = Value::Object(snapshot);

    let mut saved = session
        .preference(CUSTOM_THEMES_KEY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    saved.push(entry.clone());
    session.set_preference(CUSTOM_THEMES_KEY, Value::Array(saved.clone()))?;

    Ok(json!({
        "id": id,
        "name": name,
        "sheetIndex": sheet_idx,
        "count": saved.len(),
    }))
}

// ---- 9. theme.customList ----

pub(super) fn theme_custom_list(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let saved = session
        .preference(CUSTOM_THEMES_KEY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    if let Some(apply_id) = text(args, "applyId") {
        let found = saved
            .iter()
            .find(|t| t.get("id").and_then(Value::as_str) == Some(apply_id))
            .cloned()
            .ok_or_else(|| CommandError::BadArgs(format!("找不到自定义风格 {apply_id}")))?;
        set_field(
            session,
            Owner::Sheet(sheet_idx),
            "theme",
            Some(found.clone()),
        )?;
        return Ok(json!({
            "applied": apply_id,
            "sheetIndex": sheet_idx,
            "themes": saved,
        }));
    }

    Ok(json!({
        "count": saved.len(),
        "themes": saved,
    }))
}

// ---- 10. theme.themeEditor.preview ----

pub(super) fn theme_editor_preview(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let category = text(args, "category").unwrap_or("topic");
    if !matches!(
        category,
        "topic" | "boundary" | "relationship" | "summary" | "map"
    ) {
        return Err(CommandError::BadArgs(format!(
            "category 应为 topic/boundary/relationship/summary/map，收到 {category}"
        )));
    }
    let enabled = flag(args, "enabled").unwrap_or(true);
    let overrides = args.get("properties").cloned().unwrap_or_else(|| json!({}));

    let state = json!({
        "enabled": enabled,
        "category": category,
        "properties": overrides,
    });
    session.set_preference(THEME_EDITOR_PREVIEW_KEY, state.clone())?;
    Ok(state)
}

fn apply_color_palette_to_sheet(
    session: &mut Session,
    sheet_idx: usize,
    id: &str,
    paper: &str,
    lines: &str,
    ink: &str,
) -> Result<(), CommandError> {
    let mut theme = session.doc().sheets()[sheet_idx]
        .extra
        .get("theme")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    theme.insert("colorThemeId".into(), json!(id));

    let mut map_obj = theme
        .get("map")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut props = map_obj
        .get("properties")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    props.insert("svg:fill".into(), json!(paper));
    props.insert("multi-line-colors".into(), json!(lines));
    map_obj.insert("properties".into(), Value::Object(props));
    theme.insert("map".into(), Value::Object(map_obj));

    let mut central = Map::new();
    central.insert("properties".into(), json!({ "fo:color": ink }));
    theme.insert("centralTopic".into(), Value::Object(central));

    set_field(
        session,
        Owner::Sheet(sheet_idx),
        "theme",
        Some(Value::Object(theme)),
    )?;
    Ok(())
}

fn parse_hex_rgb(s: &str) -> Option<(u8, u8, u8)> {
    let hex = s.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}
