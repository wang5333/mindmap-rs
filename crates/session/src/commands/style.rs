//! 主题自身样式（style.properties）里的键：文本样式、形状、填充、边框、分支线，
//! 以及快速样式和重设样式。键名和取值见 docs/format/03 §2、§3。
//!
//! 设置命令的 `value` 不填时清掉主题自己的设置，回到跟随画布风格。

use super::fields::{
    Owner, effective_style, field, object_field, primary_class, set_field, set_style, style_toward,
    unknown_shape,
};
use super::topic_edit::targets;
use super::{Args, flag, required_topic, text};
use crate::{CommandError, Session};
use mm_model::TopicKey;
use serde_json::{Map, Value, json};

type Check = fn(&str) -> Result<String, CommandError>;

fn bad(what: &str, value: &str) -> CommandError {
    CommandError::BadArgs(format!("{value} 不是有效的{what}"))
}

/// `#RRGGBB`、`#RRGGBBAA` 或 `none`（docs/format/03 §2.1）。
fn color(value: &str) -> Result<String, CommandError> {
    let hex = value.strip_prefix('#').unwrap_or("");
    if value == "none"
        || ((hex.len() == 6 || hex.len() == 8) && hex.chars().all(|c| c.is_ascii_hexdigit()))
    {
        Ok(value.to_string())
    } else {
        Err(bad("颜色（#RRGGBB、#RRGGBBAA 或 none）", value))
    }
}

/// 只接受 `#RRGGBB`、`#RRGGBBAA`。文字颜色没有「无」这个取值。
fn hex_color(value: &str) -> Result<String, CommandError> {
    match color(value) {
        Ok(value) if value != "none" => Ok(value),
        _ => Err(bad("颜色（#RRGGBB 或 #RRGGBBAA）", value)),
    }
}

/// 长度：数字，可带 pt 单位，如 `2`、`1.5`、`14pt`。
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

fn not_empty(value: &str) -> Result<String, CommandError> {
    if value.trim().is_empty() {
        Err(bad("字体名", value))
    } else {
        Ok(value.to_string())
    }
}

/// `normal`、`bold` 或 1–1000 的数字。
fn weight(value: &str) -> Result<String, CommandError> {
    let numeric = value.parse::<u32>().is_ok_and(|n| (1..=1000).contains(&n));
    if value == "normal" || value == "bold" || numeric {
        Ok(value.to_string())
    } else {
        Err(bad("字重（normal、bold 或 1–1000）", value))
    }
}

