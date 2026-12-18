//! 量出每个主题的盒子，并把可见的主题按先序排好。用显式栈，深树不会耗尽调用栈。

use crate::{Metrics, Placed, PlacedImage, PlacedMarker, Rect, Side, TextMeasurer};
use mm_model::{Document, TopicKey};
use mm_style::SheetStyles;

pub(crate) struct Tree {
    /// 先序排列。子主题的下标一定大于父主题。
    pub nodes: Vec<Placed>,
    /// 每个节点可见的子主题在 `nodes` 里的下标。
    pub children: Vec<Vec<usize>>,
    pub skipped_aux: usize,
}

pub(crate) fn floating_position(topic: &mm_model::Topic) -> Option<(f32, f32)> {
    let pos = topic.extra.get("position")?;
    let x = pos.get("x")?.as_f64()?;
    let y = pos.get("y")?.as_f64()?;
    if x.abs() <= 1e7 && y.abs() <= 1e7 {
        Some((x as f32, y as f32))
    } else {
        None
    }
}

pub(crate) fn measure(
    doc: &Document,
    root: TopicKey,
    measurer: &dyn TextMeasurer,
    metrics: &Metrics,
    styles: &SheetStyles,
) -> Tree {
    let mut tree = Tree {
        nodes: Vec::new(),
        children: Vec::new(),
        skipped_aux: 0,
    };
    // 编号计数：父节点下标 → pattern → 计数器（docs/format/05 §12）。
    let mut counters: Vec<std::collections::HashMap<String, u64>> = Vec::new();
    // 父节点的编号全文本（含 tiered 前缀），供子主题 tiered 拼接。
    let mut full_texts: Vec<Option<String>> = Vec::new();
    let mut stack: Vec<(TopicKey, Option<usize>, usize)> = vec![(root, None, 0)];
    while let Some((key, parent, depth)) = stack.pop() {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        let Some(style) = styles.topic(key).cloned() else {
            continue;
        };
        let font_size = style.font_size;
        let (pad_x, pad_y) = crate::padding(&style, styles.builtin_theme, metrics);
        let text = measurer.measure(topic.title_str(), font_size);
        // 编号：父主题的 attached 子主题按 pattern 分开计数（05 §12）。
        // 节点只有 parent 存在时才可能是 attached 子主题（自由分支 parent 为 None）。
        let numbering_text = parent.and_then(|p| {
            let spec = crate::numbering::spec_of(doc, key)?;
            let counter = counters[p].entry(spec.pattern.clone()).or_insert(0);
            if let Some(fixed) = spec.fixed_index {
                *counter = fixed;
            }
            let own = crate::numbering::format(&spec.pattern, *counter);
            *counter += 1;
            if spec.tiered {
                let prefix = full_texts.get(p).cloned().flatten().unwrap_or_default();
                Some(format!("{prefix}{own}"))
            } else {
                Some(own)
            }
        });
        let numbering_size = numbering_text
            .as_ref()
            .map(|t| measurer.measure(t, font_size));
        let numbering_input = numbering_text.as_deref().zip(numbering_size);
        // 外形有斜边或弧线时盒子要更大，文字居中，内边距按最终的盒子重算。
        let content = content(topic, text, font_size, numbering_input);
        let (w, h) = crate::draw::grow(
            style.shape,
            (content.size.w + pad_x * 2.0).max(metrics.min_width),
            content.size.h + pad_y * 2.0,
        );
        let (pad_x, pad_y) = ((w - content.size.w) / 2.0, (h - content.size.h) / 2.0);
        let shift = |r: Rect| Rect {
            x: r.x + pad_x,
            y: r.y + pad_y,
            ..r
        };
        let index = tree.nodes.len();
        let aux_kind =
            matches!(topic.slot(), mm_model::Slot::Aux(k) if k == "summary" || k == "callout")
                .then(|| match topic.slot() {
                    mm_model::Slot::Aux(k) => k.clone(),
                    _ => String::new(),
                });
        counters.push(std::collections::HashMap::new());
        full_texts.push(numbering_text.clone());
        // 自由分支不受中心主题折叠影响。先入栈，让它们在主树之后绘制和命中。
        let mut hidden = if topic.folded {
            topic
                .children()
                .iter()
                .map(|&k| doc.walk(k).count())
                .sum::<usize>()
        } else {
            0
        };
        for group in topic.aux().iter().rev() {
            for child_key in group.items.iter().rev() {
                if key == root
                    && group.kind == "detached"
                    && doc.topic(*child_key).and_then(floating_position).is_some()
                {
                    stack.push((*child_key, None, 0));
                } else if matches!(group.kind.as_str(), "summary" | "callout") && !topic.folded {
                    // 概要与标注参与排版：位置由 engine 的后处理按规则计算
                    //（docs/format/06 §3.3、§3.4），不占父主题的普通子主题位次。
                    stack.push((*child_key, Some(index), depth + 1));
                } else {
                    let subtree_count = doc.walk(*child_key).count();
                    if topic.folded {
                        hidden += subtree_count;
                    } else {
                        tree.skipped_aux += subtree_count;
                    }
                }
            }
        }
        tree.nodes.push(Placed {
            topic: key,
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
            pad_x,
            pad_y,
            style,
            parent,
            hidden,
            text: shift(content.text),
            markers: content
                .markers
                .into_iter()
                .map(|(id, x, y, size)| PlacedMarker {
                    id,
                    x: x + pad_x,
                    y: y + pad_y,
                    size,
                })
                .collect(),
            image: content.image.map(|(src, rect)| PlacedImage {
                src,
                rect: shift(rect),
            }),
            numbering: content
                .numbering
                .map(|(text, rect)| crate::PlacedNumbering {
                    text,
                    rect: shift(rect),
                }),
            aux: aux_kind,
        });
        tree.children.push(Vec::new());
        if let Some(parent) = parent {
            tree.children[parent].push(index);
        }
        if !topic.folded {
            // 倒序入栈，出栈时就是文档里的顺序。
            for &child in topic.children().iter().rev() {
                stack.push((child, Some(index), depth + 1));
            }
        }
    }
    tree
}

