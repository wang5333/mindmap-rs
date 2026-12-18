use super::*;

/// 检查是最小 PDF 1.4：有文件头、startxref 指到的位置确实是 xref 表、以 %%EOF 收尾。
fn assert_pdf(bytes: &[u8], pages: usize) {
    assert!(bytes.starts_with(b"%PDF-1.4"), "PDF 文件头");
    let text = String::from_utf8_lossy(bytes);
    assert!(text.trim_end().ends_with("%%EOF"), "PDF 收尾");
    let needle = b"startxref\n";
    let pos = bytes
        .windows(needle.len())
        .rposition(|w| w == needle)
        .unwrap();
    let rest = &bytes[pos + needle.len()..];
    let end = rest.iter().position(|&b| b == b'\n').unwrap();
    let num: usize = std::str::from_utf8(&rest[..end]).unwrap().parse().unwrap();
    assert!(bytes[num..].starts_with(b"xref"), "startxref 指向 xref");
    assert_eq!(
        text.matches("/Type /Page ").count(),
        pages,
        "页对象数等于 pages"
    );
    assert!(text.contains("/Filter /DCTDecode"), "页面是 JPEG 图像");
}

#[test]
fn export_pdf_map_writes_a_valid_pdf() {
    let dir = TempDir::new("pdf-map");
    let path = dir.path("map.pdf");
    let mut s = launch_plan();
    ok(
        &mut s,
        "file.saveAs",
        json!({"path": dir.path("map.xmind")}),
    );
    let v = ok(&mut s, "export.pdf", json!({"path": path}));
    assert_eq!(v["content"], "map");
    assert_eq!(v["pages"], 1);
    let bytes = std::fs::read(&path).unwrap();
    assert_pdf(&bytes, 1);
    assert!(!s.is_dirty(), "导出不算修改文档");
}

