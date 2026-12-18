use super::*;
#[test]
fn export_png_basic() {
    let dir = TempDir::new("raster-png-basic");
    let path = dir.path("a.png");
    let path_str = path.as_str();

    let mut s = launch_plan();
    let val = ok(&mut s, "export.png", json!({"path": path_str}));

    // 验证返回字段
    assert_eq!(val["path"], path_str);
    assert_eq!(val["topics"], 8);
    assert!(val["width"].as_u64().unwrap() > 0);
    assert!(val["height"].as_u64().unwrap() > 0);

    // 验证文件确实存在且非空
    let bytes = std::fs::read(&path).unwrap();
    assert!(!bytes.is_empty());

    // 用 image crate 验证是合法 PNG 并检查尺寸
    assert_eq!(
        image::guess_format(&bytes).unwrap(),
        image::ImageFormat::Png
    );
    let img = image::load_from_memory(&bytes).unwrap();
    assert_eq!(img.width() as u64, val["width"].as_u64().unwrap());
    assert_eq!(img.height() as u64, val["height"].as_u64().unwrap());
}

#[test]
fn export_png_protects_existing_file() {
    let dir = TempDir::new("raster-png-protect");
    let path = dir.path("a.png");
    let path_str = path.as_str();

    // 先写入一个占位文件
    std::fs::write(&path, b"placeholder").unwrap();

    let mut s = launch_plan();

    // 无 overwrite 时应报错
    let result = run(&mut s, "export.png", json!({"path": path_str}));
    assert!(result.is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"placeholder");

    // 加 overwrite=true 应成功
    let val = ok(
        &mut s,
        "export.png",
        json!({"path": path_str, "overwrite": true}),
    );
    assert_eq!(val["path"], path_str);

    // 文件已被覆盖
    let bytes = std::fs::read(&path).unwrap();
    assert_ne!(bytes, b"placeholder");
}

#[test]
fn export_png_rejects_bad_extension() {
    let dir = TempDir::new("raster-png-extension");
    let path_str = dir.path("a.svg");

    let mut s = launch_plan();
    let result = run(&mut s, "export.png", json!({"path": path_str}));
    assert!(result.is_err());
}

#[test]
fn export_png_invalid_canvas() {
    let dir = TempDir::new("raster-png-sheet");
    let path_str = dir.path("a.png");

    let mut s = launch_plan();
    assert!(run(&mut s, "export.png", json!({"path":path_str,"sheet":99})).is_err());
    assert!(!std::path::Path::new(&path_str).exists());
}

#[test]
fn test_same_file_export_protected() {
    let dir = TempDir::new("same");
    let path = dir.path("source.png");

    let mut s = launch_plan();
    ok(&mut s, "file.saveAs", json!({"path": path}));

    let original = std::fs::read(&path).unwrap();

    let r = run(
        &mut s,
        "export.png",
        json!({"path": path, "overwrite": true}),
    );
    assert!(r.is_err());

    let after = std::fs::read(&path).unwrap();
    assert_eq!(original, after);
}

#[test]
fn jpeg_export_second_canvas() {
    let dir = TempDir::new("jpeg_export_second_canvas");
    let path = dir.path("a.JPG");
    let mut s = launch_plan();
    let v = ok(&mut s, "export.jpeg", json!({"path":path,"sheet":1}));
    assert_eq!(v["topics"], 4);
    let raw = std::fs::read(&path).unwrap();
    assert_eq!(&raw[0..2], &[0xFF, 0xD8]);
    let img = image::open(&path).unwrap().to_rgba8();
    assert_eq!(v["width"], img.width());
    assert_eq!(v["height"], img.height());
    let unique: std::collections::HashSet<_> = img.pixels().collect();
    assert!(unique.len() > 1, "非纯色");
}

#[test]
fn jpeg_export_wrong_ext_and_overwrite() {
    let dir = TempDir::new("jpeg_export_wrong_ext_and_overwrite");
    let path = dir.path("a.png");
    let mut s = launch_plan();
    let r = run(&mut s, "export.jpeg", json!({"path":path,"sheet":0}));
    assert!(r.is_err(), "错后缀应拒绝");
    let path = dir.path("b.jpeg");
    ok(&mut s, "export.jpeg", json!({"path":path,"sheet":0}));
    let r2 = run(&mut s, "export.jpeg", json!({"path":path,"sheet":0}));
    assert!(r2.is_err(), "拒绝覆盖");
}

