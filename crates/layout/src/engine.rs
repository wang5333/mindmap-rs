//! 各种结构的排位。
//!
//! 每个主题按自己所属的结构给子主题排位，父结构只负责摆放子主题的整个分支盒，
//! 所以不同结构可以在一张图里混用。规则和数值来自 docs/format/05-布局规则.md，
//! 那份说明是读原版代码得出的，没有用原版样本核对过。
//!
//! 做法分三遍，都是顺序扫描（节点按先序排列，子主题的下标一定比父主题大）：
//! 1. 自顶向下：确定每个主题属于哪个结构。
//! 2. 自底向上：每个主题算出子主题相对自己的偏移，以及自己整个分支的包围盒。
//! 3. 自顶向下：把偏移累加成画布坐标，并生成分支线。
//!
//! 向左的结构不单独实现：都按向右算，再整支左右翻转。

use crate::tidy::Tree;
use crate::{Connector, Kind, LineClass, Link, Placed, Rect, Seg, Side, Structure};
use mm_model::Document;

/// 主题怎样给自己的子主题排位。方向都是翻转之前的。
#[derive(Clone, Copy, Debug, PartialEq)]
enum Family {
    /// 分支分列左右。只用在中心主题上。
    /// `clockwise` 为真时前段分支在右侧从上往下、后段在左侧从下往上（右上→右下→左下→左上）；
    /// 为假（逆时针）时镜像：前段在左、后段在右（左上→左下→右下→右上）。
    /// 原版核心对逆时针没有单独分支，这里是按「顺时针的左右镜像」做的延伸实现，
    /// 目的是让设置顺逆时针在画面上确实可区分；右侧主分支数（right-number）
    /// 在两种方向下都表示「画面右侧的分支个数」。
    Map {
        unbalanced: bool,
        symmetric: bool,
        clockwise: bool,
    },
    /// 子主题在右侧排成一列。
    Logic,
    /// 和逻辑图一样排，连线是一个大括号。
    Brace,
    /// 子主题在下方（或上方）排成一行。
    Org { up: bool },
    /// 子主题在下方（或上方）依次往远处排，向右缩进。
    /// `aligned` 表示主干贴着父主题的边缘，否则在父主题正中。
    /// `reverse` 表示离父主题最近的是最后一个子主题。
    Tree {
        up: bool,
        aligned: bool,
        reverse: bool,
    },
    /// 和树形图一样往下排，但子主题在主干两侧交替。
    Sided { up: bool },
    /// 时间轴：子主题的中心都压在一条轴线上。
    Axis { vertical: bool, symmetric: bool },
    /// 侧挂的水平时间轴：子主题在轴线上下交替。
    SidedAxis,
    /// 离轴的水平时间轴：子主题的中心都压在轴线上，但所有子主题的子树统一
    /// 挂在同一侧（`above` 为真挂上方）。与 SidedAxis 的差别是不再上下交替。
    OneSidedAxis { above: bool },
    /// 鱼骨图的鱼头：子主题是斜着的大骨，上下交替。
    FishHead,
    /// 鱼骨图的大骨：子主题沿着斜骨排在它和脊线之间。
    Bone,
    /// 表格族里由表格求解器定位的主题（矩阵主表头、矩阵内容、树型表格节点、网格子格）。
    /// 不产生排位偏移，最终矩形由 crate::table 在第三遍之后统一写入。
    Table,
}

impl Family {
    /// 子主题没有自己指定结构时用什么。
    fn inherited(self) -> Family {
        match self {
            Family::Map { .. }
            | Family::Logic
            | Family::Axis { .. }
            | Family::SidedAxis
            | Family::OneSidedAxis { .. }
            | Family::FishHead
            | Family::Bone
            | Family::Table => Family::Logic,
            // 说明里没有写括号图的子主题默认用什么。这里沿用括号图，未经原版确认。
            Family::Brace => Family::Brace,
            Family::Org { up } => Family::Org { up },
            Family::Tree { .. } | Family::Sided { .. } => Family::Tree {
                up: false,
                aligned: false,
                reverse: false,
            },
        }
    }

    /// 子主题朝左还是朝右是否由本结构决定。组织结构图不管，子主题可以自己选。
    fn decides_side(self) -> bool {
        !matches!(self, Family::Org { .. })
    }

    /// 有些结构不让子主题自己选结构。返回第 `ordinal` 个子主题必须用的结构，
    /// 以及它要不要左右、上下翻转。
    fn forces(self, ordinal: usize) -> Option<(Family, bool, bool)> {
        let odd = ordinal % 2 == 1;
        match self {
            // 水平时间轴：轴上的主题把子主题挂在上方或下方，第一个在上。
            Family::Axis {
                vertical: false, ..
            } => Some((
                Family::Tree {
                    up: !odd,
                    aligned: false,
                    reverse: !odd,
                },
                false,
                false,
            )),
            Family::Axis {
                vertical: true,
                symmetric: true,
            } => Some((
                Family::Map {
                    unbalanced: true,
                    symmetric: true,
                    clockwise: true,
                },
                false,
                false,
            )),
            // 竖直时间轴：子主题排在右侧或左侧，第一个在右。
            Family::Axis {
                vertical: true,
                symmetric: false,
            } => Some((Family::Logic, odd, false)),
            // 离轴水平时间轴：轴上主题把子主题统一挂在上方或下方。
            // 挂上方的树要回退整列，使第 1 个子主题离轴最远。
            Family::OneSidedAxis { above } => Some((
                Family::Tree {
                    up: above,
                    aligned: false,
                    reverse: above,
                },
                false,
                false,
            )),
            // 鱼骨：第一根大骨在上。
            Family::FishHead => Some((Family::Bone, false, odd)),
            _ => None,
        }
    }
}

/// 解析文件里的结构名称。第二项表示这个结构是朝左的。
fn parse(class: &str) -> Option<(Structure, Family, bool, bool)> {
    let axis = |vertical, symmetric| Family::Axis {
        vertical,
        symmetric,
    };
    let extra = match class.strip_prefix("org.xmind.ui.")? {
        "timeline.horizontal" => Some((
            Structure::TimelineHorizontal,
            axis(false, false),
            false,
            false,
        )),
        "timeline.horizontal.rtl" => Some((
            Structure::TimelineHorizontalRtl,
            axis(false, false),
            true,
            false,
        )),
        "timeline.horizontal.up" => Some((
            Structure::TimelineHorizontalUp,
            Family::OneSidedAxis { above: true },
            false,
            false,
        )),
        "timeline.horizontal.down" => Some((
            Structure::TimelineHorizontalDown,
            Family::OneSidedAxis { above: false },
            false,
            false,
        )),
        "timeline.through.vertical" => {
            Some((Structure::TimelineThrough, axis(true, false), false, false))
        }
        "timeline.through.vertical.btt" => {
            Some((Structure::TimelineThroughUp, axis(true, false), false, true))
        }
        "timeline.through.symmetric.vertical" => {
            Some((Structure::TimelineSymmetric, axis(true, true), false, false))
        }
        "timeline.through.symmetric.vertical.btt" => Some((
            Structure::TimelineSymmetricUp,
            axis(true, true),
            false,
            true,
        )),
        "timeline.sided.horizontal" => {
            Some((Structure::TimelineSided, Family::SidedAxis, false, false))
        }
        "timeline.sided.horizontal.rtl" => {
            Some((Structure::TimelineSidedRtl, Family::SidedAxis, true, false))
        }
        "fishbone.leftHeaded" => Some((
            Structure::FishboneLeftHeaded,
            Family::FishHead,
            false,
            false,
        )),
        "fishbone.rightHeaded" => Some((
            Structure::FishboneRightHeaded,
            Family::FishHead,
            true,
            false,
        )),
        _ => None,
    };
    extra
        .or_else(|| {
            crate::table::parse(class).map(|structure| (structure, Family::Table, false, false))
        })
        .or_else(|| parse_basic(class).map(|(s, f, left)| (s, f, left, false)))
}

