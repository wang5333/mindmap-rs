//! 量出每个主题的盒子，并把可见的主题按先序排好。用显式栈，深树不会耗尽调用栈。

use crate::{
    Metrics, Placed, PlacedImage, PlacedMarker, PlacedNote, PlacedTask, Rect, Side, TextMeasurer,
};
use mm_model::{Document, TopicKey};
use mm_style::SheetStyles;

pub(crate) struct Tree {
    /// 先序排列。子主题的下标一定大于父主题。
    pub nodes: Vec<Placed>,
    /// 每个节点可见的子主题在 `nodes` 里的下标。
    pub children: Vec<Vec<usize>>,
    pub skipped_aux: usize,
    /// 因专区折叠（zones[].folded）而隐藏的成员主题及其后代数量。
    pub zone_hidden: usize,
}

/// 画布 `sheet.extra["zones"]` 里折叠专区引用的主题 id 集合。
/// 依据 docs/format/02 §7：专区 items 是主题 id 数组，folded 为真时原版画布
/// 隐藏成员；隐藏范围按成员整棵子树处理（成员一藏其后代无法排版，未经原版确认，
/// 审计条目 zone.fold 要求「成员不排版不绘制，验证坐标不存在」）。
pub(crate) fn folded_zone_items(
    doc: &Document,
    root: TopicKey,
) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    let Some(page) = doc.sheet_of(root) else {
        return out;
    };
    let Some(zones) = doc
        .sheets()
        .get(page)
        .and_then(|sheet| sheet.extra.get("zones"))
        .and_then(|v| v.as_array())
    else {
        return out;
    };
    for zone in zones {
        if zone.get("folded").and_then(|v| v.as_bool()) != Some(true) {
            continue;
        }
        if let Some(items) = zone.get("items").and_then(|v| v.as_array()) {
            for item in items {
                if let Some(id) = item.as_str()
                    && !id.is_empty()
                {
                    out.insert(id.to_string());
                }
            }
        }
    }
    out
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
        zone_hidden: 0,
    };
    // 专区折叠：folded 专区的成员 id 集合（02 §7）。命中者整棵子树不排版。
    let folded_zone_items = folded_zone_items(doc, root);
    // 画布级笔记/任务显示设置与 task.highlight 集合（见 docs/format/02 §1、§13.1）。
    let mut sheet_notes_display = "icon";
    let mut sheet_tasks_display = "block";
    let mut hide_creator = false;
    let mut highlight_filter_owned = String::new();
    let mut highlight_ids_owned: Vec<String> = Vec::new();
    if let Some(idx) = doc.sheet_of(root) {
        let extra = &doc.sheets()[idx].extra;
        if let Some(v) = extra.get("topicNotesDisplay").and_then(|v| v.as_str()) {
            sheet_notes_display = if v == "block" { "block" } else { "icon" };
        }
        if let Some(v) = extra.get("topicTasksDisplay").and_then(|v| v.as_str()) {
            sheet_tasks_display = v;
        }
        if extra
            .get("topicTasksCreatorVisibility")
            .and_then(|v| v.as_str())
            == Some("hidden")
        {
            hide_creator = true;
        }
        // 旧版自定义扩展也参与判定（P1 迁移期兼容）。
        if let Some(exts) = extra.get("extensions").and_then(|v| v.as_array()) {
            for ext in exts {
                if ext.get("provider").and_then(|v| v.as_str())
                    == Some("org.xmind.ui.task.settings")
                    && let Some(content) = ext.get("content")
                {
                    if content.get("displayInTopic").and_then(|v| v.as_bool()) == Some(false) {
                        sheet_tasks_display = "none";
                    }
                    if content.get("hideCreator").and_then(|v| v.as_bool()) == Some(true) {
                        hide_creator = true;
                    }
                }
                if ext.get("provider").and_then(|v| v.as_str())
                    == Some("org.xmind.ui.task.highlight")
                    && let Some(content) = ext.get("content")
                {
                    highlight_filter_owned = content
                        .get("filter")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    highlight_ids_owned = content
                        .get("topics")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_str())
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default();
                }
            }
        }
    }
    let tasks_in_topic = sheet_tasks_display != "none" && sheet_tasks_display != "icon";
    let highlight_filter = highlight_filter_owned.as_str();
    let highlight_ids: Vec<&str> = highlight_ids_owned.iter().map(String::as_str).collect();
    // 编号计数：父节点下标 → pattern → 计数器（docs/format/05 §12）。
    let mut counters: Vec<std::collections::HashMap<String, u64>> = Vec::new();
    // 父节点的编号全文本（含 tiered 前缀），供子主题 tiered 拼接。
    let mut full_texts: Vec<Option<String>> = Vec::new();

    let mut stack: Vec<(TopicKey, Option<usize>, usize)> = vec![(root, None, 0)];
    while let Some((key, parent, depth)) = stack.pop() {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        // 专区折叠消费点：成员（及其整棵子树）不排版、不绘制，数量如实计入
        // zone_hidden。根主题即使被 items 引用也绝不隐藏——否则整张画布消失，
        // 画布上不再有任何可交互对象，与专区「圈起一批主题」的语义不符。
        if key != root && folded_zone_items.contains(topic.id.as_str()) {
            tree.zone_hidden += doc.walk(key).count();
            continue;
        }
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
        // 笔记与任务几何（在盒子尺寸定案前参与高度计算）。
        let note_text = topic
            .extra
            .get("notes")
            .and_then(|n| n.pointer("/plain/content"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let topic_notes_display = topic.extra.get("notesDisplay").and_then(|v| v.as_str());
        let note_mode = topic_notes_display.unwrap_or(sheet_notes_display);
        let want_note_icon = note_text.is_some() && note_mode != "block";
        let task_info = if tasks_in_topic {
            task_row(topic, hide_creator)
        } else {
            None
        };
        let task_h = task_info.as_ref().map_or(0.0, |_| font_size * 0.72 + 8.0);
        let h = h + task_h;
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
        let mut marker_list: Vec<PlacedMarker> = content
            .markers
            .into_iter()
            .map(|(id, x, y, size)| PlacedMarker {
                id,
                x: x + pad_x,
                y: y + pad_y,
                size,
            })
            .collect();
        // 取消态注入 mm-task-cancelled 伪标记（灰底白叉）：独立于进度标记，
        // 让「取消」在主题上直接可见（贯穿渲染，docs §13.1 cancelled 未经原版确认如实标注）。
        let want_cancelled_marker =
            tasks_in_topic && topic_task_status(topic).as_deref() == Some("cancelled");
        if want_cancelled_marker {
            let cell = font_size * 4.0 / 3.0;
            let last_right = marker_list
                .iter()
                .map(|m| m.x + m.size)
                .fold(0.0f32, f32::max);
            let x = if marker_list.is_empty() {
                0.0
            } else {
                last_right + 4.0
            };
            let y = marker_list.first().map_or(pad_y, |m| m.y);
            marker_list.push(PlacedMarker {
                id: "mm-task-cancelled".into(),
                x,
                y,
                size: cell,
            });
        }
        if want_note_icon {
            // 笔记图标追加在标记队列末尾，不影响已有标记布局（自创 id mm-note）。
            let cell = font_size * 4.0 / 3.0;
            let last_right = marker_list
                .iter()
                .map(|m| m.x + m.size)
                .fold(0.0f32, f32::max);
            let x = if marker_list.is_empty() {
                0.0
            } else {
                last_right + 4.0
            };
            let y = marker_list.first().map_or(pad_y, |m| m.y);
            marker_list.push(PlacedMarker {
                id: "mm-note".into(),
                x,
                y,
                size: cell,
            });
        }
        let placed_note = if note_mode == "block" {
            note_text
                .as_deref()
                .map(|raw| place_note(raw, measurer, font_size, h))
        } else {
            None
        };
        let placed_task = task_info.map(|info| PlacedTask {
            text: info,
            rect: Rect {
                x: pad_x,
                y: h - task_h + 4.0,
                w: w - pad_x * 2.0,
                h: font_size * 0.72,
            },
            status: topic_task_status(topic),
            progress: topic_task_progress(topic),
            priority: topic_task_priority(topic),
        });
        let is_highlighted = !highlight_ids.is_empty()
            && highlight_ids.contains(&topic.id.as_str())
            && highlight_matches(topic, highlight_filter);
        tree.nodes.push(Placed {
            topic: key,
            rect: Rect {
                x: 0.0,
                y: 0.0,
                w,
                h,
            },
            note: placed_note,
            task: placed_task,
            highlighted: is_highlighted,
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
            markers: marker_list,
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
        let (mut w, mut h) = match (side("width"), side("height")) {
            (Some(w), Some(h)) => (w, h),
            (Some(s), None) | (None, Some(s)) => (s, s),
            (None, None) => (IMAGE_FALLBACK, IMAGE_FALLBACK),
        };
        // 旋转 90°/270° 时图片的占位宽高互换，旋转 0°/180° 不变。
        let rotation = image.get("rotation").and_then(|v| v.as_i64()).unwrap_or(0);
        if rotation.rem_euclid(180) != 0 {
            std::mem::swap(&mut w, &mut h);
        }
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

// ---- 笔记与任务几何（P1 #219/#221/#238：布局输出渲染所需的真实几何）----

/// 内联提取 task 扩展 content 的宏：serde_json 不在本 crate 白名单里，
/// 不能在类型位置具名，固有方法链靠推断即可编译（与上方 position/markers 读取同理）。
macro_rules! task_ext {
    ($topic:expr) => {
        $topic
            .extra
            .get("extensions")?
            .as_array()?
            .iter()
            .find(|e| e.get("provider").and_then(|v| v.as_str()) == Some("org.xmind.ui.task"))?
            .get("content")?
    };
}

/// 笔记卡片文本最大宽度（pt）。超过则折行，最多 6 行，末行加省略号。
const NOTE_MAX_W: f32 = 260.0;
const NOTE_MAX_LINES: usize = 6;
const NOTE_PAD: f32 = 6.0;
const NOTE_GAP: f32 = 4.0;

/// 折行算法：按字宽估算（中日韩 1.0，其余 0.56），不依赖字体。
fn wrap_note_lines(raw: &str, font_size: f32) -> (Vec<String>, f32, f32) {
    let note_font = font_size * 0.78;
    let budget_units = NOTE_MAX_W / note_font;
    let mut lines: Vec<String> = Vec::new();
    let mut widest = 0.0f32;
    for logical in raw.split('\n') {
        let mut cur = String::new();
        let mut cur_w = 0.0f32;
        for ch in logical.chars() {
            let w = if (ch as u32) >= 0x2E80 { 1.0 } else { 0.56 };
            if cur_w + w > budget_units && !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
                widest = widest.max(cur_w);
                cur_w = 0.0;
            }
            cur.push(ch);
            cur_w += w;
        }
        lines.push(cur);
        widest = widest.max(cur_w);
    }
    let mut truncated = false;
    if lines.len() > NOTE_MAX_LINES {
        lines.truncate(NOTE_MAX_LINES);
        truncated = true;
    }
    if truncated && let Some(last) = lines.last_mut() {
        last.push('…');
    }
    let line_h = note_font * 1.35;
    (lines, widest * note_font, line_h)
}

/// 布局笔记卡片：矩形在主题盒子下方 NOTE_GAP 处。
fn place_note(raw: &str, measurer: &dyn TextMeasurer, font_size: f32, box_h: f32) -> PlacedNote {
    let _ = measurer; // 折行用固定字宽估算，保持与字体无关的稳定几何
    let (lines, text_w, line_h) = wrap_note_lines(raw, font_size);
    let w = (text_w + NOTE_PAD * 2.0).max(48.0);
    let h = lines.len() as f32 * line_h + NOTE_PAD * 2.0;
    PlacedNote {
        rect: Rect {
            x: 0.0,
            y: box_h + NOTE_GAP,
            w,
            h,
        },
        lines,
        line_height: line_h,
        text_x: NOTE_PAD,
        text_y: box_h + NOTE_GAP + NOTE_PAD,
    }
}

/// 任务信息行文本：`MM-DD → MM-DD · 40% · 负责人 · 创建者`。
/// 仅展示文件里真实存在的字段；创建者按画布设置隐藏。
fn task_row(topic: &mm_model::Topic, hide_creator: bool) -> Option<String> {
    let content = task_ext!(topic);
    let valid = content
        .get("status")
        .and_then(|v| v.as_str())
        .is_some_and(|s| !s.is_empty())
        || content.get("progress").and_then(|v| v.as_f64()).is_some();
    if !valid {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    let fmt_ms = |ms: u64| -> String {
        let days = (ms / 86_400_000) as i64;
        let (_, m, d) = civil_from_days(days);
        format!("{m:02}-{d:02}")
    };
    let start = content.get("start").and_then(|v| v.as_u64());
    let due = content.get("due").and_then(|v| v.as_u64());
    match (start, due) {
        (Some(s), Some(d)) => parts.push(format!("{} → {}", fmt_ms(s), fmt_ms(d))),
        (Some(s), None) => parts.push(format!("{} →", fmt_ms(s))),
        (None, Some(d)) => parts.push(format!("→ {}", fmt_ms(d))),
        (None, None) => {}
    }
    if let Some(p) = content.get("progress").and_then(|v| v.as_f64()) {
        parts.push(format!("{}%", (p * 100.0).round() as i64));
    }
    if let Some(arr) = content.get("assignees").and_then(|v| v.as_array()) {
        let names: Vec<String> = arr
            .iter()
            .filter_map(|a| {
                a.as_str()
                    .map(str::to_string)
                    .or_else(|| a.get("name").and_then(|v| v.as_str()).map(str::to_string))
            })
            .collect();
        if !names.is_empty() {
            parts.push(names.join(","));
        }
    }
    if !hide_creator && let Some(creator) = content.get("creator").and_then(|v| v.as_str()) {
        parts.push(format!("创建者:{creator}"));
    }
    if parts.is_empty() {
        // 无日期无进度无人的纯待办仍给出一行状态，让 displayInTopic 有真实输出。
        let status = content
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("todo");
        parts.push(match status {
            "done" => "已完成".into(),
            "cancelled" => "已取消".into(),
            other => format!("待办（{other}）"),
        });
    }
    Some(parts.join(" · "))
}

fn topic_task_status(topic: &mm_model::Topic) -> Option<String> {
    let content = task_ext!(topic);
    content.get("status")?.as_str().map(str::to_string)
}

fn topic_task_progress(topic: &mm_model::Topic) -> Option<f32> {
    let content = task_ext!(topic);
    content.get("progress")?.as_f64().map(|v| v as f32)
}

fn topic_task_priority(topic: &mm_model::Topic) -> Option<u8> {
    let content = task_ext!(topic);
    content
        .get("priority")?
        .as_u64()
        .and_then(|v| u8::try_from(v).ok())
}

/// 高亮集合命中判断：done 只算真正完成，cancelled 两个过滤器都不算（独立第三态）。
fn highlight_matches(topic: &mm_model::Topic, filter: &str) -> bool {
    let Some(content) = topic
        .extra
        .get("extensions")
        .and_then(|e| e.as_array())
        .and_then(|arr| {
            arr.iter()
                .find(|e| e.get("provider").and_then(|v| v.as_str()) == Some("org.xmind.ui.task"))
                .and_then(|e| e.get("content"))
        })
    else {
        return false;
    };
    let status = content.get("status").and_then(|v| v.as_str());
    if status == Some("cancelled") {
        return false;
    }
    let done = status == Some("done")
        || content
            .get("progress")
            .and_then(|v| v.as_f64())
            .is_some_and(|p| p >= 1.0);
    match filter {
        "done" => done,
        "todo" => !done,
        _ => true,
    }
}

/// Howard Hinnant 算法：从 1970-01-01 起的整日数换算为公历 `(年, 月, 日)`。
/// 与 export/gantt.rs 中的实现一致（纯函数、无依赖）。
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}