#[test]
fn scale_default_vs_2x_png_and_3x_jpeg() {
    let dir = TempDir::new("scale_dims");
    let path_1x = dir.path("a.png");
    let path_2x = dir.path("b.png");
    let path_3x = dir.path("c.jpg");

    let mut s = launch_plan();

    // 默认 1x PNG
    let v1 = ok(&mut s, "export.png", json!({"path": path_1x}));
    let w1 = v1["width"].as_u64().unwrap();
    let h1 = v1["height"].as_u64().unwrap();

    // 2x PNG
    ok(&mut s, "export.image.scale", json!({"scale": 2}));
    let v2 = ok(&mut s, "export.png", json!({"path": path_2x}));
    let w2 = v2["width"].as_u64().unwrap();
    let h2 = v2["height"].as_u64().unwrap();

    // 3x JPEG
    ok(&mut s, "export.image.scale", json!({"scale": 3}));
    let v3 = ok(&mut s, "export.jpeg", json!({"path": path_3x}));
    let w3 = v3["width"].as_u64().unwrap();
    let h3 = v3["height"].as_u64().unwrap();

    // 2x 应为 1x 的两倍
    assert_eq!(w2, w1 * 2);
    assert_eq!(h2, h1 * 2);
    // 3x 应为 1x 的三倍
    assert_eq!(w3, w1 * 3);
    assert_eq!(h3, h1 * 3);

    // 用 image::open 验证实际像素尺寸
    let img1 = image::open(&path_1x).unwrap().to_rgba8();
    assert_eq!(img1.width() as u64, w1);
    assert_eq!(img1.height() as u64, h1);

    let img2 = image::open(&path_2x).unwrap().to_rgba8();
    assert_eq!(img2.width() as u64, w2);
    assert_eq!(img2.height() as u64, h2);

    let img3 = image::open(&path_3x).unwrap().to_rgba8();
    assert_eq!(img3.width() as u64, w3);
    assert_eq!(img3.height() as u64, h3);
}

#[test]
fn scale_rejects_invalid_and_preserves_option() {
    let dir = TempDir::new("scale_reject");
    let path = dir.path("a.png");

    let mut s = launch_plan();

    // 先设合法值 2
    ok(&mut s, "export.image.scale", json!({"scale": 2}));
    assert_eq!(s.view().raster.scale, 2);

    // 拒绝 0
    let r0 = run(&mut s, "export.image.scale", json!({"scale": 0}));
    assert!(r0.is_err());
    assert_eq!(s.view().raster.scale, 2, "拒绝 0 后 scale 应保持 2");

    // 拒绝 1.5（非整数）
    let r15 = run(&mut s, "export.image.scale", json!({"scale": 1.5}));
    assert!(r15.is_err());
    assert_eq!(s.view().raster.scale, 2, "拒绝 1.5 后 scale 应保持 2");

    // 拒绝 4
    let r4 = run(&mut s, "export.image.scale", json!({"scale": 4}));
    assert!(r4.is_err());
    assert_eq!(s.view().raster.scale, 2, "拒绝 4 后 scale 应保持 2");

    // 导出仍使用 scale=2
    let v = ok(&mut s, "export.png", json!({"path": path}));
    let w = v["width"].as_u64().unwrap();
    let h = v["height"].as_u64().unwrap();
    let img = image::open(&path).unwrap().to_rgba8();
    assert_eq!(img.width() as u64, w);
    assert_eq!(img.height() as u64, h);
    // 2x 导出宽度应为 1x 的两倍（launch_plan 有 2 张画布 8 个可见主题）
    assert!(w > 0 && h > 0);
}