fn parse_basic(class: &str) -> Option<(Structure, Family, bool)> {
    let name = class.strip_prefix("org.xmind.ui.")?;
    let balanced = |clockwise: bool| Family::Map {
        unbalanced: false,
        symmetric: false,
        clockwise,
    };
    let tree = |up, aligned| Family::Tree {
        up,
        aligned,
        reverse: false,
    };
    Some(match name {
        // 逆时针在原版核心里没有单独的排法；本软件把它实现为顺时针的左右镜像，
        // 让两个方向在画面上确实不同（详见 Family::Map 的注释）。
        // floating 系列原版核心没有注册，按普通导图排。
        "map" | "map.clockwise" | "map.floating" | "map.floating.clockwise" => {
            (Structure::MindMap, balanced(true), false)
        }
        "map.anticlockwise" | "map.floating.anticlockwise" => {
            (Structure::MindMap, balanced(false), false)
        }
        "map.unbalanced" => (
            Structure::MindMapUnbalanced,
            Family::Map {
                unbalanced: true,
                symmetric: false,
                clockwise: true,
            },
            false,
        ),
        "map.unbalanced.symmetric" => (
            Structure::MindMapUnbalanced,
            Family::Map {
                unbalanced: true,
                symmetric: true,
                clockwise: true,
            },
            false,
        ),
        "logic.right" | "logic-chart.right" => (Structure::LogicRight, Family::Logic, false),
        "logic.left" | "logic-chart.left" => (Structure::LogicLeft, Family::Logic, true),
        "brace.right" => (Structure::BraceRight, Family::Brace, false),
        "brace.left" => (Structure::BraceLeft, Family::Brace, true),
        "org-chart.down" => (Structure::OrgDown, Family::Org { up: false }, false),
        "org-chart.up" => (Structure::OrgUp, Family::Org { up: true }, false),
        "tree.right" => (Structure::TreeRight, tree(false, false), false),
        "tree.left" => (Structure::TreeLeft, tree(false, false), true),
        "tree.right.btt" => (Structure::TreeRightUp, tree(true, false), false),
        "tree.left.btt" => (Structure::TreeLeftUp, tree(true, false), true),
        // 「分支右对齐」的主干在父主题右边缘，子主题向左伸。
        "tree.branch-aligned.left" => (Structure::TreeAlignedLeft, tree(false, true), false),
        "tree.branch-aligned.right" => (Structure::TreeAlignedRight, tree(false, true), true),
        "tree.branch-aligned.left.btt" => (Structure::TreeAlignedLeftUp, tree(true, true), false),
        "tree.branch-aligned.right.btt" => (Structure::TreeAlignedRightUp, tree(true, true), true),
        "timeline.vertical" => (
            Structure::TimelineVertical,
            Family::Sided { up: false },
            false,
        ),
        "timeline.vertical.btt" => (
            Structure::TimelineVerticalUp,
            Family::Sided { up: true },
            false,
        ),
        _ => return None,
    })
}

/// 以主题锚点（盒子中心）为原点的包围盒。
#[derive(Clone, Copy, Debug, Default)]
struct Bounds {
    l: f32,
    t: f32,
    r: f32,
    b: f32,
}

impl Bounds {
    fn flipped(self) -> Bounds {
        Bounds {
            l: -self.r,
            r: -self.l,
            ..self
        }
    }

    fn flopped(self) -> Bounds {
        Bounds {
            t: -self.b,
            b: -self.t,
            ..self
        }
    }

    fn turned(self, flip: bool, flop: bool) -> Bounds {
        let bounds = if flip { self.flipped() } else { self };
        if flop { bounds.flopped() } else { bounds }
    }

    fn include(&mut self, other: Bounds, dx: f32, dy: f32) {
        self.l = self.l.min(other.l + dx);
        self.r = self.r.max(other.r + dx);
        self.t = self.t.min(other.t + dy);
        self.b = self.b.max(other.b + dy);
    }

    /// 沿某个方向看的 (近端, 远端)。
    fn along(self, dir: Side) -> (f32, f32) {
        match dir {
            Side::Left => (-self.r, -self.l),
            Side::Down => (self.t, self.b),
            Side::Up => (-self.b, -self.t),
            _ => (self.l, self.r),
        }
    }
}

fn unit(dir: Side) -> (f32, f32) {
    match dir {
        Side::Left => (-1.0, 0.0),
        Side::Down => (0.0, 1.0),
        Side::Up => (0.0, -1.0),
        _ => (1.0, 0.0),
    }
}

fn turned(dir: Side, flip: bool, flop: bool) -> Side {
    match dir {
        Side::Left if flip => Side::Right,
        Side::Right if flip => Side::Left,
        Side::Up if flop => Side::Down,
        Side::Down if flop => Side::Up,
        other => other,
    }
}

/// 父子间距和兄弟间距，按正在排子主题的那个主题的类别取。
pub(crate) fn spacing(kind: Kind) -> (f32, f32) {
    match kind {
        Kind::Central => (50.0, 35.0),
        Kind::Main => (26.0, 6.0),
        Kind::Sub | Kind::Floating | Kind::Summary | Kind::Callout => (26.0, 8.0),
    }
}

/// 弯线、直线的父子间距要翻倍。
fn doubles_major(class: LineClass) -> bool {
    matches!(class, LineClass::Curve | LineClass::Straight)
}

/// 折线不做「子主题多时往外推」。
fn pushes_outward(class: LineClass) -> bool {
    !matches!(class, LineClass::Elbow | LineClass::RoundedElbow)
}

/// 连线拐点离父主题多远。
const FOLD_DISTANCE: f32 = 12.0;
/// 括号图在括号和子主题之间留的空。
const BRACE_GAP: f32 = 16.0;
/// 时间轴上相邻主题的间距（中心主题的父子间距翻倍）。
const AXIS_GAP: f32 = 100.0;
/// 鱼骨图斜骨与脊线成 60 度：离开脊线 1，朝鱼头横移这么多。
const BONE_SLOPE: f32 = 0.577_35;

/// 把子主题排成一列（或一行）要用的参数。
struct Column {
    /// 子主题列在父主题的哪一边。
    primary: Side,
    /// 兄弟往哪边排。
    secondary: Side,
    major: f32,
    minor: f32,
    /// 首末子主题锚点之间至少隔多远。
    min_baseline: f32,
    /// 离父主题锚点这么近的子主题会被拉到齐平。
    snap: Option<f32>,
    /// 用分支盒的近边对齐，而不是主题盒的近边。
    branch_edge: bool,
    outward: bool,
}

/// 一个子主题：主题盒的半宽半高，以及它在父主题坐标系里的分支包围盒。
#[derive(Clone, Copy)]
struct Kid {
    half: (f32, f32),
    bounds: Bounds,
}

fn half_along(half: (f32, f32), dir: Side) -> f32 {
    match dir {
        Side::Down | Side::Up => half.1,
        _ => half.0,
    }
}