fn opacity(value: &str) -> Result<String, CommandError> {
    match value.parse::<f64>() {
        Ok(n) if (0.0..=1.0).contains(&n) => Ok(value.to_string()),
        _ => Err(bad("不透明度（0 到 1）", value)),
    }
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

/// 带前缀的形状类 ID：接受短名或完整 ID，写完整 ID。
fn prefixed(value: &str, prefix: &str, names: &[&str], what: &str) -> Result<String, CommandError> {
    let short = value.strip_prefix(prefix).unwrap_or(value);
    one_of(short, names, what).map(|short| format!("{prefix}{short}"))
}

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

fn line_pattern(value: &str) -> Result<String, CommandError> {
    one_of(value, LINE_PATTERNS, "线型")
}

fn fill_pattern(value: &str) -> Result<String, CommandError> {
    one_of(
        value,
        &[
            "none",
            "solid",
            "solid-hand-drawn",
            "hachure",
            "hachure-left-hand",
            "hachure-thin",
            "crossing",
            "crossing-thin",
        ],
        "填充方式",
    )
}

fn text_transform(value: &str) -> Result<String, CommandError> {
    one_of(
        value,
        &["manual", "uppercase", "lowercase", "capitalize"],
        "大小写（manual 为不变）",
    )
}

fn text_align(value: &str) -> Result<String, CommandError> {
    one_of(value, &["left", "center", "right"], "对齐方式")
}

/// 已注册的主题形状（docs/format/03 §3.1）。只在字符串里见到的旧值不接受。
const TOPIC_SHAPES: &[&str] = &[
    "rect",
    "roundedRect",
    "underline",
    "circle",
    "ellipse",
    "ellipserect",
    "diamond",
    "parallelogram",
    "hexagon",
    "roundedhexagon",
    "ellipticrectangle",
    "singlebreakangle",
    "doubleunderline",
    "stack",
    "card",
    "shadowCard",
    "squareBracket",
    "roundBracket",
    "curlyBracket",
    "squareQuote",
    "singleBookQuote",
    "doubleBookQuote",
    "doubleQuote",
    "waterdrop",
    "star",
    "cutdiamond",
    "cutdiamond.compact",
    "shield",
    "fatLeftArrow",
    "fatRightArrow",
    "label",
    "bookmark",
    "simpleCloud",
    "heart",
    "decision",
    "manualInput",
    "predefinedProcess",
    "manualOperation",
    "database",
    "document",
    "multiDocument",
    "delay",
    "data",
    "onPageReference",
    "offPageReference",
    "circle.compact",
    "waterdrop.compact",
    "ellipserect.compact",
    "bookmark.compact",
    "star.compact",
    "simpleCloud.compact",
    "label.compact",
    "heart.compact",
    "fatLeftArrow.compact",
    "fatRightArrow.compact",
    "decision.compact",
    "shield.compact",
    "circle.double",
    "flag",
    "trapezoid",
    "trapezoid.inverse",
];

fn topic_shape(value: &str) -> Result<String, CommandError> {
    prefixed(value, "org.xmind.topicShape.", TOPIC_SHAPES, "主题形状")
}

/// 已注册的分支连线（docs/format/03 §3.3），不含由结构自动使用的内部值。
fn branch_shape(value: &str) -> Result<String, CommandError> {
    prefixed(
        value,
        "org.xmind.branchConnection.",
        &[
            "roundedElbow",
            "elbow",
            "straight",
            "curve",
            "bight",
            "fold",
            "roundedfold",
            "brace",
        ],
        "分支线形状",
    )
}

/// 已注册的箭头（docs/format/03 §3.2）。
fn arrow(value: &str) -> Result<String, CommandError> {
    prefixed(
        value,
        "org.xmind.arrowShape.",
        &[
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
        ],
        "箭头",
    )
}

/// 标注的形状写在 callout-shape-class 里，取值换成标注专用 ID（docs/format/02 §8）。
fn callout_shape(value: &str) -> Result<String, CommandError> {
    let name = match value {
        "roundedRect" => "roundedRect",
        "rect" => "rectangle",
        "ellipse" => "ellipse",
        other => {
            return Err(CommandError::BadArgs(format!(
                "{other} 不是标注形状，可用：roundedRect、rect、ellipse"
            )));
        }
    };
    Ok(format!("org.xmind.calloutTopicShape.balloon.{name}"))
}

fn is_callout(session: &Session, key: TopicKey) -> bool {
    primary_class(session, key) == Some("calloutTopic")
}

/// 按 `value` 参数设置或清除一个样式键。
fn set_value(
    session: &mut Session,
    args: &Args,
    prop: &str,
    check: Check,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let value = text(args, "value").map(check).transpose()?;
    set_style(session, Owner::Topic(key), prop, value.clone())?;
    Ok(json!({ "value": value }))
}

macro_rules! setter {
    ($($name:ident => $prop:literal, $check:path;)*) => {$(
        pub(super) fn $name(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
            set_value(session, args, $prop, $check)
        }
    )*};
}

setter! {
    font_family => "fo:font-family", not_empty;
    font_size => "fo:font-size", positive_length;
    text_transform_cmd => "fo:text-transform", text_transform;
    text_align_cmd => "fo:text-align", text_align;
    text_color => "fo:color", hex_color;
    fill_pattern_cmd => "fill-pattern", fill_pattern;
    border_color => "border-line-color", color;
    border_width => "border-line-width", length;
    border_pattern => "border-line-pattern", line_pattern;
    branch_shape_cmd => "line-class", branch_shape;
    branch_color => "line-color", color;
    branch_pattern => "line-pattern", line_pattern;
    branch_end_arrow => "arrow-end-class", arrow;
}

/// 字重；`italic` 同时决定是否斜体（面板里「粗体斜体」这类选项是两者组合）。
pub(super) fn font_weight(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let result = set_value(session, args, "fo:font-weight", weight)?;
    if let Some(on) = flag(args, "italic") {
        let key = required_topic(session, args, "topic")?;
        set_italic(session, key, on)?;
    }
    Ok(result)
}

/// 主题形状。标注主题的形状另有一套，请用 style.callout.shape。
pub(super) fn shape(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    if is_callout(session, key) {
        return Err(CommandError::BadArgs(
            "标注主题的形状请用 style.callout.shape".into(),
        ));
    }
    set_value(session, args, "shape-class", topic_shape)
}

pub(super) fn callout_shape_cmd(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    if !is_callout(session, key) {
        return Err(CommandError::BadArgs("只有标注主题能用标注形状".into()));
    }
    set_value(session, args, "callout-shape-class", callout_shape)
}

/// 填充颜色，可同时设不透明度。
pub(super) fn fill_color(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let result = set_value(session, args, "svg:fill", color)?;
    if let Some(value) = text(args, "opacity") {
        let key = required_topic(session, args, "topic")?;
        set_style(
            session,
            Owner::Topic(key),
            "svg:opacity",
            Some(opacity(value)?),
        )?;
    }
    Ok(result)
}

// ---- 开关类：粗体、斜体、下划线、删除线 ----
//
// 不填 enabled 时按主题当前的有效样式（自身样式，其次画布风格）切换。
// 关闭时写 normal / none；如果画布风格本来就满足，只去掉主题自己的设置。
// 写 bold 还是数字字重未经原版确认。

fn is_bold(value: Option<&str>) -> bool {
    value.is_some_and(|v| v == "bold" || v.parse::<u32>().is_ok_and(|n| n >= 600))
}

fn is_italic(value: Option<&str>) -> bool {
    value == Some("italic")
}

fn set_italic(session: &mut Session, key: TopicKey, on: bool) -> Result<bool, CommandError> {
    let value = if on { "italic" } else { "normal" };
    style_toward(session, key, "fo:font-style", value.into(), move |v| {
        is_italic(v) == on
    })
}

fn toggle(
    session: &mut Session,
    args: &Args,
    prop: &str,
    is_on: fn(Option<&str>) -> bool,
    on_value: &str,
    off_value: &str,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let current = is_on(effective_style(session, key, prop)?.as_deref());
    let enabled = flag(args, "enabled").unwrap_or(!current);
    let value = if enabled { on_value } else { off_value };
    style_toward(session, key, prop, value.into(), move |v| {
        is_on(v) == enabled
    })?;
    Ok(json!({ "enabled": enabled }))
}

pub(super) fn bold(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    toggle(session, args, "fo:font-weight", is_bold, "bold", "normal")
}

pub(super) fn italic(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    toggle(
        session,
        args,
        "fo:font-style",
        is_italic,
        "italic",
        "normal",
    )
}

const UNDERLINE: &str = "underline";
const STRIKE: &str = "line-through";

fn decorations(value: Option<&str>) -> (bool, bool) {
    let words: Vec<&str> = value.unwrap_or("none").split_whitespace().collect();
    (words.contains(&UNDERLINE), words.contains(&STRIKE))
}

fn decoration_text(underline: bool, strike: bool) -> &'static str {
    match (underline, strike) {
        (false, false) => "none",
        (true, false) => "underline",
        (false, true) => "line-through",
        (true, true) => "line-through underline",
    }
}

