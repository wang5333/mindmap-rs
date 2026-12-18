//! 主题元素里纯字段的部分：标记、标签、笔记（纯文本）、网页链接、编号。
//! 字段形状见 docs/format/02 §2、§10、§11、§13。

use super::fields::{
    Owner, array_field, extension, field, object_field, set_array, set_extension, set_field,
    unknown_shape,
};
use super::{Args, flag, index, required_topic, sheet, text};
use crate::{CommandError, Session};
use mm_model::{Slot, TopicKey};
use serde_json::{Map, Value, json};

// ---- 标记 ----

const SEVEN: [&str; 7] = ["red", "orange", "yellow", "green", "blue", "purple", "gray"];
const SEVEN_DARK: [&str; 3] = ["dark-blue", "dark-green", "dark-gray"];

/// 内置标记分组，取自 docs/format/03 附录 A。附录里用省略写法列出的，按
/// 「前缀 + 后面每个词」展开；同一个 ID 出现在多个分组时以第一次出现为准
/// （附录说这一点拿不准）。
///
/// 没有收录：month（附录只写了 month-jan … month-dec，中间的 ID 没有列出）、
/// celebration 和 other（附录里只有第一个带前缀，后面的词是否带前缀看不出来）。
/// 这三组在原版标记面板里默认隐藏。同组互斥按附录的推断实现，未经原版确认。
pub fn marker_groups() -> &'static [(&'static str, Vec<String>)] {
    static GROUPS: std::sync::LazyLock<Vec<(&str, Vec<String>)>> =
        std::sync::LazyLock::new(build_marker_groups);
    &GROUPS
}

fn build_marker_groups() -> Vec<(&'static str, Vec<String>)> {
    let words = |prefix: &str, list: &[&str]| -> Vec<String> {
        list.iter().map(|w| format!("{prefix}{w}")).collect()
    };
    let colored = |prefix: &str| -> Vec<String> {
        let mut ids = words(prefix, &SEVEN);
        ids.extend(words(prefix, &SEVEN_DARK));
        ids
    };
    let full = |list: &[&str]| -> Vec<String> { list.iter().map(|s| s.to_string()).collect() };
    vec![
        (
            "tag",
            words(
                "tag-",
                &[
                    "red",
                    "orange",
                    "yellow",
                    "green",
                    "blue",
                    "dark-purple",
                    "grey",
                    "dark-blue",
                ],
            ),
        ),
        (
            "priority",
            (1..=9).map(|n| format!("priority-{n}")).collect(),
        ),
        (
            "smiley",
            words(
                "smiley-",
                &[
                    "laugh",
                    "smile",
                    "cry",
                    "surprise",
                    "boring",
                    "angry",
                    "embarrass",
                    "think",
                    "love",
                    "sad",
                    "cry-laugh",
                    "adore",
                    "devil",
                    "upset",
                ],
            ),
        ),
        (
            "task",
            words(
                "task-",
                &[
                    "start", "oct", "3oct", "half", "5oct", "7oct", "done", "quarter", "3quar",
                    "pause",
                ],
            ),
        ),
        ("flag", colored("flag-")),
        ("star", colored("star-")),
        ("people", colored("people-")),
        (
            "arrow",
            words(
                "arrow-",
                &[
                    "left",
                    "right",
                    "up",
                    "down",
                    "left-right",
                    "up-down",
                    "refresh",
                    "up-right",
                    "down-right",
                    "down-left",
                    "up-left",
                ],
            ),
        ),
        (
            "academic",
            full(&[
                "c_symbol_quote",
                "c_symbol_apostrophe",
                "symbol-question",
                "symbol-attention",
                "symbol-pause",
                "symbol-wrong",
                "symbol-about",
                "symbol-plus",
                "symbol-minus",
                "symbol-divide",
                "symbol-equality",
                "symbol-right",
                "symbol-code",
                "symbol-not-equality",
            ]),
        ),
        (
            "social",
            full(&[
                "c_symbol_broken_heart",
                "c_symbol_contact",
                "symbol-no-entry",
                "symbol-notice",
                "symbol-rss",
                "symbol_forward",
                "symbol-share",
                "symbol-comment",
            ]),
        ),
        (
            "symbol",
            full(&[
                "c_symbol_heart",
                "c_symbol_like",
                "c_symbol_dislike",
                "symbol-pin",
                "symbol-idea",
                "symbol-lightning",
                "c_symbol_hourglass",
                "c_symbol_telephone",
                "c_symbol_pen",
                "c_symbol_music",
                "symbol-entertainment",
                "symbol-100",
                "c_symbol_flight",
                "symbol-run",
                "symbol-exclam",
                "symbol-info",
                "c_simbol-plus",
                "c_simbol-minus",
                "c_simbol-question",
                "c_simbol-info",
                "c_simbol-wrong",
                "c_simbol-right",
                "c_simbol-pause",
                "c_symbol_drink",
                "c_symbol_line_graph",
                "c_symbol_medals",
                "c_symbol_thermometer",
                "c_symbol_money",
                "c_symbol_bar_chart",
                "c_simbol-exclam",
                "c_symbol_pie_chart",
                "c_symbol_shopping_cart",
                "c_symbol_exercise",
                "c_symbol_trophy",
                "symbol-unlock",
                "c_symbol_lock",
                "symbol-diamond",
            ]),
        ),
        (
            "week",
            words("week-", &["sun", "mon", "tue", "wed", "thu", "fri", "sat"]),
        ),
        (
            "halfStar",
            words(
                "half-star-",
                &["green", "red", "yellow", "purple", "blue", "gray"],
            ),
        ),
    ]
}

