use super::*;

#[test]
fn app_rate_us_and_print_settings() {
    let mut s = Session::blank_seeded(121);

    let rated = ok(
        &mut s,
        "app.rateUs",
        json!({ "rating": 5, "comment": "非常流畅" }),
    );
    assert_eq!(rated["submitted"], true);
    assert_eq!(rated["rating"], 5);
    assert!(run(&mut s, "app.rateUs", json!({ "rating": 6 })).is_err());

    let pr = ok(
        &mut s,
        "print.printer",
        json!({ "printer": "Office Laser", "copies": 3, "duplex": "longEdge" }),
    );
    assert_eq!(pr["printer"], "Office Laser");
    assert_eq!(pr["copies"], 3);
    assert_eq!(pr["duplex"], "longEdge");
    assert!(run(&mut s, "print.printer", json!({ "copies": 0 })).is_err());

    let ps = ok(
        &mut s,
        "print.pageSize",
        json!({ "size": "A3", "orientation": "portrait", "margins": "narrow" }),
    );
    assert_eq!(ps["size"], "A3");
    assert_eq!(ps["orientation"], "portrait");
    assert_eq!(ps["margins"], "narrow");
    assert!(run(&mut s, "print.pageSize", json!({ "size": "A0" })).is_err());

    let sc = ok(
        &mut s,
        "print.scale",
        json!({ "mode": "custom", "percent": 125 }),
    );
    assert_eq!(sc["mode"], "custom");
    assert_eq!(sc["percent"], 125);
    assert!(run(&mut s, "print.scale", json!({ "mode": "custom" })).is_err());

    let sp = ok(&mut s, "print.split", json!({ "columns": 2, "rows": 3 }));
    assert_eq!(sp["enabled"], true);
    assert_eq!(sp["totalPages"], 6);
    assert!(run(&mut s, "print.split", json!({ "columns": 0 })).is_err());

    assert_eq!(
        ok(&mut s, "print.background", json!({ "enabled": false }))["enabled"],
        false
    );
    assert_eq!(ok(&mut s, "print.background", json!({}))["enabled"], true);

    assert_eq!(
        ok(&mut s, "print.monochrome", json!({ "enabled": true }))["enabled"],
        true
    );
    assert_eq!(ok(&mut s, "print.monochrome", json!({}))["enabled"], false);
    assert!(!s.is_dirty());
}

#[test]
fn print_map_branch_and_zone_spool_to_pdf() {
    let dir = TempDir::new("print-ext");
    let mut s = Session::blank_seeded(122);
    let r = root(&mut s, 0);
    let b1 = add(&mut s, &r, "产品规划");
    add(&mut s, &b1, "里程碑 A");
    let b2 = add(&mut s, &r, "研发实施");
    ok(&mut s, "sheet.add", json!({ "title": "画布 2" }));
    ok(&mut s, "print.split", json!({ "columns": 2, "rows": 2 }));

    let map_pdf = dir.path("map.pdf");
    let pm = ok(
        &mut s,
        "print.map",
        json!({ "scope": "all", "path": map_pdf }),
    );
    assert_eq!(pm["sheets"], 2);
    assert_eq!(pm["pagesPerCopy"], 8);
    assert!(std::fs::read(&map_pdf).unwrap().starts_with(b"%PDF-"));

    let branch_pdf = dir.path("branch.pdf");
    let pb = ok(
        &mut s,
        "print.branch",
        json!({ "topic": b1, "path": branch_pdf }),
    );
    assert_eq!(pb["topics"], 2);
    assert_eq!(pb["pagesPerCopy"], 4);
    assert!(std::fs::read(&branch_pdf).unwrap().starts_with(b"%PDF-"));

    let z = ok(
        &mut s,
        "zone.create",
        json!({ "title": "核心专区", "items": [b1, b2] }),
    );
    let zone_id = z["id"].as_str().unwrap().to_string();
    let zone_pdf = dir.path("zone.pdf");
    let pz = ok(
        &mut s,
        "print.zone",
        json!({ "zone": zone_id, "path": zone_pdf }),
    );
    assert_eq!(pz["title"], "核心专区");
    assert_eq!(pz["items"], 2);
    assert!(std::fs::read(&zone_pdf).unwrap().starts_with(b"%PDF-"));
    assert!(run(&mut s, "print.zone", json!({ "zone": "missing" })).is_err());
}

