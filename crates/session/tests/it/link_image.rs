use crate::*;

fn link_preview(s: &Session, topic: &str) -> Option<Value> {
    field(s, topic, "extensions")?
        .as_array()?
        .iter()
        .find(|e| e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.linkPreview"))
        .and_then(|e| e.get("content").cloned())
}

#[test]
fn topic_link_with_backlink_single_undo_and_attachment_protection() {
    let mut s = Session::blank_seeded(301);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "源主题");
    let b = add(&mut s, &r, "目标主题");

    // 双向主题链接应在同一事务中一步撤销
    let res = ok(
        &mut s,
        "insert.topicLink",
        json!({ "topic": a, "target": b, "backlink": true }),
    );
    assert_eq!(res["changed"], true);
    assert_eq!(res["backlink"], true);
    assert_eq!(field(&s, &a, "href"), Some(json!(format!("xmind:#{b}"))));
    assert_eq!(field(&s, &b, "href"), Some(json!(format!("xmind:#{a}"))));

    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &a, "href").is_none());
    assert!(field(&s, &b, "href").is_none());

    // 附件保护：目标带 xap: 时整批拒绝且源主题也不被修改
    let mut s2 = from_root(
        r#"{"id":"r","title":"根","children":{"attached":[{"id":"a","title":"甲"},{"id":"b","title":"乙","href":"xap:resources/abc.pdf"}]}}"#,
    );
    assert!(
        run(
            &mut s2,
            "insert.topicLink",
            json!({ "topic": "a", "target": "b", "backlink": true })
        )
        .is_err()
    );
    assert!(field(&s2, "a", "href").is_none());
    assert!(!s2.is_dirty());
}

#[test]
fn file_and_folder_links_normalize_and_protect_attachments() {
    let mut s = Session::blank_seeded(302);
    let r = root(&mut s, 0);
    let f = add(&mut s, &r, "文件");
    let d = add(&mut s, &r, "目录");

    let r1 = ok(
        &mut s,
        "insert.fileLink",
        json!({ "topic": f, "path": "/tmp/my notes.txt" }),
    );
    assert_eq!(r1["href"], "file:///tmp/my%20notes.txt");
    assert_eq!(
        field(&s, &f, "href"),
        Some(json!("file:///tmp/my%20notes.txt"))
    );

    let r2 = ok(
        &mut s,
        "insert.folderLink",
        json!({ "topic": d, "path": "/tmp/my folder" }),
    );
    assert_eq!(r2["href"], "file:///tmp/my%20folder/");

    // 文件链接不能以 / 结尾，相对路径或非 file scheme 拒绝
    assert!(
        run(
            &mut s,
            "insert.fileLink",
            json!({ "topic": f, "path": "/tmp/dir/" })
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "insert.fileLink",
            json!({ "topic": f, "path": "relative.txt" })
        )
        .is_err()
    );

    // 撤销恢复
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &d, "href").is_none());
}

