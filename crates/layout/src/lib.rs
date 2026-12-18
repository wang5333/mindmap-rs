//! 自动布局。
//!
//! 输入是文档和一个量字接口，输出是每个主题的矩形和连线，不依赖窗口和显卡。
//! 桌面端接入真实字体排版时只需要换掉 [`TextMeasurer`] 的实现。
//!
//! 每个主题按自己所属的结构给子主题排位，不同结构可以混用，做法见 `engine` 模块。

mod draw;
mod engine;
pub use engine::map_cuts;
mod marker;
mod numbering;
mod table;
pub(crate) use engine::spacing;
pub use table::{CellKind, TableCell};
mod tidy;

pub use draw::{Connector, Outline, Seg, outline};
pub use marker::{MarkerArt, Prim, marker_art};
use mm_model::{Document, TopicKey};
pub use mm_style::{Align, Color, Kind, LineClass, Shape, TopicStyle, builtin_theme};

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
    pub min_width: f32,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            font_sizes: vec![22.0, 16.0, 14.0],
            pad_x: 14.0,
            pad_y: 8.0,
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

/// 中心主题用的结构。子主题可以各自用别的结构，见 `engine`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Structure {
    /// 中心主题居中，分支分列左右。
    MindMap,
    /// 同上，右侧放几个主分支由文件指定。
    MindMapUnbalanced,
    LogicRight,
    LogicLeft,
    BraceRight,
    BraceLeft,
    OrgDown,
    OrgUp,
    TreeRight,
    TreeLeft,
    TreeRightUp,
    TreeLeftUp,
    TreeAlignedLeft,
    TreeAlignedRight,
    TreeAlignedLeftUp,
    TreeAlignedRightUp,
    /// 竖直时间轴，子主题在主干两侧交替。
    TimelineVertical,
    TimelineVerticalUp,
    /// 水平时间轴，子主题挂在轴上主题的上下。
    TimelineHorizontal,
    TimelineHorizontalRtl,
    /// 水平时间轴，子主题统一挂在轴线上方（离轴向上）。
    TimelineHorizontalUp,
    /// 水平时间轴，子主题统一挂在轴线下方（离轴向下）。
    TimelineHorizontalDown,
    /// 竖直时间轴，轴线穿过各个主题。
    TimelineThrough,
    TimelineThroughUp,
    /// 同上，轴上主题的子主题左右对称展开。
    TimelineSymmetric,
    TimelineSymmetricUp,
    /// 水平时间轴，主题在轴线上下交替。
    TimelineSided,
    TimelineSidedRtl,
    FishboneLeftHeaded,
    FishboneRightHeaded,
    /// 矩阵（按行），根是标题，子主题是主表头，孙主题按标签组合进列。
    Matrix,
    /// 矩阵（按列），行列与 Matrix 互换。
    MatrixColumn,
    /// 树型表格，标题在左。
    TreeTable,
    /// 树型表格，标题置顶。
    TreeTableTop,
    /// 树型表格，标题在右。
    TreeTableRight,
    /// 树型表格，标题在底。
    TreeTableBottom,
    /// 网格（标准）。
    Grid,
    /// 网格（头脑风暴，便签式）。
    GridBrainstorming,
}

impl Structure {
    /// 已经实现的全部结构。
    pub const ALL: [Structure; 38] = [
        Structure::MindMap,
        Structure::MindMapUnbalanced,
        Structure::LogicRight,
        Structure::LogicLeft,
        Structure::BraceRight,
        Structure::BraceLeft,
        Structure::OrgDown,
        Structure::OrgUp,
        Structure::TreeRight,
        Structure::TreeLeft,
        Structure::TreeRightUp,
        Structure::TreeLeftUp,
        Structure::TreeAlignedLeft,
        Structure::TreeAlignedRight,
        Structure::TreeAlignedLeftUp,
        Structure::TreeAlignedRightUp,
        Structure::TimelineVertical,
        Structure::TimelineVerticalUp,
        Structure::TimelineHorizontal,
        Structure::TimelineHorizontalRtl,
        Structure::TimelineHorizontalUp,
        Structure::TimelineHorizontalDown,
        Structure::TimelineThrough,
        Structure::TimelineThroughUp,
        Structure::TimelineSymmetric,
        Structure::TimelineSymmetricUp,
        Structure::TimelineSided,
        Structure::TimelineSidedRtl,
        Structure::FishboneLeftHeaded,
        Structure::FishboneRightHeaded,
        Structure::Matrix,
        Structure::MatrixColumn,
        Structure::TreeTable,
        Structure::TreeTableTop,
        Structure::TreeTableRight,
        Structure::TreeTableBottom,
        Structure::Grid,
        Structure::GridBrainstorming,
    ];

