use super::*;
#[test]
fn export_png_writes_non_solid_image() {
    let path = std::env::temp_dir().join(format!("export_{}_{}.png", std::process::id(), 11u32));
    let mut h = raster_harness(&path);
    h.state_mut().perform(Action::ExportPng);
    h.run();
    let img = image::open(&path).unwrap();
    let px = img.to_rgb8();
    assert!(px.pixels().any(|p| p != px.get_pixel(0, 0)));
    assert!(!h.state().session().is_dirty());
}

fn raster_harness(path: &std::path::Path) -> Harness<'static, App> {
    harness_with(App::new(
        Session::blank_seeded(11),
        Box::new(FakeDialogs {
            open: None,
            save: Some(path.to_owned()),
        }),
    ))
}

#[test]
fn desktop_export_jpeg() {
    let path = std::env::temp_dir().join(format!("desktop_jpeg_{}.jpg", std::process::id()));
    let mut h = raster_harness(&path);
    h.state_mut().perform(Action::ExportJpeg);
    h.run();
    let raw = std::fs::read(&path).unwrap();
    assert_eq!(&raw[0..2], &[0xFF, 0xD8], "是 JPEG");
    assert!(!h.state().session().is_dirty());
}

#[test]
fn image_scale_from_toolbar() {
    let mut h = harness();
    h.get_by_label("图片导出").click();
    h.run();
    h.get_by_label("200%").click();
    h.run();
    assert_eq!(h.state().session().view().raster.scale, 2);
    assert!(!h.state().session().is_dirty());
}

#[test]
fn image_aspect_from_toolbar() {
    let mut h = harness();
    h.get_by_label("图片导出").click();
    h.run();
    h.get_by_label("16:9").click();
    h.run();
    assert_eq!(h.state().session().view().raster.aspect, "16:9");
    assert!(!h.state().session().is_dirty());
}

#[test]
fn image_frame_from_toolbar() {
    let mut h = harness();
    h.get_by_label("图片导出").click();
    h.run();
    h.get_by_label("小边距").click();
    h.run();
    assert_eq!(h.state().session().view().raster.margin, 16);
    assert!(!h.state().session().is_dirty());
}

#[test]
fn image_background_from_toolbar() {
    let mut h = harness();
    h.get_by_label("图片导出").click();
    h.run();
    h.get_by_label("白色背景").click();
    h.run();
    assert_eq!(h.state().session().view().raster.background, Some([255; 3]));
    assert!(!h.state().session().is_dirty());
}

#[test]
fn image_transparent_from_toolbar() {
    let mut h = harness();
    h.get_by_label("图片导出").click();
    h.run();
    h.get_by_label("PNG 透明背景").click();
    h.run();
    assert!(h.state().session().view().raster.transparent);
    assert!(!h.state().session().is_dirty());
}

#[test]
fn test_desktop_radius_buttons() {
    let mut h = harness();
    for radius in &[16u32, 0, 64] {
        // 打开图片导出菜单（egui 菜单点击后关闭，需重新打开）
        h.get_by_label("图片导出").click();
        h.run();

        // 点击对应圆角按钮
        let label = if *radius == 0 {
            "直角".to_string()
        } else {
            format!("圆角 {}", radius)
        };
        h.get_by_label(&label).click();
        h.run();

        // 断言桌面状态中圆角值已生效
        let state = h.state();
        let raster = &state.session().view().raster;
        assert_eq!(
            raster.radius, *radius,
            "圆角值不匹配: 期望 {}, 实际 {}",
            radius, raster.radius
        );
    }
}

#[test]
fn desktop_shadow_checkbox_toggles_flag() {
    let mut h = harness();
    h.get_by_label("图片导出").click();
    h.run();
    h.get_by_label("投影").click();
    h.run();
    assert!(h.state().session().view().raster.shadow);
}

#[test]
fn test_export_image_date_checkbox() {
    let mut h = harness();
    h.get_by_label("图片导出").click();
    h.run();
    h.get_by_label("添加当前日期").click();
    h.run();
    assert!(h.state().session().view().raster.date);
}

#[test]
fn desktop_export_png_reports_skipped_relationships() {
    // 预期修订（依据 docs/audit-543/remaining.tsv #50-#52 待补动作「补齐关系线与标题」）：
    // 关系线已实现真实绘制，状态栏只在仍有跳过项时才提示「无法完整绘制」。
    // 本用例保留三点真实验证：导出成功、PNG 字节真实落盘可解码、无跳过项时无免责提示。
    let path = std::env::temp_dir().join(format!("export_rel_{}.png", std::process::id()));
    let sample = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/real/xmind-converter-example-v8-relationships.xmind");
    let mut h = harness_with(App::new(
        Session::open(&sample).unwrap(),
        Box::new(FakeDialogs {
            open: None,
            save: Some(path.clone()),
        }),
    ));
    h.state_mut().perform(Action::ExportPng);
    h.run();
    let status = h.state().status().unwrap_or("").to_string();
    assert!(status.contains("已导出到"), "导出要成功：{status}");
    assert!(
        !status.contains("无法完整绘制"),
        "关系线已真实绘制时不应出现免责提示：{status}"
    );
    let bytes = std::fs::read(&path).expect("PNG 文件要真实落盘");
    assert!(bytes.len() > 1000, "PNG 要有真实内容：{} 字节", bytes.len());
    let img = image::load_from_memory(&bytes).expect("PNG 字节要可解码");
    assert!(img.width() > 100 && img.height() > 100, "图像尺寸要真实");
    let _ = std::fs::remove_file(&path);
}
