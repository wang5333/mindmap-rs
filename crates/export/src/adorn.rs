//! 附加物几何：关系线、外框、概要、标注、编号。
//!
//! 布局层（mm-layout）目前只排普通子主题，不产出这些对象的坐标。本模块在
//! 已有布局结果之上，按 docs/format/05 §12、06 §3 的规则把它们的显示几何算
//! 出来，供 SVG/位图/PDF 渲染共用。所有几何都标注了依据；标注「推断」的
//! 部分是没有用原版样本核对过的近似（括号形状、编号分隔符等）。
//!
//! 只读文档与布局结果，不修改任何东西。

use mm_layout::{Color, Kind, Placed, Rect, Shape, SheetLayout, Side, TextMeasurer, TopicStyle};
use mm_model::{Document, TopicKey};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt::Write;

/// 一条要画的关系线。
#[derive(Clone, Debug)]
pub struct RelDraw {
    /// 联系在文件里的 id（桌面拖动控制点时回写给引擎）。
    pub id: String,
    /// SVG path 的 `d`，布局坐标系。
    pub d: String,
    pub stroke: Color,
    pub width: f32,
    /// 标题文字与中点坐标（曲线 t=0.5 处）。
    pub title: Option<(f32, f32, String)>,
    /// 参与画布尺寸计算的包围盒（含控制点）。
    pub bounds: Rect,
    /// 起点端/终点端锚点（主题中心，布局坐标）。W8 追加：拖动控制点换算需要。
    pub end1: (f32, f32),
    pub end2: (f32, f32),
    /// 两端控制点的绝对位置（布局坐标；无控制点时退化为连线三分点）。
    pub ctrl1: (f32, f32),
    pub ctrl2: (f32, f32),
}

/// 一个要画的外框。
#[derive(Clone, Debug)]
pub struct BoundaryDraw {
    pub file_id: String,
    /// 外框宿主题（范围相对它的普通子主题下标）。W8 追加：画布手柄拖动需要。
    pub parent: TopicKey,
    /// 覆盖范围（闭区间下标）。master 外框为 None（不可拖动）。
    pub range: Option<(usize, usize)>,
    pub body: Rect,
    pub radius: f32,
    pub fill: Option<(Color, f32)>,
    pub stroke: Color,
    pub stroke_width: f32,
    pub dashed: bool,
    /// 标题文字、左下角坐标与颜色。
    pub title: Option<(f32, f32, String, Color)>,
}

/// 一个概要：括号 + 概要主题节点。
#[derive(Clone, Debug)]
pub struct SummaryDraw {
    /// 括号路径（SVG path 的 `d`）。
    pub brace_d: String,
    pub stroke: Color,
    pub stroke_width: f32,
    /// 概要主题，按普通主题画法渲染。
    pub node: Placed,
    pub bounds: Rect,
}

/// 一个标注主题及其指向父主题的引线。
#[derive(Clone, Debug)]
pub struct CalloutDraw {
    pub node: Placed,
    /// 从标注边缘指向父主题中心的引线两端。
    pub tail: ((f32, f32), (f32, f32)),
    pub tail_color: Color,
}

/// 一个要画的专区（P1 #202，W8）。
/// 几何依据 docs/observed/02 §6：区域体即 position/size（布局坐标，未经原版确认，
/// 与本仓库导出裁切同一约定）；标题贴在体上方，高出体 34、左边与体差 1，
/// 文字在标题框内左对齐、左缩进 10。折叠的专区照常画体（成员被布局隐藏，
/// 专区容器本身不消失，与 zone.fold 命令「只写折叠值」的语义一致）。
#[derive(Clone, Debug)]
pub struct ZoneDraw {
    pub id: String,
    /// 区域体矩形（布局坐标）。
    pub body: Rect,
    /// 填充色与不透明度（0-1）。默认 #ffffff33（§5.5.3）。
    pub fill: (Color, f32),
    pub stroke: Color,
    pub stroke_width: f32,
    pub dashed: bool,
    /// 标题文本、文字基线起点与颜色。标题框在体上方 TITLE_HEIGHT 高。
    pub title: Option<(f32, f32, String, Color)>,
    /// 标题框矩形（用于桌面命中：点在标题上也算命中专区）。
    pub title_rect: Option<Rect>,
}

/// 专区标题露出高度（docs/observed/02 §6：区域整体高 = 体高 + 34）。
pub const ZONE_TITLE_HEIGHT: f32 = 34.0;

/// 一个编号标签。x/y 是文本基线起点（左对齐）。
#[derive(Clone, Debug)]
pub struct NumberDraw {
    pub topic: TopicKey,
    pub x: f32,
    pub y: f32,
    pub text: String,
}

/// 一张画布的附加物计算结果与如实统计。
#[derive(Clone, Debug, Default)]
pub struct Adornments {
    pub relationships: Vec<RelDraw>,
    pub boundaries: Vec<BoundaryDraw>,
    /// 专区，按文件数组顺序（arrange* 命令排序后的层序，末尾最上层）。
    pub zones: Vec<ZoneDraw>,
    /// 数据不合法（缺 position/size、宽高非正）而没有画出的专区个数。
    pub skipped_zones: usize,
    pub summaries: Vec<SummaryDraw>,
    pub callouts: Vec<CalloutDraw>,
    pub numbers: Vec<NumberDraw>,
    /// 画出来的关系线条数与其中带标题的条数。
    pub rendered_relationships: usize,
    pub rendered_relationship_titles: usize,
    /// 因为端点缺失或端点是本软件不认识的对象而没有画出的条数。
    pub skipped_relationships: usize,
    pub skipped_relationship_titles: usize,
    /// 概要/标注/外框因为范围或数据不合法而没有画出的个数。
    pub skipped_summaries: usize,
    pub skipped_callouts: usize,
    pub skipped_boundaries: usize,
}

