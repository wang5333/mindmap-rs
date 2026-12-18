//! 最小 PDF 写出器：一页一张 JPEG 图像。
//!
//! 写法为本软件自定、未经原版确认：PDF 1.4，每页用一张 DCTDecode 的
//! 图片 XObject 填满页面（页面大小等于图像像素数，1 像素记 1 点）。
//! 只写导出所需的最小对象：目录、页树、页、内容流、图像。

use crate::raster::{RasterFormat, RasterOptions, svg_to_jpeg};
use crate::{Adornments, Overlays};
use mm_layout::SheetLayout;
use mm_model::Document;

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

/// 打印页面排版与分页选项，对应 `print.pageSize` / `print.scale` / `print.split` /
/// `print.background` / `print.monochrome`。
#[derive(Clone, Debug)]
pub struct PrintPageOptions {
    pub page_size: String,
    pub orientation: String,
    pub margins: String,
    pub scale_mode: String,
    pub scale_percent: u32,
    pub split_cols: usize,
    pub split_rows: usize,
    pub monochrome: bool,
    pub background: bool,
    /// 打印专区时：专区范围（布局坐标），打印源图按专区视口渲染。
    /// `None` 表示打印整张画布。
    pub zone_rect: Option<mm_layout::Rect>,
}

impl Default for PrintPageOptions {
    fn default() -> Self {
        Self {
            page_size: "A4".into(),
            orientation: "landscape".into(),
            margins: "normal".into(),
            scale_mode: "fit".into(),
            scale_percent: 100,
            split_cols: 1,
            split_rows: 1,
            monochrome: false,
            background: true,
            zone_rect: None,
        }
    }
}

fn paper_points(size: &str, orientation: &str) -> (u32, u32) {
    let (w, h) = match size {
        "A3" => (842, 1191),
        "A5" => (420, 595),
        "Letter" => (612, 792),
        "Legal" => (612, 1008),
        "Tabloid" => (792, 1224),
        "B5" => (499, 709),
        _ => (595, 842), // A4
    };
    if orientation == "landscape" {
        (h, w)
    } else {
        (w, h)
    }
}

fn margin_points(margins: &str) -> u32 {
    match margins {
        "none" => 0,
        "narrow" => 18,
        "wide" => 54,
        _ => 36, // normal
    }
}

