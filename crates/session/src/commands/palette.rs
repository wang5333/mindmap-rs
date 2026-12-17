//! 本项目原创色板。字段依据 real 中的 clockwise-summary 样本，切换行为未经原版确认。
use super::fields::{Owner, object_field, set_field, unknown_shape};
use super::{CommandError, Session};
use serde_json::{Value, json};

pub struct Palette {
    pub id: &'static str,
    pub name: &'static str,
    pub paper: &'static str,
    pub ink: &'static str,
    pub main: &'static str,
    pub lines: &'static str,
}

pub const PALETTES: &[Palette] = &[
    Palette {
        id: "bay",
        name: "海湾",
        paper: "#f0f5fa",
        ink: "#1a2a3a",
        main: "#cce6fa",
        lines: "#2277ac #138687 #5765ad #b16636",
    },
    Palette {
        id: "mist",
        name: "松雾",
        paper: "#f2f7f4",
        ink: "#1a2e22",
        main: "#ccebd7",
        lines: "#2c8558 #537831 #207779 #97732a",
    },
    Palette {
        id: "clay",
        name: "陶土",
        paper: "#faf3ef",
        ink: "#3a2a1a",
        main: "#f6d9c8",
        lines: "#b54936 #965078 #b57222 #576e86",
    },
];

pub(super) fn apply(
    s: &mut Session,
    index: usize,
    palette_id: &str,
) -> Result<Value, CommandError> {
    let palette = PALETTES
        .iter()
        .find(|p| p.id == palette_id)
        .ok_or_else(|| CommandError::BadArgs(format!("未知配色方案 {palette_id}")))?;

    let owner = Owner::Sheet(index);
    let mut theme = load_theme(s, owner)?;

    paint(&mut theme, palette)?;
    let changed = set_field(s, owner, "theme", Some(theme))?;
    Ok(json!({"sheetIndex":index,"palette":palette.id,"changed":changed}))
}

fn put(theme: &mut Value, class: &str, key: &str, value: &str) -> Result<(), CommandError> {
    let props = theme
        .as_object_mut()
        .ok_or_else(|| unknown_shape("theme"))?
        .entry(class)
        .or_insert_with(|| json!({}));
    let props = props
        .as_object_mut()
        .ok_or_else(|| unknown_shape("theme"))?
        .entry("properties")
        .or_insert_with(|| json!({}));
    let props = props
        .as_object_mut()
        .ok_or_else(|| unknown_shape("theme"))?;
    if props.get(key).is_some_and(|v| !v.is_string()) {
        return Err(unknown_shape("theme"));
    }
    props.insert(key.into(), json!(value));
    Ok(())
}

fn paint(theme: &mut Value, p: &Palette) -> Result<(), CommandError> {
    put(theme, "map", "svg:fill", p.paper)?;
    put(theme, "map", "multi-line-colors", p.lines)?;
    put(theme, "centralTopic", "svg:fill", p.ink)?;
    put(theme, "centralTopic", "fo:color", "#FFFFFF")?;
    put(theme, "centralTopic", "line-color", p.ink)?;
    put(theme, "mainTopic", "svg:fill", p.main)?;
    put(theme, "mainTopic", "fo:color", p.ink)?;
    put(theme, "subTopic", "fo:color", p.ink)?;
    Ok(())
}

fn load_theme(s: &Session, owner: Owner) -> Result<Value, CommandError> {
    Ok(object_field(s, owner, "theme")?
        .map(Value::Object)
        .unwrap_or_else(mm_layout::builtin_theme))
}

pub(super) fn colored_branch(s: &mut Session, args: &super::Args) -> Result<Value, CommandError> {
    let idx = super::sheet(s, args)?;
    let owner = Owner::Sheet(idx);
    let name = super::text(args, "value").unwrap_or("");
    let lines: &str = if name == "none" {
        "none"
    } else {
        PALETTES
            .iter()
            .find(|p| p.id == name)
            .ok_or_else(|| CommandError::BadArgs(format!("未知分支配色 {name}")))?
            .lines
    };
    if super::fields::field(s, owner, "style")
        .and_then(|v| v.pointer("/properties/multi-line-colors"))
        .is_some()
    {
        return Err(CommandError::BadArgs(
            "画布已有手动分支配色，暂不支持覆盖".to_string(),
        ));
    }
    let mut t = load_theme(s, owner)?;
    put(&mut t, "map", "multi-line-colors", lines)?;
    let changed = set_field(s, owner, "theme", Some(t))?;
    Ok(json!({"changed": changed, "sheetIndex": idx}))
}