#[test]
fn print_split_page_size_and_monochrome_produce_real_multipage_pdf() {
    let dir = TempDir::new("print-split-real");
    let mut s = Session::blank_seeded(123);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "前端架构");
    add(&mut s, &a, "渲染管线");
    let b = add(&mut s, &r, "后端引擎");
    add(&mut s, &b, "存储加密");
    // 给主题设醒目彩色填充，用于校验黑白打印确实转为灰阶
    ok(
        &mut s,
        "style.fillColor",
        json!({ "topic": a, "value": "#FF2200" }),
    );
    ok(
        &mut s,
        "style.fillColor",
        json!({ "topic": b, "value": "#00AA44" }),
    );

    // 1. 默认单页 A4 横向 PDF：/Count 1 且 MediaBox 为 A4 横向 (842 x 595)
    let default_pdf = dir.path("default.pdf");
    ok(&mut s, "print.map", json!({ "path": default_pdf }));
    let default_bytes = std::fs::read(&default_pdf).unwrap();
    let default_text = String::from_utf8_lossy(&default_bytes);
    assert!(default_text.contains("/Type /Pages /Count 1 "));
    assert!(default_text.contains("/MediaBox [0 0 842 595]"));

    // 2. 单画布 2x3 + A3 纵向 + 黑白打印：PDF 页树必须为 6 页，MediaBox 为 A3 纵向 (842 x 1191)
    ok(
        &mut s,
        "print.pageSize",
        json!({ "size": "A3", "orientation": "portrait", "margins": "narrow" }),
    );
    ok(&mut s, "print.split", json!({ "columns": 2, "rows": 3 }));
    ok(&mut s, "print.monochrome", json!({ "enabled": true }));

    let split6_pdf = dir.path("split6.pdf");
    let res6 = ok(&mut s, "print.map", json!({ "path": split6_pdf }));
    assert_eq!(res6["pagesPerCopy"], 6);
    let split6_bytes = std::fs::read(&split6_pdf).unwrap();
    let split6_text = String::from_utf8_lossy(&split6_bytes);
    assert!(split6_text.contains("/Type /Pages /Count 6 "));
    assert_eq!(split6_text.matches("/Type /Page ").count(), 6);
    assert!(split6_text.contains("/MediaBox [0 0 842 1191]"));
    assert_ne!(default_bytes, split6_bytes);

    // 3. 验证黑白模式生成的嵌入 JPEG 像素确为灰阶（无彩色色度偏移）
    let marker = b"/Filter /DCTDecode /Length ";
    let pos = split6_bytes
        .windows(marker.len())
        .position(|w| w == marker)
        .expect("PDF 应包含 JPEG 图像流");
    let after = &split6_bytes[pos + marker.len()..];
    let stream_tag = b"stream\n";
    let s_off = after
        .windows(stream_tag.len())
        .position(|w| w == stream_tag)
        .unwrap()
        + stream_tag.len();
    let e_off = after[s_off..]
        .windows(b"\nendstream".len())
        .position(|w| w == b"\nendstream")
        .unwrap();
    let jpeg_slice = &after[s_off..s_off + e_off];
    let decoded = image::load_from_memory(jpeg_slice).unwrap().to_rgb8();
    assert_eq!((decoded.width(), decoded.height()), (842, 1191));
    for px in decoded.pixels() {
        let max_c = px[0].max(px[1]).max(px[2]);
        let min_c = px[0].min(px[1]).min(px[2]);
        assert!(
            max_c - min_c <= 4,
            "黑白打印页不应存在彩色像素，收到 {:?}",
            px
        );
    }

    // 4. 两张画布 2x2，scope=all：PDF 页树必须为 8 页
    ok(&mut s, "sheet.add", json!({ "title": "画布 2" }));
    ok(&mut s, "print.split", json!({ "columns": 2, "rows": 2 }));
    let split8_pdf = dir.path("split8.pdf");
    let res8 = ok(
        &mut s,
        "print.map",
        json!({ "scope": "all", "path": split8_pdf }),
    );
    assert_eq!(res8["pagesPerCopy"], 8);
    let split8_bytes = std::fs::read(&split8_pdf).unwrap();
    let split8_text = String::from_utf8_lossy(&split8_bytes);
    assert!(split8_text.contains("/Type /Pages /Count 8 "));
    assert_eq!(split8_text.matches("/Type /Page ").count(), 8);
}