impl Adornments {
    /// 附加物是否为空（没有任何需要画的东西）。
    pub fn is_empty(&self) -> bool {
        self.relationships.is_empty()
            && self.boundaries.is_empty()
            && self.zones.is_empty()
            && self.summaries.is_empty()
            && self.callouts.is_empty()
            && self.numbers.is_empty()
    }

    /// 附加物在布局坐标系里的包围盒（用于扩展画布尺寸）。
    pub fn bounds(&self) -> Option<Rect> {
        let mut acc: Option<Rect> = None;
        let mut grow = |r: Rect| {
            acc = Some(match acc {
                Some(a) => union(a, r),
                None => r,
            });
        };
        for rel in &self.relationships {
            grow(rel.bounds);
        }
        for b in &self.boundaries {
            grow(b.body);
        }
        for z in &self.zones {
            grow(z.body);
            if let Some(title_rect) = z.title_rect {
                grow(title_rect);
            }
        }
        for s in &self.summaries {
            grow(s.bounds);
        }
        for c in &self.callouts {
            grow(c.node.rect);
        }
        for n in &self.numbers {
            // 编号文字向左伸出节点，给出一个保守的宽度估计参与画布扩展。
            let w = n.text.chars().count() as f32 * 14.0;
            grow(Rect {
                x: n.x - w,
                y: n.y - 16.0,
                w: w + 4.0,
                h: 20.0,
            });
        }
        acc
    }
}

fn union(a: Rect, b: Rect) -> Rect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    Rect {
        x,
        y,
        w: (a.x + a.w).max(b.x + b.w) - x,
        h: (a.y + a.h).max(b.y + b.h) - y,
    }
}

fn union_opt(a: Option<Rect>, b: Rect) -> Rect {
    match a {
        Some(u) => union(u, b),
        None => b,
    }
}

const FALLBACK_STYLE_FONT: f32 = 14.0;

/// 计算一张画布的全部附加物。
///
/// * `style_of` 按主题键给出解析好的样式（会话层用 `mm_style::resolve` 提供）。
///   查不到样式时按 docs/format/06 §2.3 的兜底字号 14 与圆角矩形处理。
pub fn adorn_sheet(
    doc: &Document,
    sheet: usize,
    layout: &SheetLayout,
    measurer: &dyn TextMeasurer,
    style_of: &dyn Fn(TopicKey) -> Option<TopicStyle>,
) -> Adornments {
    let mut out = Adornments::default();
    let Some(sheet_obj) = doc.sheets().get(sheet) else {
        return out;
    };
    // 主题键 → 布局节点下标。
    let mut at: HashMap<TopicKey, usize> = HashMap::with_capacity(layout.nodes.len());
    for (i, node) in layout.nodes.iter().enumerate() {
        at.insert(node.topic, i);
    }

    compute_relationships(doc, sheet_obj, layout, &at, &mut out);
    compute_zones(sheet_obj, &mut out);
    // 逐主题计算外框、概要、标注、编号。显式栈，不用递归。
    let mut stack = vec![sheet_obj.root];
    let mut done_boundaries = std::collections::HashSet::new();
    while let Some(key) = stack.pop() {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        for &child in topic.children() {
            stack.push(child);
        }
        let Some(&pi) = at.get(&key) else {
            continue;
        };
        let cx = AuxCtx {
            doc,
            layout,
            at: &at,
            measurer,
            style_of,
        };
        boundaries_for(&cx, key, topic, pi, &mut done_boundaries, &mut out);
        summaries_for(&cx, key, topic, pi, &mut out);
        callouts_for(&cx, key, pi, &mut out);
    }
    compute_numbering(doc, sheet_obj.root, layout, &at, measurer, &mut out);
    out
}

// ---- 专区（P1 #202）----

fn compute_zones(sheet: &mm_model::Sheet, out: &mut Adornments) {
    let Some(zones) = sheet.extra.get("zones").and_then(Value::as_array) else {
        return;
    };
    for zone in zones {
        let Some(obj) = zone.as_object() else {
            out.skipped_zones += 1;
            continue;
        };
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let pos = obj.get("position").and_then(Value::as_object);
        let size = obj.get("size").and_then(Value::as_object);
        let xywh = pos.zip(size).and_then(|(p, s)| {
            let x = p.get("x")?.as_f64()?;
            let y = p.get("y")?.as_f64()?;
            let w = s.get("width")?.as_f64()?;
            let h = s.get("height")?.as_f64()?;
            (x.is_finite()
                && y.is_finite()
                && w.is_finite()
                && h.is_finite()
                && w > 0.0
                && h > 0.0
                && x.abs() <= 1e7
                && y.abs() <= 1e7)
                .then_some((x as f32, y as f32, w as f32, h as f32))
        });
        let Some((x, y, w, h)) = xywh else {
            out.skipped_zones += 1;
            continue;
        };
        // 样式（docs/format/03 §5.5.3：边框 #000000/1/solid、填充 #ffffff33、
        // 文字 inherited——实测标题为深色，按 #333333 近似，未经原版确认）。
        let props = obj.get("style").and_then(|s| s.get("properties"));
        let prop_str = |keys: &[&str]| -> Option<&str> {
            keys.iter()
                .find_map(|k| props.and_then(|p| p.get(*k)).and_then(Value::as_str))
        };
        let fill_color = prop_str(&["svg:fill", "fillColor"])
            .and_then(Color::parse)
            .unwrap_or(Color::rgb(0xff, 0xff, 0xff));
        let fill_opacity = prop_str(&["svg:opacity", "fillOpacity"])
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(0.2)
            .clamp(0.0, 1.0);
        let stroke = prop_str(&["line-color", "lineColor", "svg:stroke"])
            .and_then(Color::parse)
            .unwrap_or(Color::BLACK);
        let stroke_width = prop_str(&["line-width", "lineWidth", "svg:stroke-width"])
            .and_then(|s| s.trim_end_matches("pt").parse::<f32>().ok())
            .filter(|v| v.is_finite() && *v > 0.0 && *v <= 40.0)
            .unwrap_or(1.0);
        let dashed = matches!(
            prop_str(&["line-pattern", "linePattern"]),
            Some("dash") | Some("dot") | Some("dashdot")
        );
        let body = Rect { x, y, w, h };
        let title_text = obj
            .get("title")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .map(str::to_string);
        let (title, title_rect) = match title_text {
            Some(text) => {
                // 标题框：体上方、左边与体差 1、宽按文字估算（下限 44，
                // 上限不裁——文字如实完整显示，框宽只是背景范围）。
                let text_color = prop_str(&["fo:color", "textColor"])
                    .and_then(Color::parse)
                    .unwrap_or(Color::rgb(0x33, 0x33, 0x33));
                let est_w = (text.chars().count() as f32 * 14.0 + 20.0).max(44.0);
                let tr = Rect {
                    x: x + 1.0,
                    y: y - ZONE_TITLE_HEIGHT,
                    w: est_w,
                    h: ZONE_TITLE_HEIGHT,
                };
                (
                    Some((x + 11.0, y - ZONE_TITLE_HEIGHT + 22.0, text, text_color)),
                    Some(tr),
                )
            }
            None => (None, None),
        };
        out.zones.push(ZoneDraw {
            id,
            body,
            fill: (fill_color, fill_opacity),
            stroke,
            stroke_width,
            dashed,
            title,
            title_rect,
        });
    }
}

