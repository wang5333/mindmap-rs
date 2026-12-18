use super::*;

#[test]
fn autofill_and_link_refresh_undo_redo() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let q1 = add(&mut s, &r, "Q1");

    let af = ok(
        &mut s,
        "edit.autofill",
        json!({ "topic": q1, "count": 3, "target": "siblings" }),
    );
    assert_eq!(af["titles"], json!(["Q2", "Q3", "Q4"]));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["children"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["children"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["children"]
            .as_array()
            .unwrap()
            .len(),
        4
    );

    let mon = add(&mut s, &r, "Monday");
    let wk = ok(
        &mut s,
        "edit.autofill",
        json!({ "topic": mon, "count": 2, "pattern": "weekday" }),
    );
    assert_eq!(wk["titles"], json!(["Tuesday", "Wednesday"]));

    ok(
        &mut s,
        "insert.topicLink",
        json!({ "topic": q1, "target": mon }),
    );
    let ref_res = ok(&mut s, "link.refresh", json!({ "topic": q1 }));
    assert_eq!(ref_res["kind"], "topic");
    assert_eq!(ref_res["valid"], true);
    assert_eq!(ref_res["title"], "Monday");
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &q1, "linkPreview").is_none());
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(field(&s, &q1, "linkPreview").unwrap()["status"], "ok");
}

#[test]
fn attachment_audio_marker_sticker_illustration_and_local_image() {
    let dir = TempDir::new("media-elements");
    let doc_path = dir.path("spec.txt");
    std::fs::write(&doc_path, b"hello attachment").unwrap();
    let img_path = dir.path("photo.png");
    std::fs::write(&img_path, b"\x89PNG\r\n\x1a\n").unwrap();

    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let t1 = add(&mut s, &r, "媒体节点");

    let att = ok(
        &mut s,
        "insert.attachment",
        json!({ "topic": t1, "path": doc_path }),
    );
    assert_eq!(att["name"], "spec.txt");
    assert_eq!(att["size"], 16);
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &t1, "href").is_none());
    ok(&mut s, "edit.redo", json!({}));

    let aud = ok(
        &mut s,
        "insert.audioNote",
        json!({ "topic": t1, "title": "会议纪要", "durationMs": 12000 }),
    );
    assert_eq!(aud["durationMs"], 12000);
    let play = ok(
        &mut s,
        "audio.play",
        json!({ "topic": t1, "action": "play", "speed": 1.5 }),
    );
    assert_eq!(play["playing"], true);
    assert_eq!(play["speed"], 1.5);
    let pause = ok(
        &mut s,
        "audio.play",
        json!({ "topic": t1, "action": "pause" }),
    );
    assert_eq!(pause["playing"], false);

    let cm = ok(
        &mut s,
        "marker.custom",
        json!({ "topic": t1, "name": "VIP", "color": "#FF0000" }),
    );
    assert_eq!(cm["markerId"], "custom-vip");
    let lg = ok(
        &mut s,
        "marker.legend",
        json!({ "enabled": true, "marker": "custom-vip", "description": "高优先级客户" }),
    );
    assert_eq!(lg["enabled"], true);
    assert_eq!(
        lg["legend"]["markers"]["custom-vip"]["name"],
        "高优先级客户"
    );
    ok(&mut s, "edit.undo", json!({}));
    assert!(sheet_field(&s, 0, "legend").is_none());

    let st = ok(
        &mut s,
        "insert.sticker",
        json!({ "topic": t1, "sticker": "rocket", "width": 80, "height": 80 }),
    );
    assert_eq!(st["sticker"], "rocket");
    let il = ok(
        &mut s,
        "insert.illustration",
        json!({ "topic": t1, "illustration": "teamwork" }),
    );
    assert_eq!(il["illustration"], "teamwork");
    let li = ok(
        &mut s,
        "insert.localImage",
        json!({ "topic": t1, "path": img_path, "width": 200 }),
    );
    assert_eq!(li["format"], "png");
    assert_eq!(field(&s, &t1, "image").unwrap()["width"], 200);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        field(&s, &t1, "image").unwrap()["illustrationId"],
        "teamwork"
    );

    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(&mut ro, "edit.autofill", json!({ "topic": "x" }))
            .unwrap_err()
            .code(),
        "read-only"
    );
    assert_eq!(
        run(
            &mut ro,
            "insert.sticker",
            json!({ "topic": "x", "sticker": "star" })
        )
        .unwrap_err()
        .code(),
        "read-only"
    );
}
