//! 自动布局。
//!
//! 输入是文档和一个量字接口，输出是每个主题的矩形和连线，不依赖窗口和显卡。
//! 桌面端接入真实字体排版时只需要换掉 [`TextMeasurer`] 的实现。
//!
//! 每种结构是 [`Structure`] 的一个取值，对应一个独立的排布函数。
//! 新增结构只需要加一个取值、一个函数，并在 [`Structure::from_class`] 里登记名称。

mod draw;
mod tidy;

pub use draw::{Connector, Outline, connector, outline};
use mm_model::{Document, TopicKey};
pub use mm_style::{Align, Color, Kind, LineClass, Shape, TopicStyle};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Size {
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn center_y(&self) -> f32 {
        self.y + self.h / 2.0
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    fn union(&self, other: &Rect) -> Rect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Rect {
            x,
            y,
            w: self.right().max(other.right()) - x,
            h: self.bottom().max(other.bottom()) - y,
        }
    }
}

/// 量一段文字占多大。布局只通过它了解字体。
pub trait TextMeasurer {
    fn measure(&self, text: &str, font_size: f32) -> Size;
}

/// 不读字体的估算：中日韩文字和表情按一个字宽，其余按 0.56 个字宽。
/// 用于无界面运行和测试，结果稳定，但和真实排版有出入。
pub struct EstimateMeasurer;

impl TextMeasurer for EstimateMeasurer {
    fn measure(&self, text: &str, font_size: f32) -> Size {
        let mut lines = 0usize;
        let mut widest = 0.0f32;
        for line in text.split('\n') {
            lines += 1;
            let width: f32 = line
                .chars()
                .map(|c| if (c as u32) >= 0x2E80 { 1.0 } else { 0.56 })
                .sum();
            widest = widest.max(width);
        }
        Size {
            w: widest * font_size,
            h: lines.max(1) as f32 * font_size * 1.4,
        }
    }
}

/// 布局用到的间距和字号。
#[derive(Clone, Debug, PartialEq)]
pub struct Metrics {
    /// 按层级取字号，超出的层级用最后一个。
    pub font_sizes: Vec<f32>,
    pub pad_x: f32,
    pub pad_y: f32,
    /// 父主题和子主题之间的水平距离。
    pub level_gap: f32,
    /// 相邻兄弟子树之间的垂直距离。
    pub sibling_gap: f32,
    pub min_width: f32,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            font_sizes: vec![22.0, 16.0, 14.0],
            pad_x: 14.0,
            pad_y: 8.0,
            level_gap: 48.0,
            sibling_gap: 12.0,
            min_width: 36.0,
        }
    }
}

impl Metrics {
    pub fn font_size(&self, depth: usize) -> f32 {
        self.font_sizes
            .get(depth)
            .or(self.font_sizes.last())
            .copied()
            .unwrap_or(14.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Structure {
    /// 中心主题居中，分支分列左右。
    MindMap,
    /// 全部分支向右展开。
    LogicRight,
}

impl Structure {
    /// 已经实现的全部结构。
    pub const ALL: [Structure; 2] = [Structure::MindMap, Structure::LogicRight];

    /// 功能清单里的名称，对应清单项 `structure.<名称>`。
    pub fn name(self) -> &'static str {
        match self {
            Structure::MindMap => "mindMap",
            Structure::LogicRight => "logic.right",
        }
    }

    /// 按文件里的结构名称选择算法。第二个返回值为 `false` 表示这个结构还没实现，
    /// 暂时按思维导图显示。名称取自公开资料，尚未用原版样本逐个确认。
    pub fn from_class(class: Option<&str>) -> (Structure, bool) {
        match class {
            None
            | Some("org.xmind.ui.map")
            | Some("org.xmind.ui.map.unbalanced")
            | Some("org.xmind.ui.map.clockwise")
            | Some("org.xmind.ui.map.anticlockwise") => (Structure::MindMap, true),
            Some("org.xmind.ui.logic.right") => (Structure::LogicRight, true),
            Some(_) => (Structure::MindMap, false),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Center,
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub topic: TopicKey,
    pub rect: Rect,
    pub depth: usize,
    pub side: Side,
    pub font_size: f32,
    /// 文字到边框的距离。
    pub pad_x: f32,
    pub pad_y: f32,
    /// 算好的外观：填充、边框、文字、分支线。
    pub style: TopicStyle,
    /// 父主题在 `nodes` 里的下标。
    pub parent: Option<usize>,
    /// 因为折叠而没有显示的后代数量。
    pub hidden: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SheetLayout {
    pub structure: Structure,
    /// 文件要求的结构还没实现时，这里是它的名称。
    pub unsupported_structure: Option<String>,
    /// 先序排列，中心主题在第一个。
    pub nodes: Vec<Placed>,
    pub bounds: Rect,
    /// 画布背景色。
    pub background: Color,
    /// 文件没有带主题配色，用的是本软件自己的默认外观。
    pub builtin_theme: bool,
    /// 概要、标注、自由主题目前不参与布局，这里是被跳过的数量。
    pub skipped_aux: usize,
}

/// 排布一张画布。画布序号无效时返回 `None`。
pub fn layout_sheet(
    doc: &Document,
    sheet: usize,
    measurer: &dyn TextMeasurer,
    metrics: &Metrics,
) -> Option<SheetLayout> {
    let root = doc.sheets().get(sheet)?.root;
    let class = doc.topic(root)?.structure.as_deref();
    let (structure, supported) = Structure::from_class(class);

    let styles = mm_style::resolve(doc, sheet)?;
    let mut tree = tidy::measure(doc, root, measurer, metrics, &styles);
    match structure {
        Structure::MindMap => tidy::arrange_mind_map(&mut tree, metrics),
        Structure::LogicRight => tidy::arrange_logic_right(&mut tree, metrics),
    }

    let bounds = tree
        .nodes
        .iter()
        .map(|n| n.rect)
        .reduce(|a, b| a.union(&b))
        .unwrap_or_default();
    Some(SheetLayout {
        structure,
        unsupported_structure: (!supported).then(|| class.unwrap_or_default().to_string()),
        nodes: tree.nodes,
        bounds,
        background: styles.background,
        builtin_theme: styles.builtin_theme,
        skipped_aux: tree.skipped_aux,
    })
}

impl Placed {
    /// 分支线接在主题的哪个高度：下划线式的主题接在下划线上，其余接在中线。
    pub fn anchor_y(&self) -> f32 {
        match self.style.shape {
            Shape::Underline => self.rect.bottom(),
            _ => self.rect.center_y(),
        }
    }
}

/// 文字到边框的距离。文件带主题配色时用原版各类主题的内边距，
/// 否则用本软件默认外观的间距。数值来自 docs/format/05，未经原版样本核对。
pub(crate) fn padding(style: &TopicStyle, builtin_theme: bool, metrics: &Metrics) -> (f32, f32) {
    if builtin_theme {
        return (metrics.pad_x, metrics.pad_y);
    }
    match style.kind {
        Kind::Central => (29.0, 15.0),
        Kind::Main => (18.0, 10.0),
        Kind::Sub | Kind::Callout => (6.0, 6.0),
        Kind::Floating => (11.0, 11.0),
        Kind::Summary => (12.0, 6.0),
    }
}
