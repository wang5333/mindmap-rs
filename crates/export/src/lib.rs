//! 导出。各种格式都只读布局结果，不自己排版。
//!
//! 目前只有 SVG。它同时是画面的参照实现：将来 GPU 画布画出来的位置
//! 应该和这里一致，因为两者读的是同一份布局结果。

use mm_layout::{Placed, SheetLayout, Side};
use mm_model::Document;
use std::fmt::Write;

const MARGIN: f32 = 32.0;
const FONT: &str = "system-ui, 'PingFang SC', 'Microsoft YaHei', sans-serif";
/// 一级分支及其子树的配色，按分支轮换。
const BRANCH_COLORS: [&str; 6] = [
    "#3b6fd4", "#2f9e7a", "#d9822b", "#b0549e", "#c9483f", "#5b6bbf",
];

/// 把一张画布的布局画成 SVG。
pub fn svg(doc: &Document, layout: &SheetLayout) -> String {
    let bounds = layout.bounds;
    let (width, height) = (bounds.w + MARGIN * 2.0, bounds.h + MARGIN * 2.0);
    let (dx, dy) = (MARGIN - bounds.x, MARGIN - bounds.y);
    let colors = branch_colors(layout);

    let mut out = String::new();
    // 写入 String 不会失败，忽略返回值。
    let _ = write!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width:.0}" height="{height:.0}" viewBox="0 0 {width:.1} {height:.1}" font-family="{FONT}">"#
    );
    let _ = write!(
        out,
        r##"<rect width="100%" height="100%" fill="#fbfbfa"/>"##
    );
    let _ = write!(out, r#"<g transform="translate({dx:.1} {dy:.1})">"#);

    for (index, node) in layout.nodes.iter().enumerate() {
        let Some(parent) = node.parent.and_then(|p| layout.nodes.get(p)) else {
            continue;
        };
        let (x1, x2) = match node.side {
            Side::Left => (parent.rect.x, node.rect.right()),
            _ => (parent.rect.right(), node.rect.x),
        };
        let (y1, y2) = (anchor_y(parent), anchor_y(node));
        let mid = (x1 + x2) / 2.0;
        let _ = write!(
            out,
            r#"<path d="M{x1:.1} {y1:.1} C{mid:.1} {y1:.1} {mid:.1} {y2:.1} {x2:.1} {y2:.1}" fill="none" stroke="{}" stroke-width="1.5"/>"#,
            colors[index]
        );
    }

    for (index, node) in layout.nodes.iter().enumerate() {
        draw_node(&mut out, doc, node, colors[index]);
    }
    out.push_str("</g></svg>\n");
    out
}

/// 连线接在节点的哪个高度：带框的节点接在中线，下划线式的节点接在下划线上。
fn anchor_y(node: &Placed) -> f32 {
    match node.depth {
        0 | 1 => node.rect.center_y(),
        _ => node.rect.bottom(),
    }
}

fn draw_node(out: &mut String, doc: &Document, node: &Placed, color: &str) {
    let rect = node.rect;
    let (fill, stroke, text_color) = match node.depth {
        0 => ("#1f2a44", "#1f2a44", "#ffffff"),
        1 => ("#ffffff", color, "#1f2a44"),
        _ => ("none", "none", "#1f2a44"),
    };
    let _ = write!(
        out,
        r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="8" fill="{fill}" stroke="{stroke}" stroke-width="1.5"/>"#,
        rect.x, rect.y, rect.w, rect.h
    );
    if node.depth >= 2 {
        let y = rect.bottom();
        let _ = write!(
            out,
            r#"<path d="M{:.1} {y:.1} H{:.1}" stroke="{color}" stroke-width="1.5"/>"#,
            rect.x,
            rect.right()
        );
    }

    let title = doc.topic(node.topic).map(|t| t.title_str()).unwrap_or("");
    let lines: Vec<&str> = title.split('\n').collect();
    let line_height = node.font_size * 1.4;
    // 基线大约在字高中线下方 0.35 个字号处。
    let first =
        rect.center_y() - line_height * (lines.len() as f32 - 1.0) / 2.0 + node.font_size * 0.35;
    let _ = write!(
        out,
        r#"<text text-anchor="middle" font-size="{:.0}" fill="{text_color}">"#,
        node.font_size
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
        let x = match node.side {
            Side::Left => rect.x - 12.0,
            _ => rect.right() + 12.0,
        };
        let y = rect.center_y();
        let _ = write!(
            out,
            r##"<circle cx="{x:.1}" cy="{y:.1}" r="9" fill="#ffffff" stroke="{color}" stroke-width="1.5"/><text x="{x:.1}" y="{:.1}" text-anchor="middle" font-size="9" fill="#1f2a44">{}</text>"##,
            y + 3.2,
            node.hidden
        );
    }
}

/// 每个节点沿用它所属一级分支的颜色。节点是先序排列的，父节点一定先算好。
fn branch_colors(layout: &SheetLayout) -> Vec<&'static str> {
    let mut colors: Vec<&'static str> = Vec::with_capacity(layout.nodes.len());
    let mut next = 0;
    for node in &layout.nodes {
        let color = match (node.depth, node.parent.and_then(|p| colors.get(p))) {
            (1, _) | (_, None) => {
                next += 1;
                BRANCH_COLORS[(next - 1) % BRANCH_COLORS.len()]
            }
            (_, Some(&inherited)) => inherited,
        };
        colors.push(color);
    }
    colors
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
    }
}