// ---- 关系线 ----

fn rel_title_text(rel: &Value) -> Option<String> {
    if let Some(t) = rel.get("title").and_then(Value::as_str)
        && !t.is_empty()
    {
        return Some(t.to_string());
    }
    // attributedTitle：只取纯文本段拼接（样式不还原，如实按纯文本画）。
    if let Some(segs) = rel.get("attributedTitle").and_then(Value::as_array) {
        let text: String = segs
            .iter()
            .filter_map(|s| s.get("text").and_then(Value::as_str))
            .collect();
        if !text.is_empty() {
            return Some(text);
        }
    }
    None
}

fn compute_relationships(
    doc: &Document,
    sheet: &mm_model::Sheet,
    layout: &SheetLayout,
    at: &HashMap<TopicKey, usize>,
    out: &mut Adornments,
) {
    let Some(rels) = sheet.extra.get("relationships").and_then(Value::as_array) else {
        return;
    };
    for rel in rels {
        let titled = rel_title_text(rel);
        let (Some(e1), Some(e2)) = (
            rel.get("end1Id").and_then(Value::as_str),
            rel.get("end2Id").and_then(Value::as_str),
        ) else {
            out.skipped_relationships += 1;
            if titled.is_some() {
                out.skipped_relationship_titles += 1;
            }
            continue;
        };
        // 端点可以是主题或外框。外框在此阶段还没算，先只支持主题端点；
        // 外框端点在第二轮补（见下方 boundary_endpoints）。
        let center_of = |id: &str| -> Option<(f32, f32, TopicKey)> {
            let key = doc.find(id)?;
            let &idx = at.get(&key)?;
            let r = layout.nodes[idx].rect;
            Some((r.x + r.w / 2.0, r.center_y(), key))
        };
        let (Some((x1, y1, _k1)), Some((x2, y2, k2))) = (center_of(e1), center_of(e2)) else {
            out.skipped_relationships += 1;
            if titled.is_some() {
                out.skipped_relationship_titles += 1;
            }
            continue;
        };
        // 控制点（docs/format/02 §4）：键 "0"/"1" 对应两端；{x,y} 是相对端点
        // 锚点的偏移，{angle, amount} 是极坐标（amount 为两端距离比例，angle
        // 相对两端连线方向，属于推断）。
        let dist = ((x2 - x1).powi(2) + (y2 - y1).powi(2)).sqrt().max(1.0);
        let base_angle = (y2 - y1).atan2(x2 - x1);
        let ctrl = |end: &str, bx: f32, by: f32| -> (f32, f32) {
            let Some(point) = rel
                .get("controlPoints")
                .and_then(|cp| cp.get(end))
                .filter(|p| p.is_object())
            else {
                // 缺省控制点：沿两端连线方向伸出 1/3 距离，得到平滑曲线。
                return (bx, by);
            };
            if let (Some(x), Some(y)) = (
                point.get("x").and_then(Value::as_f64),
                point.get("y").and_then(Value::as_f64),
            ) {
                return (bx + x as f32, by + y as f32);
            }
            if let (Some(angle), Some(amount)) = (
                point.get("angle").and_then(Value::as_f64),
                point.get("amount").and_then(Value::as_f64),
            ) {
                let a = base_angle + angle as f32;
                let len = amount as f32 * dist;
                return (bx + a.cos() * len, by + a.sin() * len);
            }
            (bx, by)
        };
        // 没有控制点信息时用三次贝塞尔的默认控制点（1/3、2/3 处）。
        let default_c1 = (x1 + (x2 - x1) / 3.0, y1 + (y2 - y1) / 3.0);
        let default_c2 = (x1 + (x2 - x1) * 2.0 / 3.0, y1 + (y2 - y1) * 2.0 / 3.0);
        let has_cp = rel.get("controlPoints").is_some_and(|cp| cp.is_object());
        let (c1, c2) = if has_cp {
            (ctrl("0", x1, y1), ctrl("1", x2, y2))
        } else {
            (default_c1, default_c2)
        };
        // 曲线中点（t=0.5 的三次贝塞尔）。
        let mid = |t: f32| {
            let mt = 1.0 - t;
            let x = mt * mt * mt * x1
                + 3.0 * mt * mt * t * c1.0
                + 3.0 * mt * t * t * c2.0
                + t * t * t * x2;
            let y = mt * mt * mt * y1
                + 3.0 * mt * mt * t * c1.1
                + 3.0 * mt * t * t * c2.1
                + t * t * t * y2;
            (x, y)
        };
        let (mx, my) = mid(0.5);
        // 线色：关系线自身的 style 优先（line-color / svg:stroke），否则按
        // follow-target-topic 取终点主题的分支线色（推断，未经原版确认）。
        let style_props = rel.get("style").and_then(|s| s.get("properties"));
        let color_value = |keys: &[&str]| -> Option<Color> {
            keys.iter().find_map(|k| {
                style_props
                    .and_then(|p| p.get(*k))
                    .and_then(Value::as_str)
                    .and_then(Color::parse)
            })
        };
        let stroke = color_value(&["line-color", "svg:stroke"]).unwrap_or_else(|| {
            at.get(&k2)
                .map(|&i| layout.nodes[i].style.line_color)
                .unwrap_or(Color::rgb(0x8a, 0x92, 0xa6))
        });
        let width = style_props
            .and_then(|p| p.get("line-width").or_else(|| p.get("svg:stroke-width")))
            .and_then(Value::as_str)
            .and_then(|s| s.trim_end_matches("pt").parse::<f32>().ok())
            .filter(|w| w.is_finite() && *w > 0.0 && *w <= 40.0)
            .unwrap_or(2.0);
        let mut d = String::with_capacity(96);
        let _ = write!(
            d,
            "M{x1:.1} {y1:.1} C{c0x:.1} {c0y:.1} {c1x:.1} {c1y:.1} {x2:.1} {y2:.1}",
            c0x = c1.0,
            c0y = c1.1,
            c1x = c2.0,
            c1y = c2.1,
        );
        // 包围盒取四个点的凸包再外扩线宽。
        let pad = width + 14.0;
        let mut min_x = x1.min(x2).min(c1.0).min(c2.0) - pad;
        let mut min_y = y1.min(y2).min(c1.1).min(c2.1) - pad;
        let mut max_x = x1.max(x2).max(c1.0).max(c2.0) + pad;
        let mut max_y = y1.max(y2).max(c1.1).max(c2.1) + pad;
        if min_x > max_x {
            std::mem::swap(&mut min_x, &mut max_x);
        }
        if min_y > max_y {
            std::mem::swap(&mut min_y, &mut max_y);
        }
        out.rendered_relationships += 1;
        if titled.is_some() {
            out.rendered_relationship_titles += 1;
        }
        out.relationships.push(RelDraw {
            id: rel
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            d,
            stroke,
            width,
            title: titled.map(|t| (mx, my - 6.0, t)),
            bounds: Rect {
                x: min_x,
                y: min_y,
                w: max_x - min_x,
                h: max_y - min_y,
            },
            end1: (x1, y1),
            end2: (x2, y2),
            ctrl1: c1,
            ctrl2: c2,
        });
    }
}