/// 标记所属的分组。不认识的 ID 返回 `None`。
fn marker_group(marker: &str) -> Option<&'static str> {
    marker_groups()
        .iter()
        .find(|(_, ids)| ids.iter().any(|id| id == marker))
        .map(|(group, _)| *group)
}

fn known_marker(marker: &str) -> Result<&'static str, CommandError> {
    marker_group(marker).ok_or_else(|| {
        CommandError::BadArgs(format!(
            "不认识的标记 {marker}；只支持内置标记，自定义标记还没有实现"
        ))
    })
}

fn marker_id(item: &Value) -> Option<&str> {
    item.get("markerId").and_then(Value::as_str)
}

/// 给主题加一个内置标记；同组已有的标记被替换，位置不变。已经有这个标记时不变。
fn put_marker(session: &mut Session, key: TopicKey, marker: &str) -> Result<bool, CommandError> {
    let group = known_marker(marker)?;
    let owner = Owner::Topic(key);
    let mut items = array_field(session, owner, "markers")?;
    if items.iter().any(|m| marker_id(m) == Some(marker)) {
        return Ok(false);
    }
    let same_group = |m: &Value| marker_id(m).and_then(marker_group) == Some(group);
    match items.iter().position(same_group) {
        // 同组的标记都在 at 之后或就是 at，删掉它们不影响 at。
        Some(at) => {
            items.retain(|m| !same_group(m));
            items.insert(at, json!({ "markerId": marker }));
        }
        None => items.push(json!({ "markerId": marker })),
    }
    set_array(session, owner, "markers", items)
}

fn drop_markers(
    session: &mut Session,
    key: TopicKey,
    which: impl Fn(&str) -> bool,
) -> Result<bool, CommandError> {
    let owner = Owner::Topic(key);
    let mut items = array_field(session, owner, "markers")?;
    let before = items.len();
    items.retain(|m| !marker_id(m).is_some_and(&which));
    if items.len() == before {
        return Ok(false);
    }
    set_array(session, owner, "markers", items)
}

pub(super) fn insert_marker(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let marker = text(args, "marker").unwrap_or_default();
    let changed = put_marker(session, key, marker)?;
    Ok(json!({ "changed": changed }))
}

/// ⌘1…⌘7：加优先级标记，替换已有的优先级。
pub(super) fn priority_by_number(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let number = index(args, "number").unwrap_or(0);
    if !(1..=7).contains(&number) {
        return Err(CommandError::BadArgs("优先级取 1 到 7".into()));
    }
    let changed = put_marker(session, key, &format!("priority-{number}"))?;
    Ok(json!({ "changed": changed }))
}

