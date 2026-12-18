//! 最小 PDF 写出器：一页一张 JPEG 图像。
//!
//! 写法为本软件自定、未经原版确认：PDF 1.4，每页用一张 DCTDecode 的
//! 图片 XObject 填满页面（页面大小等于图像像素数，1 像素记 1 点）。
//! 只写导出所需的最小对象：目录、页树、页、内容流、图像。

use crate::raster::svg_to_jpeg;

/// PDF 导出的视图选项：`export.pdf.background` 与 `export.pdf.scope` 改这里。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfOptions {
    /// 是否画出画布背景色（false 时白底）。
    pub background: bool,
    /// `current` 只导当前画布，`all` 导全部画布。
    pub scope: &'static str,
    /// 页面倍数：1 或 2。
    pub scale: u32,
}

impl Default for PdfOptions {
    fn default() -> Self {
        Self {
            background: true,
            scope: "current",
            scale: 1,
        }
    }
}

/// 一页：JPEG 字节和像素尺寸。
#[derive(Clone, Debug)]
pub struct PdfImagePage {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// 把若干 JPEG 页面装进一份 PDF。没有页面时返回 `None`。
pub fn pdf_from_jpegs(pages: &[PdfImagePage]) -> Option<Vec<u8>> {
    if pages.is_empty() {
        return None;
    }
    let n = pages.len();
    // 对象编号：1 目录，2 页树，其后每页 3 个（页、内容流、图像）。
    let total = 2 + n * 3;
    let page_obj = |i: usize| 3 + i * 3;
    let content_obj = |i: usize| 4 + i * 3;
    let image_obj = |i: usize| 5 + i * 3;

    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = vec![0usize; total + 1];
    let mut put = |out: &mut Vec<u8>, num: usize, body: &[u8]| {
        offsets[num] = out.len();
        out.extend_from_slice(format!("{num} 0 obj\n").as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };

    put(&mut out, 1, b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", page_obj(i))).collect();
    let pages_body = format!("<< /Type /Pages /Count {n} /Kids [{}] >>", kids.join(" "));
    put(&mut out, 2, pages_body.as_bytes());

    for (i, page) in pages.iter().enumerate() {
        let (w, h) = (page.width.max(1), page.height.max(1));
        let body = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Resources << /ProcSet [/PDF /ImageC] /XObject << /Im0 {} 0 R >> >> /Contents {} 0 R >>",
            image_obj(i),
            content_obj(i)
        );
        put(&mut out, page_obj(i), body.as_bytes());

        let stream = format!("q {w} 0 0 {h} 0 0 cm /Im0 Do Q\n");
        let mut content = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
        content.extend_from_slice(stream.as_bytes());
        content.extend_from_slice(b"endstream");
        put(&mut out, content_obj(i), &content);

        let mut image = format!(
            "<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            page.jpeg.len()
        )
        .into_bytes();
        image.extend_from_slice(&page.jpeg);
        image.extend_from_slice(b"\nendstream");
        put(&mut out, image_obj(i), &image);
    }

    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", total + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for offset in offsets.iter().skip(1) {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            total + 1
        )
        .as_bytes(),
    );
    Some(out)
}

const TEXT_WIDTH: f32 = 794.0;
const TEXT_LEFT: f32 = 64.0;

/// 把标题和若干带缩进的文字行排成一张白底页面并栅格化为 JPEG。
/// 大纲、演说内容的 PDF 页用；排版是本软件自定，不做分页。
pub fn text_image_page(title: &str, lines: &[(usize, String)]) -> Result<PdfImagePage, String> {
    let line_height = 28.0f32;
    let top = 96.0f32;
    let height = (top + line_height * lines.len() as f32 + 48.0).max(200.0);
    let mut svg = String::new();
    svg.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{TEXT_WIDTH:.0}\" height=\"{height:.0}\" viewBox=\"0 0 {TEXT_WIDTH:.0} {height:.0}\" font-family=\"system-ui, 'PingFang SC', 'Microsoft YaHei', sans-serif\">"
    ));
    svg.push_str("<rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>");
    svg.push_str(&format!(
        "<text x=\"{TEXT_LEFT:.0}\" y=\"58\" font-size=\"30\" font-weight=\"bold\" fill=\"#222222\">{}</text>",
        crate::escape(title)
    ));
    for (i, (depth, line)) in lines.iter().enumerate() {
        let x = TEXT_LEFT + (*depth as f32) * 24.0;
        let y = top + i as f32 * line_height;
        svg.push_str(&format!(
            "<text x=\"{x:.0}\" y=\"{y:.0}\" font-size=\"16\" fill=\"#333333\">{}</text>",
            crate::escape(line)
        ));
    }
    svg.push_str("</svg>");
    let (jpeg, width, height) = svg_to_jpeg(&svg)?;
    Ok(PdfImagePage {
        jpeg,
        width,
        height,
    })
}
