//! 将文档导出为 PNG 或 JPEG 位图。

use resvg::{tiny_skia, usvg};
use std::sync::OnceLock;

use super::{Adornments, Document, Overlays, SheetLayout, render_svg, union_rect};

/// 系统字体缓存，全局只初始化一次。
static FONT_DB: OnceLock<usvg::FontdbResolver> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RasterFormat {
    Png,
    Jpeg,
}

impl RasterFormat {
    pub fn accepts(self, path: &std::path::Path) -> bool {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match self {
            RasterFormat::Png => ext == "png",
            RasterFormat::Jpeg => ext == "jpeg" || ext == "jpg",
        }
    }

    fn encode(self, pixmap: &tiny_skia::Pixmap) -> Result<Vec<u8>, String> {
        match self {
            RasterFormat::Png => pixmap.encode_png().map_err(|e| e.to_string()),
            RasterFormat::Jpeg => {
                let mut buf = Vec::new();
                let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 92);
                let rgb: Vec<u8> = pixmap
                    .data()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|px| [px[0], px[1], px[2]])
                    .collect();
                let w = pixmap.width();
                let h = pixmap.height();
                enc.encode(&rgb, w, h, image::ExtendedColorType::Rgb8)
                    .map_err(|e| e.to_string())?;
                Ok(buf)
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct RasterOptions {
    pub scale: u32,
    pub aspect: &'static str,
    pub margin: u32,
    pub background: Option<[u8; 3]>,
    pub radius: u32,
    pub shadow: bool,
    pub date: bool,
    pub transparent: bool,
}
impl Default for RasterOptions {
    fn default() -> Self {
        Self {
            scale: 1,
            aspect: "auto",
            margin: 32,
            background: None,
            radius: 0,
            shadow: false,
            date: false,
            transparent: false,
        }
    }
}

pub(super) const DATE_HEIGHT: f32 = 32.;
/// 把文档渲染为图片字节流，同时返回像素宽高。
///
/// * `doc`    — 文档模型。
/// * `layout` — 已计算好的画布布局。
/// * `image`  — 按路径查找嵌入图片的回调。
pub fn rasterize(
    options: &RasterOptions,
    date: Option<&str>,
    format: RasterFormat,
    doc: &Document,
    layout: &SheetLayout,
    image: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<(Vec<u8>, u32, u32, usize), String> {
    rasterize_full(
        options,
        date,
        format,
        &crate::SceneInput {
            doc,
            layout,
            image,
            adornments: None,
            overlays: &Overlays::default(),
        },
    )
}

/// 完整版位图渲染：附加物（关系线、外框、概要、标注、编号）参与画面与画布尺寸，
/// 叠加层（水印、署名）画在图像上。
pub fn rasterize_full(
    options: &RasterOptions,
    date: Option<&str>,
    format: RasterFormat,
    scene: &crate::SceneInput,
) -> Result<(Vec<u8>, u32, u32, usize), String> {
    let (doc, layout, image, adornments, overlays) = (
        scene.doc,
        scene.layout,
        scene.image,
        scene.adornments,
        scene.overlays,
    );
    let bounds = match adornments.and_then(Adornments::bounds) {
        Some(extra) => union_rect(layout.bounds, extra),
        None => layout.bounds,
    };
    use std::cell::Cell;
    let remaining = Cell::new((16 * 1024 * 1024usize, 16_000_000u64));
    let loaded = Cell::new(0usize);
    let safe_image: &dyn Fn(&str) -> Option<Vec<u8>> = &|name: &str| {
        let ext = name.rsplit('.').next()?.to_ascii_lowercase();
        let fmt = match ext.as_str() {
            "png" => image::ImageFormat::Png,
            "jpg" | "jpeg" => image::ImageFormat::Jpeg,
            _ => {
                return None;
            }
        };
        let (budget, pixels) = remaining.get();
        if budget == 0 || pixels == 0 {
            return None;
        }
        let bytes = image(name)?;
        if bytes.len() > budget.min(8 * 1024 * 1024)
            || image::guess_format(&bytes).ok() != Some(fmt)
        {
            return None;
        }
        let (w, h) = image::ImageReader::with_format(std::io::Cursor::new(&bytes), fmt)
            .into_dimensions()
            .ok()?;
        let area = u64::from(w) * u64::from(h);
        if area > pixels || w > 16384 || h > 16384 {
            return None;
        }
        remaining.set((budget - bytes.len(), pixels - area));
        // 头部可读不代表像素数据完整。损坏的资源与缺失资源一起报告。
        image::load_from_memory_with_format(&bytes, fmt).ok()?;
        loaded.set(loaded.get() + 1);
        Some(bytes)
    };
    let margin = (options.margin as f32)
        .max((options.radius as f32 * (1.0 - std::f32::consts::FRAC_1_SQRT_2)).ceil())
        + ink_padding(layout);
    // 为阴影留出两轮模糊半径和向下偏移，再校正最终长宽比。
    let inset = if options.shadow { 12u32 } else { 0 };
    let extra = (2 * inset) as f32;
    let (footer_width, footer_height) = if date.is_some() {
        (128.0 + 2.0 * options.radius as f32, DATE_HEIGHT)
    } else {
        (0.0, 0.0)
    };
    let outer = fit_ratio(
        (bounds.w + margin * 2.0).max(footer_width) + extra,
        bounds.h + margin * 2.0 + extra + footer_height,
        options.aspect,
    )?;
    let size = (outer.0 - extra, outer.1 - extra);
    let background: String = match options.background {
        Some([r, g, b]) => format!("#{r:02x}{g:02x}{b:02x}"),
        None => layout.background.to_hex(),
    };

    let background: Option<String> = if options.transparent && format == RasterFormat::Png {
        None
    } else {
        Some(background)
    };
    let date = date.map(|label| {
        let bg = layout.background;
        let [r, g, b] = options.background.unwrap_or([bg.r, bg.g, bg.b]);
        let light =
            background.is_some() && (299 * r as u32 + 587 * g as u32 + 114 * b as u32) < 128000;
        (label, light)
    });
    let svg = render_svg(
        &crate::SceneInput {
            doc,
            layout,
            image: safe_image,
            adornments,
            overlays,
        },
        &crate::SvgFrame {
            size,
            background,
            date: date.map(|(label, light)| (label.to_string(), light)),
            bounds,
            frame: None,
        },
    );
    let skipped = layout
        .nodes
        .iter()
        .filter(|n| n.image.is_some())
        .count()
        .saturating_sub(loaded.get());

    let fonts = FONT_DB.get_or_init(usvg::FontdbResolver::system);
    let resolvers = usvg::Resolvers {
        font: fonts,
        ..Default::default()
    };
    let tree = usvg::Tree::from_data(svg.as_bytes(), &usvg::Options::default(), &resolvers)
        .map_err(|e| format!("SVG 解析失败: {e}"))?;

    let size = tiny_skia::IntSize::from_wh(outer.0 as u32, outer.1 as u32)
        .ok_or_else(|| "非法图像尺寸".to_string())?;
    let scale = options.scale;
    if scale == 0 || scale > 3 {
        return Err(format!("非法倍数: {scale}"));
    }
    let w = size
        .width()
        .checked_mul(scale)
        .ok_or_else(|| "宽度溢出".to_string())?;
    let h = size
        .height()
        .checked_mul(scale)
        .ok_or_else(|| "高度溢出".to_string())?;
    if w > 16384 || h > 16384 {
        return Err(format!("边长超限: {w}x{h}"));
    }
    let pixels = (w as u64)
        .checked_mul(h as u64)
        .ok_or_else(|| "像素总数溢出".to_string())?;
    if pixels > 32_000_000 {
        return Err(format!("像素总数超限: {pixels}"));
    }
    let pad = inset * scale;
    let transform = tiny_skia::Transform::from_scale(scale as f32, scale as f32)
        .post_translate(pad as f32, pad as f32);
    let mut pixmap =
        tiny_skia::Pixmap::new(w, h).ok_or_else(|| format!("画布创建失败: {w}x{h}"))?;

    // JPEG 不存透明度。先铺白色以免预乘像素的边缘变暗。
    if format == RasterFormat::Jpeg && !options.shadow {
        pixmap.fill(tiny_skia::Color::WHITE);
    }
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    if options.shadow {
        round_corners(
            &mut pixmap,
            options.radius.saturating_mul(scale),
            RasterFormat::Png,
            pad,
        );
        add_shadow(&mut pixmap, scale, format);
    } else {
        round_corners(&mut pixmap, options.radius.saturating_mul(scale), format, 0);
    }
    let bytes = format.encode(&pixmap)?;

    Ok((bytes, w, h, skipped))
}

/// 专区位图导出：先渲染整张画布（含附加物与叠加层），再把画面平移到
/// 专区视口重新栅格化，产出正好按专区边界裁切的位图。
/// 返回 `(图像字节, 宽, 高, 跳过图片数)`。
pub fn rasterize_zone(
    format: RasterFormat,
    doc: &Document,
    layout: &SheetLayout,
    image: &dyn Fn(&str) -> Option<Vec<u8>>,
    adornments: Option<&Adornments>,
    overlays: &Overlays,
    zone: mm_layout::Rect,
) -> Result<(Vec<u8>, u32, u32, usize), String> {
    use std::cell::Cell;
    let loaded = Cell::new(0usize);
    let counting: &dyn Fn(&str) -> Option<Vec<u8>> = &|name: &str| {
        let bytes = image(name)?;
        loaded.set(loaded.get() + 1);
        Some(bytes)
    };
    let svg = super::svg_zone(doc, layout, counting, adornments, overlays, zone);
    let (bytes, w, h) = svg_to_raster(&svg, format)?;
    let skipped = layout
        .nodes
        .iter()
        .filter(|n| n.image.is_some())
        .count()
        .saturating_sub(loaded.get());
    Ok((bytes, w, h, skipped))
}

/// 把一段独立的 SVG 栅格化为 PNG 或 JPEG 字节。
/// 返回 `(图像字节, 宽, 高)`。
pub fn svg_to_raster(svg: &str, format: RasterFormat) -> Result<(Vec<u8>, u32, u32), String> {
    let fonts = FONT_DB.get_or_init(usvg::FontdbResolver::system);
    let resolvers = usvg::Resolvers {
        font: fonts,
        ..Default::default()
    };
    let tree = usvg::Tree::from_data(svg.as_bytes(), &usvg::Options::default(), &resolvers)
        .map_err(|e| format!("SVG 解析失败: {e}"))?;
    let size = tree.size();
    let w = size.width().ceil().max(1.0) as u32;
    let h = size.height().ceil().max(1.0) as u32;
    let mut pixmap =
        tiny_skia::Pixmap::new(w, h).ok_or_else(|| format!("画布创建失败: {w}x{h}"))?;
    if format == RasterFormat::Jpeg {
        pixmap.fill(tiny_skia::Color::WHITE);
    }
    resvg::render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    let bytes = format.encode(&pixmap)?;
    Ok((bytes, w, h))
}

/// 把一段独立的 SVG 栅格化为 JPEG 字节（PDF 的大纲、演说文字页用）。
/// 返回 (jpeg, 宽, 高)。
pub(crate) fn svg_to_jpeg(svg: &str) -> Result<(Vec<u8>, u32, u32), String> {
    svg_to_raster(svg, RasterFormat::Jpeg)
}

fn fit_ratio(width: f32, height: f32, aspect: &str) -> Result<(f32, f32), String> {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(format!("非法尺寸 {width}x{height}"));
    }
    let (rw, rh): (f32, f32) = match aspect {
        "auto" => return Ok((width.ceil(), height.ceil())),
        "1:1" => (1.0, 1.0),
        "4:3" => (4.0, 3.0),
        "16:9" => (16.0, 9.0),
        "3:4" => (3.0, 4.0),
        "9:16" => (9.0, 16.0),
        other => return Err(format!("未知比例 {other}")),
    };
    let units = (width / rw).max(height / rh).ceil();
    Ok((units * rw, units * rh))
}

fn ink_padding(layout: &SheetLayout) -> f32 {
    let mut max_pad: f32 = 0.0;
    for node in &layout.nodes {
        let bw = node.style.border_width / 2.0;
        let lw = node.style.line_width / 2.0;
        if bw > max_pad {
            max_pad = bw;
        }
        if lw > max_pad {
            max_pad = lw;
        }
        if node.hidden > 0 {
            let (cx, cy) = node.badge_center(12.0);
            let r = 10.0;
            let b = &layout.bounds;
            let overflow = (b.x + r - cx)
                .max(cx + r - b.x - b.w)
                .max(b.y + r - cy)
                .max(cy + r - b.y - b.h);
            if overflow > max_pad {
                max_pad = overflow;
            }
        }
    }
    max_pad.ceil()
}

fn round_corners(map: &mut tiny_skia::Pixmap, radius: u32, format: RasterFormat, pad: u32) {
    let w = map.width();
    let h = map.height();
    let r = radius.min((w.min(h) / 2).saturating_sub(pad));
    let pad = pad as usize;
    if r == 0 {
        return;
    }
    let bg = if matches!(format, RasterFormat::Jpeg) {
        255.0
    } else {
        0.0
    };
    let data = map.data_mut();
    let w = w as usize;
    let ri = r as usize;
    for y in 0..ri {
        for x in 0..ri {
            let dx = r as f32 - x as f32 - 0.5;
            let dy = r as f32 - y as f32 - 0.5;
            let a = (r as f32 + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
            let (x, y) = (x + pad, y + pad);
            let positions = [
                y * w + x,
                y * w + (w - 1 - x),
                (h as usize - 1 - y) * w + x,
                (h as usize - 1 - y) * w + (w - 1 - x),
            ];
            for &idx in &positions {
                let off = idx * 4;
                for c in 0..4 {
                    let old = data[off + c] as f32;
                    data[off + c] = (old * a + bg * (1.0 - a)).round() as u8;
                }
            }
        }
    }
}

/// 滑动窗口在边界外补零，横纵各扫描一遍。
fn blur(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, horizontal: bool) {
    let (len, lines, stride, step) = if horizontal {
        (w, h, 1usize, w)
    } else {
        (h, w, w, 1usize)
    };
    let win = (2 * r + 1) as u32;
    for line in 0..lines {
        let base = line * step;
        let mut sum: u32 = 0u32;
        for k in 0..=r.min(len - 1) {
            sum += src[base + k * stride] as u32;
        }
        for i in 0..len {
            let half = win / 2;
            dst[base + i * stride] = ((sum + half) / win) as u8;
            if i >= r {
                sum -= src[base + (i - r) * stride] as u32;
            }
            if i + r + 1 < len {
                sum += src[base + (i + r + 1) * stride] as u32;
            }
        }
    }
}

/// 预乘像素下，黑色投影位于图像后方，只增加不透明度。
fn add_shadow(map: &mut tiny_skia::Pixmap, scale: u32, format: RasterFormat) {
    let w = map.width() as usize;
    let h = map.height() as usize;
    let r = (4 * scale) as usize;
    let mut alpha: Vec<u8> = map.data().as_chunks::<4>().0.iter().map(|p| p[3]).collect();
    let mut tmp: Vec<u8> = vec![0u8; alpha.len()];
    for _ in 0..2 {
        blur(&alpha, &mut tmp, w, h, r, true);
        blur(&tmp, &mut alpha, w, h, r, false);
    }
    map.data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
        .for_each(|(i, p)| {
            let sa = i
                .checked_sub(r * w)
                .and_then(|j| alpha.get(j))
                .copied()
                .unwrap_or(0u8);
            let sa = (sa as u32 * 28 + 50) / 100;
            let a = p[3] as u32 + ((255 - p[3] as u32) * sa + 127) / 255;
            if format == RasterFormat::Jpeg {
                p[0] = (p[0] as u32 + 255 - a) as u8;
                p[1] = (p[1] as u32 + 255 - a) as u8;
                p[2] = (p[2] as u32 + 255 - a) as u8;
                p[3] = 255;
            } else {
                p[3] = a as u8;
            }
        });
}