/// 换成同组的另一个标记，位置不变。
pub(super) fn change_marker(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let from = text(args, "from").unwrap_or_default();
    let to = text(args, "to").unwrap_or_default();
    let items = array_field(session, Owner::Topic(key), "markers")?;
    if !items.iter().any(|m| marker_id(m) == Some(from)) {
        return Err(CommandError::BadArgs(format!("主题上没有标记 {from}")));
    }
    if marker_group(from) != Some(known_marker(to)?) {
        return Err(CommandError::BadArgs(format!(
            "{to} 和 {from} 不在同一组，请用 insert.marker"
        )));
    }
    put_marker(session, key, to)?;
    Ok(Value::Null)
}

/// 移除标记：指定 marker 时只移除它，否则移除主题上的全部标记。
pub(super) fn remove_marker(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let changed = match text(args, "marker") {
        Some(marker) => drop_markers(session, key, |m| m == marker)?,
        None => set_field(session, Owner::Topic(key), "markers", None)?,
    };
    Ok(json!({ "changed": changed }))
}

/// 从画布上所有主题移除某个标记（以画布为范围，未经原版确认）。
pub(super) fn remove_marker_from_all(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let marker = text(args, "marker").unwrap_or_default().to_string();
    let index = sheet(session, args)?;
    let root = session
        .doc()
        .sheets()
        .get(index)
        .map(|s| s.root)
        .ok_or_else(|| CommandError::BadArgs("找不到这张画布".into()))?;
    let topics: Vec<TopicKey> = session.doc().walk(root).collect();
    let mut removed = 0;
    for key in topics {
        removed += usize::from(drop_markers(session, key, |m| m == marker)?);
    }
    Ok(json!({ "topics": removed }))
}

// ---- 标签 ----

fn label_arg(args: &Args) -> Result<String, CommandError> {
    let label = text(args, "label").unwrap_or_default().trim().to_string();
    if label.is_empty() {
        return Err(CommandError::BadArgs("标签不能为空".into()));
    }
    Ok(label)
}

/// 插入标签：加在已有标签后面，已有同名标签时不变。
pub(super) fn insert_label(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let label = label_arg(args)?;
    let owner = Owner::Topic(key);
    let mut labels = array_field(session, owner, "labels")?;
    if !labels.iter().any(|l| l.as_str() == Some(&label)) {
        labels.push(Value::String(label));
        set_array(session, owner, "labels", labels.clone())?;
    }
    Ok(json!({ "labels": labels }))
}

/// 删除一个标签。
pub(super) fn delete_label(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let label = label_arg(args)?;
    let owner = Owner::Topic(key);
    let mut labels = array_field(session, owner, "labels")?;
    let before = labels.len();
    labels.retain(|l| l.as_str() != Some(&label));
    if labels.len() == before {
        return Err(CommandError::BadArgs(format!("主题上没有标签 {label}")));
    }
    set_array(session, owner, "labels", labels.clone())?;
    Ok(json!({ "labels": labels }))
}

/// 移除主题上的全部标签。
pub(super) fn remove_labels(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let changed = set_field(session, Owner::Topic(key), "labels", None)?;
    Ok(json!({ "changed": changed }))
}

// ---- 笔记 ----

/// 带格式的笔记写法（docs/format/02 §10）。本软件只会写纯文本。
pub(super) const RICH_NOTES: [&str; 3] = ["realHTML", "ops", "html"];

