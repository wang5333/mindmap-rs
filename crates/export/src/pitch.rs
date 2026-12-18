//! 演说序列：PDF（`export.pdf content=pitch`）与 PowerPoint（`export.powerpoint`）
//! 共用同一套「先序遍历、每主题一页、子主题列表」的幻灯片序列，排版各自实现。
//!
//! 版式为本软件自定、未经原版确认：1280×720 页、标题左上、面包屑副标题、
//! 子主题按层级缩进成列表，导图缩略图嵌在右侧。

use mm_model::{Document, TopicKey};

const ACCENT: &str = "#4A86E8";

/// 一页幻灯片。
#[derive(Clone, Debug)]
pub struct PitchPage {
    /// 是否封面（中心主题页）。
    pub cover: bool,
    /// 大标题（主题标题）。
    pub title: String,
    /// 面包屑路径（封面为空；其余是「根 › … › 父」）。
    pub breadcrumb: String,
    /// 子主题列表：`(层级, 标题)`，层级从 0 起。
    pub bullets: Vec<(usize, String)>,
}

/// 演说序列：先序遍历所有主题（含根），每主题一页。
pub fn pitch_pages(doc: &Document, sheet_idx: usize) -> Vec<PitchPage> {
    let Some(sheet) = doc.sheets().get(sheet_idx) else {
        return Vec::new();
    };
    pitch_pages_from(doc, sheet.root, sheet.root)
}

/// 从任意主题构建演说序列（分支导出用）；`sheet_root` 决定封面判定。
pub fn pitch_pages_from(doc: &Document, root: TopicKey, sheet_root: TopicKey) -> Vec<PitchPage> {
    let mut slides = Vec::new();
    // (key, 祖先标题链——不含自身)
    let mut stack: Vec<(TopicKey, Vec<String>)> = vec![(root, Vec::new())];
    while let Some((key, ancestors)) = stack.pop() {
        let Some(t) = doc.topic(key) else { continue };
        let bullets = collect_bullets(doc, key, 8);
        let cover = key == sheet_root;
        slides.push(PitchPage {
            cover,
            title: t.title_str().to_string(),
            breadcrumb: if cover {
                String::new()
            } else {
                ancestors.join(" › ")
            },
            bullets,
        });
        let mut chain = ancestors;
        chain.push(t.title_str().to_string());
        for &child in t.children().iter().rev() {
            stack.push((child, chain.clone()));
        }
    }
    slides
}

/// 子主题列表：深度优先，最多 `max_depth` 层、60 条（超出截断，防超长页）。
fn collect_bullets(doc: &Document, key: TopicKey, max_depth: usize) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut stack: Vec<(TopicKey, usize)> = Vec::new();
    if let Some(t) = doc.topic(key) {
        for &child in t.children().iter().rev() {
            stack.push((child, 0));
        }
    }
    while let Some((k, d)) = stack.pop() {
        if out.len() >= 60 {
            break;
        }
        let Some(t) = doc.topic(k) else { continue };
        out.push((d, t.title_str().replace(['\r', '\n'], " ")));
        if d + 1 <= max_depth {
            for &child in t.children().iter().rev() {
                stack.push((child, d + 1));
            }
        }
    }
    out
}