    /// 功能清单里的名称，对应清单项 `structure.<名称>`。
    pub fn name(self) -> &'static str {
        match self {
            Structure::MindMap => "mindMap",
            Structure::MindMapUnbalanced => "mindMap.unbalanced",
            Structure::LogicRight => "logic.right",
            Structure::LogicLeft => "logic.left",
            Structure::BraceRight => "brace.right",
            Structure::BraceLeft => "brace.left",
            Structure::OrgDown => "org.down",
            Structure::OrgUp => "org.up",
            Structure::TreeRight => "tree.right",
            Structure::TreeLeft => "tree.left",
            Structure::TreeRightUp => "tree.right.up",
            Structure::TreeLeftUp => "tree.left.up",
            Structure::TreeAlignedLeft => "tree.alignedLeft",
            Structure::TreeAlignedRight => "tree.alignedRight",
            Structure::TreeAlignedLeftUp => "tree.alignedLeft.up",
            Structure::TreeAlignedRightUp => "tree.alignedRight.up",
            Structure::TimelineVertical => "timeline.vertical",
            Structure::TimelineVerticalUp => "timeline.vertical.up",
            Structure::TimelineHorizontal => "timeline.horizontal",
            Structure::TimelineHorizontalRtl => "timeline.horizontal.rtl",
            Structure::TimelineHorizontalUp => "timeline.horizontal.up",
            Structure::TimelineHorizontalDown => "timeline.horizontal.down",
            Structure::TimelineThrough => "timeline.through",
            Structure::TimelineThroughUp => "timeline.through.up",
            Structure::TimelineSymmetric => "timeline.symmetric",
            Structure::TimelineSymmetricUp => "timeline.symmetric.up",
            Structure::TimelineSided => "timeline.sided",
            Structure::TimelineSidedRtl => "timeline.sided.rtl",
            Structure::FishboneLeftHeaded => "fishbone.leftHeaded",
            Structure::FishboneRightHeaded => "fishbone.rightHeaded",
            Structure::Matrix => "matrix",
            Structure::MatrixColumn => "matrix.column",
            Structure::TreeTable => "treeTable",
            Structure::TreeTableTop => "treeTable.top",
            Structure::TreeTableRight => "treeTable.right",
            Structure::TreeTableBottom => "treeTable.bottom",
            Structure::Grid => "grid",
            Structure::GridBrainstorming => "grid.brainstorming",
        }
    }
}

/// 方向。用在两处：子主题在父主题的哪一边，以及主题自己的子主题往哪边长。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Center,
    Left,
    Right,
    Down,
    Up,
}

/// 一条分支线。
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// 线连到的子主题在 `nodes` 里的下标。
    pub node: usize,
    pub color: Color,
    pub width: f32,
    pub shape: Connector,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub topic: TopicKey,
    pub rect: Rect,
    pub depth: usize,
    /// 在父主题的哪一边。树形图的子主题在父主题下方，这里记的是它向哪一侧伸出。
    pub side: Side,
    /// 自己的子主题往哪边长，折叠标记画在这一边。
    pub grow: Side,
    /// 普通子主题按文档顺序沿横轴排列时的前进方向，含祖先镜像。
    pub horizontal_order: Option<Side>,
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
    /// 标题文字占的位置，相对主题盒子的左上角。
    pub text: Rect,
    /// 标记，按文件里的顺序。排在前面的画在上层。
    pub markers: Vec<PlacedMarker>,
    pub image: Option<PlacedImage>,
    /// 编号文本和它在盒子里的位置（相对主题盒子左上角）。没有编号时为 `None`。
    pub numbering: Option<PlacedNumbering>,
    /// 附属主题类别（"summary" / "callout"）。普通主题为 `None`。
    /// 附属主题不占父主题的普通子主题位次，位置由概要/标注规则计算。
    pub aux: Option<String>,
    /// 富文本标题的段（attributedTitle），位置相对主题盒子左上角。
    /// 纯文本主题为 `None`。粗体的宽度修正在 TextMeasurer 能力之外，
    /// 量字按普通字重（如实简化，见 tidy.rs）。
    pub spans: Option<Vec<PlacedSpan>>,
    /// 「块」模式显示的笔记卡片（主题盒子下方），没有或不显示时为 `None`。
    pub note: Option<PlacedNote>,
    /// 主题内显示的任务信息行，未开启或无任务时为 `None`。
    pub task: Option<PlacedTask>,
    /// 本主题被 task.highlight 命令列入突出集合（渲染端画高亮底色）。
    pub highlighted: bool,
}

/// 富文本标题的一段。
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedSpan {
    pub text: String,
    pub rect: Rect,
    pub weight: Option<String>,
    pub color: Option<String>,
    pub font_size: f32,
}

/// 主题的编号。位置相对主题盒子的左上角，宽上限 300（docs/format/06 §1.1）。
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedNumbering {
    /// 编号全文，含 tiered 拼接的父级前缀。
    pub text: String,
    pub rect: Rect,
}

/// 主题上的一个标记。位置相对主题盒子的左上角。
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedMarker {
    pub id: String,
    pub x: f32,
    pub y: f32,
    /// 占一个边长为 `size` 的方格。
    pub size: f32,
}