/// 把笔记内容设为纯文本。笔记里有带格式的内容时，原版显示优先用它，只改纯文本
/// 不会生效，所以要明确同意丢掉格式（discardFormatting）才去掉这些内容。
/// 笔记对象里的其他键原样保留。
fn write_note(session: &mut Session, key: TopicKey, args: &Args) -> Result<(), CommandError> {
    let content = text(args, "text").unwrap_or_default();
    if content.is_empty() {
        return Err(CommandError::BadArgs(
            "笔记内容不能为空；删除笔记请用 edit.removeNote".into(),
        ));
    }
    let owner = Owner::Topic(key);
    let mut notes = object_field(session, owner, "notes")?.unwrap_or_default();
    if RICH_NOTES.iter().any(|k| notes.contains_key(*k)) {
        if flag(args, "discardFormatting") != Some(true) {
            return Err(CommandError::BadArgs(
                "这条笔记带有格式，本软件还只能写纯文本；确认丢掉格式请加 discardFormatting: true"
                    .into(),
            ));
        }
        for k in RICH_NOTES {
            notes.shift_remove(k);
        }
    }
    let mut plain = match notes.get("plain") {
        None => Map::new(),
        Some(Value::Object(plain)) => plain.clone(),
        Some(_) => return Err(unknown_shape("notes.plain")),
    };
    plain.insert("content".into(), Value::String(content.to_string()));
    notes.insert("plain".into(), Value::Object(plain));
    set_field(session, owner, "notes", Some(Value::Object(notes)))?;
    Ok(())
}

/// 插入笔记（纯文本）。
pub(super) fn insert_note(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    write_note(session, key, args)?;
    Ok(Value::Null)
}

/// 编辑笔记、删除笔记、设置这条笔记在画布上的显示方式。
pub(super) fn edit_note(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let owner = Owner::Topic(key);
    let remove = flag(args, "remove") == Some(true);
    let display = text(args, "display");
    if remove && (args.contains_key("text") || display.is_some()) {
        return Err(CommandError::BadArgs(
            "remove 不能和 text、display 一起用".into(),
        ));
    }
    if remove {
        set_field(session, owner, "notes", None)?;
        return Ok(Value::Null);
    }
    if !args.contains_key("text") && display.is_none() {
        return Err(CommandError::BadArgs(
            "请填 text、display 或 remove 之一".into(),
        ));
    }
    if args.contains_key("text") {
        write_note(session, key, args)?;
    }
    if let Some(display) = display {
        if field(session, owner, "notes").is_none() {
            return Err(CommandError::BadArgs("主题没有笔记".into()));
        }
        let value = match display {
            "icon" | "block" => Some(Value::String(display.into())),
            "sheet" => None,
            other => {
                return Err(CommandError::BadArgs(format!(
                    "display 取 icon、block 或 sheet（跟随画布），不是 {other}"
                )));
            }
        };
        set_field(session, owner, "notesDisplay", value)?;
    }
    Ok(Value::Null)
}

/// 移除笔记。
pub(super) fn remove_note(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let changed = set_field(session, Owner::Topic(key), "notes", None)?;
    Ok(json!({ "changed": changed }))
}

// ---- 链接 ----

const LINK_PREVIEW: &str = "org.xmind.ui.linkPreview";

fn href(session: &Session, key: TopicKey) -> Option<&str> {
    field(session, Owner::Topic(key), "href").and_then(Value::as_str)
}

fn is_attachment(href: &str) -> bool {
    href.starts_with("xap:")
}

fn refuse_attachment(session: &Session, key: TopicKey) -> Result<(), CommandError> {
    if href(session, key).is_some_and(is_attachment) {
        return Err(CommandError::BadArgs(
            "不能直接改动包内链接。移除附件请用 attachment.remove".into(),
        ));
    }
    Ok(())
}

/// 插入网页链接。一个主题只有一个链接（href），已有的网页或主题链接会被替换。
/// 需要写完整地址（带 scheme）；主题链接、本地文件、附件不走这里。
pub(super) fn insert_web_link(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let url = text(args, "url").unwrap_or_default().trim();
    let lower = url.to_ascii_lowercase();
    if ["xap:", "xmind:", "file:"]
        .iter()
        .any(|p| lower.starts_with(p))
    {
        return Err(CommandError::BadArgs(
            "这是附件、主题链接或本地文件链接，不是网页链接".into(),
        ));
    }
    let has_scheme = url.split_once(':').is_some_and(|(scheme, rest)| {
        !scheme.is_empty()
            && !rest.is_empty()
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    });
    if !has_scheme || url.chars().any(char::is_whitespace) {
        return Err(CommandError::BadArgs(format!(
            "请写完整地址，如 https://example.com，而不是 {url}"
        )));
    }
    refuse_attachment(session, key)?;
    let owner = Owner::Topic(key);
    if href(session, key) != Some(url) {
        // 旧链接的预览卡片数据不再适用。
        set_extension(session, owner, LINK_PREVIEW, None)?;
    }
    set_field(session, owner, "href", Some(Value::String(url.to_string())))?;
    Ok(Value::Null)
}

