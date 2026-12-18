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
        // 外形有斜边或弧线时盒子要更大，文字居中，内边距按最终的盒子重算。
        let content = content(topic, text, font_size);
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
/// 规则来自 docs/format/06 §1.1，未经原版样本核对。
fn content(topic: &mm_model::Topic, text: crate::Size, font_size: f32) -> Content {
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
    let prefix = match ids.len() {
        0 => 0.0,
        n => cell + step * (n - 1) as f32 + GAP_X,
    };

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