/// 主题上的图片。位置相对主题盒子的左上角。
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedImage {
    /// 文件里写的来源，例如 `xap:resources/a.png`。
    pub src: String,
    pub rect: Rect,
}

impl PlacedImage {
    /// 图片在文件包里的条目名。来源是网址等别的写法时返回 `None`。
    pub fn entry(&self) -> Option<&str> {
        self.src.strip_prefix("xap:")
    }
}

/// 主题笔记的「块」显示。笔记是一张贴在主题盒子下方的小卡片，
/// 坐标相对主题盒子左上角；它不参与盒子自身尺寸的推导。
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedNote {
    /// 卡片矩形（相对主题盒子左上角，y 从盒子底边下方开始）。
    pub rect: Rect,
    /// 折行后的文本行（已经按卡片宽度截断/折行）。
    pub lines: Vec<String>,
    /// 一行的高度。
    pub line_height: f32,
    /// 文本起笔位置（相对主题盒子左上角）。
    pub text_x: f32,
    pub text_y: f32,
}

/// 主题内显示的任务信息行（`task.displayInTopic`）。坐标相对主题盒子左上角，
/// 这一行计入盒子高度。
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedTask {
    /// 整行文本，例如 `12-01 → 12-05 · 40% · 负责人A`。
    pub text: String,
    /// 行文本位置（相对主题盒子左上角）。
    pub rect: Rect,
    /// 任务状态：todo / done / cancelled（按文件原样记录，未核实值见 session 层说明）。
    pub status: Option<String>,
    /// 归一化进度 0.0–1.0。
    pub progress: Option<f32>,
    pub priority: Option<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SheetLayout {
    pub structure: Structure,
    /// 文件要求的结构还没实现时，这里是它的名称。
    pub unsupported_structure: Option<String>,
    /// 先序排列，中心主题在第一个。
    pub nodes: Vec<Placed>,
    /// 分支线。括号图里一个括号算两条，中间的子主题没有线。
    pub links: Vec<Link>,
    pub bounds: Rect,
    /// 画布背景色。
    pub background: Color,
    /// 文件没有带主题配色，用的是本软件自己的默认外观。
    pub builtin_theme: bool,
    /// 未排版的附属主题及其后代数量，包括缺少有效坐标的自由分支。
    pub skipped_aux: usize,
    /// 因为所属专区折叠（zones[].folded）而没有排版的主题及其后代数量。
    /// 语义见 `tidy`：成员子树整棵隐藏，根主题即使被 items 引用也绝不隐藏。
    pub zone_hidden: usize,
    /// 表格族（矩阵/树型表格/网格）的格线几何；其他结构为空。
    pub table_cells: Vec<TableCell>,
}

/// 排布一张画布。画布序号无效时返回 `None`。
pub fn layout_sheet(
    doc: &Document,
    sheet: usize,
    measurer: &dyn TextMeasurer,
    metrics: &Metrics,
) -> Option<SheetLayout> {
    layout_branch(doc, sheet, None, measurer, metrics)
}
/// 以指定分支为临时布局根，沿用画布样式。全图导出仍使用 layout_sheet。
pub fn layout_branch(
    doc: &Document,
    sheet: usize,
    branch: Option<TopicKey>,
    measurer: &dyn TextMeasurer,
    metrics: &Metrics,
) -> Option<SheetLayout> {
    let root = match branch {
        Some(key) if doc.is_live(key) && doc.sheet_of(key) == Some(sheet) => key,
        Some(_) => return None,
        None => doc.sheets().get(sheet)?.root,
    };
    let styles = mm_style::resolve(doc, sheet)?;
    let mut tree = tidy::measure(doc, root, measurer, metrics, &styles);
    let arranged = engine::arrange(doc, &mut tree);

    let bounds = tree
        .nodes
        .iter()
        .map(|n| n.rect)
        .reduce(|a, b| a.union(&b))
        .unwrap_or_default();
    Some(SheetLayout {
        structure: arranged.structure,
        unsupported_structure: arranged.unsupported,
        links: arranged.links,
        nodes: tree.nodes,
        bounds,
        background: styles.background,
        builtin_theme: styles.builtin_theme,
        skipped_aux: tree.skipped_aux,
        zone_hidden: tree.zone_hidden,
        table_cells: arranged.table_cells,
    })
}

impl Placed {
    /// 把相对主题盒子的矩形换成画布坐标。
    pub fn absolute(&self, inner: Rect) -> Rect {
        Rect {
            x: self.rect.x + inner.x,
            y: self.rect.y + inner.y,
            ..inner
        }
    }

    /// 折叠标记的圆心，`gap` 是它离主题边框多远。
    pub fn badge_center(&self, gap: f32) -> (f32, f32) {
        let center_x = self.rect.x + self.rect.w / 2.0;
        match self.grow {
            Side::Left => (self.rect.x - gap, self.anchor_y()),
            Side::Down => (center_x, self.rect.bottom() + gap),
            Side::Up => (center_x, self.rect.y - gap),
            _ => (self.rect.right() + gap, self.anchor_y()),
        }
    }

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