/// 移除贴纸、图片或方程（连同 org.xmind.ui.mathJax 扩展），保留包内资源与其他字段。
pub(super) fn remove_sticker_image(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let owner = Owner::Topic(key);
    let image_changed = set_field(session, owner, "image", None)?;
    let math_changed = set_extension(session, owner, "org.xmind.ui.mathJax", None)?;
    Ok(json!({ "changed": image_changed || math_changed }))
}

/// 移除链接（网页、主题、本地文件链接），连同链接预览数据。附件拒绝。
pub(super) fn remove_link(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    refuse_attachment(session, key)?;
    let owner = Owner::Topic(key);
    let changed = set_field(session, owner, "href", None)?;
    set_extension(session, owner, LINK_PREVIEW, None)?;
    Ok(json!({ "changed": changed }))
}

// 仅接受样本中确认的结构，避免一起删除嵌套的未知数据。
fn known_content(name: &str, v: &Value) -> bool {
    match name {
        "markers" => v.as_array().is_some_and(|arr| {
            arr.iter().all(|item| {
                item.as_object()
                    .is_some_and(|obj| obj.len() == 1 && marker_id(item).is_some())
            })
        }),
        "labels" => v
            .as_array()
            .is_some_and(|arr| arr.iter().all(Value::is_string)),
        "href" => v.is_string(),
        "notes" => v.as_object().is_some_and(|obj| {
            obj.iter().all(|(k, val)| {
                matches!(k.as_str(), "plain" | "realHTML")
                    && val.as_object().is_some_and(|inner| {
                        inner.len() == 1 && inner.get("content").is_some_and(Value::is_string)
                    })
            })
        }),
        "image" => v.as_object().is_some_and(|obj| {
            obj.get("src")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty())
                && obj.keys().all(|k| matches!(k.as_str(), "src" | "type"))
                && obj.get("type").is_none_or(|t| t.as_str() == Some("image"))
        }),
        _ => false,
    }
}

/// 清除范围未经原版确认。只改选中主题的独立字段，不改子树或包内资源。
pub(super) fn keep_text_only(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut changed = 0usize;
    let keys = super::topic_edit::targets(s, args)?;
    if keys.is_empty() {
        return Err(CommandError::BadArgs("请至少选择一个主题".into()));
    }
    for key in keys {
        let owner = Owner::Topic(key);
        refuse_attachment(s, key)?;
        // 格式说明 02 §13，不能把公式的渲染图和公式扩展拆开。
        if extension(s, owner, "org.xmind.ui.mathJax")?.is_some() {
            return Err(CommandError::BadArgs("暂不支持清除含公式的主题内容".into()));
        }
        let mut modified = false;
        for name in ["markers", "labels", "href", "notes", "image"] {
            let Some(field) = field(s, owner, name) else {
                continue;
            };
            if !known_content(name, field) {
                return Err(unknown_shape(name));
            }
            if name == "href" && extension(s, owner, LINK_PREVIEW)?.is_some() {
                return Err(CommandError::BadArgs(
                    "链接含预览数据，请先单独处理链接".into(),
                ));
            }
            set_field(s, owner, name, None)?;
            modified = true;
        }
        if modified {
            changed += 1;
        }
    }
    Ok(json!({"changed": changed}))
}

// ---- 编号 ----

const NUMBERING: &str = "org.xmind.ui.numbering";
const PATTERNS: [&str; 4] = [
    "numeral-arabic",
    "numeral-roman",
    "alphabet-uppercase",
    "alphabet-lowercase",
];