// ---- 子树包围盒工具 ----

/// `nodes[i]` 的整棵子树在先序序列里的结束下标（不含）。
fn subtree_end(nodes: &[Placed], i: usize) -> usize {
    let depth = nodes[i].depth;
    let mut j = i + 1;
    while j < nodes.len() && nodes[j].depth > depth {
        j += 1;
    }
    j
}

/// `nodes[i]` 的子树包围盒（节点矩形之并，近似原版「分支盒」：不含标签组、
/// 折叠按钮与 outerPadding，差异已在模块文档说明）。
fn branch_union(nodes: &[Placed], i: usize) -> Rect {
    let end = subtree_end(nodes, i);
    let mut acc: Option<Rect> = None;
    for node in &nodes[i..end] {
        acc = Some(union_opt(acc, node.rect));
    }
    acc.unwrap_or(nodes[i].rect)
}

/// 解析外框/概要的范围串 `(s,e)`。返回闭区间下标。
fn parse_range(range: &str) -> Option<(usize, usize)> {
    let inner = range.strip_prefix('(')?.strip_suffix(')')?;
    let (s, e) = inner.split_once(',')?;
    let s = s.trim().parse::<usize>().ok()?;
    let e = e.trim().parse::<usize>().ok()?;
    (s <= e).then_some((s, e))
}

/// 外框/概要的公共输入：父主题的 attached 子主题里被 range 覆盖的分支盒并。
/// 返回 `None` 表示范围不合法或子主题不在布局里（折叠等）。
fn range_union(
    doc: &Document,
    parent_key: TopicKey,
    parent_index: usize,
    range: &str,
    layout: &SheetLayout,
    at: &HashMap<TopicKey, usize>,
) -> Option<Rect> {
    let (s, e) = parse_range(range)?;
    let parent = doc.topic(parent_key)?;
    let children = parent.children();
    if e >= children.len() {
        return None;
    }
    let _ = parent_index;
    let mut acc: Option<Rect> = None;
    for &child in &children[s..=e] {
        let &ci = at.get(&child)?;
        acc = Some(union_opt(acc, branch_union(&layout.nodes, ci)));
    }
    acc
}

/// 附加物几何计算的共享上下文：文档、布局与测量服务装箱传递，
/// 避免外框/概要/标注/编号各函数的参数清单膨胀。
pub(crate) struct AuxCtx<'a> {
    pub doc: &'a Document,
    pub layout: &'a SheetLayout,
    pub at: &'a HashMap<TopicKey, usize>,
    pub measurer: &'a dyn TextMeasurer,
    pub style_of: &'a dyn Fn(TopicKey) -> Option<TopicStyle>,
}

// ---- 外框 ----