/// 按打印配置（纸型、方向、页边距、缩放、行列拆分、背景与黑白模式）将画布栅格化并切分为真实多页。
pub fn render_print_pages(
    doc: &Document,
    layout: &SheetLayout,
    opts: &PrintPageOptions,
    image: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<Vec<PdfImagePage>, String> {
    render_print_pages_full(doc, layout, opts, image, None, &Overlays::default())
}

/// 完整版打印分页：附加物参与画面，叠加层（打印水印/画布水印）进入像素，
/// `opts.crop` 按归一化范围裁切打印源图（专区打印用）。
pub fn render_print_pages_full(
    doc: &Document,
    layout: &SheetLayout,
    opts: &PrintPageOptions,
    image: &dyn Fn(&str) -> Option<Vec<u8>>,
    adornments: Option<&Adornments>,
    overlays: &Overlays,
) -> Result<Vec<PdfImagePage>, String> {
    let cols = opts.split_cols.clamp(1, 20);
    let rows = opts.split_rows.clamp(1, 20);
    let (page_w, page_h) = paper_points(&opts.page_size, &opts.orientation);
    let margin = margin_points(&opts.margins).min(page_w / 4).min(page_h / 4);
    let content_w = page_w.saturating_sub(margin * 2).max(1);
    let content_h = page_h.saturating_sub(margin * 2).max(1);

    let mut raster_opts = RasterOptions::default();
    if !opts.background {
        raster_opts.background = Some([255, 255, 255]);
    }
    let png = if let Some(zone) = opts.zone_rect {
        // 专区打印：打印源图按专区视口渲染（与专区导出同一套裁切）。
        let svg = crate::svg_zone(doc, layout, image, adornments, overlays, zone);
        let (bytes, _, _) = crate::raster::svg_to_raster(&svg, RasterFormat::Png)?;
        bytes
    } else {
        crate::rasterize_full(
            &raster_opts,
            None,
            RasterFormat::Png,
            &crate::SceneInput {
                doc,
                layout,
                image,
                adornments,
                overlays,
            },
        )?
        .0
    };
    let mut rgb_img = image::load_from_memory(&png)
        .map_err(|e| format!("解码打印图像失败：{e}"))?
        .to_rgb8();

    if opts.monochrome {
        for px in rgb_img.pixels_mut() {
            let luma =
                (0.299 * f32::from(px[0]) + 0.587 * f32::from(px[1]) + 0.114 * f32::from(px[2]))
                    .round()
                    .clamp(0.0, 255.0) as u8;
            px[0] = luma;
            px[1] = luma;
            px[2] = luma;
        }
    }

    let total_w = (content_w as u64)
        .saturating_mul(cols as u64)
        .clamp(1, 16_384) as u32;
    let total_h = (content_h as u64)
        .saturating_mul(rows as u64)
        .clamp(1, 16_384) as u32;

    let src_w = rgb_img.width().max(1);
    let src_h = rgb_img.height().max(1);
    let scale = match opts.scale_mode.as_str() {
        "actual" => 1.0_f64,
        "custom" => f64::from(opts.scale_percent.clamp(10, 400)) / 100.0,
        _ => (f64::from(total_w) / f64::from(src_w)).min(f64::from(total_h) / f64::from(src_h)),
    };
    let scaled_w = ((f64::from(src_w) * scale).round() as u32).clamp(1, 16_384);
    let scaled_h = ((f64::from(src_h) * scale).round() as u32).clamp(1, 16_384);

    let resized = if scaled_w == src_w && scaled_h == src_h {
        rgb_img
    } else {
        image::imageops::resize(
            &rgb_img,
            scaled_w,
            scaled_h,
            image::imageops::FilterType::Triangle,
        )
    };

    // 居中拼到整个 cols×rows 的内容平面上（超出部分自动裁切，不足部分留白底）
    let mut canvas = image::RgbImage::from_pixel(total_w, total_h, image::Rgb([255, 255, 255]));
    let off_x = if total_w > scaled_w {
        (total_w - scaled_w) / 2
    } else {
        0
    };
    let off_y = if total_h > scaled_h {
        (total_h - scaled_h) / 2
    } else {
        0
    };
    let copy_w = scaled_w.min(total_w.saturating_sub(off_x));
    let copy_h = scaled_h.min(total_h.saturating_sub(off_y));
    for y in 0..copy_h {
        for x in 0..copy_w {
            canvas.put_pixel(off_x + x, off_y + y, *resized.get_pixel(x, y));
        }
    }

    let mut pages = Vec::with_capacity(cols.saturating_mul(rows));
    for r in 0..rows {
        for c in 0..cols {
            let mut page_img =
                image::RgbImage::from_pixel(page_w, page_h, image::Rgb([255, 255, 255]));
            let tile_x = (c as u32).saturating_mul(content_w);
            let tile_y = (r as u32).saturating_mul(content_h);
            let tile_w = content_w.min(total_w.saturating_sub(tile_x));
            let tile_h = content_h.min(total_h.saturating_sub(tile_y));
            for y in 0..tile_h {
                for x in 0..tile_w {
                    page_img.put_pixel(
                        margin + x,
                        margin + y,
                        *canvas.get_pixel(tile_x + x, tile_y + y),
                    );
                }
            }
            let mut jpeg = Vec::new();
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90);
            enc.encode(
                page_img.as_raw(),
                page_w,
                page_h,
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|e| format!("编码打印页 JPEG 失败：{e}"))?;
            pages.push(PdfImagePage {
                jpeg,
                width: page_w,
                height: page_h,
            });
        }
    }
    Ok(pages)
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