/// 编号设在被编号的主题自己身上，按父主题的普通子主题顺序计数（docs/format/05 §4）。
/// 中心主题和自由主题、概要、标注不参与计数，拒绝。
fn numbered_topic(session: &Session, args: &Args) -> Result<TopicKey, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let node = session
        .doc()
        .topic(key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    if node.parent().is_none() || node.slot() != &Slot::Attached {
        return Err(CommandError::BadArgs(
            "只有普通子主题能编号，中心主题和自由主题、概要、标注不能".into(),
        ));
    }
    Ok(key)
}

fn numbering(session: &Session, key: TopicKey) -> Result<Option<Map<String, Value>>, CommandError> {
    match extension(session, Owner::Topic(key), NUMBERING)? {
        None => Ok(None),
        Some((_, Value::Object(content))) => Ok(Some(content)),
        Some(_) => Err(unknown_shape("numbering")),
    }
}

fn require_numbering(session: &Session, key: TopicKey) -> Result<Map<String, Value>, CommandError> {
    numbering(session, key)?
        .filter(|c| c.contains_key("pattern"))
        .ok_or_else(|| CommandError::BadArgs("主题还没有编号，先设置编号格式".into()))
}

/// 设置编号格式，保留已有的分级、重新编号设置。
pub(super) fn set_pattern(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = numbered_topic(session, args)?;
    let pattern = text(args, "pattern").unwrap_or_default();
    if !PATTERNS.contains(&pattern) {
        return Err(CommandError::BadArgs(format!(
            "编号格式取 {}",
            PATTERNS.join("、")
        )));
    }
    let mut content = numbering(session, key)?.unwrap_or_default();
    content.insert("pattern".into(), Value::String(pattern.into()));
    set_extension(
        session,
        Owner::Topic(key),
        NUMBERING,
        Some(Value::Object(content)),
    )?;
    Ok(Value::Null)
}

/// 移除编号。
pub(super) fn remove_numbering(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = numbered_topic(session, args)?;
    let changed = set_extension(session, Owner::Topic(key), NUMBERING, None)?;
    Ok(json!({ "changed": changed }))
}

/// 打开或关闭编号里的一个开关。`on` 是打开时写的值，关闭时删掉这个键
/// （原版只写非默认值）。
fn toggle_numbering(
    session: &mut Session,
    args: &Args,
    name: &str,
    on: Value,
) -> Result<Value, CommandError> {
    let key = numbered_topic(session, args)?;
    let mut content = require_numbering(session, key)?;
    let current = match content.get(name) {
        None | Some(Value::Bool(false)) => false,
        Some(_) => true,
    };
    let enabled = flag(args, "enabled").unwrap_or(!current);
    if enabled != current {
        if enabled {
            content.insert(name.into(), on);
        } else {
            content.shift_remove(name);
        }
        set_extension(
            session,
            Owner::Topic(key),
            NUMBERING,
            Some(Value::Object(content)),
        )?;
    }
    Ok(json!({ "enabled": enabled }))
}

/// 分级编号：编号前拼上父主题的编号。
pub(super) fn tiered(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    toggle_numbering(session, args, "tiered", Value::Bool(true))
}

/// 重新开始编号：从这个主题起重新从第一个序号数（fixedIndex = 0）。
pub(super) fn restart(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    toggle_numbering(session, args, "fixedIndex", json!(0))
}

/// 把这个主题的编号格式和分级设置应用到所有并列主题；各自的重新编号设置保留。
pub(super) fn apply_to_siblings(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = numbered_topic(session, args)?;
    let source = require_numbering(session, key)?;
    let parent = session
        .doc()
        .topic(key)
        .and_then(|t| t.parent())
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    let siblings: Vec<TopicKey> = session
        .doc()
        .topic(parent)
        .map(|t| t.children().to_vec())
        .unwrap_or_default();
    let mut changed = 0;
    for sibling in siblings.into_iter().filter(|&k| k != key) {
        let mut content = numbering(session, sibling)?.unwrap_or_default();
        for name in ["pattern", "tiered"] {
            match source.get(name) {
                Some(value) => content.insert(name.into(), value.clone()),
                None => content.shift_remove(name),
            };
        }
        changed += usize::from(set_extension(
            session,
            Owner::Topic(sibling),
            NUMBERING,
            Some(Value::Object(content)),
        )?);
    }
    Ok(json!({ "changed": changed }))
}