/// 下划线和删除线共用 fo:text-decoration，改一个保留另一个。
fn toggle_decoration(
    session: &mut Session,
    args: &Args,
    underline_part: bool,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let prop = "fo:text-decoration";
    let (underline, strike) = decorations(effective_style(session, key, prop)?.as_deref());
    let current = if underline_part { underline } else { strike };
    let enabled = flag(args, "enabled").unwrap_or(!current);
    let wanted = if underline_part {
        (enabled, strike)
    } else {
        (underline, enabled)
    };
    let value = decoration_text(wanted.0, wanted.1);
    style_toward(session, key, prop, value.into(), move |v| {
        decorations(v) == wanted
    })?;
    Ok(json!({ "enabled": enabled }))
}

pub(super) fn underline(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    toggle_decoration(session, args, true)
}

pub(super) fn strikethrough(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    toggle_decoration(session, args, false)
}

// ---- 快速样式、重设样式 ----

/// 快速样式对应的用户类别（docs/inventory/04 §2）：极其重要、重要、删去。
const PRESETS: [(&str, &str); 3] = [
    ("important", "importantTopic"),
    ("minor", "minorTopic"),
    ("expired", "expiredTopic"),
];

/// 快速样式：在 `class` 里换上对应的类别，其他类别保留。外观由画布风格决定。
/// 没有 class 字段的主题写成只有这个类别（是否要带 `topic` 未经原版确认）。
pub(super) fn preset(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let chosen = text(args, "value").unwrap_or_default();
    let class = match chosen {
        "default" => None,
        other => Some(
            PRESETS
                .iter()
                .find(|(name, _)| *name == other)
                .map(|(_, class)| *class)
                .ok_or_else(|| {
                    CommandError::BadArgs(
                        "快速样式取 default、important（极其重要）、minor（重要）、expired（删去）"
                            .into(),
                    )
                })?,
        ),
    };
    let owner = Owner::Topic(key);
    let mut words: Vec<String> = match field(session, owner, "class") {
        None => Vec::new(),
        Some(Value::String(s)) => s.split_whitespace().map(str::to_string).collect(),
        Some(_) => return Err(unknown_shape("class")),
    };
    words.retain(|w| !PRESETS.iter().any(|(_, c)| c == w));
    if let Some(class) = class {
        words.push(class.into());
    }
    let value = (!words.is_empty()).then(|| Value::String(words.join(" ")));
    set_field(session, owner, "class", value)?;
    Ok(Value::Null)
}

