//! 样式计算。
//!
//! 文件里每个主题只记录用户改过的样式，其余来自画布的 `theme`。这里按
//! `docs/format/03-样式与主题.md` 的层叠规则，算出每个主题最终的填充、边框、文字和
//! 分支线外观，布局和绘制都读这份结果。
//!
//! 层叠顺序（高到低）：主题自身的 style → theme.global → 主题 class 指定的类别 →
//! 多分支配色 → 按层级的默认类别（levelN、centralTopic/mainTopic/subTopic 等）→
//! 「没写就跟随」的几个键 → 按类别的兜底表（`fallback.rs`）→ 内置常量。
//! 这套规则来自对原版的盘点。分支主题底色、子主题形状和中心连线在原版样本的
//! 缩略图上核对过（`cargo xtask compare`），其余尚未逐项核对。

mod color;
mod fallback;
mod theme;
pub use theme::builtin as builtin_theme;

pub use color::Color;

use mm_model::{Document, Slot, TopicKey};
use serde_json::Value;
use std::collections::HashMap;

/// 主题的外形。还不会画的形状归入 [`Shape::Other`]，按圆角矩形画。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Rect,
    RoundedRect,
    /// 只有一条下划线，没有边框和填充。
    Underline,
    Ellipse,
    /// 两端半圆的长条。
    Pill,
    Diamond,
    Hexagon,
    Parallelogram,
    Other,
}

impl Shape {
    fn parse(id: &str) -> Shape {
        match id.strip_prefix("org.xmind.topicShape.").unwrap_or(id) {
            "rect" => Shape::Rect,
            "roundedRect" => Shape::RoundedRect,
            "underline" | "doubleunderline" => Shape::Underline,
            "ellipse" | "circle" => Shape::Ellipse,
            "ellipserect" | "ellipticrectangle" => Shape::Pill,
            "diamond" => Shape::Diamond,
            "hexagon" | "roundedhexagon" => Shape::Hexagon,
            "parallelogram" => Shape::Parallelogram,
            _ => Shape::Other,
        }
    }
}

/// 分支线的走法。还不会画的归入 [`LineClass::Other`]，按曲线画。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineClass {
    Curve,
    Straight,
    Elbow,
    RoundedElbow,
    Other,
}

impl LineClass {
    fn parse(id: &str) -> LineClass {
        match id.strip_prefix("org.xmind.branchConnection.").unwrap_or(id) {
            "curve" | "bight" => LineClass::Curve,
            "straight" => LineClass::Straight,
            "elbow" | "fold" => LineClass::Elbow,
            "roundedElbow" | "roundedfold" => LineClass::RoundedElbow,
            _ => LineClass::Other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// 主题在样式上的类别，决定它默认取 theme 里的哪一组属性。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Central,
    Main,
    Sub,
    Floating,
    Summary,
    Callout,
}

impl Kind {
    pub fn class(self) -> &'static str {
        match self {
            Kind::Central => "centralTopic",
            Kind::Main => "mainTopic",
            Kind::Sub => "subTopic",
            Kind::Floating => "floatingTopic",
            Kind::Summary => "summaryTopic",
            Kind::Callout => "calloutTopic",
        }
    }
}

/// 一个主题最终的外观。
#[derive(Clone, Debug, PartialEq)]
pub struct TopicStyle {
    pub kind: Kind,
    pub shape: Shape,
    /// 文件里的形状 ID。`shape` 为 [`Shape::Other`] 时用它说明是哪个形状没实现。
    pub shape_id: String,
    /// `None` 表示不填充。
    pub fill: Option<Color>,
    pub border_color: Option<Color>,
    pub border_width: f32,
    pub text_color: Color,
    pub font_size: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub align: Align,
    /// 从父主题连到本主题的分支线。
    pub line_color: Color,
    pub line_width: f32,
    /// 本主题连向子主题的线怎么走。
    pub line_class: LineClass,
}

/// 一张画布上全部主题的外观。
#[derive(Clone, Debug)]
pub struct SheetStyles {
    pub background: Color,
    /// 文件没有带 theme，用的是本软件自己的默认外观。
    pub builtin_theme: bool,
    topics: HashMap<TopicKey, TopicStyle>,
}

impl SheetStyles {
    pub fn topic(&self, key: TopicKey) -> Option<&TopicStyle> {
        self.topics.get(&key)
    }