/// 通用的「一列」排位。返回每个子主题锚点相对父主题锚点的偏移。
fn column(parent_half: (f32, f32), kids: &[Kid], c: &Column) -> Vec<(f32, f32)> {
    if kids.is_empty() {
        return Vec::new();
    }
    let lengths: Vec<(f32, f32)> = kids.iter().map(|k| k.bounds.along(c.secondary)).collect();
    let total: f32 = lengths.iter().map(|(a, b)| b - a).sum();
    let vertical = matches!(c.secondary, Side::Down | Side::Up);
    let push = match (c.outward, vertical) {
        (true, true) if kids.len() >= 8 => 0.15 * (total.clamp(400.0, 800.0) - 400.0),
        (true, false) if kids.len() >= 7 => 0.09 * (total.clamp(1000.0, 1600.0) - 1000.0),
        _ => 0.0,
    };
    let line = half_along(parent_half, c.primary) + c.major + push;
    // 分支盒比主题盒更靠近父主题的部分，取最大的，让所有主题盒的近边对齐。
    let align = kids
        .iter()
        .map(|k| -half_along(k.half, c.primary) - k.bounds.along(c.primary).0)
        .fold(0.0f32, f32::max);

    let mut along: Vec<f32> = Vec::with_capacity(kids.len());
    let mut cursor = 0.0;
    for (near, far) in &lengths {
        along.push(cursor - near);
        cursor += far - near + c.minor;
    }
    let last = along.len() - 1;
    let span = along[last] - along[0];
    if last > 0 && span < c.min_baseline {
        let extra = (c.min_baseline - span) / last as f32;
        for (i, s) in along.iter_mut().enumerate() {
            *s += extra * i as f32;
        }
    }
    // 父主题对齐首末子主题锚点的中点，不是整列包围盒的中心。
    let middle = (along[0] + along[last]) / 2.0;
    for s in &mut along {
        *s -= middle;
    }
    if let Some(snap) = c.snap {
        let mut near: Vec<f32> = along.iter().copied().filter(|s| s.abs() < snap).collect();
        near.sort_by(|a, b| a.abs().total_cmp(&b.abs()));
        let clear = match near.as_slice() {
            [_] => true,
            [a, b, ..] => b.abs() - a.abs() >= 5.0,
            [] => false,
        };
        if clear {
            let shift = near[0];
            for s in &mut along {
                *s -= shift;
            }
        }
    }

    let (px, py) = unit(c.primary);
    let (sx, sy) = unit(c.secondary);
    kids.iter()
        .zip(along)
        .map(|(kid, s)| {
            let p = if c.branch_edge {
                line - kid.bounds.along(c.primary).0
            } else {
                line + align + half_along(kid.half, c.primary)
            };
            (p * px + s * sx, p * py + s * sy)
        })
        .collect()
}

/// 切口 i 在外框或概要内部时，分支 i 必须与上一支同侧。
/// 按起点记最远终点，线性合并交叠的范围（布局规则 §2.3）。
fn group_cuts(extra: &mm_model::Extra, n: usize) -> Vec<bool> {
    let mut ends = vec![0usize; n + 1];
    for key in ["summaries", "boundaries"] {
        let Some(items) = extra.get(key).and_then(|v| v.as_array()) else {
            continue;
        };
        for item in items {
            if let Some(range) = item.get("range").and_then(|v| v.as_str())
                && let Some(inner) = range.strip_prefix('(').and_then(|s| s.strip_suffix(')'))
                && let Some((start, end)) = inner.split_once(',')
                && let (Ok(s), Ok(e)) = (start.trim().parse::<usize>(), end.trim().parse::<usize>())
                && s < e
                && e < n
            {
                ends[s + 1] = ends[s + 1].max(e);
            }
        }
    }
    let mut max_end = 0;
    ends.into_iter()
        .enumerate()
        .map(|(i, e)| {
            max_end = max_end.max(e);
            i > 0 && i <= max_end
        })
        .collect()
}

/// 按主分支顺序列出不拆开外框或概要的所有右侧数量。
pub fn map_cuts(topic: &mm_model::Topic) -> Vec<usize> {
    let children = topic.children();
    let cuts = group_cuts(&topic.extra, children.len());
    cuts.iter()
        .enumerate()
        .filter_map(|(i, &banned)| (!banned).then_some(i))
        .collect()
}

/// 从两端按高度分配，连续同组的主分支一次放完。
fn right_count(heights: &[f32], minor: f32, cuts: &[bool]) -> usize {
    let n = heights.len();
    let mut right = 0;
    let mut left = n;
    let mut sum_right = 0.0f32;
    let mut sum_left = 0.0f32;
    while right < left {
        if sum_right <= sum_left {
            loop {
                sum_right += heights[right];
                if right > 0 {
                    sum_right += minor;
                }
                right += 1;
                if right >= left || !cuts[right] {
                    break;
                }
            }
        } else {
            loop {
                left -= 1;
                sum_left += heights[left];
                if left < n - 1 {
                    sum_left += minor;
                }
                if right >= left || !cuts[left] {
                    break;
                }
            }
        }
    }
    let limit = 180.0 * ((n.max(1) as f32).ln() + 1.0);
    if n >= 2 && !cuts[2] && heights[0] < limit && heights[1] < limit {
        right.max(2)
    } else {
        right
    }
}

/// 不平衡导图记在中心主题上的「右侧放几个」。
fn right_number(doc: &Document, root: mm_model::TopicKey) -> Option<usize> {
    let extensions = doc.topic(root)?.extra.get("extensions")?.as_array()?;
    let extension = extensions.iter().find(|e| {
        e.get("provider").and_then(|p| p.as_str()) == Some("org.xmind.ui.map.unbalanced")
    })?;
    let entry = extension
        .get("content")?
        .as_array()?
        .iter()
        .find(|c| c.get("name").and_then(|n| n.as_str()) == Some("right-number"))?;
    let content = entry.get("content")?;
    let number = match content.as_str() {
        Some(text) => text.trim().parse::<i64>().ok()?,
        None => content.as_i64()?,
    };
    // 负数的含义没有查明，按平衡导图排。
    usize::try_from(number).ok()
}

/// 父主题到子主题的线怎么画。
#[derive(Clone, Copy, Debug, PartialEq)]
enum Route {
    /// 从中心主题内部出发。
    Radial,
    /// 从父主题的侧边到子主题的近边。
    Side,
    /// 括号。
    Brace,
    /// 从父主题的底边（或顶边）到子主题的顶边（或底边）。
    Vertical,
    /// 先沿主干竖着走，再横着拐进子主题。
    Trunk,
    /// 时间轴的一段：从前一个主题到这一个。
    AxisH,
    AxisV,
    /// 侧挂时间轴：从轴线垂直连到主题。
    Hang,
    /// 鱼骨图的大骨：从主题斜着连到脊线。
    Bone,
    /// 鱼骨图的小骨：从大骨水平连到主题。
    Rib,
}

pub(crate) struct Arranged {
    pub structure: Structure,
    pub unsupported: Option<String>,
    pub links: Vec<Link>,
    pub table_cells: Vec<crate::table::TableCell>,
}

