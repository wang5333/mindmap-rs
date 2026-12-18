use super::*;

#[test]
fn grid_cell_fill_border_and_matrix_borders() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);

    let v = ok(
        &mut s,
        "style.grid.cellFill",
        json!({ "topic": r, "color": "#AABBCC", "pattern": "hachure" }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["content"]["grid-cell-fill-color"], "#AABBCC");
    assert_eq!(v["content"]["grid-cell-fill-pattern"], "hachure");

    let v = ok(
        &mut s,
        "style.grid.cellBorder",
        json!({ "topic": r, "color": "#112233", "width": "1.5pt", "pattern": "dash" }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["content"]["grid-cell-border-line-color"], "#112233");
    assert_eq!(v["content"]["grid-cell-border-line-width"], "1.5pt");
    assert_eq!(v["content"]["grid-cell-border-line-pattern"], "dash");

    let v = ok(
        &mut s,
        "style.matrix.borders",
        json!({ "topic": r, "value": "merged" }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["value"], "merged");
    assert_eq!(v["content"]["matrix-cell-merging"], "merged");

    // 非法值拒绝
    assert!(
        run(
            &mut s,
            "style.matrix.borders",
            json!({ "topic": r, "value": "bad" })
        )
        .is_err()
    );

    // 撤销恢复
    ok(&mut s, "edit.undo", json!({}));
    assert!(
        field(&s, &r, "extensions").unwrap()[0]["content"]
            .get("matrix-cell-merging")
            .is_none()
    );
}

#[test]
fn note_rich_text_syncs_plain_ops_and_html() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);

    let v = ok(
        &mut s,
        "note.richText",
        json!({
            "topic": r,
            "ops": [
                { "insert": "重要", "attributes": { "bold": true, "italic": true } },
                { "insert": " 链接", "attributes": { "link": "https://example.com" } }
            ]
        }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["plain"], "重要 链接");
    let html = v["html"].as_str().unwrap();
    assert!(html.contains("<em><strong>重要</strong></em>"));
    assert!(html.contains(r#"<a href="https://example.com"> 链接</a>"#));

    let notes = field(&s, &r, "notes").unwrap();
    assert_eq!(notes["plain"]["content"], "重要 链接");
    assert_eq!(notes["ops"]["ops"].as_array().unwrap().len(), 2);

    // 非法链接协议拒绝
    assert!(
        run(
            &mut s,
            "note.richText",
            json!({
                "topic": r,
                "ops": [{ "insert": "x", "attributes": { "link": "javascript:alert(1)" } }]
            })
        )
        .is_err()
    );

    // 空 ops 移除笔记
    let v = ok(&mut s, "note.richText", json!({ "topic": r, "ops": [] }));
    assert_eq!(v["changed"], true);
    assert!(field(&s, &r, "notes").is_none());
}

#[test]
fn audio_remove_deletes_only_audio_extension() {
    let mut s = from_root(
        r#"{"id":"r","title":"根","extensions":[{"provider":"org.xmind.ui.audionotes","content":{"src":"xap:resources/voice.m4a"}},{"provider":"org.xmind.ui.other","content":{"keep":true}}]}"#,
    );
    let r = root(&mut s, 0);

    let v = ok(&mut s, "audio.remove", json!({ "topic": r }));
    assert_eq!(v["changed"], true);

    let exts = field(&s, &r, "extensions").unwrap();
    let arr = exts.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["provider"], "org.xmind.ui.other");

    // 再次移除报错
    assert!(run(&mut s, "audio.remove", json!({ "topic": r })).is_err());

    // 撤销恢复语音备注
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        field(&s, &r, "extensions")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn insert_equation_and_resize() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);

    // 未插方程时 resize 拒绝
    assert!(
        run(
            &mut s,
            "equation.resize",
            json!({ "topic": r, "width": 120 })
        )
        .is_err()
    );

    // 新实现（P1 #275/#276）：真实排版为矢量 SVG 并打包，公式源存 org.xmind.ui.mathJax。
    // 该命令的完整排版/往返/缩放验证见 p1_media.rs 的 p1_insert_equation_* 与 p1_equation_resize_*。
    let v = ok(
        &mut s,
        "insert.equation",
        json!({ "topic": r, "latex": "E = mc^2", "size": "large" }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["latex"], "E = mc^2");
    assert_eq!(v["typeset"], true);

    let v = ok(
        &mut s,
        "equation.resize",
        json!({ "topic": r, "width": 240, "height": 80 }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["retypeset"], true);
    let ext_entry = field(&s, &r, "extensions")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["provider"] == "org.xmind.ui.mathJax")
        .expect("mathJax 扩展必须存在")
        .clone();
    let ext_text = ext_entry.to_string();
    assert!(ext_text.contains("E = mc^2"), "公式源必须保留");

    // 空白 latex 拒绝
    assert!(
        run(
            &mut s,
            "insert.equation",
            json!({ "topic": r, "latex": "   " })
        )
        .is_err()
    );
}

#[test]
fn image_rotate_left_cycles_and_refuses_equation_image() {
    let mut s =
        from_root(r#"{"id":"r","title":"根","image":{"src":"xap:resources/pic.png","width":200}}"#);
    let r = root(&mut s, 0);

    for expected in [270, 180, 90, 0] {
        let v = ok(&mut s, "image.rotateLeft", json!({ "topic": r }));
        assert_eq!(v["rotation"], expected);
        assert_eq!(v["changed"], true);
    }
    assert!(field(&s, &r, "image").unwrap().get("rotation").is_none());

    // 拒绝旋转公式渲染图
    let mut eq = from_root(
        r#"{"id":"r","title":"根","image":{"src":"xap:resources/eq.svg","isMathJaxImage":true}}"#,
    );
    let er = root(&mut eq, 0);
    assert!(run(&mut eq, "image.rotateLeft", json!({ "topic": er })).is_err());
}

#[test]
fn insert_embed_link_and_link_open_actions() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);

    let v = ok(
        &mut s,
        "insert.embedLink",
        json!({ "topic": r, "url": "https://example.com/video", "width": 640, "height": 360, "fetch": false }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["href"], "https://example.com/video");
    assert_eq!(v["linkPreview"]["mode"], "embed");
    assert_eq!(v["linkPreview"]["embedWidth"], 640);
    assert_eq!(v["linkPreview"]["embedHeight"], 360);

    // open & copy
    let v = ok(&mut s, "link.open", json!({ "topic": r }));
    assert_eq!(v["action"], "open");
    assert_eq!(v["kind"], "web");
    assert_eq!(v["href"], "https://example.com/video");

    let v = ok(&mut s, "link.open", json!({ "topic": r, "action": "copy" }));
    assert_eq!(v["action"], "copy");
    assert_eq!(v["href"], "https://example.com/video");

    // edit
    let v = ok(
        &mut s,
        "link.open",
        json!({ "topic": r, "action": "edit", "url": "https://rust-lang.org" }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(field(&s, &r, "href"), Some(json!("https://rust-lang.org")));

    // remove
    let v = ok(
        &mut s,
        "link.open",
        json!({ "topic": r, "action": "remove" }),
    );
    assert_eq!(v["changed"], true);
    assert!(field(&s, &r, "href").is_none());
    assert!(field(&s, &r, "extensions").is_none());

    // 无链接时 open 报错
    assert!(run(&mut s, "link.open", json!({ "topic": r })).is_err());
}