    pub fn len(&self) -> usize {
        self.topics.len()
    }

    pub fn is_empty(&self) -> bool {
        self.topics.is_empty()
    }
}

fn properties(holder: Option<&Value>) -> Option<&serde_json::Map<String, Value>> {
    holder?.get("properties")?.as_object()
}

/// 样式值在文件里几乎都是字符串，个别是数字或布尔，统一成字符串再解析。
fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// 解析长度：`"14pt"`、`"14"`、`"1.5px"` 都取前面的数字。
fn length(value: &str) -> Option<f32> {
    let digits: String = value
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
        .collect();
    digits.parse().ok().filter(|v: &f32| v.is_finite())
}

struct Cascade<'a> {
    theme: &'a Value,
    map: Option<&'a serde_json::Map<String, Value>>,
    sheet_style: Option<&'a serde_json::Map<String, Value>>,
    multi_colors: Vec<Color>,
    /// theme 带 `colorThemeId`。旧文件没有，这时底色和字色没写就查兜底表。
    has_color_theme: bool,
    /// 自动挑文字颜色时的候选色（没有多分支配色时用）。
    text_candidates: Vec<Color>,
}

/// theme 里没写时直接当作「跟随」的键（`docs/format/03` §5.5.1）。
const INHERIT_WHEN_MISSING: &[&str] = &[
    "line-width",
    "line-color",
    "line-pattern",
    "border-line-width",
    "border-line-color",
    "border-line-pattern",
    "svg:fill",
    "fo:color",
];

impl<'a> Cascade<'a> {
    /// 画布属性：画布自己的 style 优先，其次 theme.map。
    fn map_value(&self, key: &str) -> Option<String> {
        self.sheet_style
            .and_then(|p| p.get(key))
            .or_else(|| self.map.and_then(|p| p.get(key)))
            .and_then(text)
    }

    fn class_value(&self, class: &str, key: &str) -> Option<String> {
        properties(self.theme.get(class))
            .and_then(|p| p.get(key))
            .and_then(text)
    }

    /// 按层叠顺序找一个属性。`preset` 是多分支配色这类派生值，排在用户类别之后、
    /// 默认类别之前。
    fn lookup(
        &self,
        own: Option<&serde_json::Map<String, Value>>,
        user_classes: &[&str],
        default_classes: &[String],
        kind: Kind,
        key: &str,
        preset: Option<String>,
    ) -> Option<String> {
        own.and_then(|p| p.get(key))
            .and_then(text)
            .or_else(|| self.class_value("global", key))
            .or_else(|| user_classes.iter().find_map(|c| self.class_value(c, key)))
            .or(preset)
            .or_else(|| {
                default_classes
                    .iter()
                    .find_map(|c| self.class_value(c, key))
            })
            .or_else(|| {
                self.inherits_when_missing(kind, key)
                    .then(|| "inherited".into())
            })
            .or_else(|| {
                user_classes
                    .iter()
                    .copied()
                    .chain([kind.class()])
                    .find_map(|c| fallback::value(c, key))
                    .map(str::to_string)
            })
    }

    /// 这个键在 theme 里没写时，是不是直接跟随（而不去查兜底表）。
    fn inherits_when_missing(&self, kind: Kind, key: &str) -> bool {
        if !INHERIT_WHEN_MISSING.contains(&key) {
            return false;
        }
        let exempt = match key {
            "line-width" | "line-color" | "line-pattern" => kind == Kind::Central,
            "svg:fill" => !self.has_color_theme || self.multi_colors.is_empty(),
            "fo:color" => !self.has_color_theme,
            _ => false,
        };
        !exempt
    }
}

struct Pending {
    key: TopicKey,
    kind: Kind,
    depth: usize,
    /// 所在的主分支在中心主题下的序号，用来取多分支配色。
    branch: Option<usize>,
    parent: Option<TopicKey>,
}

