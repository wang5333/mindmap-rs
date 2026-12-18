//! 导出。画图的格式只读布局结果，不自己排版；文本类格式（Markdown、OPML）
//! 只遍历主题树，不需要布局。
//!
//! SVG 同时是画面的参照实现：将来 GPU 画布画出来的位置应该和这里一致，
//! 因为两者读的是同一份布局结果。

mod bg_remove;
mod gantt;
mod raster;
mod video;
pub use bg_remove::{ImageInfo, decode_image_info, remove_image_background};
pub use gantt::{GanttTask, render_gantt_svg};
pub use raster::{RasterFormat, RasterOptions, rasterize, svg_to_raster};
pub use video::{PitchSlide, render_pitch_mp4};
mod markdown;
mod office;
mod opml;
mod pdf;
mod textbundle;
mod tree;

pub use markdown::markdown;
pub use office::{docx, pptx, xlsx, xlsx_table};
pub use opml::opml;
pub use pdf::{
    PdfImagePage, PdfOptions, PrintPageOptions, pdf_from_jpegs, render_print_pages, text_image_page,
};
pub use textbundle::{TEXTBUNDLE_INFO, textpack, textpack_with_assets};
pub use tree::TextExport;

use mm_layout::{Connector, Outline, Placed, Prim, Seg, SheetLayout, marker_art, outline};
use mm_model::Document;
use std::fmt::Write;

const MARGIN: f32 = 32.0;
const FONT: &str = "system-ui, 'PingFang SC', 'Microsoft YaHei', sans-serif";

/// 把一张画布的布局画成 SVG。主题上的图片只画出占位的框。
pub fn svg(doc: &Document, layout: &SheetLayout) -> String {
    svg_with_images(doc, layout, &|_| None)
}