fn boundaries_for(
    cx: &AuxCtx,
    parent_key: TopicKey,
    topic: &mm_model::Topic,
    parent_index: usize,
    done: &mut std::collections::HashSet<String>,
    out: &mut Adornments,
) {
    let (doc, layout, at) = (cx.doc, cx.layout, cx.at);
    let Some(items) = topic.extra.get("boundaries").and_then(Value::as_array) else {
        return;
    };
    for item in items {
        let file_id = item
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if !file_id.is_empty() && !done.insert(file_id.clone()) {
            continue;
        }
        let range = item.get("range").and_then(Value::as_str).unwrap_or("");
        let inner = if range == "master" {
            Some(branch_union(&layout.nodes, parent_index))
        } else {
            range_union(doc, parent_key, parent_index, range, layout, at)
        };
        let Some(inner) = inner else {
            out.skipped_boundaries += 1;
            continue;
        };
        // 外框样式（docs/observed/03 §282：lineWidth/lineColor/linePattern/
        // fillColor/fillOpacity，以及 textColor/textBackgroundColor）。
        let props = item.get("style").and_then(|s| s.get("properties"));
        let prop_str = |keys: &[&str]| -> Option<&str> {
            keys.iter()
                .find_map(|k| props.and_then(|p| p.get(*k)).and_then(Value::as_str))
        };
        let number = |keys: &[&str], default: f32| -> f32 {
            prop_str(keys)
                .and_then(|s| s.trim_end_matches("pt").parse::<f32>().ok())
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(default)
        };
        let line_width = number(&["lineWidth", "svg:stroke-width"], 2.0).min(40.0);
        let line_color = prop_str(&["lineColor", "svg:stroke"])
            .and_then(Color::parse)
            .unwrap_or(Color::rgb(0x76, 0x7c, 0x88));
        let dashed = matches!(
            prop_str(&["linePattern"]),
            Some("dash") | Some("dot") | Some("dashdot")
        );
        let fill_color = prop_str(&["fillColor", "svg:fill"]).and_then(Color::parse);
        let fill_opacity = number(&["fillOpacity"], 1.0).clamp(0.0, 1.0);
        // 兜底主题：外框默认填充接近透明的灰（推断，未经原版确认）。
        let fill = fill_color.map(|c| (c, fill_opacity));
        // 体外扩 9 + 线宽（docs/format/06 §3.2）。
        let pad = 9.0 + line_width;
        let body = Rect {
            x: inner.x - pad,
            y: inner.y - pad,
            w: inner.w + pad * 2.0,
            h: inner.h + pad * 2.0,
        };
        let radius = (6.0 + line_width).min(body.h / 2.0).min(body.w / 2.0);
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .map(|t| {
                let text_color = prop_str(&["textColor"])
                    .and_then(Color::parse)
                    .unwrap_or(Color::rgb(0x33, 0x33, 0x33));
                // 标题坐在体上边外侧：左下角 = (体左 + 15 + lw, 体上)。
                (
                    body.x + 15.0 + line_width,
                    body.y - 4.0,
                    t.to_string(),
                    text_color,
                )
            });
        let range_idx = if range == "master" {
            None
        } else {
            parse_range(range)
        };
        out.boundaries.push(BoundaryDraw {
            file_id,
            parent: parent_key,
            range: range_idx,
            body,
            radius,
            fill,
            stroke: line_color,
            stroke_width: line_width.max(0.5),
            dashed,
            title,
        });
    }
}

// ---- 概要 ----

/// 概要括号的朝向。
#[derive(Clone, Copy, PartialEq)]
enum Facing {
    Right,
    Left,
    Down,
    Up,
}

/// 由被范围第一个子主题相对父主题的位置判断概要朝向。
fn facing_of(parent: &Placed, first_child: &Placed) -> Facing {
    let dx =
        (first_child.rect.x + first_child.rect.w / 2.0) - (parent.rect.x + parent.rect.w / 2.0);
    let dy = first_child.rect.center_y() - parent.rect.center_y();
    if dx.abs() >= dy.abs() {
        if dx >= 0.0 {
            Facing::Right
        } else {
            Facing::Left
        }
    } else if dy >= 0.0 {
        Facing::Down
    } else {
        Facing::Up
    }
}

/// 复制 tidy 的内容测量（普通子主题用）：标题 + 标记前缀 + 图片，
/// 返回 (盒宽, 盒高, 文字矩形(相对盒左上), padx, pady)。
/// 形状按圆角矩形近似（概要/标注极少用异形；差异已在模块文档说明）。
fn measure_aux_box(
    topic: &mm_model::Topic,
    font_size: f32,
    pad: (f32, f32),
    measurer: &dyn TextMeasurer,
) -> (f32, f32, Rect) {
    let text = measurer.measure(topic.title_str(), font_size);
    let ids = topic
        .extra
        .get("markers")
        .and_then(|m| m.as_array())
        .map(|arr| arr.len())
        .unwrap_or(0);
    let cell = font_size * 4.0 / 3.0;
    let step = cell - font_size / 2.0;
    let prefix = if ids == 0 {
        0.0
    } else {
        cell + step * (ids as f32 - 1.0) + 10.0
    };
    let (img_w, img_h) = match topic.extra.get("image") {
        Some(image) => {
            let side = |key: &str| {
                image
                    .get(key)
                    .and_then(Value::as_f64)
                    .map(|v| v as f32)
                    .filter(|v| v.is_finite() && *v > 0.0)
            };
            match (side("width"), side("height")) {
                (Some(w), Some(h)) => (w, h),
                (Some(s), None) | (None, Some(s)) => (s, s),
                (None, None) => (120.0, 120.0),
            }
        }
        None => (0.0, 0.0),
    };
    let content_w = prefix + text.w.max(img_w);
    let content_h = if img_h > 0.0 {
        img_h + 12.0 + text.h
    } else {
        text.h
    };
    let w = (content_w + pad.0 * 2.0).max(36.0);
    let h = content_h + pad.1 * 2.0;
    let text_rect = Rect {
        x: pad.0 + prefix + (text.w.max(img_w) - text.w) / 2.0,
        y: pad.1 + if img_h > 0.0 { img_h + 12.0 } else { 0.0 },
        w: text.w,
        h: text.h,
    };
    (w, h, text_rect)
}

