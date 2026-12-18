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