/// 算出一张画布上全部主题的外观。画布序号无效时返回 `None`。
pub fn resolve(doc: &Document, sheet: usize) -> Option<SheetStyles> {
    let entry = doc.sheets().get(sheet)?;
    let builtin = theme::builtin();
    let file_theme = entry.extra.get("theme").filter(|t| t.is_object());
    let theme = file_theme.unwrap_or(&builtin);
    let mut cascade = Cascade {
        theme,
        map: properties(theme.get("map")),
        sheet_style: properties(entry.extra.get("style")),
        multi_colors: Vec::new(),
        has_color_theme: theme.get("colorThemeId").is_some_and(|id| !id.is_null()),
        text_candidates: Vec::new(),
    };
    let colors = |key: &str| -> Vec<Color> {
        cascade
            .map_value(key)
            .map(|list| list.split_whitespace().filter_map(Color::parse).collect())
            .unwrap_or_default()
    };
    let (multi, list) = (colors("multi-line-colors"), colors("color-list"));
    cascade.text_candidates = match (list.is_empty(), multi.is_empty()) {
        (false, _) => list,
        (true, false) => multi.clone(),
        (true, true) => vec![Color::WHITE, Color::BLACK],
    };
    cascade.multi_colors = multi;
    let background = cascade
        .map_value("svg:fill")
        .and_then(|v| Color::parse(&v))
        .unwrap_or(Color::WHITE);

    let mut topics: HashMap<TopicKey, TopicStyle> = HashMap::new();
    let mut stack = vec![Pending {
        key: entry.root,
        kind: Kind::Central,
        depth: 0,
        branch: None,
        parent: None,
    }];
    while let Some(item) = stack.pop() {
        let Some(topic) = doc.topic(item.key) else {
            continue;
        };
        let style = {
            let parent = item.parent.and_then(|key| topics.get(&key));
            compute(&cascade, topic, &item, parent, background)
        };
        topics.insert(item.key, style);

        for (index, child) in topic.children().iter().enumerate() {
            stack.push(Pending {
                key: *child,
                kind: if item.depth == 0 {
                    Kind::Main
                } else {
                    Kind::Sub
                },
                depth: item.depth + 1,
                branch: item.branch.or((item.depth == 0).then_some(index)),
                parent: Some(item.key),
            });
        }
        for group in topic.aux() {
            let kind = match group.kind.as_str() {
                "detached" => Kind::Floating,
                "summary" => Kind::Summary,
                "callout" => Kind::Callout,
                _ => Kind::Sub,
            };
            for child in &group.items {
                stack.push(Pending {
                    key: *child,
                    kind,
                    depth: item.depth + 1,
                    branch: item.branch,
                    parent: Some(item.key),
                });
            }
        }
    }

    Some(SheetStyles {
        background,
        builtin_theme: file_theme.is_none(),
        topics,
    })
}

