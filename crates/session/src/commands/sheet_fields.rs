//! 画布级的设置：画布样式里的键，以及画布对象上的开关字段（docs/format/02 §1、
//! docs/format/03 §7）。还有调整画布顺序。

use super::fields::{Owner, field, own_style, set_field, set_style};
use super::{Args, flag, index, sheet, text};
use crate::{CommandError, Session};
use mm_model::Op;
use serde_json::{Value, json};

/// 画布风格（theme.map）给这个键的值。
fn themed(session: &Session, sheet: usize, prop: &str) -> Option<String> {
    let value = session
        .doc()
        .sheets()
        .get(sheet)?
        .extra
        .get("theme")?
        .get("map")?
        .get("properties")?
        .get(prop)?;
    Some(match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    })
}

fn color(value: &str) -> Result<String, CommandError> {
    let hex = value.strip_prefix('#').unwrap_or("");
    if (hex.len() == 6 || hex.len() == 8) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(value.to_string())
    } else {
        Err(CommandError::BadArgs(format!(
            "{value} 不是有效的颜色（#RRGGBB 或 #RRGGBBAA）"
        )))
    }
}

/// 画布背景颜色：画布样式 svg:fill。不填 value 回到风格给的背景。
pub(super) fn background(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = sheet(session, args)?;
    if let Some(id) = text(args, "palette") {
        if args.contains_key("value") {
            return Err(CommandError::BadArgs("请单独指定背景色或配色方案".into()));
        }
        return super::palette::apply(session, index, id);
    }
    let value = text(args, "value").map(color).transpose()?;
    set_style(session, Owner::Sheet(index), "svg:fill", value)?;
    Ok(Value::Null)
}

/// 中日韩字体：画布样式 cjk-font-family。
pub(super) fn cjk_font(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = sheet(session, args)?;
    let value = match text(args, "value") {
        Some(v) if v.trim().is_empty() => {
            return Err(CommandError::BadArgs("字体名不能为空".into()));
        }
        other => other.map(str::to_string),
    };
    set_style(session, Owner::Sheet(index), "cjk-font-family", value)?;
    Ok(Value::Null)
}

/// 主分支线条渐细：画布样式 line-tapered 取 tapered / none。按画布样式、其次
/// theme.map 的有效值切换；风格已满足时只去掉画布自己的设置。
pub(super) fn tapered_line(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = sheet(session, args)?;
    let owner = Owner::Sheet(index);
    let prop = "line-tapered";
    let is_on = |v: Option<&str>| v == Some("tapered");
    let current = is_on(
        own_style(session, owner, prop)?
            .or_else(|| themed(session, index, prop))
            .as_deref(),
    );
    let enabled = flag(args, "enabled").unwrap_or(!current);
    let value = if is_on(themed(session, index, prop).as_deref()) == enabled {
        None
    } else {
        Some(if enabled { "tapered" } else { "none" }.to_string())
    };
    set_style(session, owner, prop, value)?;
    Ok(json!({ "enabled": enabled }))
}

/// 画布对象上的开关字段：打开写 `on`，关闭删除字段（缺省即关闭，原版只写非默认值）。
fn sheet_switch(
    session: &mut Session,
    args: &Args,
    name: &str,
    on: Value,
) -> Result<Value, CommandError> {
    let index = sheet(session, args)?;
    let owner = Owner::Sheet(index);
    let current = field(session, owner, name) == Some(&on);
    let enabled = flag(args, "enabled").unwrap_or(!current);
    if enabled != current {
        set_field(session, owner, name, enabled.then_some(on))?;
    }
    Ok(json!({ "enabled": enabled }))
}

pub(super) fn flexible_floating(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    sheet_switch(session, args, "floatingTopicFlexible", Value::Bool(true))
}

pub(super) fn topic_overlap(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    sheet_switch(session, args, "topicOverlapping", json!("overlap"))
}

pub(super) fn auto_color_floating(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    sheet_switch(
        session,
        args,
        "floatingTopicAutoColor",
        json!("follow-color-theme"),
    )
}

pub(super) fn rel_line_follow_topic(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    sheet_switch(
        session,
        args,
        "relationshipAutoColor",
        json!("follow-target-topic"),
    )
}

/// 在画布上显示所有笔记：topicNotesDisplay 取 block；关闭回到缺省的 icon。
/// 单个主题自己的 notesDisplay 不动（未经原版确认）。
pub(super) fn notes_display_all(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    sheet_switch(session, args, "topicNotesDisplay", json!("block"))
}