/// 把一张画布的布局画成 SVG。`image` 按文件包里的条目名给出图片内容，
/// 给不出的图片画成占位的框。
pub fn svg_with_images(
    doc: &Document,
    layout: &SheetLayout,
    image: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> String {
    let bounds = layout.bounds;
    let (width, height) = (bounds.w + MARGIN * 2.0, bounds.h + MARGIN * 2.0);
    render_svg(
        doc,
        layout,
        image,
        (width, height),
        Some(layout.background.to_hex()),
        None,
    )
}

fn render_svg(
    doc: &Document,
    layout: &SheetLayout,
    image: &dyn Fn(&str) -> Option<Vec<u8>>,
    (width, height): (f32, f32),
    background: Option<String>,
    date: Option<(&str, bool)>,
) -> String {
    let bounds = layout.bounds;
    let (dx, dy) = (
        (width - bounds.w) * 0.5 - bounds.x,
        (height
            - bounds.h
            - if date.is_some() {
                raster::DATE_HEIGHT
            } else {
                0.
            })
            * 0.5
            - bounds.y,
    );

    let mut out = String::new();
    // 写入 String 不会失败，忽略返回值。
    let _ = write!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width:.0}" height="{height:.0}" viewBox="0 0 {width:.1} {height:.1}" font-family="{FONT}">"#
    );
    if let Some(color) = background {
        let _ = write!(out, r#"<rect width="100%" height="100%" fill="{color}"/>"#);
    }
    let _ = write!(out, r#"<g transform="translate({dx:.1} {dy:.1})">"#);

    for link in &layout.links {
        let mut d = String::new();
        let mut join = "miter";
        match &link.shape {
            Connector::Curve([a, b, c, e]) => {
                let _ = write!(
                    d,
                    "M{:.1} {:.1} C{:.1} {:.1} {:.1} {:.1} {:.1} {:.1}",
                    a.0, a.1, b.0, b.1, c.0, c.1, e.0, e.1
                );
            }
            Connector::Polyline { points, rounded } => {
                if *rounded {
                    join = "round";
                }
                for (i, (x, y)) in points.iter().enumerate() {
                    let _ = write!(d, "{}{x:.1} {y:.1}", if i == 0 { "M" } else { " L" });
                }
            }
            Connector::Path(segments) => {
                for segment in segments {
                    let _ = match segment {
                        Seg::Move((x, y)) => write!(d, "M{x:.1} {y:.1} "),
                        Seg::Line((x, y)) => write!(d, "L{x:.1} {y:.1} "),
                        Seg::Quad((cx, cy), (x, y)) => {
                            write!(d, "Q{cx:.1} {cy:.1} {x:.1} {y:.1} ")
                        }
                    };
                }
            }
        }
        let _ = write!(
            out,
            r#"<path d="{d}" fill="none" stroke="{}" stroke-width="{:.1}" stroke-linejoin="{join}"/>"#,
            link.color.to_hex(),
            link.width
        );
    }

    for node in &layout.nodes {
        draw_node(&mut out, doc, node, image);
    }
    out.push_str("</g>");
    if let Some((label, light)) = date {
        draw_date(&mut out, width, height, label, light);
    }
    out.push_str("</svg>\n");
    out
}

fn draw_node(
    out: &mut String,
    doc: &Document,
    node: &Placed,
    image: &dyn Fn(&str) -> Option<Vec<u8>>,
) {
    let rect = node.rect;
    let style = &node.style;
    // task.highlight 突出光圈：画在形状之下，外圈 3px 露出来，不遮盖文字。
    if node.highlighted {
        let _ = write!(
            out,
            r##"<rect class="task-highlight" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="6" fill="#f59e0b" fill-opacity="0.25" stroke="#f59e0b" stroke-width="2.5"/>"##,
            rect.x - 4.0,
            rect.y - 4.0,
            rect.w + 8.0,
            rect.h + 8.0
        );
    }
    let fill = style.fill.map_or("none".to_string(), |c| c.to_hex());
    let stroke = match style.border_color {
        Some(color) if style.border_width > 0.0 => color.to_hex(),
        _ => "none".to_string(),
    };
    let paint = format!(
        r#"fill="{fill}" stroke="{stroke}" stroke-width="{:.1}""#,
        style.border_width
    );
    match outline(style.shape, rect) {
        Outline::RoundRect { radius } => {
            let _ = write!(
                out,
                r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{radius:.1}" {paint}/>"#,
                rect.x, rect.y, rect.w, rect.h
            );
        }
        Outline::Ellipse => {
            let _ = write!(
                out,
                r#"<ellipse cx="{:.1}" cy="{:.1}" rx="{:.1}" ry="{:.1}" {paint}/>"#,
                rect.x + rect.w / 2.0,
                rect.center_y(),
                rect.w / 2.0,
                rect.h / 2.0
            );
        }
        Outline::Polygon(points) => {
            let list: Vec<String> = points
                .iter()
                .map(|(x, y)| format!("{x:.1},{y:.1}"))
                .collect();
            let _ = write!(out, r#"<polygon points="{}" {paint}/>"#, list.join(" "));
        }
        Outline::Underline => {
            let y = rect.bottom();
            let _ = write!(
                out,
                r#"<line x1="{:.1}" y1="{y:.1}" x2="{:.1}" y2="{y:.1}" stroke="{}" stroke-width="{:.1}"/>"#,
                rect.x,
                rect.right(),
                style.line_color.to_hex(),
                style.line_width
            );
        }
    }

    let title = doc.topic(node.topic).map(|t| t.title_str()).unwrap_or("");
    let lines: Vec<&str> = title.split('\n').collect();
    let line_height = node.font_size * 1.4;
    let text = node.absolute(node.text);
    // 基线大约在字高中线下方 0.35 个字号处。
    let first =
        text.center_y() - line_height * (lines.len() as f32 - 1.0) / 2.0 + node.font_size * 0.35;
    let mut attrs = String::new();
    if style.bold {
        attrs.push_str(r#" font-weight="bold""#);
    }
    if style.italic {
        attrs.push_str(r#" font-style="italic""#);
    }
    let decoration = match (style.underline, style.strike) {
        (true, true) => "underline line-through",
        (true, false) => "underline",
        (false, true) => "line-through",
        (false, false) => "",
    };
    if !decoration.is_empty() {
        let _ = write!(attrs, r#" text-decoration="{decoration}""#);
    }
    let _ = write!(
        out,
        r#"<text text-anchor="middle" font-size="{:.0}" fill="{}"{attrs}>"#,
        node.font_size,
        style.text_color.to_hex()
    );
    for (i, line) in lines.iter().enumerate() {
        let _ = write!(
            out,
            r#"<tspan x="{:.1}" y="{:.1}">{}</tspan>"#,
            text.x + text.w / 2.0,
            first + line_height * i as f32,
            escape(line)
        );
    }
    out.push_str("</text>");

    if let Some(picture) = &node.image {
        let at = node.absolute(picture.rect);
        let place = format!(
            r#"x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}""#,
            at.x, at.y, at.w, at.h
        );
        let data = picture
            .entry()
            .and_then(|entry| Some((mime(entry)?, image(entry)?)));
        match data {
            Some((mime, bytes)) => {
                let _ = write!(
                    out,
                    r#"<image {place} preserveAspectRatio="xMidYMid meet" href="data:{mime};base64,{}"/>"#,
                    base64(&bytes)
                );
            }
            None => {
                let _ = write!(
                    out,
                    r##"<rect {place} fill="none" stroke="#9aa0a6" stroke-dasharray="4 3"/>"##
                );
            }
        }
    }
    // 排在前面的标记画在上层，所以倒着画。
    for marker in node.markers.iter().rev() {
        let class = match marker.id.as_str() {
            "mm-note" => " class=\"note-icon\"",
            "mm-task-cancelled" => " class=\"task-cancelled-icon\"",
            _ => "",
        };
        let _ = write!(
            out,
            r#"<g{class} transform="translate({:.1} {:.1}) scale({:.2})">"#,
            rect.x + marker.x,
            rect.y + marker.y,
            marker.size
        );
        for prim in marker_art(&marker.id).prims {
            draw_prim(out, &prim);
        }
        out.push_str("</g>");
    }

    // 「块」模式笔记卡片：矩形卡片 + 折行文本（真实几何来自布局层）。
    if let Some(note) = &node.note {
        let at = node.absolute(note.rect);
        let _ = write!(
            out,
            r##"<rect class="note-card" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="3" fill="#fffbe8" stroke="#d9c97e" stroke-width="0.8"/>"##,
            at.x, at.y, at.w, at.h
        );
        let note_font = node.font_size * 0.78;
        for (i, line) in note.lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let baseline = rect.y + note.text_y + note.line_height * (i as f32 + 0.75);
            let _ = write!(
                out,
                r##"<text class="note-text" x="{:.1}" y="{:.1}" font-size="{note_font:.1}" fill="#5c5644">{}</text>"##,
                rect.x + note.text_x,
                baseline,
                escape(line)
            );
        }
    }

    // 主题内任务信息行（task.displayInTopic）。
    if let Some(task) = &node.task {
        let at = node.absolute(task.rect);
        let color = match task.status.as_deref() {
            Some("done") => "#16a34a",
            Some("cancelled") => "#8a8f98",
            _ => "#475569",
        };
        let deco = if task.status.as_deref() == Some("cancelled") {
            r#" text-decoration="line-through""#
        } else {
            ""
        };
        let task_font = node.font_size * 0.72;
        let _ = write!(
            out,
            r##"<text class="task-row" x="{:.1}" y="{:.1}" font-size="{task_font:.1}" fill="{color}"{deco}>{}</text>"##,
            at.x,
            at.y + task_font,
            escape(&task.text)
        );
    }

    if node.hidden > 0 {
        let (x, y) = node.badge_center(12.0);
        let _ = write!(
            out,
            r##"<circle cx="{x:.1}" cy="{y:.1}" r="9" fill="#ffffff" stroke="{}" stroke-width="1.5"/><text x="{x:.1}" y="{:.1}" text-anchor="middle" font-size="9" fill="#1f2a44">{}</text>"##,
            style.line_color.to_hex(),
            y + 3.2,
            node.hidden
        );
    }
}

fn draw_prim(out: &mut String, prim: &Prim) {
    let _ = match prim {
        Prim::Circle {
            center,
            radius,
            fill,
            stroke,
        } => {
            let fill = fill.map_or("none".to_string(), |c| c.to_hex());
            let (color, width) = stroke.map_or(("none".to_string(), 0.0), |(c, w)| (c.to_hex(), w));
            write!(
                out,
                r#"<circle cx="{:.3}" cy="{:.3}" r="{radius:.3}" fill="{fill}" stroke="{color}" stroke-width="{width:.3}"/>"#,
                center.0, center.1
            )
        }
        Prim::Polygon { points, fill } => {
            let list: Vec<String> = points
                .iter()
                .map(|(x, y)| format!("{x:.3},{y:.3}"))
                .collect();
            write!(
                out,
                r#"<polygon points="{}" fill="{}"/>"#,
                list.join(" "),
                fill.to_hex()
            )
        }
        Prim::Line {
            from,
            to,
            color,
            width,
        } => write!(
            out,
            r#"<line x1="{:.3}" y1="{:.3}" x2="{:.3}" y2="{:.3}" stroke="{}" stroke-width="{width:.3}" stroke-linecap="round"/>"#,
            from.0,
            from.1,
            to.0,
            to.1,
            color.to_hex()
        ),
        Prim::Text { text, size, color } => write!(
            out,
            r#"<text x="0.5" y="{:.3}" text-anchor="middle" font-size="{size:.3}" font-weight="bold" fill="{}">{}</text>"#,
            0.5 + size * 0.35,
            color.to_hex(),
            escape(text)
        ),
    };
}

/// 按扩展名判断图片类型。不认识的不嵌入。
fn mime(entry: &str) -> Option<&'static str> {
    let extension = entry.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

pub fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(TABLE[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // XML 1.0 不允许除制表、换行、回车以外的控制字符。
            c if c < ' ' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

fn draw_date(out: &mut String, width: f32, height: f32, date: &str, light_text: bool) {
    let x = width / 2.0;
    let y = height - 12.0;
    let color = if light_text { "#ffffff" } else { "#333333" };
    let _ = write!(
        out,
        r#"<text x="{x}" y="{y}" text-anchor="middle" font-size="14" fill="{color}">{date}</text>"#,
        date = escape(date),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use mm_layout::{EstimateMeasurer, Metrics, layout_sheet};
    use mm_model::{Sheet, Slot, Topic};

    #[test]
    fn titles_are_escaped_and_every_node_is_drawn() {
        let mut doc = Document::new();
        let root = doc
            .alloc(Topic::new("r", Some("A & B <tag>".into())))
            .unwrap();
        let child = doc
            .alloc(Topic::new("c", Some("两行\n标题".into())))
            .unwrap();
        doc.link(root, Slot::Attached, child).unwrap();
        doc.push_sheet(Sheet {
            id: "s".into(),
            title: None,
            root,
            extra: Default::default(),
        })
        .unwrap();
        let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
        let image = svg(&doc, &layout);

        assert!(image.contains("A &amp; B &lt;tag&gt;"));
        assert!(!image.contains("<tag>"));
        assert_eq!(image.matches("<tspan").count(), 3, "根 1 行 + 子主题 2 行");
        assert_eq!(image.matches("<path d=\"M").count(), 1, "一条连线");
        assert!(
            image.contains(&format!("fill=\"{}\"", layout.background.to_hex())),
            "背景用算出来的画布颜色"
        );
    }

    #[test]
    fn markers_and_images_are_drawn_and_images_are_embedded() {
        let mut doc = Document::new();
        let mut topic = Topic::new("r", Some("带图".into()));
        topic.extra.insert(
            "markers".into(),
            serde_json::json!([{"markerId": "priority-1"}, {"markerId": "task-half"}]),
        );
        topic.extra.insert(
            "image".into(),
            serde_json::json!({"src": "xap:resources/a.png", "width": 40, "height": 30}),
        );
        let root = doc.alloc(topic).unwrap();
        doc.push_sheet(Sheet {
            id: "s".into(),
            title: None,
            root,
            extra: Default::default(),
        })
        .unwrap();
        let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
        let node = &layout.nodes[0];
        assert_eq!(node.markers.len(), 2);
        let picture = node.image.as_ref().unwrap();
        assert!(picture.rect.bottom() <= node.text.y, "图片默认在标题上方");
        assert!(
            node.markers[1].x + node.markers[1].size <= node.text.x,
            "标记在标题左边"
        );

        let plain = svg(&doc, &layout);
        assert_eq!(
            plain.matches("<g transform=\"translate(").count(),
            3,
            "两个标记各一组"
        );
        assert!(
            plain.contains("stroke-dasharray"),
            "拿不到图片内容时画占位框"
        );

        let embedded = svg_with_images(&doc, &layout, &|entry| {
            (entry == "resources/a.png").then(|| b"Man".to_vec())
        });
        assert!(embedded.contains("data:image/png;base64,TWFu"));
    }

    #[test]
    fn base64_pads_short_tails() {
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(base64(b""), "");
    }
}