pub(crate) fn arrange(doc: &Document, tree: &mut Tree) -> Arranged {
    let n = tree.nodes.len();
    let mut structure = Structure::MindMap;
    let mut unsupported = None;
    if n == 0 {
        return Arranged {
            structure,
            unsupported,
            links: Vec::new(),
            table_cells: Vec::new(),
        };
    }

    // 每个主题是父主题的第几个可见子主题，以及前一个兄弟是谁。
    let mut ordinal = vec![0usize; n];
    let mut previous: Vec<Option<usize>> = vec![None; n];
    for kids in &tree.children {
        // 附属主题不参与序数（编号计数、交替分侧都只看普通子主题）。
        let plain: Vec<usize> = kids
            .iter()
            .copied()
            .filter(|&k| tree.nodes[k].aux.is_none())
            .collect();
        for (i, &kid) in plain.iter().enumerate() {
            ordinal[kid] = i;
            previous[kid] = i.checked_sub(1).map(|p| plain[p]);
        }
    }

    // 第一遍：每个主题属于哪个结构，是否整支左右翻转（flip）、上下翻转（flop），
    // 都是相对父主题的坐标系说的。
    let mut family = vec![Family::Logic; n];
    let mut flip = vec![false; n];
    let mut flop = vec![false; n];
    // 表格求解器定位的主题（矩阵主表头与内容、树型表格节点、网格子格）。
    let mut is_table_member = vec![false; n];
    for index in 0..n {
        let class = doc
            .topic(tree.nodes[index].topic)
            .and_then(|t| t.structure.as_deref());
        let parsed = class.and_then(parse);
        if class.is_some() && parsed.is_none() && unsupported.is_none() {
            unsupported = class.map(str::to_string);
        }
        match tree.nodes[index].parent {
            None => {
                if index != 0 {
                    // 独立分支没有指定结构时按锚点左右生长（docs/format/05 §0.5）。
                    if let Some((_, f, left, up)) = parsed {
                        family[index] = f;
                        flip[index] = left;
                        flop[index] = up;
                    } else {
                        flip[index] = doc
                            .topic(tree.nodes[index].topic)
                            .and_then(crate::tidy::floating_position)
                            .is_some_and(|(x, _)| x < 0.0);
                    }
                    continue;
                }
                let (s, f, left, up) = parsed.unwrap_or((
                    Structure::MindMap,
                    Family::Map {
                        unbalanced: false,
                        symmetric: false,
                        clockwise: true,
                    },
                    false,
                    false,
                ));
                structure = s;
                family[index] = f;
                flip[index] = left;
                flop[index] = up;
                if f == Family::Table {
                    is_table_member[index] = true;
                }
            }
            Some(parent) => {
                if let Some((f, left, up)) = family[parent].forces(ordinal[index]) {
                    family[index] = f;
                    flip[index] = left;
                    flop[index] = up;
                    continue;
                }
                // 表格族的后代由表格求解器定位：矩阵到孙主题（内容格成员），
                // 树型表格到全部后代，网格只到一级子格；更深的后代继承普通结构、
                // 按格内父主题的相对偏移排位（见 crate::table 的简化说明）。
                if family[parent] == Family::Table {
                    let member = match structure {
                        Structure::Matrix | Structure::MatrixColumn => tree.nodes[index].depth <= 2,
                        Structure::TreeTable
                        | Structure::TreeTableTop
                        | Structure::TreeTableRight
                        | Structure::TreeTableBottom => true,
                        Structure::Grid | Structure::GridBrainstorming => {
                            tree.nodes[index].depth <= 1
                        }
                        _ => false,
                    };
                    if member {
                        family[index] = Family::Table;
                        is_table_member[index] = true;
                        continue;
                    }
                }
                // 只能用在中心主题上的结构，子主题上写了也不生效。
                let own = parsed.filter(|(_, f, _, _)| {
                    !matches!(
                        f,
                        Family::Map { .. }
                            | Family::Axis { .. }
                            | Family::SidedAxis
                            | Family::OneSidedAxis { .. }
                            | Family::FishHead
                    )
                });
                family[index] = own.map_or(family[parent].inherited(), |(_, f, _, _)| f);
                flip[index] =
                    !family[parent].decides_side() && own.is_some_and(|(_, _, left, _)| left);
            }
        }
    }

    // 第二遍：子主题的偏移和每个分支的包围盒。
    let mut offset = vec![(0.0f32, 0.0f32); n];
    let mut bounds = vec![Bounds::default(); n];
    // 子主题在父主题的哪一边（翻转之前）。
    let mut placed_on = vec![Side::Center; n];
    for index in (0..n).rev() {
        let node = &tree.nodes[index];
        let half = (node.rect.w / 2.0, node.rect.h / 2.0);
        // 概要与标注不占普通子主题位次，位置由第三遍后的附属物规则计算。
        let kids: Vec<usize> = tree.children[index]
            .iter()
            .copied()
            .filter(|&k| tree.nodes[k].aux.is_none())
            .collect();
        let (table_major, minor) = spacing(node.style.kind);
        let class = node.style.line_class;
        let major = if doubles_major(class) {
            table_major * 2.0
        } else {
            table_major
        };
        let kid = |k: usize, flip: bool, flop: bool| Kid {
            half: (tree.nodes[k].rect.w / 2.0, tree.nodes[k].rect.h / 2.0),
            bounds: bounds[k].turned(flip, flop),
        };

        let mut placed: Vec<(usize, (f32, f32), Side)> = Vec::with_capacity(kids.len());
        match family[index] {
            Family::Map {
                unbalanced,
                symmetric,
                clockwise,
            } => {
                let heights: Vec<f32> = kids.iter().map(|&k| bounds[k].b - bounds[k].t).collect();
                let fixed = if unbalanced {
                    right_number(doc, node.topic)
                } else {
                    None
                };
                let cuts = doc
                    .topic(node.topic)
                    .map(|t| group_cuts(&t.extra, kids.len()))
                    .unwrap_or_else(|| vec![false; kids.len() + 1]);
                // k 是前段分支的个数。顺时针时前段在右、后段在左；逆时针互为镜像，
                // 平衡模式直接取两侧互换（前 n−k 个在左）。right-number（文件里的
                // 右侧主分支数）在两种方向下都表示画面右侧的分支个数：逆时针时
                // 右侧是后段，所以前段个数 = 总数 − right-number。
                let k = if let Some(fixed) = fixed {
                    let m = (fixed..=kids.len())
                        .find(|&i| !cuts[i])
                        .unwrap_or(fixed.min(kids.len()));
                    if clockwise {
                        m
                    } else {
                        kids.len().saturating_sub(m)
                    }
                } else {
                    let balanced = right_count(&heights, minor, &cuts);
                    if clockwise {
                        balanced
                    } else {
                        kids.len() - balanced
                    }
                };
                let (first_side, second_side) = if clockwise {
                    (Side::Right, Side::Left)
                } else {
                    (Side::Left, Side::Right)
                };
                // 绕向：右上→右下→左下→左上为顺时针。镜像后同侧分支的堆叠方向翻转。
                for (part, side) in [(&kids[..k], first_side), (&kids[k..], second_side)] {
                    let secondary = if (side == Side::Right) == clockwise {
                        Side::Down
                    } else {
                        Side::Up
                    };
                    let left = side == Side::Left;
                    let items: Vec<Kid> = part.iter().map(|&c| kid(c, left, flop[c])).collect();
                    let spots = column(
                        half,
                        &items,
                        &Column {
                            primary: side,
                            secondary,
                            // 中心主题的间距不随线型翻倍。
                            major: table_major,
                            minor,
                            min_baseline: if symmetric { 0.0 } else { 130.0 },
                            snap: Some(if node.style.kind == Kind::Central {
                                50.0
                            } else {
                                25.0
                            }),
                            branch_edge: false,
                            outward: pushes_outward(class),
                        },
                    );
                    for (&c, spot) in part.iter().zip(spots) {
                        flip[c] = left;
                        placed.push((c, spot, side));
                    }
                }
            }
            Family::Logic | Family::Brace | Family::Org { .. } | Family::Table => {
                let (primary, secondary) = match family[index] {
                    Family::Org { up: true } => (Side::Up, Side::Right),
                    Family::Org { up: false } => (Side::Down, Side::Right),
                    _ => (Side::Right, Side::Down),
                };
                let brace = family[index] == Family::Brace;
                // 表格定位主题自己由求解器摆放（offset 不用），但它的非表格后代
                // 按普通 logic 列排开，格内分支由此成形。
                let items: Vec<Kid> = kids.iter().map(|&c| kid(c, flip[c], flop[c])).collect();
                let spots = column(
                    half,
                    &items,
                    &Column {
                        primary,
                        secondary,
                        major: if brace {
                            table_major + BRACE_GAP
                        } else {
                            major
                        },
                        minor,
                        min_baseline: 0.0,
                        snap: (!brace).then_some(15.0),
                        branch_edge: brace,
                        outward: !brace && pushes_outward(class),
                    },
                );
                for (&c, spot) in kids.iter().zip(spots) {
                    placed.push((c, spot, primary));
                }
            }
            Family::Tree {
                up,
                aligned,
                reverse,
            } => {
                let dir = if up { Side::Up } else { Side::Down };
                let trunk = if aligned { -half.0 } else { 0.0 };
                let mut order = kids.clone();
                if reverse {
                    order.reverse();
                }
                let items: Vec<Kid> = order.iter().map(|&c| kid(c, flip[c], flop[c])).collect();
                let indent = trunk
                    + table_major
                    + items
                        .iter()
                        .map(|k| -k.half.0 - k.bounds.l)
                        .fold(0.0f32, f32::max);
                let mut cursor = half.1 + table_major;
                for (&c, item) in order.iter().zip(&items) {
                    let (near, far) = item.bounds.along(dir);
                    let s = cursor - near;
                    cursor += far - near + minor;
                    placed.push((c, (indent + item.half.0, s * unit(dir).1), Side::Right));
                }
            }
            Family::Sided { up } => {
                let dir = if up { Side::Up } else { Side::Down };
                let start = half.1 + table_major;
                // 下标 0 是右侧，1 是左侧。
                let mut branch_floor = [start; 2];
                let mut node_floor = [start; 2];
                for (i, &c) in kids.iter().enumerate() {
                    let side = i % 2;
                    let left = side == 1;
                    flip[c] = left;
                    let item = kid(c, left, flop[c]);
                    let (near, far) = item.bounds.along(dir);
                    let s = (branch_floor[side] - near).max(node_floor[side] + item.half.1);
                    branch_floor[side] = s + far + minor;
                    node_floor[1 - side] = s + minor;
                    let reach = if left {
                        item.bounds.r - item.half.0
                    } else {
                        -item.half.0 - item.bounds.l
                    };
                    let x = table_major + reach.max(0.0) + item.half.0;
                    placed.push((
                        c,
                        (if left { -x } else { x }, s * unit(dir).1),
                        if left { Side::Left } else { Side::Right },
                    ));
                }
            }
            Family::Axis {
                vertical: false, ..
            } => {
                // 上下各一条跑道：两侧的子树可以沿轴穿插，轴上的主题本身依次排开。
                let start = half.0 + AXIS_GAP;
                let mut lane = [start; 2];
                let mut node_floor = start;
                for (i, &c) in kids.iter().enumerate() {
                    let side = i % 2;
                    let item = kid(c, flip[c], flop[c]);
                    let x = (lane[side] - item.bounds.l).max(node_floor + item.half.0);
                    lane[side] = x + item.bounds.r + AXIS_GAP;
                    node_floor = x + item.half.0 + AXIS_GAP;
                    lane[1 - side] = lane[1 - side].max(node_floor);
                    placed.push((c, (x, 0.0), Side::Right));
                }
            }
            Family::Axis { vertical: true, .. } => {
                let mut floor = half.1 + AXIS_GAP;
                for (i, &c) in kids.iter().enumerate() {
                    let item = kid(c, flip[c], flop[c]);
                    // 第一个按主题盒留间距，之后按分支盒堆叠。
                    let near = if i == 0 { -item.half.1 } else { item.bounds.t };
                    let y = floor - near;
                    floor = y + item.bounds.b + AXIS_GAP;
                    placed.push((c, (0.0, y), Side::Down));
                }
            }
            Family::SidedAxis => {
                // 和两侧交替的竖直时间轴一样，只是转了 90 度。第一个在上。
                let gap = table_major / 2.0;
                let start = half.0 + gap;
                let mut branch_floor = [start; 2];
                let mut node_floor = [start; 2];
                for (i, &c) in kids.iter().enumerate() {
                    let side = i % 2;
                    let above = side == 0;
                    let item = kid(c, flip[c], flop[c]);
                    let x =
                        (branch_floor[side] - item.bounds.l).max(node_floor[side] + item.half.0);
                    branch_floor[side] = x + item.bounds.r + minor;
                    node_floor[1 - side] = x + minor;
                    let reach = if above {
                        item.bounds.b - item.half.1
                    } else {
                        -item.half.1 - item.bounds.t
                    };
                    let y = gap + reach.max(0.0) + item.half.1;
                    placed.push((
                        c,
                        (x, if above { -y } else { y }),
                        if above { Side::Up } else { Side::Down },
                    ));
                }
            }
            Family::OneSidedAxis { above } => {
                // 离轴排布：所有轴上主题的中心都压在轴线上（垂直偏移为 0），
                // 沿轴依次排开，相邻主题按「分支盒不重叠」让位。子主题的子树由
                // forces() 统一挂向同一侧（见 Family::OneSidedAxis 的注释）。
                let start = half.0 + AXIS_GAP;
                let mut floor = start;
                for &c in kids.iter() {
                    let item = kid(c, flip[c], flop[c]);
                    let x = floor - item.bounds.l;
                    floor = x + item.bounds.r + AXIS_GAP;
                    placed.push((c, (x, 0.0), if above { Side::Up } else { Side::Down }));
                }
            }
            Family::FishHead => {
                // 关节是大骨和脊线相交的点。每侧记两个下限：分支盒的和关节的。
                let start = half.0 + table_major;
                let mut branch_floor = [start; 2];
                let mut joint_floor = [start; 2];
                for (i, &c) in kids.iter().enumerate() {
                    let side = i % 2;
                    let below = side == 1;
                    flop[c] = below;
                    let item = kid(c, flip[c], below);
                    let away = if below { Side::Down } else { Side::Up };
                    // 分支盒、主题盒朝脊线的边离锚点多远。
                    let branch_reach = -item.bounds.along(away).0;
                    let rise = table_major + branch_reach - item.half.1;
                    let lean = BONE_SLOPE * rise;
                    let joint = joint_floor[side].max(branch_floor[side] - lean - item.bounds.l);
                    let x = joint + lean;
                    branch_floor[side] = x + item.bounds.r + minor;
                    joint_floor[side] = branch_floor[side];
                    joint_floor[1 - side] = joint_floor[1 - side].max(joint + minor);
                    let y = table_major + branch_reach;
                    placed.push((c, (x, if below { y } else { -y }), Side::Right));
                }
            }
            Family::Bone => {
                // 按在脊线上方的大骨算：子主题排在它下方，越往下越靠近鱼头。
                let mut depth = table_major;
                for &c in &kids {
                    let item = kid(c, flip[c], flop[c]);
                    let y = half.1 + depth - item.bounds.t;
                    let bone_x = -BONE_SLOPE * (y - half.1);
                    placed.push((c, (bone_x + table_major - item.bounds.l, y), Side::Right));
                    depth += item.bounds.b - item.bounds.t + minor;
                }
            }
        }

        let mut own = Bounds {
            l: -half.0,
            t: -half.1,
            r: half.0,
            b: half.1,
        };
        for (c, spot, side) in placed {
            offset[c] = spot;
            placed_on[c] = side;
            own.include(bounds[c].turned(flip[c], flop[c]), spot.0, spot.1);
        }
        bounds[index] = own;
    }

    // 表格族：第二遍的分支盒尺寸喂给求解器，把格内主题的锚点直接写到
    // 画布坐标（表格只用在画布根上，没有翻转坐标系），第三遍的后代按它累加。
    let mut table_anchor: Vec<Option<(f32, f32)>> = vec![None; n];
    let mut table_cells = Vec::new();
    if family[0] == Family::Table
        && let Some(plan) = crate::table::plan(
            doc,
            tree,
            &|i| {
                let b = bounds[i];
                (b.r - b.l, b.b - b.t)
            },
            structure,
        )
    {
        for (index, rect) in plan.rects {
            table_anchor[index] = Some((rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
        }
        table_cells = plan.cells;
    }

    // 第三遍：画布坐标。中心主题的锚点在原点。
    let mut anchor = vec![(0.0f32, 0.0f32); n];
    let mut flipped = vec![false; n];
    let mut flopped = vec![false; n];
    let mut route = vec![Route::Side; n];
    for index in 0..n {
        if let Some(parent) = tree.nodes[index].parent {
            flipped[index] = flipped[parent] ^ flip[index];
            flopped[index] = flopped[parent] ^ flop[index];
            if family[index] != Family::Table {
                let (dx, dy) = offset[index];
                let dx = if flipped[parent] { -dx } else { dx };
                let dy = if flopped[parent] { -dy } else { dy };
                anchor[index] = (anchor[parent].0 + dx, anchor[parent].1 + dy);
            }
            // 表格定位主题没有排位偏移：锚点已由表格求解器直接写好（见上）。
            tree.nodes[index].side = turned(placed_on[index], flipped[parent], flopped[parent]);
            route[index] = match family[parent] {
                Family::Map { .. } => Route::Radial,
                Family::Logic => Route::Side,
                Family::Brace => Route::Brace,
                Family::Org { .. } => Route::Vertical,
                Family::Tree { .. } | Family::Sided { .. } => Route::Trunk,
                Family::Axis {
                    vertical: false, ..
                } => Route::AxisH,
                Family::Axis { vertical: true, .. } => Route::AxisV,
                Family::SidedAxis => Route::Hang,
                Family::OneSidedAxis { .. } => Route::AxisH,
                Family::Table => Route::Side,
                Family::FishHead => Route::Bone,
                Family::Bone => Route::Rib,
            };
        } else {
            flipped[index] = flip[index];
            flopped[index] = flop[index];
            if index != 0
                && let Some(pos) = doc
                    .topic(tree.nodes[index].topic)
                    .and_then(crate::tidy::floating_position)
            {
                anchor[index] = pos;
            }
        }
        let own = match family[index] {
            Family::Org { up: true }
            | Family::Tree { up: true, .. }
            | Family::Sided { up: true } => Side::Up,
            Family::Org { .. }
            | Family::Tree { .. }
            | Family::Sided { .. }
            | Family::Bone
            | Family::Axis { vertical: true, .. } => Side::Down,
            _ => Side::Right,
        };
        let node = &mut tree.nodes[index];
        node.grow = turned(own, flipped[index], flopped[index]);
        node.horizontal_order = match family[index] {
            Family::Org { .. }
            | Family::Axis {
                vertical: false, ..
            }
            | Family::SidedAxis
            | Family::OneSidedAxis { .. }
            | Family::FishHead => Some(turned(Side::Right, flipped[index], false)),
            _ => None,
        };

        if let Some((ax, ay)) = table_anchor[index] {
            anchor[index] = (ax, ay);
        }
        node.rect.x = anchor[index].0 - node.rect.w / 2.0;
        node.rect.y = anchor[index].1 - node.rect.h / 2.0;
    }

    // 概要与标注的后处理（docs/format/06 §3.3、§3.4）：
    // 位置依赖普通主题的排布结果，所以在第三遍后统一改写。
    // 附属主题的子树随它一起平移。
    let mut aux_links: Vec<(usize, Connector, crate::Color, f32)> = Vec::new();
    for index in 0..n {
        let Some(kind) = tree.nodes[index].aux.clone() else {
            continue;
        };
        let Some(parent) = tree.nodes[index].parent else {
            continue;
        };
        let (dx, dy, connector) = match kind.as_str() {
            "summary" => {
                // 范围 = summaries 条目里 range "(start,end)" 按父主题子主题序数。
                let range = doc
                    .topic(tree.nodes[parent].topic)
                    .and_then(|t| t.extra.get("summaries"))
                    .and_then(|v| v.as_array())
                    .and_then(|arr| {
                        let topic_id = doc.topic(tree.nodes[index].topic)?.id.clone();
                        arr.iter().find_map(|e| {
                            (e.get("topicId").and_then(|v| v.as_str()) == Some(&*topic_id))
                                .then(|| {
                                    e.get("range").and_then(|v| v.as_str()).map(str::to_string)
                                })
                                .flatten()
                        })
                    })
                    .and_then(|range| {
                        let inner = range.trim_matches(|c| c == '(' || c == ')');
                        let (a, b) = inner.split_once(',')?;
                        Some((
                            a.trim().parse::<usize>().ok()?,
                            b.trim().parse::<usize>().ok()?,
                        ))
                    });
                let visible = &tree.children[parent];
                let Some((start, end)) = range else {
                    continue;
                };
                if visible.is_empty() || start >= visible.len() {
                    continue;
                }
                let end = end.min(visible.len() - 1);
                let (mut top, mut bottom, mut right) = (f32::MAX, f32::MIN, f32::MIN);
                for &m in &visible[start..=end.max(start).min(visible.len() - 1)] {
                    let r = tree.nodes[m].rect;
                    top = top.min(r.y);
                    bottom = bottom.max(r.bottom());
                    right = right.max(r.right());
                }
                // 括号与参考位置（规范坐标向右生长，lw 取概要线宽，最小 1）。
                let lw = tree.nodes[index].style.line_width.max(1.0);
                let ref_x = right + 2.5 * lw + 40.0;
                let ref_y = (top - 2.0 - lw / 2.0 + bottom + 2.0 + lw / 2.0) / 2.0;
                let rect = tree.nodes[index].rect;
                // 概要主题分支盒左边 = 参考 x：用节点盒近似（简化，见文件头注释）。
                let target = (ref_x, ref_y - rect.h / 2.0);
                // 括线：右缘竖线 + 尖端横线（angle 形状的简化路径）。
                let brace_x = right + 9.0 + lw / 2.0;
                let tip_x = brace_x + lw + 22.0 + lw;
                let connector = Connector::Polyline {
                    points: vec![
                        (brace_x, top - 2.0 - lw / 2.0),
                        (brace_x, bottom + 2.0 + lw / 2.0),
                        (tip_x, ref_y),
                    ],
                    rounded: false,
                };
                (target.0 - rect.x, target.1 - rect.y, Some(connector))
            }
            _ => {
                // 标注：position 是相对父锚点的偏移，缺省放父节点正上方、
                // 水平居中、间隔 5；与父节点及可见后代的外盒碰撞时推开 5。
                let parent_rect = tree.nodes[parent].rect;
                let rect = tree.nodes[index].rect;
                let explicit = doc
                    .topic(tree.nodes[index].topic)
                    .and_then(crate::tidy::floating_position);
                let (tx, mut ty) = match explicit {
                    Some((px, py)) => (
                        parent_rect.x + parent_rect.w / 2.0 + px - rect.w / 2.0,
                        parent_rect.y + parent_rect.h / 2.0 + py - rect.h / 2.0,
                    ),
                    None => (
                        parent_rect.x + (parent_rect.w - rect.w) / 2.0,
                        parent_rect.y - rect.h - 5.0,
                    ),
                };
                // 防重叠：对所有已排好的普通主题外盒（不含标注自己与其子树）。
                // 先前已定位的标注也是障碍（aux 节点的 rect 此时已是最终坐标），
                // 否则同父多个标注会叠在同一默认位置。
                let mut guard = 0;
                'outer: loop {
                    guard += 1;
                    if guard > 64 {
                        break;
                    }
                    let me = Rect {
                        x: tx,
                        y: ty,
                        w: rect.w,
                        h: rect.h,
                    };
                    for (j, other) in tree.nodes.iter().enumerate() {
                        if j == index {
                            continue;
                        }
                        // 概要/标注等尚未处理的 aux 节点仍是初始位置，不能当障碍；
                        // 但已处理过的（j < index，rect 已被本轮平移到位）必须避让。
                        if other.aux.is_some() && j >= index {
                            continue;
                        }
                        // 标注自己的后代不是障碍（它们随标注移动）。
                        if tree.nodes[j].parent == Some(index) {
                            continue;
                        }
                        if me.intersects(&other.rect) {
                            let above = ty + rect.h / 2.0 < parent_rect.y + parent_rect.h / 2.0;
                            if above || explicit.is_none() {
                                ty = other.rect.y - rect.h - 5.0;
                            } else {
                                ty = other.rect.bottom() + 5.0;
                            }
                            continue 'outer;
                        }
                    }
                    break;
                }
                // 引线：标注底部中心到父节点顶部中心。
                let connector = Connector::Polyline {
                    points: vec![
                        (tx + rect.w / 2.0, ty + rect.h),
                        (parent_rect.x + parent_rect.w / 2.0, parent_rect.y),
                    ],
                    rounded: false,
                };
                (tx - rect.x, ty - rect.y, Some(connector))
            }
        };
        if dx.abs() > 0.001 || dy.abs() > 0.001 {
            // 平移附属主题与其全部后代（显式栈）。
            let mut stack = vec![index];
            while let Some(m) = stack.pop() {
                tree.nodes[m].rect.x += dx;
                tree.nodes[m].rect.y += dy;
                for &c in &tree.children[m] {
                    stack.push(c);
                }
            }
        }
        if let Some(shape) = connector {
            let style = &tree.nodes[index].style;
            aux_links.push((index, shape, style.line_color, style.line_width.max(1.0)));
        }
    }

    let mut links = Vec::with_capacity(n.saturating_sub(1));
    for (index, &route) in route.iter().enumerate().skip(1) {
        let Some(parent) = tree.nodes[index].parent else {
            continue;
        };
        // 表格内部（两端都由求解器定位）不画连线；格内主题的子树连线保留。
        if is_table_member[index] && is_table_member[parent] {
            continue;
        }
        // 附属主题的引导线/括线由后处理单独生成。
        if tree.nodes[index].aux.is_some() {
            continue;
        }
        let aligned = matches!(family[parent], Family::Tree { aligned: true, .. });
        let siblings = &tree.children[parent];
        let shape = link_shape(
            &tree.nodes[parent],
            &tree.nodes[previous[index].unwrap_or(parent)],
            &tree.nodes[index],
            route,
            aligned,
            siblings.first() == Some(&index),
            siblings.last() == Some(&index),
        );
        if let Some(shape) = shape {
            let style = &tree.nodes[index].style;
            links.push(Link {
                node: index,
                color: style.line_color,
                width: style.line_width,
                shape,
            });
        }
    }
    // 侧挂时间轴的底线、鱼骨图的脊线：从主题画到它整个分支的尽头。
    for index in 0..n {
        if !matches!(family[index], Family::SidedAxis | Family::FishHead) {
            continue;
        }
        let Some(&last) = tree.children[index].last() else {
            continue;
        };
        let rect = tree.nodes[index].rect;
        let (from, to) = if flipped[index] {
            (rect.x, anchor[index].0 - bounds[index].r)
        } else {
            (rect.right(), anchor[index].0 + bounds[index].r)
        };
        let style = &tree.nodes[last].style;
        links.push(Link {
            node: last,
            color: style.line_color,
            width: style.line_width,
            shape: Connector::Polyline {
                points: vec![(from, rect.center_y()), (to, rect.center_y())],
                rounded: false,
            },
        });
    }

    for (node, shape, color, width) in aux_links {
        links.push(Link {
            node,
            color,
            width,
            shape,
        });
    }

    Arranged {
        structure,
        unsupported,
        links,
        table_cells,
    }
}

fn link_shape(
    parent: &Placed,
    before: &Placed,
    node: &Placed,
    route: Route,
    aligned: bool,
    first: bool,
    last: bool,
) -> Option<Connector> {
    let class = parent.style.line_class;
    let left = node.side == Side::Left;
    let sign = if left { -1.0 } else { 1.0 };
    let parent_cx = parent.rect.x + parent.rect.w / 2.0;
    let node_cx = node.rect.x + node.rect.w / 2.0;
    // 子主题朝向父主题的那条边。
    let near_x = if left { node.rect.right() } else { node.rect.x };
    let parent_edge = if left {
        parent.rect.x
    } else {
        parent.rect.right()
    };
    let rounded = class == LineClass::RoundedElbow;

    Some(match route {
        Route::Radial => {
            // 起点藏在中心主题里面，离中心三分之二个半宽。
            let x1 = parent_cx + sign * parent.rect.w / 3.0;
            let (y1, y2) = (parent.rect.center_y(), node.anchor_y());
            let (dx, dy) = (near_x - x1, y2 - y1);
            match class {
                LineClass::Curve | LineClass::Other => Connector::Curve([
                    (x1, y1),
                    (x1 + dx * 0.2, y1 + dy * 0.9),
                    (x1 + dx * 0.6, y2),
                    (near_x, y2),
                ]),
                LineClass::Straight => Connector::Polyline {
                    points: vec![(parent_edge, y1), (near_x, y2)],
                    rounded: false,
                },
                _ => {
                    let fold = parent_edge + sign * FOLD_DISTANCE;
                    Connector::Polyline {
                        points: vec![(parent_edge, y1), (fold, y1), (fold, y2), (near_x, y2)],
                        rounded,
                    }
                }
            }
        }
        Route::Side => {
            let (y1, y2) = (parent.anchor_y(), node.anchor_y());
            match class {
                LineClass::Curve | LineClass::Other => {
                    let mid = (parent_edge + near_x) / 2.0;
                    Connector::Curve([(parent_edge, y1), (mid, y1), (mid, y2), (near_x, y2)])
                }
                LineClass::Straight => Connector::Polyline {
                    points: vec![(parent_edge, y1), (near_x, y2)],
                    rounded: false,
                },
                _ => {
                    let fold = parent_edge + sign * FOLD_DISTANCE;
                    Connector::Polyline {
                        points: vec![(parent_edge, y1), (fold, y1), (fold, y2), (near_x, y2)],
                        rounded,
                    }
                }
            }
        }
        Route::Brace => {
            if !first && !last {
                return None;
            }
            let tip = (parent_edge + sign * FOLD_DISTANCE, parent.rect.center_y());
            let end_x = near_x - sign * BRACE_GAP;
            let mid = (tip.0 + end_x) / 2.0;
            let mut path = Vec::new();
            // 只有一个子主题时，括号的两端在它的上边和下边。
            let half = |path: &mut Vec<Seg>, end_y: f32| {
                let bend = ((end_x - tip.0).abs() / 2.0).min((end_y - tip.1).abs() / 4.0);
                let toward = if end_y < tip.1 { -bend } else { bend };
                path.extend([
                    Seg::Move(tip),
                    Seg::Quad((mid, tip.1), (mid, tip.1 + toward)),
                    Seg::Line((mid, end_y - toward)),
                    Seg::Quad((mid, end_y), (end_x, end_y)),
                ]);
            };
            match (first, last) {
                (true, true) => {
                    half(&mut path, node.rect.y);
                    half(&mut path, node.rect.bottom());
                }
                _ => half(&mut path, node.rect.center_y()),
            }
            Connector::Path(path)
        }
        Route::Vertical => {
            let up = node.side == Side::Up;
            let dir = if up { -1.0 } else { 1.0 };
            let y1 = if up {
                parent.rect.y
            } else {
                parent.rect.bottom()
            };
            let y2 = if up { node.rect.bottom() } else { node.rect.y };
            match class {
                LineClass::Curve | LineClass::Other => {
                    let mid = (y1 + y2) / 2.0;
                    Connector::Curve([
                        (parent_cx, y1),
                        (parent_cx, mid),
                        (node_cx, mid),
                        (node_cx, y2),
                    ])
                }
                LineClass::Straight => Connector::Polyline {
                    points: vec![(parent_cx, y1), (node_cx, y2)],
                    rounded: false,
                },
                _ => {
                    let fold = y1 + dir * FOLD_DISTANCE;
                    Connector::Polyline {
                        points: vec![
                            (parent_cx, y1),
                            (parent_cx, fold),
                            (node_cx, fold),
                            (node_cx, y2),
                        ],
                        rounded,
                    }
                }
            }
        }
        Route::Trunk => {
            let up = node.rect.center_y() < parent.rect.center_y();
            let y1 = if up {
                parent.rect.y
            } else {
                parent.rect.bottom()
            };
            // 主干贴边时，在子主题伸出去的反方向那条边上。
            let trunk = match (aligned, left) {
                (false, _) => parent_cx,
                (true, false) => parent.rect.x,
                (true, true) => parent.rect.right(),
            };
            let y2 = node.anchor_y();
            Connector::Polyline {
                points: vec![(trunk, y1), (trunk, y2), (near_x, y2)],
                rounded: class != LineClass::Elbow && class != LineClass::Straight,
            }
        }
        Route::AxisH => {
            let (y1, y2) = (before.rect.center_y(), node.rect.center_y());
            let points = if node_cx >= before.rect.x + before.rect.w / 2.0 {
                vec![(before.rect.right(), y1), (node.rect.x, y2)]
            } else {
                vec![(before.rect.x, y1), (node.rect.right(), y2)]
            };
            Connector::Polyline {
                points,
                rounded: false,
            }
        }
        Route::AxisV => {
            let x1 = before.rect.x + before.rect.w / 2.0;
            let points = if node.rect.center_y() >= before.rect.center_y() {
                vec![(x1, before.rect.bottom()), (node_cx, node.rect.y)]
            } else {
                vec![(x1, before.rect.y), (node_cx, node.rect.bottom())]
            };
            Connector::Polyline {
                points,
                rounded: false,
            }
        }
        Route::Hang => {
            let axis = parent.rect.center_y();
            let edge = if node.rect.center_y() < axis {
                node.rect.bottom()
            } else {
                node.rect.y
            };
            Connector::Polyline {
                points: vec![(node_cx, axis), (node_cx, edge)],
                rounded: false,
            }
        }
        Route::Bone => {
            let spine = parent.rect.center_y();
            let edge = if node.rect.center_y() < spine {
                node.rect.bottom()
            } else {
                node.rect.y
            };
            let joint = node_cx - sign * BONE_SLOPE * (spine - edge).abs();
            Connector::Polyline {
                points: vec![(joint, spine), (node_cx, edge)],
                rounded: false,
            }
        }
        Route::Rib => {
            let y = node.rect.center_y();
            let edge = if y > parent.rect.center_y() {
                parent.rect.bottom()
            } else {
                parent.rect.y
            };
            let bone = parent_cx - sign * BONE_SLOPE * (y - edge).abs();
            Connector::Polyline {
                points: vec![(bone, y), (near_x, y)],
                rounded: false,
            }
        }
    })
}

#[cfg(test)]
mod tests {
    //! 用 docs/format/05 里的数值例子核对排位公式。

    use super::*;

    fn leaf(w: f32, h: f32) -> Kid {
        Kid {
            half: (w / 2.0, h / 2.0),
            bounds: Bounds {
                l: -w / 2.0,
                t: -h / 2.0,
                r: w / 2.0,
                b: h / 2.0,
            },
        }
    }

    fn params(primary: Side, secondary: Side, major: f32, minor: f32) -> Column {
        Column {
            primary,
            secondary,
            major,
            minor,
            min_baseline: 0.0,
            snap: Some(15.0),
            branch_edge: false,
            outward: false,
        }
    }

    #[test]
    fn logic_column_matches_the_documented_example() {
        let kids = [leaf(80.0, 30.0); 3];
        let spots = column(
            (50.0, 20.0),
            &kids,
            &params(Side::Right, Side::Down, 26.0, 6.0),
        );
        assert_eq!(spots, [(116.0, -36.0), (116.0, 0.0), (116.0, 36.0)]);
    }

    #[test]
    fn org_row_matches_the_documented_example() {
        let kids = [leaf(80.0, 30.0); 3];
        let spots = column(
            (50.0, 20.0),
            &kids,
            &params(Side::Down, Side::Right, 50.0, 35.0),
        );
        assert_eq!(spots, [(-115.0, 85.0), (0.0, 85.0), (115.0, 85.0)]);
    }

    #[test]
    fn mind_map_halves_match_the_documented_example() {
        let heights = [30.0; 3];
        assert_eq!(right_count(&heights, 35.0, &[false; 4]), 2);
        let mut right = params(Side::Right, Side::Down, 50.0, 35.0);
        right.min_baseline = 130.0;
        right.snap = Some(50.0);
        let spots = column((50.0, 20.0), &[leaf(80.0, 30.0); 2], &right);
        assert_eq!(spots, [(140.0, -65.0), (140.0, 65.0)]);
    }

    #[test]
    fn brace_column_aligns_branch_edges_and_keeps_a_gap() {
        let mut brace = params(Side::Right, Side::Down, 50.0 + BRACE_GAP, 35.0);
        brace.branch_edge = true;
        brace.snap = None;
        let spots = column((50.0, 20.0), &[leaf(80.0, 30.0); 3], &brace);
        assert_eq!(spots, [(156.0, -65.0), (156.0, 0.0), (156.0, 65.0)]);
    }

    #[test]
    fn a_child_near_the_parent_line_snaps_onto_it() {
        // 居中后三个锚点在 -21、5、21，只有第二个离父主题的中线不到 15，被拉平。
        let kids = [leaf(80.0, 30.0), leaf(80.0, 10.0), leaf(80.0, 10.0)];
        let spots = column(
            (50.0, 20.0),
            &kids,
            &params(Side::Right, Side::Down, 26.0, 6.0),
        );
        let ys: Vec<f32> = spots.iter().map(|s| s.1).collect();
        assert_eq!(ys, [-26.0, 0.0, 16.0]);
    }
}