#[test]
fn export_pdf_refuses_to_overwrite_by_default() {
    let dir = TempDir::new("pdf-overwrite");
    let path = dir.path("map.pdf");
    let mut s = launch_plan();
    ok(&mut s, "export.pdf", json!({"path": path}));
    let before = std::fs::read(&path).unwrap();
    assert!(run(&mut s, "export.pdf", json!({"path": path})).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    ok(
        &mut s,
        "export.pdf",
        json!({"path": path, "overwrite": true}),
    );
}

#[test]
fn export_pdf_outline_and_pitch_contents() {
    let dir = TempDir::new("pdf-contents");
    let mut s = launch_plan();
    let outline = ok(
        &mut s,
        "export.pdf",
        json!({"path": dir.path("outline.pdf"), "content": "outline"}),
    );
    assert_eq!(outline["content"], "outline");
    assert_eq!(outline["pages"], 1);
    assert_pdf(&std::fs::read(dir.path("outline.pdf")).unwrap(), 1);

    let pitch = ok(
        &mut s,
        "export.pdf",
        json!({"path": dir.path("pitch.pdf"), "content": "pitch"}),
    );
    assert_eq!(pitch["content"], "pitch");
    assert_eq!(pitch["pages"], 8, "演说模式每个普通子主题一页");
    assert_pdf(&std::fs::read(dir.path("pitch.pdf")).unwrap(), 8);
}

#[test]
fn export_pdf_rejects_bad_content_and_extension() {
    let dir = TempDir::new("pdf-bad-args");
    let mut s = launch_plan();
    assert!(
        run(
            &mut s,
            "export.pdf",
            json!({"path": dir.path("a.pdf"), "content": "slides"})
        )
        .is_err()
    );
    assert!(run(&mut s, "export.pdf", json!({"path": dir.path("a.txt")})).is_err());
    assert!(
        run(
            &mut s,
            "export.pdf",
            json!({"path": dir.path("a.pdf"), "sheet": 99})
        )
        .is_err()
    );
    assert!(!std::path::Path::new(&dir.path("a.txt")).exists());
}

#[test]
fn export_pdf_background_toggles_canvas_background() {
    let dir = TempDir::new("pdf-background");
    let mut s = launch_plan();
    ok(&mut s, "map.background", json!({"value": "#112233"}));

    let with_bg = ok(&mut s, "export.pdf.background", json!({"enabled": true}));
    assert_eq!(with_bg["enabled"], true);
    let path_bg = dir.path("with-bg.pdf");
    ok(&mut s, "export.pdf", json!({"path": path_bg}));

    let without_bg = ok(&mut s, "export.pdf.background", json!({"enabled": false}));
    assert_eq!(without_bg["enabled"], false);
    let path_white = dir.path("white-bg.pdf");
    ok(&mut s, "export.pdf", json!({"path": path_white}));

    let bytes_bg = std::fs::read(&path_bg).unwrap();
    let bytes_white = std::fs::read(&path_white).unwrap();
    assert_pdf(&bytes_bg, 1);
    assert_pdf(&bytes_white, 1);
    assert_ne!(bytes_bg, bytes_white, "关闭背景色后渲染出的 PDF 应不同");
    assert!(run(&mut s, "export.pdf.background", json!({})).is_err());
}

fn first_media_box(bytes: &[u8]) -> (u32, u32) {
    let text = String::from_utf8_lossy(bytes);
    let marker = "/MediaBox [0 0 ";
    let start = text.find(marker).expect("包含 MediaBox") + marker.len();
    let end = start + text[start..].find(']').expect("MediaBox 结束");
    let mut parts = text[start..end].split_whitespace();
    let w: u32 = parts.next().expect("w").parse().expect("u32 w");
    let h: u32 = parts.next().expect("h").parse().expect("u32 h");
    (w, h)
}

#[test]
fn export_pdf_scope_controls_sheet_range_and_scale() {
    let dir = TempDir::new("pdf-scope");
    let mut s = launch_plan();
    ok(&mut s, "sheet.add", json!({"title": "第二画布"}));

    let path_1x = dir.path("one-1x.pdf");
    let v1 = ok(&mut s, "export.pdf", json!({"path": path_1x}));
    assert_eq!(v1["pages"], 1);
    let (w1, h1) = first_media_box(&std::fs::read(&path_1x).unwrap());

    let total_sheets = s.doc().sheets().len();
    assert!(total_sheets >= 2);
    let set_all = ok(&mut s, "export.pdf.scope", json!({"scope": "all"}));
    assert_eq!(set_all["scope"], "all");
    assert_eq!(set_all["scale"], 1);
    let path_all = dir.path("all.pdf");
    let v_all = ok(&mut s, "export.pdf", json!({"path": path_all}));
    assert_eq!(v_all["pages"], total_sheets);
    assert_pdf(&std::fs::read(&path_all).unwrap(), total_sheets);

    let set_2x = ok(
        &mut s,
        "export.pdf.scope",
        json!({"scope": "current", "scale": 2}),
    );
    assert_eq!(set_2x["scope"], "current");
    assert_eq!(set_2x["scale"], 2);
    let path_2x = dir.path("one-2x.pdf");
    let v2 = ok(&mut s, "export.pdf", json!({"path": path_2x}));
    assert_eq!(v2["pages"], 1);
    let (w2, h2) = first_media_box(&std::fs::read(&path_2x).unwrap());
    assert!(
        w2 >= w1 * 2 - 2 && h2 >= h1 * 2 - 2,
        "2 倍尺寸应约为原尺寸两倍"
    );

    // 非法参数拒绝且不改变状态
    assert!(run(&mut s, "export.pdf.scope", json!({})).is_err());
    assert!(run(&mut s, "export.pdf.scope", json!({"scope": "branch"})).is_err());
    assert!(run(&mut s, "export.pdf.scope", json!({"scale": 0})).is_err());
    assert!(run(&mut s, "export.pdf.scope", json!({"scale": 3})).is_err());
}