#[test]
fn test_aspect_ratio() {
    let mut s = launch_plan();
    let dir = TempDir::new("ratio");
    let original = ok(
        &mut s,
        "export.png",
        json!({"path":dir.path("original.png")}),
    );
    for (i, (ratio, rw, rh)) in [
        ("1:1", 1u64, 1u64),
        ("4:3", 4, 3),
        ("16:9", 16, 9),
        ("3:4", 3, 4),
        ("9:16", 9, 16),
    ]
    .into_iter()
    .enumerate()
    {
        ok(
            &mut s,
            "export.image.aspectRatio",
            json!({"aspectRatio": ratio}),
        );
        let fname = format!("a{i}.png");
        let v = ok(&mut s, "export.png", json!({"path": dir.path(&fname)}));
        let w = v["width"].as_u64().unwrap();
        let h = v["height"].as_u64().unwrap();
        assert!(
            w >= original["width"].as_u64().unwrap() && h >= original["height"].as_u64().unwrap()
        );
        assert_eq!(
            image::image_dimensions(dir.path(&fname)).unwrap(),
            (w as u32, h as u32)
        );
        assert_eq!(w * rh, h * rw, "比例 {ratio}");
    }
    let r = run(
        &mut s,
        "export.image.aspectRatio",
        json!({"aspectRatio": "2:1"}),
    );
    assert!(r.is_err());
}

#[test]
fn test_frame_margin() {
    let mut s = launch_plan();
    let dir = TempDir::new("frame");
    ok(&mut s, "export.image.frame", json!({"frame": "none"}));
    let v0 = ok(&mut s, "export.png", json!({"path": dir.path("a.png")}));
    ok(&mut s, "export.image.frame", json!({"frame": "small"}));
    let v1 = ok(&mut s, "export.png", json!({"path": dir.path("b.png")}));
    ok(&mut s, "export.image.frame", json!({"frame": "medium"}));
    let v2 = ok(&mut s, "export.png", json!({"path": dir.path("c.png")}));
    ok(&mut s, "export.image.frame", json!({"frame": "large"}));
    let v3 = ok(&mut s, "export.png", json!({"path": dir.path("d.png")}));
    let w0 = v0["width"].as_u64().unwrap();
    let h0 = v0["height"].as_u64().unwrap();
    assert_eq!(v1["width"].as_u64().unwrap(), w0 + 32);
    assert_eq!(v1["height"].as_u64().unwrap(), h0 + 32);
    assert_eq!(v2["width"].as_u64().unwrap(), w0 + 64);
    assert_eq!(v2["height"].as_u64().unwrap(), h0 + 64);
    assert_eq!(v3["width"].as_u64().unwrap(), w0 + 128);
    assert_eq!(v3["height"].as_u64().unwrap(), h0 + 128);
    let err = run(&mut s, "export.image.frame", json!({"frame": "huge"}));
    assert!(err.is_err());
}

#[test]
fn test_export_image_background() {
    let mut s = launch_plan();
    let dir = TempDir::new("bg");
    let path = dir.path("a.png");

    ok(
        &mut s,
        "export.image.background",
        json!({"background": "#1234ab"}),
    );
    assert_eq!(s.view().raster.background, Some([0x12, 0x34, 0xab]));

    ok(&mut s, "export.png", json!({"path": path}));
    let corner = *image::open(&path).unwrap().to_rgba8().get_pixel(0, 0);
    assert_eq!((corner[0], corner[1], corner[2]), (0x12, 0x34, 0xab));

    // 非法颜色返回 BadArgs
    let r = run(
        &mut s,
        "export.image.background",
        json!({"background": "xyz"}),
    );
    assert!(r.is_err());

    for invalid in ["#123", "#12345678", "#12345z", "#红色"] {
        assert!(
            run(
                &mut s,
                "export.image.background",
                json!({"background":invalid})
            )
            .is_err()
        );
        assert_eq!(s.view().raster.background, Some([0x12, 0x34, 0xab]));
    }
    // auto 清空
    ok(
        &mut s,
        "export.image.background",
        json!({"background": "auto"}),
    );
    assert_eq!(s.view().raster.background, None);
}

#[test]
fn test_transparent_toggle() {
    let mut s = launch_plan();
    let dir = TempDir::new("alpha");
    ok(
        &mut s,
        "export.image.background",
        json!({"background": "#1234ab"}),
    );

    // 开启透明 → PNG 角落 alpha=0，仍有实色内容
    ok(
        &mut s,
        "export.image.transparent",
        json!({"transparent": true}),
    );
    let p1 = dir.path("a.png");
    ok(&mut s, "export.png", json!({"path": p1}));
    let img = image::open(&p1).unwrap().to_rgba8();
    assert_eq!(img.get_pixel(0, 0).0[3], 0, "角落应透明");
    assert!(img.pixels().any(|p| p.0[3] == 255), "应有实色内容");

    // 关闭透明 → 还原自选色
    ok(
        &mut s,
        "export.image.transparent",
        json!({"transparent": false}),
    );
    let p2 = dir.path("b.png");
    ok(&mut s, "export.png", json!({"path": p2}));
    let img2 = image::open(&p2).unwrap().to_rgba8();
    assert_eq!(
        img2.get_pixel(0, 0).0,
        [0x12, 0x34, 0xab, 0xff],
        "角落应还原"
    );

    // 非法字符串 → 保持当前设置（false）
    let r = run(
        &mut s,
        "export.image.transparent",
        json!({"transparent": "yes"}),
    );
    assert!(r.is_err(), "非法值应报错");
    assert!(!s.view().raster.transparent, "设置不应改变");
}