/// 重设样式：去掉主题自己的全部样式，回到画布风格。快速样式类别不动。
pub(super) fn reset_style(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let changed = set_field(session, Owner::Topic(key), "style", None)?;
    Ok(json!({ "changed": changed }))
}

/// 主题样式可拷贝属性白名单（仅字符串值）
const COPY_STYLE_PROPS: &[&str] = &[
    "fo:font-family",
    "fo:font-size",
    "fo:font-weight",
    "fo:font-style",
    "fo:text-decoration",
    "fo:text-transform",
    "fo:text-align",
    "fo:color",
    "callout-shape-class",
    "shape-class",
    "svg:fill",
    "svg:opacity",
    "fill-pattern",
    "border-line-color",
    "border-line-width",
    "border-line-pattern",
    "line-class",
    "line-color",
    "line-pattern",
    "arrow-end-class",
];

fn copyable(s: &Session, key: TopicKey) -> Result<Map<String, Value>, CommandError> {
    let mut out = Map::new();
    let Some(style) = field(s, Owner::Topic(key), "style") else {
        return Ok(out);
    };
    let style = style.as_object().ok_or_else(|| unknown_shape("style"))?;
    let Some(props) = style.get("properties") else {
        return Ok(out);
    };
    let props = props
        .as_object()
        .ok_or_else(|| unknown_shape("style.properties"))?;
    for prop in COPY_STYLE_PROPS {
        if let Some(v) = props.get(*prop) {
            out.insert(
                prop.to_string(),
                v.as_str().ok_or_else(|| unknown_shape(prop))?.into(),
            );
        }
    }
    Ok(out)
}

/// 复制主题样式到内部剪贴板。
///
/// 仅拷贝白名单中主题自身明确设置的字符串属性；
/// 不拷贝样式 id、未知属性、class、主题内容或继承样式。
/// 空样式同样有效。成功才替换。
pub(super) fn copy_style(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let copyable = copyable(s, key)?;
    s.style_clipboard = Some(copyable.clone());
    Ok(json!({ "properties": copyable }))
}

pub(super) fn paste_style(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let keys = targets(s, args)?;
    let clip = match &s.style_clipboard {
        Some(c) => c.clone(),
        None => return Err(CommandError::BadArgs("剪贴板中没有样式".to_string())),
    };
    apply_style(s, keys, clip)
}