/// 主题盒子里的内容怎么摆。坐标相对内容区的左上角。
struct Content {
    size: crate::Size,
    text: Rect,
    markers: Vec<(String, f32, f32, f32)>,
    image: Option<(String, Rect)>,
    numbering: Option<(String, Rect)>,
}

/// 横向相邻两项之间的间隔。
const GAP_X: f32 = 10.0;
/// 纵向相邻两项之间的间隔。
const GAP_Y: f32 = 12.0;
/// 文件没写图片尺寸时用的边长。原版会按原图等比缩进 200×200，
/// 布局这一层读不到图片本身，先用一个固定的方块。
const IMAGE_FALLBACK: f32 = 120.0;
const IMAGE_MAX: f32 = 4000.0;

/// 标记在标题左边排成一排，互相叠住半个；图片按 `align` 放在标题的上下左右。
/// 编号在最前（docs/format/06 §1.1：前缀 = 横排[编号(右10), 勾选, 标记组(右10), 优先级]），
/// 宽上限 300、不换行。规则未经原版样本核对。
fn content(
    topic: &mm_model::Topic,
    text: crate::Size,
    font_size: f32,
    numbering: Option<(&str, crate::Size)>,
) -> Content {
    let ids: Vec<String> = topic
        .extra
        .get("markers")
        .and_then(|m| m.as_array())
        .into_iter()
        .flatten()
        .filter_map(|m| m.get("markerId")?.as_str())
        .map(str::to_string)
        .collect();
    let cell = font_size * 4.0 / 3.0;
    let step = cell - font_size / 2.0;
    let markers_w = match ids.len() {
        0 => 0.0,
        n => cell + step * (n - 1) as f32 + GAP_X,
    };
    // 编号在标记之前，宽上限 300（06 §1.1）。
    let numbering_w = numbering
        .map(|(_, size)| size.w.min(300.0) + GAP_X)
        .unwrap_or(0.0);
    let prefix = numbering_w + markers_w;

    let picture = topic.extra.get("image").and_then(|image| {
        let src = image.get("src")?.as_str()?.to_string();
        let side = |key: &str| {
            image
                .get(key)
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .filter(|v| v.is_finite() && *v > 0.0)
                .map(|v| v.min(IMAGE_MAX))
        };
        let (w, h) = match (side("width"), side("height")) {
            (Some(w), Some(h)) => (w, h),
            (Some(s), None) | (None, Some(s)) => (s, s),
            (None, None) => (IMAGE_FALLBACK, IMAGE_FALLBACK),
        };
        let align = image.get("align").and_then(|a| a.as_str()).unwrap_or("top");
        Some((src, w, h, align.to_string()))
    });

    // 中心组：图片和标题。
    let (group, mut text_at, image_at) = match &picture {
        None => ((text.w, text.h), (0.0, 0.0), None),
        Some((_, w, h, align)) => match align.as_str() {
            "left" | "right" => {
                let height = text.h.max(*h);
                let (image_x, text_x) = if align == "left" {
                    (0.0, w + GAP_X)
                } else {
                    (text.w + GAP_X, 0.0)
                };
                (
                    (w + GAP_X + text.w, height),
                    (text_x, (height - text.h) / 2.0),
                    Some((image_x, (height - h) / 2.0)),
                )
            }
            other => {
                let width = text.w.max(*w);
                let (image_y, text_y) = if other == "bottom" {
                    (text.h + GAP_Y, 0.0)
                } else {
                    (0.0, h + GAP_Y)
                };
                (
                    (width, h + GAP_Y + text.h),
                    ((width - text.w) / 2.0, text_y),
                    Some(((width - w) / 2.0, image_y)),
                )
            }
        },
    };

    // 标记对齐标题那一行，而不是整个中心组。
    let title_center = text_at.1 + text.h / 2.0;
    // 标记比标题高时，整个中心组往下让出位置。没有标记就不用让。
    let lift = if prefix > 0.0 {
        (cell / 2.0 - title_center).max(0.0)
    } else {
        0.0
    };
    text_at = (text_at.0 + prefix, text_at.1 + lift);
    let markers = ids
        .into_iter()
        .enumerate()
        .map(|(i, id)| (id, step * i as f32, title_center + lift - cell / 2.0, cell))
        .collect();
    let image = picture.zip(image_at).map(|((src, w, h, _), (x, y))| {
        (
            src,
            Rect {
                x: x + prefix,
                y: y + lift,
                w,
                h,
            },
        )
    });
    let bottom =
        (group.1 + lift).max(title_center + lift + if prefix > 0.0 { cell / 2.0 } else { 0.0 });
    let numbering_at = numbering.map(|(text, size)| {
        let w = size.w.min(300.0);
        (
            text.to_string(),
            Rect {
                x: 0.0,
                y: title_center + lift - size.h / 2.0,
                w,
                h: size.h,
            },
        )
    });
    Content {
        size: crate::Size {
            w: prefix + group.0,
            h: bottom,
        },
        text: Rect {
            x: text_at.0,
            y: text_at.1,
            w: text.w,
            h: text.h,
        },
        markers,
        image,
        numbering: numbering_at,
    }
}