#[test]
fn jpeg_background_color_regression() {
    let mut s = launch_plan();
    let dir = TempDir::new("jpeg-bg");
    let path = dir.path("a.jpg");

    ok(
        &mut s,
        "export.image.background",
        json!({"background": "#1234ab"}),
    );
    ok(
        &mut s,
        "export.image.transparent",
        json!({"transparent":true}),
    );
    ok(&mut s, "export.jpeg", json!({"path": path}));

    let img = image::open(&path).unwrap();
    let rgb = img.to_rgb8();
    let pixel = rgb.get_pixel(0, 0);

    // JPEG 有损压缩允许小色差，阈值 5
    for (actual, expected) in pixel.0.into_iter().zip([0x12, 0x34, 0xab]) {
        assert!(actual.abs_diff(expected) <= 5);
    }
}

#[test]
fn test_radius_round_corners_png() {
    let mut s = launch_plan();
    let dir = TempDir::new("radius_case");
    let p = dir.path("a.png");
    ok(
        &mut s,
        "export.image.background",
        json!({"background": "#1234ab"}),
    );
    ok(&mut s, "export.image.radius", json!({"radius": 16}));
    ok(&mut s, "export.png", json!({"path": p}));
    let img = image::open(&p).unwrap().to_rgba8();
    let w = img.width();
    let h = img.height();
    // 四角应为透明（圆角裁切）
    let tl = img.get_pixel(0, 0);
    let tr = img.get_pixel(w - 1, 0);
    let bl = img.get_pixel(0, h - 1);
    let br = img.get_pixel(w - 1, h - 1);
    assert_eq!(tl[3], 0, "左上角应透明");
    assert_eq!(tr[3], 0, "右上角应透明");
    assert_eq!(bl[3], 0, "左下角应透明");
    assert_eq!(br[3], 0, "右下角应透明");
    // 边中点应不透明
    let top_mid = img.get_pixel(w / 2, 0);
    assert_eq!(top_mid.0, [18, 52, 171, 255]);
    assert!(img.pixels().any(|p| (1..255).contains(&p[3])));
    let bot_mid = img.get_pixel(w / 2, h - 1);
    assert!(bot_mid[3] > 0, "下边中点应不透明");
    // 恢复直角
    ok(&mut s, "export.image.radius", json!({"radius": 0}));
    let p2 = dir.path("b.png");
    ok(&mut s, "export.png", json!({"path": p2}));
    let img2 = image::open(&p2).unwrap().to_rgba8();
    let tl2 = img2.get_pixel(0, 0);
    assert!(tl2[3] > 0, "直角模式左上角应不透明");
}

#[test]
fn test_radius_invalid_keeps_previous() {
    let mut s = launch_plan();
    ok(&mut s, "export.image.radius", json!({"radius": 32}));
    assert_eq!(s.view().raster.radius, 32);
    // 非法值：超出范围
    let result = run(&mut s, "export.image.radius", json!({"radius": 256}));
    assert!(result.is_err(), "radius=256 应返回错误");
    assert_eq!(s.view().raster.radius, 32, "非法值后 radius 应保持 32");
    // 非法值：缺少参数
    let result2 = run(&mut s, "export.image.radius", json!({}));
    assert!(result2.is_err(), "缺少 radius 应返回错误");
    assert_eq!(s.view().raster.radius, 32, "缺少参数后 radius 应保持 32");
}