fn apply_style(
    s: &mut Session,
    keys: Vec<TopicKey>,
    clip: Map<String, Value>,
) -> Result<Value, CommandError> {
    let mut changed = 0usize;
    for key in keys {
        let existing = copyable(s, key)?;
        let is_co = is_callout(s, key);
        if is_co && clip.contains_key("shape-class") {
            return Err(CommandError::BadArgs(
                "标注不能使用普通主题形状".to_string(),
            ));
        }
        if !is_co && clip.contains_key("callout-shape-class") {
            return Err(CommandError::BadArgs(
                "普通主题不能使用标注形状".to_string(),
            ));
        }
        if existing == clip {
            continue;
        }
        let style_opt = object_field(s, Owner::Topic(key), "style")?;
        let mut map = match style_opt {
            Some(m) => m,
            None => {
                let mut m = Map::new();
                m.insert("id".to_string(), Value::String(s.fresh_id()));
                m
            }
        };
        let props = map
            .entry("properties")
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .ok_or_else(|| unknown_shape("style.properties"))?;
        // 只替换能从目标中拷贝的属性，保留其余属性和样式元数据。
        for name in existing.keys() {
            if !clip.contains_key(name) {
                props.shift_remove(name);
            }
        }
        for (k, v) in &clip {
            props.insert(k.clone(), v.clone());
        }
        let clear = props.is_empty() && map.keys().all(|k| k == "id" || k == "properties");
        if set_field(
            s,
            Owner::Topic(key),
            "style",
            (!clear).then_some(Value::Object(map)),
        )? {
            changed += 1;
        }
    }
    Ok(json!({"changed": changed}))
}

pub(super) fn update_same_level(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let clip = copyable(s, key)?;
    let keys = super::selection::level_keys(s, key)?;
    let others: Vec<TopicKey> = keys.into_iter().filter(|k| *k != key).collect();
    apply_style(s, others, clip)
}

pub(super) fn update_same_type(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let clip = copyable(s, key)?;
    let cls = primary_class(s, key).ok_or_else(|| CommandError::BadArgs("未知主题类别".into()))?;
    let page = s
        .doc()
        .sheet_of(key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    let root = s.doc().sheets()[page].root;
    let mut targets = Vec::new();
    for tk in s.doc().walk(root) {
        if tk == key {
            continue;
        }
        if primary_class(s, tk) == Some(cls) {
            targets.push(tk);
        }
    }
    apply_style(s, targets, clip)
}

pub(super) fn update_subtopics(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let clip = copyable(s, key)?;
    let keys = super::selection::descendant_keys(s, key);
    apply_style(s, keys, clip)
}

pub(super) fn font_size_up(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    shift_font_size(s, args, 1.0)
}

pub(super) fn font_size_down(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    shift_font_size(s, args, -1.0)
}

// 原版步长待测。按同一份画布快照解析内置字号，避免多选时逐个重算整张图。
fn shift_font_size(s: &mut Session, args: &Args, delta: f64) -> Result<Value, CommandError> {
    let keys = targets(s, args)?;
    let index = keys
        .first()
        .and_then(|&key| s.doc().sheet_of(key))
        .ok_or_else(|| CommandError::BadArgs("没有选中主题".into()))?;
    let styles = mm_style::resolve(s.doc(), index).ok_or(mm_model::ModelError::NoSuchSheet)?;
    let prop = "fo:font-size";
    for &key in &keys {
        let current = match effective_style(s, key, prop)? {
            Some(v) => length_value(&v).ok_or_else(|| bad("字号", &v))?,
            None => f64::from(
                styles
                    .topic(key)
                    .ok_or(mm_model::ModelError::NoSuchTopic)?
                    .font_size,
            ),
        };
        let next = current + delta;
        let valid = |size: f32| size.is_finite() && size > 0.0;
        if !valid(current as f32) || !valid(next as f32) || next as f32 == current as f32 {
            return Err(CommandError::BadArgs(
                "字号须为正数且调整后有实际变化".into(),
            ));
        }
        set_style(s, Owner::Topic(key), prop, Some(format!("{next}pt")))?;
    }
    Ok(json!({"count":keys.len()}))
}