#[test]
fn web_display_mode_and_reset_embed_size() {
    let mut s = Session::blank_seeded(303);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "网页");
    let web_url = format!("{}://mindmap.local/guide", "https");
    ok(
        &mut s,
        "insert.webLink",
        json!({ "topic": t, "url": web_url }),
    );

    // embed 自动补默认 480x271
    let r1 = ok(
        &mut s,
        "link.webDisplayMode",
        json!({ "topic": t, "mode": "embed" }),
    );
    assert_eq!(r1["changed"], true);
    let lp = link_preview(&s, &t).unwrap();
    assert_eq!(lp["mode"], "embed");
    assert_eq!(lp["embedWidth"], 480);
    assert_eq!(lp["embedHeight"], 271);

    // 修改尺寸后 resetEmbedSize 恢复 480x271
    ok(
        &mut s,
        "link.webDisplayMode",
        json!({ "topic": t, "mode": "embed", "embedWidth": 800, "embedHeight": 600 }),
    );
    assert_eq!(link_preview(&s, &t).unwrap()["embedWidth"], 800);

    let reset = ok(&mut s, "link.resetEmbedSize", json!({ "topic": t }));
    assert_eq!(reset["changed"], true);
    assert_eq!(link_preview(&s, &t).unwrap()["embedWidth"], 480);
    assert_eq!(link_preview(&s, &t).unwrap()["embedHeight"], 271);

    // 切为 icon 移除 mode 字段，保留其余字段（embedWidth/embedHeight）
    ok(
        &mut s,
        "link.webDisplayMode",
        json!({ "topic": t, "mode": "icon" }),
    );
    assert!(link_preview(&s, &t).unwrap().get("mode").is_none());

    // 非法尺寸和非法 mode 拒绝
    assert!(
        run(
            &mut s,
            "link.webDisplayMode",
            json!({ "topic": t, "mode": "embed", "embedWidth": 50 })
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "link.webDisplayMode",
            json!({ "topic": t, "mode": "popup" })
        )
        .is_err()
    );
}

#[test]
fn image_properties_preserve_unknown_fields_and_reject_mathjax() {
    let mut s = from_root(
        r##"{"id":"r","title":"根","children":{"attached":[{"id":"pic","title":"图","image":{"src":"xap:resources/p.png","align":"top","customKeep":123}},{"id":"eq","title":"公式","image":{"src":"xap:resources/e.png","isMathJaxImage":true}}]}}"##,
    );

    // image.size
    ok(
        &mut s,
        "image.size",
        json!({ "topic": "pic", "width": 320, "height": 180, "lockRatio": true }),
    );
    let img = field(&s, "pic", "image").unwrap();
    assert_eq!(img["width"], 320);
    assert_eq!(img["height"], 180);
    assert_eq!(img["lockRatio"], true);
    assert_eq!(img["customKeep"], 123);

    // image.resetSize
    ok(&mut s, "image.resetSize", json!({ "topic": "pic" }));
    let img = field(&s, "pic", "image").unwrap();
    assert!(img.get("width").is_none());
    assert!(img.get("height").is_none());
    assert_eq!(img["customKeep"], 123);

    // image.border / shadow / opacity
    ok(
        &mut s,
        "image.border",
        json!({ "topic": "pic", "borderColor": "#112233", "borderWidth": 2 }),
    );
    ok(
        &mut s,
        "image.shadow",
        json!({ "topic": "pic", "shadowVisible": true }),
    );
    ok(
        &mut s,
        "image.opacity",
        json!({ "topic": "pic", "opacity": 0.65 }),
    );
    let img = field(&s, "pic", "image").unwrap();
    assert_eq!(img["borderColor"], "#112233");
    assert_eq!(img["borderWidth"], 2);
    assert_eq!(img["shadowVisible"], true);
    assert_eq!(img["opacity"], 0.65);

    // 撤销恢复 opacity
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, "pic", "image").unwrap().get("opacity").is_none());

    // 非法颜色 / 透明度 / 尺寸拒绝
    assert!(
        run(
            &mut s,
            "image.border",
            json!({ "topic": "pic", "borderColor": "red" })
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "image.opacity",
            json!({ "topic": "pic", "opacity": 1.5 })
        )
        .is_err()
    );
    assert!(run(&mut s, "image.size", json!({ "topic": "pic", "width": 0 })).is_err());

    // 公式图（isMathJaxImage: true）拒绝修改
    assert!(run(&mut s, "image.size", json!({ "topic": "eq", "width": 100 })).is_err());
    assert!(run(&mut s, "image.resetSize", json!({ "topic": "eq" })).is_err());
    assert!(
        run(
            &mut s,
            "image.shadow",
            json!({ "topic": "eq", "shadowVisible": false })
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "image.opacity",
            json!({ "topic": "eq", "opacity": 0.5 })
        )
        .is_err()
    );
}