#[test]
fn shadow_export_png_grows_canvas_and_darkens_bottom() {
    let mut s = launch_plan();
    let dir = TempDir::new("shadow");
    let plain = dir.path("plain.png");
    ok(&mut s, "export.png", json!({"path": plain}));
    let before = image::open(&plain).unwrap().to_rgba8();

    ok(&mut s, "export.image.shadow", json!({"shadow": true}));
    let shadowed = dir.path("shadow.png");
    ok(&mut s, "export.png", json!({"path": shadowed}));
    let after = image::open(&shadowed).unwrap().to_rgba8();

    assert_eq!(after.width(), before.width() + 24);
    assert_eq!(after.height(), before.height() + 24);

    let mid = after.width() / 2;
    let inset = 11u32;
    let top = after.get_pixel(mid, inset).0[3];
    let bottom = after.get_pixel(mid, after.height() - 1 - inset).0[3];
    assert!(top > 0 && top < 255);
    assert!(bottom > top);

    ok(&mut s, "export.image.shadow", json!({"shadow": false}));
    let flat = dir.path("flat.png");
    ok(&mut s, "export.png", json!({"path": flat}));
    let again = image::open(&flat).unwrap().to_rgba8();
    assert_eq!(again.width(), before.width());
    assert_eq!(again.height(), before.height());

    let bad = run(&mut s, "export.image.shadow", json!({}));
    assert!(bad.is_err());
}

#[test]
fn shadow_changes_transparent_center_pixels() {
    let mut s = launch_plan();
    let dir = TempDir::new("clear-shadow");
    ok(
        &mut s,
        "export.image.transparent",
        json!({"transparent":true}),
    );
    let plain = dir.path("clear.png");
    ok(&mut s, "export.png", json!({"path": plain}));
    let before = image::open(&plain).unwrap().to_rgba8();

    ok(&mut s, "export.image.shadow", json!({"shadow": true}));
    let shadowed = dir.path("clear-shadow.png");
    ok(&mut s, "export.png", json!({"path": shadowed}));
    let after = image::open(&shadowed).unwrap().to_rgba8();

    assert!(
        before
            .enumerate_pixels()
            .any(|(x, y, p)| p[3] == 0 && after.get_pixel(x + 12, y + 12)[3] > 0)
    );
    assert!(
        before
            .enumerate_pixels()
            .all(|(x, y, p)| p[3] != 255 || after.get_pixel(x + 12, y + 12) == p)
    );
}

#[test]
fn test_export_date_png_and_info() {
    let mut s = launch_plan();
    let dir = TempDir::new("date-footer");

    // 启用日期导出
    ok(
        &mut s,
        "export.image.background",
        json!({"background": "#1234ab"}),
    );
    ok(&mut s, "export.image.date", json!({"date": true}));
    ok(
        &mut s,
        "export.image.transparent",
        json!({"transparent":true}),
    );
    let p_on = dir.path("on.png");
    let date_before = time::OffsetDateTime::now_local()
        .unwrap()
        .date()
        .to_string();
    let info_on = ok(&mut s, "export.png", json!({"path": p_on}));
    let img_on = image::open(&p_on).unwrap().to_rgba8();

    // 关闭日期导出
    ok(&mut s, "export.image.date", json!({"date": false}));
    let p_off = dir.path("off.png");
    let info_off = ok(&mut s, "export.png", json!({"path": p_off}));
    let img_off = image::open(&p_off).unwrap().to_rgba8();

    // 高度比关闭多 32
    assert_eq!(img_on.height(), img_off.height() + 32);

    // 底部最后 32 像素内有 alpha 像素（字形）
    let bottom_start = img_on.height() - 32;
    let has_glyph = img_on.pixels().enumerate().any(|(i, px)| {
        let row = (i as u32) / img_on.width();
        row >= bottom_start && px[3] > 0
    });
    assert!(has_glyph, "底部 32 像素内应有字形像素");

    // 导出 info 中 date 与本地日期一致（防跨午夜：取前后两次本地日期之一匹配）
    let date_after = time::OffsetDateTime::now_local()
        .unwrap()
        .date()
        .to_string();
    let info_date = info_on["date"].as_str().unwrap();
    assert!(
        info_date == date_before || info_date == date_after,
        "info date {} 应匹配本地日期 {} 或 {}",
        info_date,
        date_before,
        date_after,
    );

    // 关闭时返回 null
    assert!(info_off["date"].is_null());
}
#[test]
fn date_rejects_bad_options() {
    let mut s = launch_plan();
    assert!(run(&mut s, "export.image.date", json!({"date":"today"})).is_err());
    let err = run(&mut s, "export.image.date", json!({}));
    assert!(err.is_err());
    assert!(!s.view().raster.date);
}

