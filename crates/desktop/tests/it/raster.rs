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
    assert!(
        status.contains("联系线"),
        "状态栏要说明联系线没有绘制：{status}"
    );
}
