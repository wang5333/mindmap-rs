use super::*;

#[test]
fn image_change_web_video_and_outline_insert_elements() {
    let dir = TempDir::new("tools-ext-media");
    let img1 = dir.path("a.png");
    let img2 = dir.path("b.png");
    std::fs::write(&img1, b"png1").unwrap();
    std::fs::write(&img2, b"png2").unwrap();

    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "视频节点");

    ok(
        &mut s,
        "insert.localImage",
        json!({ "topic": t, "path": img1 }),
    );
    let changed = ok(
        &mut s,
        "image.change",
        json!({ "topic": t, "path": img2, "width": 300 }),
    );
    assert!(changed["src"].as_str().unwrap().contains("b.png"));
    ok(&mut s, "edit.undo", json!({}));
    assert!(
        field(&s, &t, "image").unwrap()["src"]
            .as_str()
            .unwrap()
            .contains("a.png")
    );
    ok(&mut s, "edit.redo", json!({}));

    let vid = ok(
        &mut s,
        "insert.webVideo",
        json!({ "topic": t, "url": "https://www.youtube.com/watch?v=dQw4w9WgXcQ", "autoplay": true }),
    );
    assert_eq!(vid["provider"], "youtube");
    assert_eq!(vid["autoplay"], true);
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &t, "linkPreview").is_none());

    ok(
        &mut s,
        "outline.insertElements",
        json!({ "topic": t, "kind": "label", "value": "重点" }),
    );
    ok(
        &mut s,
        "outline.insertElements",
        json!({ "topic": t, "kind": "task" }),
    );
    assert_eq!(field(&s, &t, "labels").unwrap(), json!(["重点"]));
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &t, "labels").is_none());
}

#[test]
fn pitch_gantt_map_shot_merge_and_masking() {
    let dir = TempDir::new("tools-ext-exports");
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "联系人 alice@example.com 13812345678");
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": a, "text": "演讲备注 A" }),
    );
    ok(&mut s, "insert.task", json!({ "topic": a, "progress": 60 }));

    let pv = ok(
        &mut s,
        "pitch.presenterView",
        json!({ "enabled": true, "slide": 1 }),
    );
    assert_eq!(pv["enabled"], true);
    assert_eq!(pv["current"]["note"], "演讲备注 A");

    let pre = ok(&mut s, "pitch.preview", json!({ "limit": 2 }));
    assert_eq!(pre["count"], 2);

    let vid_path = dir.path("pitch-video.json");
    let vres = ok(
        &mut s,
        "pitch.video",
        json!({ "path": vid_path, "secondsPerSlide": 5, "overwrite": true }),
    );
    assert_eq!(vres["slides"], 2);
    assert_eq!(vres["totalSeconds"], 10);
    assert!(std::path::Path::new(&vid_path).exists());

    let gantt_svg = dir.path("gantt.svg");
    let gres = ok(
        &mut s,
        "gantt.exportImage",
        json!({ "path": gantt_svg, "format": "svg", "overwrite": true }),
    );
    assert_eq!(gres["tasks"], 1);
    assert!(
        std::fs::read_to_string(&gantt_svg)
            .unwrap()
            .contains("Gantt Schedule")
    );

    let shot_path = dir.path("shot.png");
    let shot = ok(
        &mut s,
        "tools.mapShot",
        json!({ "path": shot_path, "frame": "large", "aspectRatio": "16:9", "shadow": true, "overwrite": true }),
    );
    assert!(shot["width"].as_u64().unwrap() > 0);
    assert!(std::path::Path::new(&shot_path).exists());

    let extra_path = dir.path("extra.xmind");
    let mut other = Session::blank();
    let or = root(&mut other, 0);
    add(&mut other, &or, "外部子主题");
    ok(
        &mut other,
        "file.saveAs",
        json!({ "path": extra_path, "overwrite": true }),
    );

    let merged = ok(
        &mut s,
        "tools.mergeFiles",
        json!({ "paths": [extra_path], "mode": "sheets", "createToc": true }),
    );
    assert_eq!(merged["mergedFiles"], 1);
    assert_eq!(merged["totalSheets"], 3);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().sheets().len(), 1);

    let masked = ok(&mut s, "tools.dataMasking", json!({ "level": "sensitive" }));
    assert_eq!(masked["maskedTopics"], 1);
    assert_eq!(s.doc().sheets().len(), 2);
    let masked_tree = tree(&mut s, 1);
    assert!(masked_tree.contains("a***@example.com"));
    assert!(masked_tree.contains("*******5678"));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().sheets().len(), 1);

    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(&mut ro, "tools.dataMasking", json!({}))
            .unwrap_err()
            .code(),
        "read-only"
    );
    assert_eq!(
        run(
            &mut ro,
            "image.change",
            json!({ "topic": "x", "src": "a.png" })
        )
        .unwrap_err()
        .code(),
        "read-only"
    );
}

