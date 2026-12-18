//! 纯 Rust 像素级图片背景移除（边缘连通域背景分割 + 边缘 Alpha 羽化）与图像真实性校验。
//!
//! 用于 `#490 ai.removeImageBackground` 与 `#486 ai.illustration`：
//! 真实解码输入像素、生成带真实透明通道的 RGBA PNG，绝不只写布尔标志。

use std::collections::VecDeque;
use std::io::Cursor;

/// 图像解码校验结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageInfo {
    pub width: u32,
    pub height: u32,
    pub format: &'static str,
    pub transparent_pixels: usize,
}

/// 严格解码图像字节并检查真实像素宽高、格式与透明像素数。
pub fn decode_image_info(bytes: &[u8]) -> Result<ImageInfo, String> {
    let format = match image::guess_format(bytes) {
        Ok(image::ImageFormat::Png) => "png",
        Ok(image::ImageFormat::Jpeg) => "jpeg",
        Ok(image::ImageFormat::Gif) => "gif",
        Ok(image::ImageFormat::WebP) => "webp",
        Ok(other) => return Err(format!("不支持的图像格式：{other:?}")),
        Err(e) => return Err(format!("无法识别图像格式：{e}")),
    };
    let img = image::load_from_memory(bytes)
        .map_err(|e| format!("图像像素解码失败：{e}"))?
        .to_rgba8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return Err("图像尺寸为空".into());
    }
    let transparent_pixels = img.pixels().filter(|p| p[3] < 250).count();
    Ok(ImageInfo {
        width: w,
        height: h,
        format,
        transparent_pixels,
    })
}

/// 纯 Rust 像素级背景移除：
/// 1. 采样图像四条边界估计主背景色；
/// 2. 从四条外边缘执行显式队列 BFS 连通域分割，仅移除与外边缘连通的背景像素，保护前景内部同色区域；
/// 3. 对前背景交界 1px 做柔和半透明羽化；
/// 4. 编码为真实 RGBA PNG，返回 `(png字节, 宽, 高, 透明像素数)`。
pub fn remove_image_background(
    bytes: &[u8],
    tolerance: u8,
) -> Result<(Vec<u8>, u32, u32, usize), String> {
    let mut img = image::load_from_memory(bytes)
        .map_err(|e| format!("解码待去背图像失败：{e}"))?
        .to_rgba8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return Err("待去背图像尺寸为空".into());
    }
    if u64::from(w) * u64::from(h) > 16_000_000 {
        return Err(format!("图像像素过多（{w}x{h}），超过安全上限"));
    }

    let bg = estimate_border_background(&img);
    let tol = i32::from(tolerance.max(8));
    let tol_sq = tol * tol * 3;
    let feather_sq = ((tol * 14) / 10) * ((tol * 14) / 10) * 3;

    let total = (w as usize) * (h as usize);
    let mut is_bg = vec![false; total];
    let mut queue: VecDeque<(u32, u32)> = VecDeque::new();

    let color_dist_sq = |p: &image::Rgba<u8>| -> i32 {
        let dr = i32::from(p[0]) - i32::from(bg[0]);
        let dg = i32::from(p[1]) - i32::from(bg[1]);
        let db = i32::from(p[2]) - i32::from(bg[2]);
        dr * dr + dg * dg + db * db
    };

    let try_seed = |x: u32, y: u32, is_bg: &mut [bool], queue: &mut VecDeque<(u32, u32)>| {
        let idx = (y as usize) * (w as usize) + (x as usize);
        if is_bg[idx] {
            return;
        }
        let px = img.get_pixel(x, y);
        if px[3] <= 16 || color_dist_sq(px) <= tol_sq {
            is_bg[idx] = true;
            queue.push_back((x, y));
        }
    };

    for x in 0..w {
        try_seed(x, 0, &mut is_bg, &mut queue);
        if h > 1 {
            try_seed(x, h - 1, &mut is_bg, &mut queue);
        }
    }
    for y in 1..h.saturating_sub(1) {
        try_seed(0, y, &mut is_bg, &mut queue);
        if w > 1 {
            try_seed(w - 1, y, &mut is_bg, &mut queue);
        }
    }

    while let Some((x, y)) = queue.pop_front() {
        let neighbors = [
            x.checked_sub(1).map(|nx| (nx, y)),
            (x + 1 < w).then_some((x + 1, y)),
            y.checked_sub(1).map(|ny| (x, ny)),
            (y + 1 < h).then_some((x, y + 1)),
        ];
        for (nx, ny) in neighbors.into_iter().flatten() {
            let nidx = (ny as usize) * (w as usize) + (nx as usize);
            if is_bg[nidx] {
                continue;
            }
            let px = img.get_pixel(nx, ny);
            if px[3] <= 16 || color_dist_sq(px) <= tol_sq {
                is_bg[nidx] = true;
                queue.push_back((nx, ny));
            }
        }
    }

    // 将连通背景置为完全透明，并对邻接背景的 1px 过渡边做羽化
    let mut transparent_count = 0usize;
    for y in 0..h {
        for x in 0..w {
            let idx = (y as usize) * (w as usize) + (x as usize);
            if is_bg[idx] {
                let px = img.get_pixel_mut(x, y);
                px[3] = 0;
                transparent_count += 1;
            } else {
                let touches_bg = (x > 0 && is_bg[idx - 1])
                    || (x + 1 < w && is_bg[idx + 1])
                    || (y > 0 && is_bg[idx - w as usize])
                    || (y + 1 < h && is_bg[idx + w as usize]);
                if touches_bg {
                    let px = img.get_pixel_mut(x, y);
                    if color_dist_sq(px) <= feather_sq {
                        px[3] /= 2;
                        if px[3] < 250 {
                            transparent_count += 1;
                        }
                    }
                }
            }
        }
    }

    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|e| format!("编码透明 PNG 失败：{e}"))?;
    Ok((out, w, h, transparent_count))
}

