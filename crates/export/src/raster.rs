//! 将文档导出为 PNG 或 JPEG 位图。

use resvg::{tiny_skia, usvg};
use std::sync::OnceLock;

use super::{Document, SheetLayout, svg_with_images};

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
}
impl Default for RasterOptions {
    fn default() -> Self {
        Self { scale: 1 }
    }
}

/// 把文档渲染为图片字节流，同时返回像素宽高。
///
/// * `doc`    — 文档模型。
/// * `layout` — 已计算好的画布布局。
/// * `image`  — 按路径查找嵌入图片的回调。
pub fn rasterize(
    options: &RasterOptions,
    format: RasterFormat,
    doc: &Document,
    layout: &SheetLayout,
    image: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<(Vec<u8>, u32, u32, usize), String> {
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
    let svg = svg_with_images(doc, layout, safe_image);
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

    let size = tree.size().to_int_size();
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
    let transform = tiny_skia::Transform::from_scale(scale as f32, scale as f32);
    let mut pixmap =
        tiny_skia::Pixmap::new(w, h).ok_or_else(|| format!("画布创建失败: {w}x{h}"))?;

    // JPEG 不存透明度。先铺白色以免预乘像素的边缘变暗。
    if format == RasterFormat::Jpeg {
        pixmap.fill(tiny_skia::Color::WHITE);
    }
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let bytes = format.encode(&pixmap)?;

    Ok((bytes, w, h, skipped))
}
