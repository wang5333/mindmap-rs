//! 导出。画图的格式只读布局结果，不自己排版；文本类格式（Markdown、OPML）
//! 只遍历主题树，不需要布局。
//!
//! SVG 同时是画面的参照实现：将来 GPU 画布画出来的位置应该和这里一致，
//! 因为两者读的是同一份布局结果。

mod markdown;
mod opml;
mod tree;

pub use markdown::markdown;
pub use opml::opml;
pub use tree::TextExport;

use mm_layout::{Connector, Outline, Placed, Seg, SheetLayout, outline};
use mm_model::Document;
use std::fmt::Write;

const MARGIN: f32 = 32.0;
const FONT: &str = "system-ui, 'PingFang SC', 'Microsoft YaHei', sans-serif";

/// 把一张画布的布局画成 SVG。
pub fn svg(doc: &Document, layout: &SheetLayout) -> String {
    let bounds = layout.bounds;
    let (width, height) = (bounds.w + MARGIN * 2.0, bounds.h + MARGIN * 2.0);
    let (dx, dy) = (MARGIN - bounds.x, MARGIN - bounds.y);

    let mut out = String::new();
    // 写入 String 不会失败，忽略返回值。
    let _ = write!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width:.0}" height="{height:.0}" viewBox="0 0 {width:.1} {height:.1}" font-family="{FONT}">"#
    );
    let _ = write!(
        out,
        r#"<rect width="100%" height="100%" fill="{}"/>"#,
        layout.background.to_hex()
    );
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
        draw_node(&mut out, doc, node);
    }
    out.push_str("</g></svg>\n");
    out
}

fn draw_node(out: &mut String, doc: &Document, node: &Placed) {
    let rect = node.rect;
    let style = &node.style;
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
    // 基线大约在字高中线下方 0.35 个字号处。
    let first =
        rect.center_y() - line_height * (lines.len() as f32 - 1.0) / 2.0 + node.font_size * 0.35;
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
            rect.x + rect.w / 2.0,
            first + line_height * i as f32,
            escape(line)
        );
    }
    out.push_str("</text>");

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
}