fn esc(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// 文字截断：按字符数近似宽度，超过 `max_chars` 加省略号。
fn truncate(title: &str, max_chars: usize) -> String {
    let count = title.chars().count();
    if count <= max_chars {
        return title.to_string();
    }
    let cut: String = title.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{cut}…")
}

fn text_el(
    x: f32,
    y: f32,
    size: f32,
    color: &str,
    weight: &str,
    anchor: &str,
    content: &str,
) -> String {
    let weight_attr = if weight.is_empty() {
        String::new()
    } else {
        format!(" font-weight=\"{weight}\"")
    };
    let anchor_attr = if anchor.is_empty() {
        String::new()
    } else {
        format!(" text-anchor=\"{anchor}\"")
    };
    format!(
        "<text x=\"{x}\" y=\"{y}\" font-family=\"Helvetica, Arial, sans-serif\" font-size=\"{size}\" fill=\"{color}\"{weight_attr}{anchor_attr}>{content}</text>"
    )
}

/// 一张幻灯片的 SVG（1280×720）。
/// `background` 为画布背景色十六进制；`thumb_svg` 为导图缩略 SVG，
/// 嵌入右半部分（外层 `<svg>` 会被剥壳成 group）。
pub fn pitch_page_svg(slide: &PitchPage, background: &str, thumb_svg: Option<&str>) -> String {
    const W: f32 = 1280.0;
    const H: f32 = 720.0;
    let mut out = String::with_capacity(4096);
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"{W}\" height=\"{H}\" viewBox=\"0 0 {W} {H}\">"
    ));
    out.push_str(&format!(
        "<rect x=\"0\" y=\"0\" width=\"{W}\" height=\"{H}\" fill=\"{background}\"/>"
    ));

    if slide.cover {
        // 封面：标题居中大字。
        out.push_str(&format!(
            "<rect x=\"0\" y=\"{}\" width=\"{W}\" height=\"4\" fill=\"{ACCENT}\"/>",
            H * 0.42
        ));
        out.push_str(&text_el(
            W / 2.0,
            H * 0.42 - 24.0,
            52.0,
            "#202124",
            "bold",
            "middle",
            &esc(&truncate(&slide.title, 40)),
        ));
    } else {
        // 面包屑 + 标题。
        if !slide.breadcrumb.is_empty() {
            out.push_str(&text_el(
                64.0,
                64.0,
                20.0,
                "#80868B",
                "",
                "",
                &esc(&truncate(&slide.breadcrumb, 60)),
            ));
        }
        out.push_str(&text_el(
            64.0,
            118.0,
            38.0,
            "#202124",
            "bold",
            "",
            &esc(&truncate(&slide.title, 30)),
        ));
        out.push_str(&format!(
            "<rect x=\"64\" y=\"138\" width=\"120\" height=\"4\" fill=\"{ACCENT}\"/>"
        ));
        // 列表：有缩略图时列表占左半，否则占全宽。
        let bullet_x = 80.0_f32;
        let has_thumb = thumb_svg.is_some();
        let max_chars = if has_thumb { 24 } else { 44 };
        let mut y = 192.0_f32;
        let line_h = 34.0_f32;
        for (depth, text) in &slide.bullets {
            if y > H - 48.0 {
                out.push_str(&text_el(bullet_x, y, 16.0, "#80868B", "", "", "…"));
                break;
            }
            let indent = *depth as f32 * 28.0;
            let size = if *depth == 0 { 22.0 } else { 18.0 };
            let color = if *depth == 0 { "#3C4043" } else { "#5F6368" };
            out.push_str(&format!(
                "<circle cx=\"{}\" cy=\"{}\" r=\"3\" fill=\"{ACCENT}\"/>",
                bullet_x + indent - 14.0,
                y - size * 0.32
            ));
            out.push_str(&text_el(
                bullet_x + indent,
                y,
                size,
                color,
                "",
                "",
                &esc(&truncate(text, max_chars - depth * 2)),
            ));
            y += line_h;
        }
    }

    // 缩略图：把导图 SVG 嵌进来（剥掉外层 <svg> 声明，缩放到右半）。
    if let Some(thumb) = thumb_svg
        && !slide.cover
    {
        let inner = strip_svg_shell(thumb);
        if !inner.is_empty() {
            out.push_str(&format!(
                "<g transform=\"translate(700,110)\"><rect x=\"0\" y=\"0\" width=\"540\" height=\"520\" rx=\"8\" fill=\"#FFFFFF\" stroke=\"#E1E3E6\" stroke-width=\"1\"/><g transform=\"translate(20,20) scale(0.30)\">{inner}</g></g>"
            ));
        }
    }
    out.push_str("</svg>");
    out
}

/// 剥掉 `<svg ...>` / `</svg>` 外壳与 XML 声明，取内容片段。
fn strip_svg_shell(svg: &str) -> String {
    let mut body = svg;
    if let Some(start) = body.find("<svg")
        && let Some(open_end) = body[start..].find('>')
    {
        body = &body[start + open_end + 1..];
    }
    if let Some(end) = body.rfind("</svg>") {
        body = &body[..end];
    }
    body.trim().to_string()
}
