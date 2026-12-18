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
        // customWidth 是整个节点盒的宽（06 §1.6），上限 3000。
        // 换算内容宽的精确形状修正（circle 的 √2、ellipse 数值搜索）未实现，
        // 按 rect/roundedRect 的近似：内容宽 = customWidth − 2·pad_x。
        let custom_width = topic
            .extra
            .get("customWidth")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| (v as f32).min(3000.0));
        // 富文本：attributedTitle 段数组，逐段量字（fontSize 段级覆盖有效；
        // 粗体的宽度修正不在 TextMeasurer 能力内，见 PlacedSpan 说明）。
        let spans_in: Vec<(String, f32, Option<String>, Option<String>)> = topic
            .extra
            .get("attributedTitle")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|span| {
                        let text = span.get("text")?.as_str()?.to_string();
                        if text.is_empty() {
                            return None;
                        }
                        let size = ["fo:font-size", "fo:fontSize"]
                            .iter()
                            .find_map(|k| span.get(*k))
                            .and_then(|v| v.as_f64())
                            .filter(|v| v.is_finite() && *v > 0.0)
                            .map(|v| v as f32)
                            .unwrap_or(font_size);
                        let weight = ["fo:font-weight", "fo:fontWeight"]
                            .iter()
                            .find_map(|k| span.get(*k))
                            .and_then(|v| v.as_str())
                            .map(str::to_string);
                        let color = span
                            .get("fo:color")
                            .and_then(|v| v.as_str())
                            .map(str::to_string);
                        Some((text, size, weight, color))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let text = if spans_in.is_empty() {
            match custom_width {
                Some(cw) => {
                    // 内容宽减去前缀宽是标题最大宽（06 §1.6）。前缀在 content() 里
                    // 才知道，这里先用内容宽上限折行（近似，多折一行的情况见简化说明）。
                    let max_w = (cw - pad_x * 2.0).max(10.0);
                    wrap_text(topic.title_str(), font_size, max_w, measurer)
                }
                None => measurer.measure(topic.title_str(), font_size),
            }
        } else {
            // 富文本单行排开（多段折行未实现，见简化说明）：
            // 逐段量字求和，高度取各段最大值。
            let mut w = 0.0f32;
            let mut h = 0.0f32;
            for (t, size, _, _) in &spans_in {
                let m = measurer.measure(t, *size);
                w += m.w;
                h = h.max(m.h);
            }
            crate::Size { w, h }
        };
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
        // customWidth 是硬限制：内容折行后不足时也把盒子撑到 customWidth
        //（06 §1.6「设了 customWidth 的盒子恰好等于 customWidth，除非内容更宽」）。
        let width_floor = custom_width.unwrap_or(metrics.min_width);
        let (w, h) = crate::draw::grow(
            style.shape,
            (content.size.w + pad_x * 2.0).max(width_floor),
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
        // 自由主题按画布 arrangeableLayerOrder 排序入栈（02 §1：数组末尾最上层，
        // 后入后出所以倒序排，出栈时最上层最后排版、最后绘制）。
        if key == root {
            let layer_order: Vec<String> = doc
                .sheet_of(key)
                .and_then(|page| doc.sheets().get(page))
                .and_then(|sheet| sheet.extra.get("arrangeableLayerOrder"))
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            if !layer_order.is_empty() {
                // 本轮循环统一处理 detached：排序后逐个入栈，跳过下面的通用分支。
                for group in topic.aux().iter().rev() {
                    if group.kind != "detached" {
                        continue;
                    }
                    let mut items: Vec<(mm_model::TopicKey, usize)> = group
                        .items
                        .iter()
                        .enumerate()
                        .map(|(i, &k)| (k, i))
                        .collect();
                    let rank = |k: mm_model::TopicKey, fallback: usize| {
                        doc.topic(k)
                            .and_then(|t| layer_order.iter().position(|id| *id == t.id))
                            .map(|p| p + group.items.len())
                            .unwrap_or(fallback)
                    };
                    items.sort_by_key(|&(k, i)| rank(k, i));
                    for &(child_key, _) in items.iter().rev() {
                        if doc.topic(child_key).and_then(floating_position).is_some() {
                            stack.push((child_key, None, 0));
                        } else {
                            tree.skipped_aux += doc.walk(child_key).count();
                        }
                    }
                }
            }
        }
        let layered = key == root
            && doc
                .sheet_of(key)
                .and_then(|page| doc.sheets().get(page))
                .and_then(|sheet| sheet.extra.get("arrangeableLayerOrder"))
                .is_some();
        for group in topic.aux().iter().rev() {
            for child_key in group.items.iter().rev() {
                if layered && key == root && group.kind == "detached" {
                    // 已在上面按层序处理。
                    continue;
                }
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
            spans: if spans_in.is_empty() {
                None
            } else {
                // 段在标题行内依次排开。x 相对盒子左上角（与 text 同一基准）。
                let base = shift(content.text);
                let mut cursor = base.x;
                let mut out = Vec::with_capacity(spans_in.len());
                for (t, size, weight, color) in spans_in {
                    let m = measurer.measure(&t, size);
                    out.push(crate::PlacedSpan {
                        text: t,
                        rect: Rect {
                            x: cursor,
                            y: base.y,
                            w: m.w,
                            h: m.h,
                        },
                        weight,
                        color,
                        font_size: size,
                    });
                    cursor += m.w;
                }
                Some(out)
            },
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

/// 用二分法做贪心折行：每行放入尽可能多的字符使宽度不超过 max_w。
/// 这是排版近似（真实换行按词边界并依赖字体回退），docs/format/06 §2.1
/// 只说用 foreignObject 测量，没给算法细节。
fn wrap_text(title: &str, font_size: f32, max_w: f32, measurer: &dyn TextMeasurer) -> crate::Size {
    let chars: Vec<char> = title.chars().collect();
    if chars.is_empty() {
        return measurer.measure(title, font_size);
    }
    let line_h = measurer.measure("行", font_size).h;
    let mut widest = 0.0f32;
    let mut lines = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        // 二分找这一行能放下的最多字符数。
        let (mut lo, mut hi) = (1usize, chars.len() - i);
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let probe: String = chars[i..i + mid].iter().collect();
            if measurer.measure(&probe, font_size).w <= max_w {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let line: String = chars[i..i + lo].iter().collect();
        widest = widest.max(measurer.measure(&line, font_size).w);
        lines += 1;
        i += lo;
    }
    crate::Size {
        w: widest,
        h: line_h * lines.max(1) as f32,
    }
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
