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
