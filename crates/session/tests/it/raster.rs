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