/// 给概要/标注主题构造一个可渲染的 Placed（位置随后由调用方定）。
fn aux_placed(
    topic_key: TopicKey,
    topic: &mm_model::Topic,
    style: Option<TopicStyle>,
    measurer: &dyn TextMeasurer,
    depth: usize,
    parent: Option<usize>,
) -> Placed {
    let style = style.unwrap_or_else(|| TopicStyle {
        kind: Kind::Summary,
        shape: Shape::RoundedRect,
        shape_id: String::new(),
        fill: Some(Color::rgb(0xff, 0xff, 0xff)),
        border_color: Some(Color::rgb(0x9a, 0xa0, 0xa6)),
        border_width: 1.0,
        text_color: Color::rgb(0x1f, 0x2a, 0x44),
        font_size: FALLBACK_STYLE_FONT,
        bold: false,
        italic: false,
        underline: false,
        strike: false,
        align: mm_layout::Align::Left,
        line_color: Color::rgb(0x9a, 0xa0, 0xa6),
        line_width: 1.0,
        line_class: mm_layout::LineClass::RoundedElbow,
    });
    let font_size = if style.font_size.is_finite() && style.font_size > 0.0 {
        style.font_size
    } else {
        FALLBACK_STYLE_FONT
    };
    let pad = crate::aux_padding(&style);
    let (w, h, text_rect) = measure_aux_box(topic, font_size, pad, measurer);
    Placed {
        topic: topic_key,
        rect: Rect {
            x: 0.0,
            y: 0.0,
            w,
            h,
        },
        depth,
        side: Side::Center,
        grow: Side::Right,
        horizontal_order: None,
        font_size,
        pad_x: pad.0,
        pad_y: pad.1,
        style,
        parent,
        hidden: 0,
        text: text_rect,
        markers: Vec::new(),
        image: None,
        note: None,
        task: None,
        highlighted: false,
        numbering: None,
        aux: None,
        spans: None,
    }
}

fn summaries_for(
    cx: &AuxCtx,
    parent_key: TopicKey,
    topic: &mm_model::Topic,
    parent_index: usize,
    out: &mut Adornments,
) {
    let (doc, layout, at) = (cx.doc, cx.layout, cx.at);
    let (measurer, style_of) = (cx.measurer, cx.style_of);
    let Some(items) = topic.extra.get("summaries").and_then(Value::as_array) else {
        return;
    };
    for item in items {
        let Some(range) = item.get("range").and_then(Value::as_str) else {
            out.skipped_summaries += 1;
            continue;
        };
        let Some(inner) = range_union(doc, parent_key, parent_index, range, layout, at) else {
            out.skipped_summaries += 1;
            continue;
        };
        let Some(topic_id) = item.get("topicId").and_then(Value::as_str) else {
            out.skipped_summaries += 1;
            continue;
        };
        let Some(summary_key) = doc.find(topic_id) else {
            out.skipped_summaries += 1;
            continue;
        };
        let Some(summary_topic) = doc.topic(summary_key) else {
            out.skipped_summaries += 1;
            continue;
        };
        // 布局层已排布概要主题节点（含括号连线进 links）时由布局几何渲染，
        // 附加物层不再重复计算，避免同一条概要在 SVG 里画两遍。
        if at.contains_key(&summary_key) {
            continue;
        }
        // 朝向：第一个被概要的子主题相对父主题的方向。
        let facing = topic
            .children()
            .first()
            .and_then(|&c| at.get(&c))
            .map(|&ci| facing_of(&layout.nodes[parent_index], &layout.nodes[ci]))
            .unwrap_or(Facing::Right);

        // 括号线宽：兜底主题 2（docs/format/06 §3.3 的例子）。
        let line_width = 2.0f32;
        let line_color = Color::rgb(0x76, 0x7c, 0x88);
        let mut node = aux_placed(
            summary_key,
            summary_topic,
            style_of(summary_key),
            measurer,
            layout.nodes[parent_index].depth + 1,
            Some(parent_index),
        );

        // 几何（docs/format/06 §3.3，向右生长的规范坐标）：
        //   起止线 = R + 9 + lw/2；尖端 = 起止线 + lw + 22；参考点 = 尖端 + lw/2 + 9
        //   括号竖直范围 = [范围上 − 2 − lw/2, 范围下 + 2 + lw/2]，中点对齐概要中心。
        // 对 Left/Down/Up 做镜像。
        let horizontal = matches!(facing, Facing::Right | Facing::Left);
        let sign = match facing {
            Facing::Right | Facing::Down => 1.0f32,
            _ => -1.0f32,
        };
        // 规范坐标（沿朝向为正）的范围起止。
        let (r_far, span_lo, span_hi) = if horizontal {
            let far = if sign > 0.0 {
                inner.x + inner.w
            } else {
                inner.x
            };
            (far, inner.y, inner.y + inner.h)
        } else {
            let far = if sign > 0.0 {
                inner.y + inner.h
            } else {
                inner.y
            };
            (far, inner.x, inner.x + inner.w)
        };
        let brace_line = r_far + sign * (9.0 + line_width / 2.0);
        let tip = brace_line + sign * (line_width + 22.0);
        let ref_pos = tip + sign * (line_width / 2.0 + 9.0);
        let span_top = span_lo - 2.0 - line_width / 2.0;
        let span_bottom = span_hi + 2.0 + line_width / 2.0;
        let mid = (span_top + span_bottom) / 2.0;

        // 概要主题定位：分支盒近边在参考点（近似为节点近边），竖直中心对齐中点。
        if horizontal {
            let x = if sign > 0.0 {
                ref_pos
            } else {
                ref_pos - node.rect.w
            };
            node.rect.x = x;
            node.rect.y = mid - node.rect.h / 2.0;
        } else {
            let y = if sign > 0.0 {
                ref_pos
            } else {
                ref_pos - node.rect.h
            };
            node.rect.y = y;
            node.rect.x = mid - node.rect.w / 2.0;
        }

        // 括号路径：两条臂从起止线两端弯向尖端。
        // 形状区分（angle/square/round/straight/curly）：文件未写形状时按 square。
        // round/curly 用二次曲线，其余用折线（近似，未经原版确认）。
        let shape = summary_topic
            .extra
            .get("style")
            .and_then(|s| s.get("properties"))
            .and_then(|p| {
                p.get("shape-class")
                    .or_else(|| p.get("summary-shape-class"))
            })
            .and_then(Value::as_str)
            .unwrap_or("square");
        let curved = shape.contains("round") || shape.contains("curly");
        let bend = sign * (tip - brace_line).abs() / if curved { 2.0 } else { 3.0 };
        let pt = |along: f32, across: f32| -> (f32, f32) {
            if horizontal {
                (along, across)
            } else {
                (across, along)
            }
        };
        let mut brace_d = String::with_capacity(160);
        for lo_hi in [(span_top, true), (span_bottom, false)] {
            let (span_edge, _) = lo_hi;
            let (sx, sy) = pt(brace_line, span_edge);
            let (bx, by) = pt(brace_line + bend, span_edge);
            let (tx, ty) = pt(tip, mid);
            if curved {
                let _ = write!(
                    brace_d,
                    "M{sx:.1} {sy:.1} Q{bx:.1} {by:.1} {tx:.1} {ty:.1} "
                );
            } else {
                let _ = write!(
                    brace_d,
                    "M{sx:.1} {sy:.1} L{bx:.1} {by:.1} L{tx:.1} {ty:.1} "
                );
            }
        }
        // 包围盒：括号 ∪ 概要主题。
        let brace_min_a = brace_line.min(tip) - line_width;
        let brace_max_a = brace_line.max(tip) + line_width;
        let brace_rect = if horizontal {
            Rect {
                x: brace_min_a,
                y: span_top - line_width,
                w: brace_max_a - brace_min_a,
                h: span_bottom - span_top + line_width * 2.0,
            }
        } else {
            Rect {
                x: span_top - line_width,
                y: brace_min_a,
                w: span_bottom - span_top + line_width * 2.0,
                h: brace_max_a - brace_min_a,
            }
        };
        let bounds = union(brace_rect, brace_rect_node(&node));
        out.summaries.push(SummaryDraw {
            brace_d,
            stroke: line_color,
            stroke_width: line_width,
            node,
            bounds,
        });
    }
}