fn compute(
    cascade: &Cascade<'_>,
    topic: &mm_model::Topic,
    item: &Pending,
    parent: Option<&TopicStyle>,
    background: Color,
) -> TopicStyle {
    debug_assert!(matches!(topic.slot(), Slot::Attached | Slot::Aux(_)));
    let own = properties(topic.extra.get("style"));
    let class_attr = topic
        .extra
        .get("class")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let user_classes: Vec<&str> = class_attr
        .split_whitespace()
        .filter(|c| *c != "topic")
        .collect();
    let mut default_classes = Vec::new();
    let level = format!("level{}", item.depth);
    if item.kind == Kind::Sub && cascade.theme.get(&level).is_some() {
        default_classes.push(level);
    }
    default_classes.push(item.kind.class().to_string());

    let get =
        |key: &str| cascade.lookup(own, &user_classes, &default_classes, item.kind, key, None);
    let inherited = |value: &Option<String>| value.as_deref() == Some("inherited");

    // 分支线：主分支可以取多分支配色，其余默认沿用父主题的。
    let multi = (item.kind == Kind::Main)
        .then(|| {
            item.branch
                .filter(|_| !cascade.multi_colors.is_empty())
                .map(|i| cascade.multi_colors[i % cascade.multi_colors.len()])
        })
        .flatten();
    let line_color_raw = cascade.lookup(
        own,
        &user_classes,
        &default_classes,
        item.kind,
        "line-color",
        multi.map(Color::to_hex),
    );
    let line_color = match &line_color_raw {
        Some(value) if value != "inherited" => Color::parse(value),
        _ => None,
    }
    .or(parent.map(|p| p.line_color))
    .unwrap_or(Color::BLACK);
    let line_width_raw = get("line-width");
    let line_width = line_width_raw
        .as_deref()
        .filter(|_| !inherited(&line_width_raw))
        .and_then(length)
        .or(parent.map(|p| p.line_width))
        .unwrap_or(1.0);
    let line_class = get("line-class")
        .map(|id| LineClass::parse(&id))
        .unwrap_or(LineClass::RoundedElbow);

    let shape_id = get("shape-class").unwrap_or_else(|| "org.xmind.topicShape.roundedRect".into());
    let shape = Shape::parse(&shape_id);

    let fill_raw = get("svg:fill");
    let fill = match fill_raw.as_deref() {
        // 跟随线色：主分支直接用线色；更深的层级在多分支配色下用两成不透明的线色。
        // 其余类别跟随时原版画成什么没查清，按不填充处理（未经原版确认）。
        Some("inherited") => match item.kind {
            Kind::Main => Some(line_color),
            Kind::Sub if cascade.multi_colors.is_empty() => Some(line_color),
            Kind::Sub => Some(line_color.over(background).with_alpha(0.2)),
            _ => None,
        },
        Some("none") => None,
        Some(value) => Color::parse(value),
        None => Some(Color::WHITE),
    }
    .filter(|_| get("fill-pattern").as_deref() != Some("none") && shape != Shape::Underline);

    let border_raw = get("border-line-color");
    let border_color = match border_raw.as_deref() {
        Some("inherited") => Some(line_color),
        Some("none") => None,
        Some(value) => Color::parse(value),
        None => Some(Color::BLACK),
    };
    let border_width_raw = get("border-line-width");
    let border_width = match border_width_raw.as_deref() {
        Some("inherited") => line_width,
        Some(value) => length(value).unwrap_or(1.0),
        None => 1.0,
    };
    let border_color = border_color
        .filter(|_| border_width > 0.0 && get("border-line-pattern").as_deref() != Some("none"));

    let text_raw = get("fo:color");
    let text_color = match text_raw.as_deref() {
        Some(value) if value != "inherited" => Color::parse(value),
        _ => None,
    }
    // 没有指定文字颜色时，挑一个和底色对比够强的。
    .unwrap_or_else(|| {
        let under = fill.map_or(background, |f| f.over(background));
        let shade;
        let candidates: &[Color] = match item.kind {
            _ if cascade.multi_colors.is_empty() => &cascade.text_candidates,
            Kind::Main => &[Color::WHITE, Color::BLACK],
            Kind::Sub => {
                shade = [Color::WHITE, line_color.with_lightness(0.2)];
                &shade
            }
            _ => &cascade.text_candidates,
        };
        Color::readable_on(under, candidates)
    });

    let weight = get("fo:font-weight").unwrap_or_default();
    let decoration = get("fo:text-decoration").unwrap_or_default();
    TopicStyle {
        kind: item.kind,
        shape,
        shape_id,
        fill,
        border_color,
        border_width,
        text_color,
        font_size: get("fo:font-size")
            .as_deref()
            .and_then(length)
            .filter(|size| *size > 0.0)
            .unwrap_or(12.0),
        bold: weight == "bold" || length(&weight).is_some_and(|w| w >= 600.0),
        italic: get("fo:font-style").as_deref() == Some("italic"),
        underline: decoration.contains("underline"),
        strike: decoration.contains("line-through"),
        align: match get("fo:text-align").as_deref() {
            Some("center") => Align::Center,
            Some("right") => Align::Right,
            _ => Align::Left,
        },
        line_color,
        line_width,
        line_class,
    }
}