#[test]
fn gantt_export_image_renders_real_timeline_distinct_from_mindmap() {
    let dir = TempDir::new("gantt-real-export");
    let mut s = Session::blank_seeded(2026);
    let r = root(&mut s, 0);
    let phase = add(&mut s, &r, "版本发布");
    let t1 = add(&mut s, &phase, "架构设计");
    let t2 = add(&mut s, &phase, "核心编码");

    // 2026-05-01 ~ 2026-05-04 与 2026-05-04 ~ 2026-05-09（UTC 毫秒）
    let may1: u64 = 1_777_593_600_000;
    let may4: u64 = may1 + 3 * 86_400_000;
    let may9: u64 = may1 + 8 * 86_400_000;

    ok(
        &mut s,
        "gantt.edit",
        json!({ "topic": t1, "start": may1, "due": may4, "progress": 100, "status": "done" }),
    );
    ok(
        &mut s,
        "gantt.edit",
        json!({ "topic": t2, "start": may4, "due": may9, "progress": 50, "status": "todo" }),
    );
    ok(
        &mut s,
        "gantt.linkTasks",
        json!({ "from": t1, "to": t2, "type": "FS" }),
    );
    ok(&mut s, "gantt.summaryTask", json!({ "topic": phase }));

    // 1. 导出甘特图 SVG，验证真实日期刻度、任务条、进度与依赖连线
    let gantt_svg = dir.path("gantt.svg");
    let svg_res = ok(
        &mut s,
        "gantt.exportImage",
        json!({ "path": gantt_svg, "format": "svg", "overwrite": true }),
    );
    assert_eq!(svg_res["tasks"], 3);
    let svg_text = std::fs::read_to_string(&gantt_svg).unwrap();
    assert!(
        svg_text.contains("05-01"),
        "甘特 SVG 应包含真实日期刻度 05-01"
    );
    assert!(
        svg_text.contains("05/01-05/04"),
        "甘特 SVG 应包含任务日期区间"
    );
    assert!(svg_text.contains("50%"), "甘特 SVG 应包含任务进度 50%");
    assert!(svg_text.contains("<path "), "甘特 SVG 应绘制依赖连线");
    assert!(
        svg_text.contains("<polygon "),
        "甘特 SVG 应绘制汇总任务角标与箭头"
    );

    // 2. 导出甘特图 PNG / JPEG，并与普通导图 PNG / JPEG 逐字节比较：必须真正不同且合法可解码
    let gantt_png = dir.path("gantt.png");
    let gantt_jpg = dir.path("gantt.jpg");
    let map_png = dir.path("map.png");
    let map_jpg = dir.path("map.jpg");

    let gp = ok(
        &mut s,
        "gantt.exportImage",
        json!({ "path": gantt_png, "format": "png", "overwrite": true }),
    );
    let gj = ok(
        &mut s,
        "gantt.exportImage",
        json!({ "path": gantt_jpg, "format": "jpeg", "overwrite": true }),
    );
    ok(
        &mut s,
        "export.png",
        json!({ "path": map_png, "overwrite": true }),
    );
    ok(
        &mut s,
        "export.jpeg",
        json!({ "path": map_jpg, "overwrite": true }),
    );

    let gantt_png_bytes = std::fs::read(&gantt_png).unwrap();
    let map_png_bytes = std::fs::read(&map_png).unwrap();
    assert_ne!(
        gantt_png_bytes, map_png_bytes,
        "甘特图 PNG 不得等于普通导图 PNG"
    );
    let dec_png = image::load_from_memory(&gantt_png_bytes).unwrap();
    assert_eq!(u64::from(dec_png.width()), gp["width"].as_u64().unwrap());
    assert_eq!(u64::from(dec_png.height()), gp["height"].as_u64().unwrap());

    let gantt_jpg_bytes = std::fs::read(&gantt_jpg).unwrap();
    let map_jpg_bytes = std::fs::read(&map_jpg).unwrap();
    assert_ne!(
        gantt_jpg_bytes, map_jpg_bytes,
        "甘特图 JPEG 不得等于普通导图 JPEG"
    );
    let dec_jpg = image::load_from_memory(&gantt_jpg_bytes).unwrap();
    assert_eq!(u64::from(dec_jpg.width()), gj["width"].as_u64().unwrap());
    assert_eq!(u64::from(dec_jpg.height()), gj["height"].as_u64().unwrap());
}