fn brace_rect_node(node: &Placed) -> Rect {
    node.rect
}

// ---- 标注 ----

fn callouts_for(cx: &AuxCtx, parent_key: TopicKey, parent_index: usize, out: &mut Adornments) {
    let (doc, layout, measurer, style_of) = (cx.doc, cx.layout, cx.measurer, cx.style_of);
    let at = cx.at;
    let Some(parent_topic) = doc.topic(parent_key) else {
        return;
    };
    let mut callout_keys: Vec<TopicKey> = Vec::new();
    for group in parent_topic.aux() {
        if group.kind == "callout" {
            callout_keys.extend(group.items.iter().copied());
        }
    }
    if callout_keys.is_empty() {
        return;
    }
    let parent_node = &layout.nodes[parent_index];
    let parent_rect = parent_node.rect;
    let parent_cx = parent_rect.x + parent_rect.w / 2.0;
    let parent_cy = parent_rect.center_y();
    // 障碍：父节点 + 全部可见后代（docs/format/06 §3.4）；
    // 已放置的标注也计入障碍，否则同父多个标注会叠在一起。
    let end = subtree_end(&layout.nodes, parent_index);
    let mut obstacles: Vec<Rect> = layout.nodes[parent_index..end]
        .iter()
        .map(|n| n.rect)
        .collect();

    for key in callout_keys {
        let Some(callout) = doc.topic(key) else {
            out.skipped_callouts += 1;
            continue;
        };
        // 布局层已排布该标注节点（含引线进 links、多标注互撞推开）时由布局几何
        // 渲染，附加物层跳过，避免同一条标注画两遍且坐标不一致。
        if at.contains_key(&key) {
            continue;
        }
        let mut node = aux_placed(
            key,
            callout,
            style_of(key),
            measurer,
            parent_node.depth + 1,
            Some(parent_index),
        );
        let pos = callout
            .extra
            .get("position")
            .and_then(|p| {
                let x = p.get("x")?.as_f64()?;
                let y = p.get("y")?.as_f64()?;
                Some((x as f32, y as f32))
            })
            .filter(|(x, y)| x.abs() <= 1e7 && y.abs() <= 1e7);
        match pos {
            Some((px, py)) => {
                node.rect.x = parent_cx + px - node.rect.w / 2.0;
                node.rect.y = parent_cy + py - node.rect.h / 2.0;
            }
            None => {
                // 缺省：父节点正上方、水平居中、间隔 5（推断）。
                node.rect.x = parent_cx - node.rect.w / 2.0;
                node.rect.y = parent_rect.y - node.rect.h - 5.0;
            }
        }
        // 防重叠：与障碍相交时竖直推开 5（docs/format/06 §3.4）。
        // 标注中心在父中心上方时往上推，否则往下推。上限 40 次避免死循环。
        for _ in 0..40 {
            let hit = obstacles.iter().any(|o| node.rect.intersects(o));
            if !hit {
                break;
            }
            let center = node.rect.y + node.rect.h / 2.0;
            if center < parent_cy {
                // 推到最低相交障碍的上边再减 5。
                let top = obstacles
                    .iter()
                    .filter(|o| node.rect.intersects(o))
                    .map(|o| o.y)
                    .fold(f32::INFINITY, f32::min);
                node.rect.y = top - node.rect.h - 5.0;
            } else {
                let bottom = obstacles
                    .iter()
                    .filter(|o| node.rect.intersects(o))
                    .map(|o| o.y + o.h)
                    .fold(f32::NEG_INFINITY, f32::max);
                node.rect.y = bottom + 5.0;
            }
        }
        // 引线：从标注盒子朝向父主题那一边的中点，指向父主题中心。
        let cx = node.rect.x + node.rect.w / 2.0;
        let cy = node.rect.y + node.rect.h / 2.0;
        let from = if cy < parent_cy {
            (cx, node.rect.y + node.rect.h)
        } else {
            (cx, node.rect.y)
        };
        obstacles.push(node.rect);
        out.callouts.push(CalloutDraw {
            node,
            tail: (from, (parent_cx, parent_cy)),
            tail_color: Color::rgb(0x9a, 0xa0, 0xa6),
        });
    }
}

// ---- 编号 ----