/// 通过四边像素量化直方图估计主背景 RGB。
fn estimate_border_background(img: &image::RgbaImage) -> [u8; 3] {
    let (w, h) = img.dimensions();
    #[derive(Default)]
    struct Bucket {
        count: usize,
        r: u64,
        g: u64,
        b: u64,
    }
    let mut buckets: std::collections::HashMap<(u8, u8, u8), Bucket> =
        std::collections::HashMap::new();
    let mut sample = |x: u32, y: u32| {
        let px = img.get_pixel(x, y);
        if px[3] < 32 {
            return;
        }
        let key = (px[0] >> 4, px[1] >> 4, px[2] >> 4);
        let entry = buckets.entry(key).or_default();
        entry.count += 1;
        entry.r += u64::from(px[0]);
        entry.g += u64::from(px[1]);
        entry.b += u64::from(px[2]);
    };
    for x in 0..w {
        sample(x, 0);
        if h > 1 {
            sample(x, h - 1);
        }
    }
    for y in 1..h.saturating_sub(1) {
        sample(0, y);
        if w > 1 {
            sample(w - 1, y);
        }
    }
    buckets
        .into_values()
        .max_by_key(|v| v.count)
        .map(|b| {
            let n = b.count.max(1) as u64;
            [(b.r / n) as u8, (b.g / n) as u8, (b.b / n) as u8]
        })
        .unwrap_or([255, 255, 255])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_solid_background_while_preserving_foreground_pixels() {
        // 白底 20x20 图，中心 8x8 为纯红方块
        let mut src = image::RgbaImage::from_pixel(20, 20, image::Rgba([255, 255, 255, 255]));
        for y in 6..14 {
            for x in 6..14 {
                src.put_pixel(x, y, image::Rgba([220, 30, 30, 255]));
            }
        }
        let mut png = Vec::new();
        assert!(
            image::DynamicImage::ImageRgba8(src)
                .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
                .is_ok()
        );
        let res = remove_image_background(&png, 32);
        assert!(res.is_ok());
        if let Ok((out_png, w, h, transparent)) = res {
            assert_eq!((w, h), (20, 20));
            // 外围 400 - 64 = 336 像素应变为透明
            assert!(transparent >= 300, "透明像素数过少：{transparent}");
            let decoded = image::load_from_memory(&out_png).ok().map(|i| i.to_rgba8());
            assert!(decoded.is_some());
            if let Some(dec) = decoded {
                assert_eq!(dec.get_pixel(0, 0)[3], 0);
                assert_eq!(dec.get_pixel(10, 10)[3], 255);
                assert_eq!(dec.get_pixel(10, 10)[0], 220);
            }
        }
    }
}