/// 高亮只影响视图。匹配范围是单张画布，包括折叠分支和附属主题。
fn highlight(
    session: &Session,
    args: &Args,
    name: &str,
    matches: impl Fn(&mm_model::Topic, &str) -> bool,
) -> Result<Value, CommandError> {
    let index = sheet(session, args)?;
    let doc = session.doc();
    let sheet = &doc.sheets()[index];
    let value = text(args, name);
    let mut ids = Vec::new();
    if let Some(filter) = value {
        if filter.trim().is_empty() {
            return Err(CommandError::BadArgs(
                "高亮条件不能为空，取消高亮请省略条件".into(),
            ));
        }
        for key in doc.walk(sheet.root) {
            if let Some(node) = doc.topic(key)
                && matches(node, filter)
            {
                ids.push(&node.id);
            }
        }
    }
    Ok(json!({"sheetIndex":index,"sheet":sheet.id,"value":value,"topics":ids}))
}

pub(super) fn highlight_label(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    highlight(session, args, "label", |node, label| {
        node.extra
            .get("labels")
            .and_then(Value::as_array)
            .is_some_and(|labels| labels.iter().any(|item| item.as_str() == Some(label)))
    })
}

pub(super) fn highlight_marker(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    highlight(session, args, "marker", |node, marker| {
        node.extra
            .get("markers")
            .and_then(Value::as_array)
            .is_some_and(|markers| markers.iter().any(|item| marker_id(item) == Some(marker)))
    })
}

/// 只解除当前引用。其他主题和未建模字段可能仍使用同一个资源。
pub(super) fn remove_attachment(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    if session
        .doc()
        .topic(key)
        .and_then(super::attachment_entry)
        .is_none()
    {
        return Err(CommandError::BadArgs("该主题没有可移除的包内附件".into()));
    }
    let changed = set_field(session, Owner::Topic(key), "href", None)?;
    Ok(json!({"changed":changed}))
}

pub(super) fn marker_clipboard(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let k = required_topic(s, args, "topic")?;
    let action = text(args, "action").unwrap_or_default();
    let items = array_field(s, Owner::Topic(k), "markers")?;
    let marker = if action == "paste" {
        match s.marker_clipboard.as_deref() {
            Some(m) if !m.is_empty() => m.to_string(),
            _ => return Err(CommandError::BadArgs("剪贴板为空".into())),
        }
    } else {
        match text(args, "marker") {
            Some(m) => m.to_string(),
            None => return Err(CommandError::BadArgs("需要 marker".into())),
        }
    };
    let group = known_marker(&marker)?;
    let changed = match action {
        "copy" | "cut" | "delete" => {
            let matched: Vec<_> = items
                .iter()
                .filter(|m| marker_id(m) == Some(marker.as_str()))
                .collect();
            if matched.len() != 1 || matched[0].as_object().is_none_or(|o| o.len() != 1) {
                return Err(CommandError::BadArgs(
                    "标记不存在、重复或包含未知字段".into(),
                ));
            }
            let removed = action != "copy" && drop_markers(s, k, |m| m == marker)?;
            if action != "delete" {
                s.marker_clipboard = Some(marker.clone());
            }
            removed
        }
        "paste" => {
            if args.contains_key("marker") {
                return Err(CommandError::BadArgs("粘贴时不能指定 marker".into()));
            }
            if items.iter().any(|m| {
                marker_id(m).and_then(marker_group) == Some(group)
                    && m.as_object().is_some_and(|o| o.len() != 1)
            }) {
                return Err(CommandError::BadArgs("同组标记含未知字段，无法替换".into()));
            }
            put_marker(s, k, &marker)?
        }
        _ => return Err(CommandError::BadArgs("不支持的标记操作".into())),
    };
    Ok(json!({"marker": marker, "changed": changed}))
}