/// 调整画布顺序。没有专门的移动操作，用「取下再放回」两步完成；画布上有被引用的
/// 主题时取下会被拒绝，整条命令也就拒绝。
pub(super) fn move_sheet(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let from = sheet(session, args)?;
    let count = session.doc().sheets().len();
    let to = index(args, "index").unwrap_or(0);
    if to >= count {
        return Err(CommandError::BadArgs(format!(
            "目标位置要小于画布数 {count}"
        )));
    }
    if from == to {
        return Ok(json!({ "index": to, "moved": false }));
    }
    let moving = session
        .doc()
        .sheets()
        .get(from)
        .cloned()
        .ok_or_else(|| CommandError::BadArgs("找不到这张画布".into()))?;
    session.apply(Op::RemoveSheet { index: from })?;
    session.apply(Op::InsertSheet {
        index: to,
        sheet: Box::new(moving),
    })?;
    Ok(json!({ "index": to, "moved": true }))
}

pub(super) fn count_sheet_text(
    doc: &mm_model::Document,
    root: mm_model::TopicKey,
) -> (usize, usize, usize) {
    let (mut topics, mut words, mut characters) = (0usize, 0usize, 0usize);
    for key in doc.walk(root) {
        let Some(node) = doc.topic(key) else { continue };
        topics += 1;
        let mut in_word = false;
        for ch in node.title_str().chars() {
            characters += 1;
            let han = matches!(
                ch as u32,
                0x3400..=0x4dbf
                    | 0x4e00..=0x9fff
                    | 0xf900..=0xfaff
                    | 0x20000..=0x2fa1f
                    | 0x30000..=0x3347f
            );
            let word = !han && ch.is_alphanumeric();
            if han || (word && !in_word) {
                words += 1;
            }
            in_word = word;
        }
    }
    (topics, words, characters)
}

/// 只统计标题，不含笔记和标签。字数按汉字和连续字母数字计，字符按 Unicode 标量值计。
/// docs/observed/01 只有 C 档开关记录，计数规则未经原版确认。
pub(super) fn topic_count(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = sheet(session, args)?;
    let doc = session.doc();
    let (topics, words, characters) = count_sheet_text(doc, doc.sheets()[index].root);
    Ok(
        json!({"sheetIndex":index,"topics":topics,"words":words,"characters":characters,"enabled":flag(args,"enabled").unwrap_or(true)}),
    )
}

pub(super) fn check_copyable(source: &mm_model::Sheet) -> Result<(), CommandError> {
    for field in ["relationships", "zones", "arrangeableLayerOrder"] {
        if source
            .extra
            .get(field)
            .is_some_and(|v| !v.as_array().is_some_and(Vec::is_empty))
        {
            return Err(CommandError::BadArgs(format!(
                "画布含有 {field}，暂不能安全复制"
            )));
        }
    }
    Ok(())
}

/// 复制的命名、插入位置及样式 ID 的处理未经原版确认。
/// 画布上的关系和层序可能引用主题或区域，尚不能安全重建这些引用。
pub(super) fn duplicate(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let index = sheet(session, args)?;
    let doc = session.doc();
    let source = &doc.sheets()[index];
    check_copyable(source)?;
    // 插入操作的逆操作会移除整张画布。不能让副本绕过被引用主题的删除保护。
    if doc
        .walk(source.root)
        .any(|k| doc.topic(k).is_some_and(|t| t.pinned))
    {
        return Err(CommandError::BadArgs(
            "画布含有被引用保护的主题，暂不能安全复制".into(),
        ));
    }
    let mut copy = source.clone();
    let name = source
        .title
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("未命名画布");
    copy.title = Some(
        text(args, "title")
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{name} 副本")),
    );
    copy.root = session.copy_subtree(copy.root)?;
    renew_sheet_ids(session, &mut copy);
    let result = json!({"id":copy.id,"sheetIndex":index+1,"sourceIndex":index,"rootTopic":super::id_of(session,copy.root)});
    session.apply(Op::InsertSheet {
        index: index + 1,
        sheet: Box::new(copy),
    })?;
    Ok(result)
}

pub(super) fn renew_sheet_ids(session: &mut Session, copy: &mut mm_model::Sheet) {
    copy.id = session.fresh_id();
    if let Some(Value::String(id)) = copy.extra.get_mut("revisionId") {
        *id = session.fresh_id();
    }
    if let Some(Value::Object(style)) = copy.extra.get_mut("style")
        && let Some(Value::String(id)) = style.get_mut("id")
    {
        *id = session.fresh_id();
    }
    if let Some(Value::Object(theme)) = copy.extra.get_mut("theme") {
        for category in theme.values_mut() {
            if let Some(Value::String(id)) = category.get_mut("id") {
                *id = session.fresh_id();
            }
        }
    }
}