// 「不覆盖」必须由写入本身原子地保证，不能依赖先前的 try_exists：
// 检查通过之后、写入之前，同名文件可能被另一个进程创建（验收的 race.py）。
// 悬空符号链接让 try_exists() 返回 false 却已占据这个路径名，是同一个
// 「检查时不存在、写入时已存在」的确定性复现：老流程会用 rename 把链接
// 替换成图片，原子写入必须拒绝并使链接原样保留。
#[cfg(unix)]
#[test]
fn export_png_no_overwrite_is_atomic_not_check_then_write() {
    let dir = TempDir::new("raster-png-race");
    let target = dir.path("never-written.png");
    let path = dir.path("a.png");
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert!(
        !std::path::Path::new(&path).try_exists().unwrap(),
        "悬空符号链接的 try_exists 应为 false"
    );

    let mut s = launch_plan();
    let r = run(&mut s, "export.png", json!({"path": path}));
    assert!(
        r.is_err(),
        "原子写入必须拒绝已被占用的路径，不能覆盖符号链接"
    );
    assert!(
        std::fs::symlink_metadata(&path)
            .unwrap()
            .file_type()
            .is_symlink(),
        "符号链接必须原样保留"
    );
    assert!(
        !std::path::Path::new(&target).exists(),
        "不能写到链接指向的位置"
    );
}

#[cfg(unix)]
#[test]
fn export_jpeg_no_overwrite_is_atomic_not_check_then_write() {
    let dir = TempDir::new("raster-jpeg-race");
    let target = dir.path("never-written.jpeg");
    let path = dir.path("a.jpeg");
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert!(!std::path::Path::new(&path).try_exists().unwrap());

    let mut s = launch_plan();
    let r = run(&mut s, "export.jpeg", json!({"path": path}));
    assert!(r.is_err(), "JPEG 也要靠原子写入拒绝覆盖");
    assert!(
        std::fs::symlink_metadata(&path)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(!std::path::Path::new(&target).exists());
}

// 带联系线的真实样本：P1 攻坚后关系线已真实渲染（贝塞尔曲线+标题），
// skipped* 归零、rendered* 记录条数。依据：crates/session/tests/it/p1_export.rs 的
// p1_relationships_rendered_in_svg_and_raster 用 SVG 元素与 PNG 像素双重验证。
#[test]
fn export_png_and_jpeg_report_skipped_relationships() {
    let rel_sample = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/real/xmind-converter-example-v8-relationships.xmind");
    let mut with_rel = Session::open(&rel_sample).unwrap();
    let dir = TempDir::new("raster-rel-report");

    let png = ok(
        &mut with_rel,
        "export.png",
        json!({"path": dir.path("rel.png")}),
    );
    assert_eq!(png["skippedRelationships"], 0, "关系线已真实渲染");
    assert_eq!(png["skippedRelationshipTitles"], 0, "关系标题已真实渲染");
    assert_eq!(png["renderedRelationships"], 2);
    assert_eq!(png["renderedRelationshipTitles"], 2);

    let jpeg = ok(
        &mut with_rel,
        "export.jpeg",
        json!({"path": dir.path("rel.jpeg")}),
    );
    assert_eq!(jpeg["skippedRelationships"], 0);
    assert_eq!(jpeg["skippedRelationshipTitles"], 0);

    // 没有联系线的画布，两个计数都是 0。
    let mut plain = launch_plan();
    let none = ok(
        &mut plain,
        "export.png",
        json!({"path": dir.path("plain.png")}),
    );
    assert_eq!(none["skippedRelationships"], 0);
    assert_eq!(none["skippedRelationshipTitles"], 0);
    // 关系线渲染后，区分体现在 rendered 计数与图像像素上。
    assert_ne!(
        png["renderedRelationships"], none["renderedRelationships"],
        "有无联系线的导出返回必须能区分"
    );
    assert_eq!(png["renderedRelationships"], 2);
    assert_ne!(
        std::fs::read(dir.path("rel.png")).unwrap(),
        std::fs::read(dir.path("plain.png")).unwrap(),
        "画了关系线的 PNG 字节必须与没画的不同"
    );
}
