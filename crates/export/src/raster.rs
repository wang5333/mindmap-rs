//! 将文档导出为 PNG 位图。

use resvg::{tiny_skia, usvg};
use std::sync::OnceLock;

use super::{Document, SheetLayout, svg_with_images};

/// 系统字体缓存，全局只初始化一次。
static FONT_DB: OnceLock<usvg::FontdbResolver> = OnceLock::new();

/// 把文档渲染为 PNG 字节流，同时返回像素宽高。
///
/// * `doc`    — 文档模型。
/// * `layout` — 已计算好的画布布局。
/// * `image`  — 按路径查找嵌入图片的回调。
pub fn png(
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
    const MAX_SIDE: u32 = 16384;
    const MAX_PIXELS: u32 = 32_000_000;

    if size.width() > MAX_SIDE
        || size.height() > MAX_SIDE
        || size.width().saturating_mul(size.height()) > MAX_PIXELS
    {
        return Err("图片过大，单边最多 16384 像素，总计最多 3200 万像素".into());
    }
    let w = size.width();
    let h = size.height();

    let mut pixmap =
        tiny_skia::Pixmap::new(w, h).ok_or_else(|| format!("画布创建失败: {w}x{h}"))?;

    resvg::render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );

    let bytes = pixmap
        .encode_png()
        .map_err(|e| format!("PNG 编码失败 {e}"))?;

    Ok((bytes, w, h, skipped))
}
