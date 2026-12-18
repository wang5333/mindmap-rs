use super::*;

#[test]
fn export_image_content_branding_and_remove_watermark() {
    let mut s = Session::blank();

    let c0 = ok(&mut s, "export.image.content", json!({}));
    assert_eq!(c0["content"], "currentSheet");
    let c1 = ok(
        &mut s,
        "export.image.content",
        json!({ "content": "allSheets" }),
    );
    assert_eq!(c1["content"], "allSheets");
    assert!(run(&mut s, "export.image.content", json!({ "content": "bad" })).is_err());

    let b1 = ok(
        &mut s,
        "export.image.branding",
        json!({ "enabled": true, "text": "Acme Map", "position": "bottomCenter" }),
    );
    assert_eq!(b1["enabled"], true);
    assert_eq!(b1["text"], "Acme Map");
    assert_eq!(b1["position"], "bottomCenter");

    let b2 = ok(&mut s, "export.image.branding", json!({}));
    assert_eq!(b2["enabled"], false);
    assert_eq!(b2["text"], "Acme Map");

    let w1 = ok(&mut s, "export.removeWatermark", json!({ "enabled": true }));
    assert_eq!(w1["enabled"], true);
    assert_eq!(w1["sheetWatermarkPresent"], false);

    ok(
        &mut s,
        "map.watermark",
        json!({ "enabled": true, "text": "内部资料" }),
    );
    let w2 = ok(&mut s, "export.removeWatermark", json!({}));
    assert_eq!(w2["enabled"], false);
    assert_eq!(w2["sheetWatermarkPresent"], true);
}

#[test]
fn export_split_by_main_branch_and_branch_and_copy_as_image() {
    let dir = TempDir::new("export-edit-ext");
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let b1 = add(&mut s, &r, "产品规划");
    add(&mut s, &r, "研发排期");
    add(&mut s, &b1, "需求调研");

    let out_dir = dir.path("split-branches-dir");
    let split = ok(
        &mut s,
        "export.image.splitByMainBranch",
        json!({ "directory": out_dir, "format": "svg", "overwrite": true }),
    );
    assert_eq!(split["count"], 2);
    let files = split["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    for f in files {
        let p = std::path::Path::new(f["path"].as_str().unwrap());
        assert!(p.exists());
        let content = std::fs::read_to_string(p).unwrap();
        assert!(content.contains("<svg"));
    }

    let branch_md = dir.path("branch-export.md");
    let md_res = ok(
        &mut s,
        "export.branch",
        json!({ "topic": b1, "path": branch_md, "overwrite": true }),
    );
    assert_eq!(md_res["format"], "markdown");
    assert_eq!(md_res["topics"], 2);
    let md_text = std::fs::read_to_string(&branch_md).unwrap();
    assert!(md_text.contains("产品规划"));
    assert!(md_text.contains("需求调研"));

    let branch_png = dir.path("branch-export.png");
    let png_res = ok(
        &mut s,
        "export.branch",
        json!({ "topic": b1, "path": branch_png, "overwrite": true }),
    );
    assert_eq!(png_res["format"], "png");
    assert!(std::path::Path::new(&branch_png).exists());
    assert!(png_res["width"].as_u64().unwrap() > 0);

    let copied_png = ok(&mut s, "export.copyAsImage", json!({ "topic": b1 }));
    assert_eq!(copied_png["format"], "png");
    assert!(
        copied_png["dataUrl"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    let copied_svg = ok(&mut s, "export.copyAsImage", json!({ "format": "svg" }));
    assert!(
        copied_svg["dataUrl"]
            .as_str()
            .unwrap()
            .starts_with("data:image/svg+xml;base64,")
    );
}

#[test]
fn export_zone_renders_svg_and_png() {
    let dir = TempDir::new("export-zone");
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let child = add(&mut s, &r, "专区主题");
    let zone_id = ok(
        &mut s,
        "zone.create",
        json!({
            "title": "核心模块",
            "x": 10.0,
            "y": 20.0,
            "width": 300.0,
            "height": 180.0,
            "items": [child],
        }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();

    let svg_path = dir.path("zone-export.svg");
    let res = ok(
        &mut s,
        "export.zone",
        json!({ "zone": zone_id, "path": svg_path, "overwrite": true }),
    );
    assert_eq!(res["format"], "svg");
    assert_eq!(res["items"], 1);
    let svg = std::fs::read_to_string(&svg_path).unwrap();
    // P1 攻坚后专区导出是真正的视口裁切：viewBox 归一化到专区大小（含 8px 留白边），
    // 画面只含专区内内容；像素级裁切证据见 p1_export.rs 的 p1_zone_export_crops_pixels。
    assert!(
        svg.contains("viewBox=\"0 0 316.0 196.0\"") || svg.contains("viewBox=\"0 0 316 196\""),
        "专区视口应为 300+16 × 180+16"
    );

    let png_path = dir.path("zone-export.png");
    let png_res = ok(
        &mut s,
        "export.zone",
        json!({ "zone": zone_id, "path": png_path, "overwrite": true }),
    );
    assert_eq!(png_res["format"], "png");
    assert!(std::path::Path::new(&png_path).exists());
}

#[test]
fn edit_spell_check_dictation_and_writing_tools_with_undo_redo_and_readonly() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let t1 = add(&mut s, &r, "Teh recieve seperate the the report");

    let check = ok(&mut s, "edit.spellCheck", json!({ "topic": t1 }));
    assert!(check["issueCount"].as_u64().unwrap() >= 4);
    assert_eq!(check["fixed"], 0);

    let fixed = ok(
        &mut s,
        "edit.spellCheck",
        json!({ "topic": t1, "fix": true }),
    );
    assert_eq!(fixed["fixed"], 1);
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": t1 }))["title"],
        "The receive separate the report"
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": t1 }))["title"],
        "Teh recieve seperate the the report"
    );
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": t1 }))["title"],
        "The receive separate the report"
    );

    let d1 = ok(
        &mut s,
        "edit.dictation",
        json!({ "topic": t1, "text": "today", "mode": "append" }),
    );
    assert_eq!(d1["text"], "The receive separate the report today");
    let d2 = ok(
        &mut s,
        "edit.dictation",
        json!({ "topic": t1, "text": "voice child", "mode": "child" }),
    );
    assert!(d2["created"].as_str().is_some());
    let d3 = ok(
        &mut s,
        "edit.dictation",
        json!({ "topic": t1, "text": "dictated note", "mode": "note" }),
    );
    assert_eq!(d3["text"], "dictated note");
    ok(&mut s, "edit.undo", json!({}));

    let w1 = ok(
        &mut s,
        "edit.writingTools",
        json!({ "topic": t1, "mode": "titleCase" }),
    );
    assert_eq!(w1["changed"], true);
    assert_eq!(w1["text"], "The Receive Separate The Report Today");
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": t1 }))["title"],
        "The receive separate the report today"
    );
    ok(&mut s, "edit.redo", json!({}));

    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(&mut ro, "edit.spellCheck", json!({ "fix": true }))
            .unwrap_err()
            .code(),
        "read-only"
    );
    assert_eq!(
        run(
            &mut ro,
            "edit.dictation",
            json!({ "topic": "x", "text": "hello" })
        )
        .unwrap_err()
        .code(),
        "read-only"
    );
    assert_eq!(
        run(
            &mut ro,
            "edit.writingTools",
            json!({ "topic": "x", "mode": "upper" })
        )
        .unwrap_err()
        .code(),
        "read-only"
    );
}