/// 读取主题的编号扩展 `org.xmind.ui.numbering`。
fn numbering_ext(topic: &mm_model::Topic) -> Option<(String, bool, Option<i64>)> {
    let exts = topic.extra.get("extensions")?.as_array()?;
    for ext in exts {
        if ext.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.numbering") {
            let content = ext.get("content")?;
            let pattern = content
                .get("pattern")
                .and_then(Value::as_str)
                .unwrap_or("numeral-arabic")
                .to_string();
            let tiered = content
                .get("tiered")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let fixed = content.get("fixedIndex").and_then(Value::as_i64);
            return Some((pattern, tiered, fixed));
        }
    }
    None
}

/// 序号文本。`n` 从 1 起。模式见 docs/format/05 §12。
pub(crate) fn number_text(n: i64, pattern: &str) -> Option<String> {
    if n < 1 {
        return None;
    }
    let n = n as u64;
    Some(match pattern {
        "numeral-roman" => format!("{}.", roman(n)?),
        "alphabet-uppercase" => format!("{}.", letters(n, true)),
        "alphabet-lowercase" => format!("{}.", letters(n, false)),
        _ => format!("{n}."),
    })
}

/// 1-3999 的罗马数字（大写）。
fn roman(n: u64) -> Option<String> {
    if n == 0 || n > 3999 {
        return None;
    }
    const TABLE: &[(u64, &str)] = &[
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut rest = n;
    let mut out = String::new();
    for &(v, s) in TABLE {
        while rest >= v {
            out.push_str(s);
            rest -= v;
        }
    }
    Some(out)
}

/// A..Z, AA, AB, ...（类似表格列名）。
fn letters(mut n: u64, upper: bool) -> String {
    let mut buf = Vec::new();
    while n > 0 {
        n -= 1;
        buf.push((n % 26) as u8);
        n /= 26;
    }
    buf.reverse();
    buf.iter()
        .map(|c| {
            if upper {
                (b'A' + c) as char
            } else {
                (b'a' + c) as char
            }
        })
        .collect()
}

fn compute_numbering(
    doc: &Document,
    root: TopicKey,
    layout: &SheetLayout,
    at: &HashMap<TopicKey, usize>,
    measurer: &dyn TextMeasurer,
    out: &mut Adornments,
) {
    // 父主题 → 每个子主题的编号文本。按 docs/format/05 §12：连续同 pattern 计数，
    // fixedIndex 重置计数器；tiered 时拼接父编号（分隔符推断为直接相连）。
    // 显式栈遍历整棵树。
    let mut labels: HashMap<TopicKey, String> = HashMap::new();
    let mut stack = vec![root];
    while let Some(key) = stack.pop() {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        let children = topic.children();
        let mut counter: i64 = 0;
        let mut active_pattern: Option<String> = None;
        for &child in children {
            stack.push(child);
            let Some(ctopic) = doc.topic(child) else {
                continue;
            };
            let Some((pattern, tiered, fixed)) = numbering_ext(ctopic) else {
                continue;
            };
            if active_pattern.as_deref() != Some(pattern.as_str()) {
                // 新的一组：计数器从第一个主题的 fixedIndex（缺省 0）开始。
                counter = fixed.unwrap_or(0);
                active_pattern = Some(pattern.clone());
            } else if let Some(f) = fixed {
                counter = f;
            }
            // 序号 = 计数器；文本用 序号+1（序号从 0 起算，docs §12）。
            let own = number_text(counter + 1, &pattern);
            counter += 1;
            let Some(own) = own else { continue };
            let label = if tiered {
                match labels.get(&key) {
                    Some(parent_label) => {
                        // 推断：父编号末尾的 "." 不重复出现。
                        format!("{}{}", parent_label.trim_end_matches('.'), {
                            let own_core = own.trim_end_matches('.');
                            format!(".{own_core}.")
                        })
                    }
                    None => own.clone(),
                }
            } else {
                own.clone()
            };
            labels.insert(child, label);
        }
    }
    // 把编号放到节点标题左边。y 对齐标题第一行基线。
    for (key, label) in &labels {
        let Some(&idx) = at.get(key) else { continue };
        let node = &layout.nodes[idx];
        let text = node.absolute(node.text);
        let line_height = node.font_size * 1.4;
        let size = measurer.measure(label, node.font_size);
        let y = text.center_y() - line_height * (line_count(doc, *key) as f32 - 1.0) / 2.0
            + node.font_size * 0.35;
        out.numbers.push(NumberDraw {
            topic: *key,
            x: text.x - size.w - 6.0,
            y,
            text: label.clone(),
        });
    }
}

fn line_count(doc: &Document, key: TopicKey) -> usize {
    doc.topic(key)
        .map(|t| t.title_str().split('\n').count())
        .unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_text_patterns() {
        assert_eq!(number_text(1, "numeral-arabic").as_deref(), Some("1."));
        assert_eq!(number_text(12, "numeral-arabic").as_deref(), Some("12."));
        assert_eq!(number_text(1, "numeral-roman").as_deref(), Some("I."));
        assert_eq!(number_text(9, "numeral-roman").as_deref(), Some("IX."));
        assert_eq!(
            number_text(2024, "numeral-roman").as_deref(),
            Some("MMXXIV.")
        );
        assert_eq!(number_text(4000, "numeral-roman"), None);
        assert_eq!(number_text(1, "alphabet-uppercase").as_deref(), Some("A."));
        assert_eq!(
            number_text(27, "alphabet-uppercase").as_deref(),
            Some("AA.")
        );
        assert_eq!(
            number_text(28, "alphabet-lowercase").as_deref(),
            Some("ab.")
        );
    }

    #[test]
    fn parse_range_validation() {
        assert_eq!(parse_range("(0,2)"), Some((0, 2)));
        assert_eq!(parse_range("(3,3)"), Some((3, 3)));
        assert_eq!(parse_range("(2,1)"), None);
        assert_eq!(parse_range("master"), None);
        assert_eq!(parse_range("(0,)"), None);
    }
}
