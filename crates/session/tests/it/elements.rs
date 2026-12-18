use crate::*;

fn markers(s: &Session, topic: &str) -> Vec<String> {
    field(s, topic, "markers")
        .map(|v| {
            v.as_array()
                .unwrap()
                .iter()
                .map(|m| m["markerId"].as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn marked() -> Session {
    from_root(
        r#"{"id":"r","class":"topic","title":"根","children":{"attached":[
            {"id":"t","title":"甲","markers":[{"markerId":"flag-red"},{"markerId":"priority-2"},
              {"markerId":"my-custom","extra":1}],"labels":["一","二"]},
            {"id":"u","title":"乙","markers":[{"markerId":"priority-2"}]}]}}"#,
    )
}

#[test]
fn a_marker_replaces_the_one_from_the_same_group_in_place() {
    let mut s = marked();
    ok(
        &mut s,
        "insert.marker",
        json!({ "topic": "t", "marker": "priority-5" }),
    );
    assert_eq!(markers(&s, "t"), ["flag-red", "priority-5", "my-custom"]);
    // 不认识的标记对象原样保留，包括它的其他键。
    assert_eq!(field(&s, "t", "markers").unwrap()[2]["extra"], 1);
    ok(
        &mut s,
        "insert.marker",
        json!({ "topic": "t", "marker": "star-blue" }),
    );
    assert_eq!(
        markers(&s, "t"),
        ["flag-red", "priority-5", "my-custom", "star-blue"]
    );
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(markers(&s, "t"), ["flag-red", "priority-2", "my-custom"]);

    for bad in ["not-a-marker", "month-jan"] {
        assert_eq!(
            run(
                &mut s,
                "insert.marker",
                json!({ "topic": "t", "marker": bad })
            )
            .unwrap_err()
            .code(),
            "bad-args",
            "{bad}"
        );
    }
}

#[test]
fn priority_by_number_sets_one_to_seven() {
    let mut s = Session::blank_seeded(21);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "甲");
    ok(
        &mut s,
        "marker.priorityByNumber",
        json!({ "topic": t, "number": 3 }),
    );
    ok(
        &mut s,
        "marker.priorityByNumber",
        json!({ "topic": t, "number": 7 }),
    );
    assert_eq!(markers(&s, &t), ["priority-7"]);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(markers(&s, &t), ["priority-3"]);
    for n in [0, 8] {
        assert_eq!(
            run(
                &mut s,
                "marker.priorityByNumber",
                json!({ "topic": t, "number": n })
            )
            .unwrap_err()
            .code(),
            "bad-args"
        );
    }
}

#[test]
fn changing_a_marker_stays_within_its_group() {
    let mut s = marked();
    ok(
        &mut s,
        "marker.change",
        json!({ "topic": "t", "from": "flag-red", "to": "flag-dark-green" }),
    );
    assert_eq!(
        markers(&s, "t"),
        ["flag-dark-green", "priority-2", "my-custom"]
    );
    for (from, to) in [("flag-dark-green", "star-red"), ("flag-blue", "flag-red")] {
        assert_eq!(
            run(
                &mut s,
                "marker.change",
                json!({ "topic": "t", "from": from, "to": to })
            )
            .unwrap_err()
            .code(),
            "bad-args"
        );
    }
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(markers(&s, "t")[0], "flag-red");
}

#[test]
fn markers_are_removed_one_all_or_across_the_sheet() {
    let mut s = marked();
    ok(
        &mut s,
        "edit.removeMarker",
        json!({ "topic": "t", "marker": "flag-red" }),
    );
    assert_eq!(markers(&s, "t"), ["priority-2", "my-custom"]);
    assert_eq!(
        ok(
            &mut s,
            "marker.removeFromAll",
            json!({ "marker": "priority-2" })
        )["topics"],
        2
    );
    assert_eq!(markers(&s, "t"), ["my-custom"]);
    assert_eq!(field(&s, "u", "markers"), None, "空了就去掉字段");
    ok(&mut s, "edit.removeMarker", json!({ "topic": "t" }));
    assert_eq!(field(&s, "t", "markers"), None);

    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(markers(&s, "u"), ["priority-2"]);
    assert_eq!(markers(&s, "t"), ["priority-2", "my-custom"]);
}

#[test]
fn labels_are_added_once_deleted_and_cleared() {
    let mut s = marked();
    ok(
        &mut s,
        "insert.label",
        json!({ "topic": "t", "label": " 三 " }),
    );
    ok(
        &mut s,
        "insert.label",
        json!({ "topic": "t", "label": "一" }),
    );
    assert_eq!(field(&s, "t", "labels"), Some(json!(["一", "二", "三"])));
    ok(
        &mut s,
        "label.delete",
        json!({ "topic": "t", "label": "二" }),
    );
    assert_eq!(field(&s, "t", "labels"), Some(json!(["一", "三"])));
    assert_eq!(
        run(
            &mut s,
            "label.delete",
            json!({ "topic": "t", "label": "没有" })
        )
        .unwrap_err()
        .code(),
        "bad-args"
    );
    assert_eq!(
        run(
            &mut s,
            "insert.label",
            json!({ "topic": "t", "label": "  " })
        )
        .unwrap_err()
        .code(),
        "bad-args"
    );
    ok(&mut s, "edit.removeLabel", json!({ "topic": "t" }));
    assert_eq!(field(&s, "t", "labels"), None);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(field(&s, "t", "labels"), Some(json!(["一", "三"])));
}

#[test]
fn plain_notes_are_written_edited_shown_and_removed() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let content = id(&mut s, "内容");
    let venue = id(&mut s, "场地");
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": venue, "text": "两层\n楼" }),
    );
    assert_eq!(
        field(&s, &venue, "notes"),
        Some(json!({ "plain": { "content": "两层\n楼" } }))
    );
    ok(
        &mut s,
        "note.edit",
        json!({ "topic": content, "text": "新内容", "display": "block" }),
    );
    assert_eq!(
        field(&s, &content, "notes").unwrap()["plain"]["content"],
        "新内容"
    );
    assert_eq!(field(&s, &content, "notesDisplay"), Some(json!("block")));
    ok(
        &mut s,
        "note.edit",
        json!({ "topic": content, "display": "sheet" }),
    );
    assert_eq!(field(&s, &content, "notesDisplay"), None);
    ok(
        &mut s,
        "note.edit",
        json!({ "topic": content, "remove": true }),
    );
    assert_eq!(field(&s, &content, "notes"), None);
    ok(&mut s, "edit.removeNote", json!({ "topic": venue }));
    assert_eq!(field(&s, &venue, "notes"), None);

    for _ in 0..5 {
        ok(&mut s, "edit.undo", json!({}));
    }
    assert_eq!(
        field(&s, &content, "notes").unwrap()["plain"]["content"],
        "两段\n备注"
    );
    assert_eq!(field(&s, &venue, "notes"), None);
}

#[test]
fn formatted_notes_are_not_flattened_without_consent() {
    let mut s = from_root(
        r#"{"id":"r","class":"topic","title":"根","notes":{
            "plain":{"content":"粗"},"realHTML":{"content":"<div><b>粗</b></div>"},"zz":7}}"#,
    );
    assert_eq!(
        run(&mut s, "note.edit", json!({ "topic": "r", "text": "细" }))
            .unwrap_err()
            .code(),
        "bad-args"
    );
    assert!(field(&s, "r", "notes").unwrap().get("realHTML").is_some());
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": "r", "text": "细", "discardFormatting": true }),
    );
    assert_eq!(
        field(&s, "r", "notes"),
        Some(json!({ "plain": { "content": "细" }, "zz": 7 })),
        "去掉格式，其他键保留"
    );
    assert_eq!(
        run(&mut s, "insert.note", json!({ "topic": "r", "text": "" }))
            .unwrap_err()
            .code(),
        "bad-args"
    );
}

#[test]
fn web_links_replace_the_href_and_drop_its_stale_preview() {
    let mut s = from_root(
        r#"{"id":"r","class":"topic","title":"根","children":{"attached":[
            {"id":"t","title":"甲","href":"https://old.example",
             "extensions":[{"provider":"org.xmind.ui.linkPreview","content":{"mode":"embed"}},
                           {"provider":"other","content":1}]},
            {"id":"a","title":"附件","href":"xap:resources/x.pdf"}]}}"#,
    );
    ok(
        &mut s,
        "insert.webLink",
        json!({ "topic": "t", "url": "https://new.example/路径" }),
    );
    assert_eq!(
        field(&s, "t", "href"),
        Some(json!("https://new.example/路径"))
    );
    assert_eq!(
        field(&s, "t", "extensions"),
        Some(json!([{ "provider": "other", "content": 1 }]))
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(field(&s, "t", "href"), Some(json!("https://old.example")));
    assert_eq!(
        field(&s, "t", "extensions")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );

    for bad in ["example.com", "xmind:#r", "file:///tmp", "https://a b"] {
        assert_eq!(
            run(
                &mut s,
                "insert.webLink",
                json!({ "topic": "t", "url": bad })
            )
            .unwrap_err()
            .code(),
            "bad-args",
            "{bad}"
        );
    }
    assert_eq!(
        run(
            &mut s,
            "insert.webLink",
            json!({ "topic": "a", "url": "https://x.example" })
        )
        .unwrap_err()
        .code(),
        "bad-args",
        "不覆盖附件"
    );
}

#[test]
fn remove_link_clears_web_and_topic_links_but_not_attachments() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    let script = id(&mut s, "讲稿");
    ok(&mut s, "edit.removeLink", json!({ "topic": script }));
    assert_eq!(field(&s, &script, "href"), None);
    assert_eq!(field(&s, &script, "labels"), Some(json!(["重要"])));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(field(&s, &script, "href"), Some(json!("xmind:#b1")));

    let mut s = from_root(r#"{"id":"r","class":"topic","href":"xap:resources/x.pdf"}"#);
    assert_eq!(
        run(&mut s, "edit.removeLink", json!({ "topic": "r" }))
            .unwrap_err()
            .code(),
        "bad-args"
    );
}

fn numbering(s: &Session, topic: &str) -> Option<Value> {
    field(s, topic, "extensions")?
        .as_array()?
        .iter()
        .find(|e| e["provider"] == "org.xmind.ui.numbering")
        .map(|e| e["content"].clone())
}

fn numbered() -> Session {
    from_root(
        r#"{"id":"r","class":"topic","title":"根","children":{"attached":[
            {"id":"a","title":"一","extensions":[{"provider":"keep","content":[1]}]},
            {"id":"b","title":"二","extensions":[{"provider":"org.xmind.ui.numbering",
              "content":{"pattern":"numeral-roman","fixedIndex":4}}]},
            {"id":"c","title":"三"}]}}"#,
    )
}

#[test]
fn numbering_pattern_is_set_and_removed_on_the_numbered_topic() {
    let mut s = numbered();
    ok(
        &mut s,
        "numbering.setPattern",
        json!({ "topic": "a", "pattern": "numeral-arabic" }),
    );
    assert_eq!(
        numbering(&s, "a"),
        Some(json!({ "pattern": "numeral-arabic" }))
    );
    assert_eq!(field(&s, "a", "extensions").unwrap()[0]["provider"], "keep");
    ok(
        &mut s,
        "numbering.setPattern",
        json!({ "topic": "b", "pattern": "alphabet-lowercase" }),
    );
    assert_eq!(
        numbering(&s, "b"),
        Some(json!({ "pattern": "alphabet-lowercase", "fixedIndex": 4 })),
        "换格式时保留重新编号"
    );
    ok(&mut s, "numbering.none", json!({ "topic": "b" }));
    assert_eq!(field(&s, "b", "extensions"), None);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(numbering(&s, "b").unwrap()["pattern"], "alphabet-lowercase");

    let central = "r";
    assert_eq!(
        run(
            &mut s,
            "numbering.setPattern",
            json!({ "topic": central, "pattern": "numeral-arabic" })
        )
        .unwrap_err()
        .code(),
        "bad-args"
    );
    assert_eq!(
        run(
            &mut s,
            "numbering.setPattern",
            json!({ "topic": "a", "pattern": "dots" })
        )
        .unwrap_err()
        .code(),
        "bad-args"
    );
}

#[test]
fn tiered_and_restart_toggle_and_need_a_pattern_first() {
    let mut s = numbered();
    assert_eq!(
        ok(&mut s, "numbering.tiered", json!({ "topic": "b" }))["enabled"],
        true
    );
    assert_eq!(numbering(&s, "b").unwrap()["tiered"], true);
    assert_eq!(
        ok(&mut s, "numbering.restart", json!({ "topic": "b" }))["enabled"],
        false
    );
    assert_eq!(
        numbering(&s, "b"),
        Some(json!({ "pattern": "numeral-roman", "tiered": true }))
    );
    ok(
        &mut s,
        "numbering.restart",
        json!({ "topic": "b", "enabled": true }),
    );
    assert_eq!(numbering(&s, "b").unwrap()["fixedIndex"], 0);
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(numbering(&s, "b").unwrap()["fixedIndex"], 4);
    assert_eq!(
        run(&mut s, "numbering.tiered", json!({ "topic": "c" }))
            .unwrap_err()
            .code(),
        "bad-args"
    );
}

#[test]
fn numbering_applies_to_siblings_keeping_their_restart_points() {
    let mut s = numbered();
    ok(
        &mut s,
        "numbering.setPattern",
        json!({ "topic": "c", "pattern": "alphabet-uppercase" }),
    );
    ok(&mut s, "numbering.tiered", json!({ "topic": "c" }));
    assert_eq!(
        ok(&mut s, "numbering.applyToSiblings", json!({ "topic": "c" }))["changed"],
        2
    );
    assert_eq!(
        numbering(&s, "a"),
        Some(json!({ "pattern": "alphabet-uppercase", "tiered": true }))
    );
    assert_eq!(
        numbering(&s, "b"),
        Some(json!({ "pattern": "alphabet-uppercase", "fixedIndex": 4, "tiered": true }))
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(numbering(&s, "a"), None);
    assert_eq!(numbering(&s, "b").unwrap()["pattern"], "numeral-roman");
}

#[test]
fn label_highlight_matches_exact_labels_once_on_one_sheet() {
    let mut s = from_content(
        r#"[{"id":"one","rootTopic":{"id":"r","labels":["QA","QA"],"branch":"folded","children":{"attached":[
        {"id":"a","labels":["qa","QAX"]},{"id":"b","labels":["待办","QA"]}]}}},
        {"id":"two","rootTopic":{"id":"c","labels":["QA"]}}]"#,
    );
    assert_eq!(
        ok(&mut s, "label.highlight", json!({"label":"QA"}))["topics"],
        json!(["r", "b"])
    );
    assert_eq!(
        ok(
            &mut s,
            "label.highlight",
            json!({"label":"QA","sheet":"two"})
        )["topics"],
        json!(["c"])
    );
    assert_eq!(
        ok(&mut s, "label.highlight", json!({}))["topics"],
        json!([])
    );
    assert!(run(&mut s, "label.highlight", json!({"label":" "})).is_err());
    assert!(!s.is_dirty() && !s.can_undo());
}

#[test]
fn marker_highlight_matches_ids_including_custom_markers_without_editing() {
    let mut s = from_content(
        r#"[{"id":"s","rootTopic":{"id":"r","branch":"folded","markers":[{"markerId":"custom"},{"markerId":"custom"}],"children":{"attached":[{"id":"a","markers":[{"markerId":"custom-1"}]},{"id":"b","markers":[{},{"markerId":"custom"}]}]}}},{"id":"two","rootTopic":{"id":"c","markers":[{"markerId":"custom"}]}}]"#,
    );
    assert_eq!(
        ok(&mut s, "marker.highlight", json!({"marker":"custom"}))["topics"],
        json!(["r", "b"])
    );
    assert_eq!(
        ok(&mut s, "marker.highlight", json!({}))["topics"],
        json!([])
    );
    assert!(run(&mut s, "marker.highlight", json!({"marker":" "})).is_err());
    assert!(!s.is_dirty() && !s.can_undo());
}

#[test]
fn floating_toolbar_does_not_offer_to_flatten_formatted_notes() {
    let mut s = from_root(
        r#"{"id":"r","class":"topic","title":"根","notes":{"plain":{"content":"粗"},"realHTML":{"content":"<b>粗</b>"}}}"#,
    );
    assert!(
        run(
            &mut s,
            "topic.floatingToolbar",
            json!({"topic":"r","action":"note"})
        )
        .is_err()
    );
    assert!(!s.is_dirty());
}

#[test]
fn keep_text_only_clears_known_fields() {
    let mut s = from_root(
        &json!({
            "id": "r", "class": "topic", "title": "根",
            "children": {
                "attached": [
                    {
                        "id": "b", "class": "topic", "title": "子",
                        "markers": [{"markerId": "flag-red"}],
                        "labels": ["标签A"],
                        "href": "https://example.com",
                        "notes": {"plain": {"content": "备注"}},
                        "image": {"src": "xap:resources/img.png", "type": "image"}
                    }
                ]
            }
        })
        .to_string(),
    );

    let result = ok(&mut s, "edit.keepTextOnly", json!({"topic": ["r", "b"]}));
    assert_eq!(result["changed"], 1);

    // 被清字段应为 None
    assert!(field(&s, "b", "markers").is_none());
    assert!(field(&s, "b", "labels").is_none());
    assert!(field(&s, "b", "href").is_none());
    assert!(field(&s, "b", "notes").is_none());
    assert!(field(&s, "b", "image").is_none());
}

#[test]
fn keep_text_only_preserves_unknown_fields_and_children() {
    let mut s = from_root(
        &json!({
            "id": "r", "class": "topic", "title": "根",
            "children": {
                "attached": [
                    {
                        "id": "b", "class": "topic", "title": "子",
                        "labels": ["x"],
                        "customField": {"nested": true},
                        "children": {
                            "attached": [
                                {"id": "c", "class": "topic", "title": "孙", "labels":["子标签"]}
                            ],
                            "callout": [{"id":"d","title":"标注","labels":["附属标签"]}]
                        }
                    }
                ]
            }
        })
        .to_string(),
    );

    ok(&mut s, "edit.keepTextOnly", json!({"topic": ["r", "b"]}));

    // 未知字段保留
    assert_eq!(field(&s, "b", "customField"), Some(json!({"nested":true})));
    // 子主题保留
    assert_eq!(id(&mut s, "孙"), "c");
    assert_eq!(field(&s, "c", "labels"), Some(json!(["子标签"])));
    assert_eq!(field(&s, "d", "labels"), Some(json!(["附属标签"])));
    assert_eq!(id(&mut s, "子"), "b");
}

#[test]
fn keep_text_only_no_change_no_history() {
    let mut s = from_root(
        &json!({
            "id": "r", "class": "topic", "title": "根",
            "children": {
                "attached": [
                    {"id": "b", "class": "topic", "title": "子"}
                ]
            }
        })
        .to_string(),
    );

    for invalid in [json!([]), json!(["r", "r"]), json!(["r", "missing"])] {
        assert!(run(&mut s, "edit.keepTextOnly", json!({"topic":invalid})).is_err());
    }
    let result = ok(&mut s, "edit.keepTextOnly", json!({"topic": ["r", "b"]}));
    assert_eq!(result["changed"], 0);
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn keep_text_only_rejects_unknown_content_and_attachments_atomically() {
    // P1 #137 后语义更新：包内附件与公式对按规则安全清除（不再拒绝），
    // 仍有明确未知形状的字段才拒绝（见 keep_text_only_clears_complex_objects 正向验证）。
    for mut other in [
        json!({"labels":[42]}),
        json!({"image":{"src":"xap:resources/a.svg","future":2}}),
        json!({"markers":[{"markerId":"flag-red","extra":1}]}),
        json!({"notes":{"plain":{"content":"保留","extra":true}}}),
        json!({"href":"https://example.com","extensions":[{"provider":"org.xmind.ui.linkPreview","extra":1}]}),
    ] {
        other["id"] = json!("b");
        let mut s = from_root(
            &json!({"id":"r","labels":["保留"],"children":{"attached":[other]}}).to_string(),
        );
        let before = s.doc().clone();
        assert!(run(&mut s, "edit.keepTextOnly", json!({"topic":["r","b"]})).is_err());
        assert!(s.doc().content_eq(&before));
        assert!(!s.is_dirty());
        assert!(!s.can_undo());
    }
}

#[test]
fn keep_text_only_clears_complex_objects_per_rule() {
    // 依据 docs/audit-543/remaining.tsv #137：附件/公式按规则清除（解除引用/成对移除），
    // 资源字节保留、未知字段不动、单事务可撤销。
    let mut s = from_root(
        &json!({"id":"r","children":{"attached":[
            {"id":"b","class":"topic","title":"附件",
             "href":"xap:resources/file.pdf",
             "extensions":[{"provider":"org.xmind.ui.attachment-meta","content":{"name":"file.pdf"}}]},
            {"id":"c","class":"topic","title":"公式",
             "image":{"src":"xap:resources/a.svg","type":"image"},
             "extensions":[{"provider":"org.xmind.ui.mathJax","content":{"equation":"x^2"}}]}
        ]}}).to_string(),
    );
    let v = ok(&mut s, "edit.keepTextOnly", json!({"topic":["b","c"]}));
    assert_eq!(v["changed"], 2);
    assert_eq!(field(&s, "b", "href"), None);
    assert_eq!(field(&s, "b", "extensions"), None);
    assert_eq!(field(&s, "c", "image"), None);
    assert_eq!(field(&s, "c", "extensions"), None);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        field(&s, "b", "href"),
        Some(json!("xap:resources/file.pdf"))
    );
    assert!(field(&s, "c", "image").is_some());
}

#[test]
fn keep_text_only_read_only_session() {
    let mut s = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(&mut s, "edit.keepTextOnly", json!({"topic":"r"}))
            .unwrap_err()
            .code(),
        "read-only"
    );
    assert!(!s.can_undo());
}

#[test]
fn keep_text_only_real_image_preserves_resource() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/real/xmindparser-2026-clockwise-summary.xmind");
    let mut s = Session::open(&path).unwrap();

    let sticker_id = id(&mut s, "sticker1");
    let jpeg_id = id(&mut s, "0.jpeg");
    let note_id = id(&mut s, "note");

    let sticker_img = field(&s, &sticker_id, "image").unwrap();
    let jpeg_img = field(&s, &jpeg_id, "image").unwrap();
    assert!(
        sticker_img["src"]
            .as_str()
            .unwrap()
            .starts_with("xap:resources/")
    );
    assert!(
        jpeg_img["src"]
            .as_str()
            .unwrap()
            .starts_with("xap:resources/")
    );

    let note_notes = field(&s, &note_id, "notes").unwrap();
    assert!(note_notes["plain"]["content"].is_string());
    assert!(note_notes["realHTML"]["content"].is_string());

    let sticker_entry = sticker_img["src"]
        .as_str()
        .unwrap()
        .trim_start_matches("xap:");
    let jpeg_entry = jpeg_img["src"].as_str().unwrap().trim_start_matches("xap:");

    let sticker_bytes_before = s
        .package()
        .entry_bytes(sticker_entry)
        .unwrap()
        .unwrap()
        .to_vec();
    let jpeg_bytes_before = s
        .package()
        .entry_bytes(jpeg_entry)
        .unwrap()
        .unwrap()
        .to_vec();

    let before = s.doc().clone();

    let result = ok(
        &mut s,
        "edit.keepTextOnly",
        json!({"topic": [sticker_id, jpeg_id, note_id]}),
    );
    assert_eq!(result["changed"], 3);

    assert!(field(&s, &sticker_id, "image").is_none());
    assert!(field(&s, &jpeg_id, "image").is_none());
    assert!(field(&s, &note_id, "notes").is_none());

    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));

    ok(&mut s, "edit.redo", json!({}));

    let dir = TempDir::new("keep-real");
    let new_path = dir.path("result.xmind");
    ok(&mut s, "file.saveAs", json!({"path": new_path}));
    let s2 = Session::open(PathBuf::from(new_path).as_path()).unwrap();

    assert!(field(&s2, &sticker_id, "image").is_none());
    assert!(field(&s2, &jpeg_id, "image").is_none());

    assert!(field(&s2, &note_id, "notes").is_none());
    assert_eq!(
        s2.package().entry_bytes(sticker_entry).unwrap().unwrap(),
        sticker_bytes_before
    );
    assert_eq!(
        s2.package().entry_bytes(jpeg_entry).unwrap().unwrap(),
        jpeg_bytes_before
    );
}

#[test]
fn test_marker_copy_cut_paste() {
    let mut s = Session::blank();
    let id = root(&mut s, 0);
    ok(
        &mut s,
        "insert.marker",
        json!({"topic": id, "marker": "priority-1"}),
    );
    ok(
        &mut s,
        "marker.copyCut",
        json!({"topic": id, "action": "copy", "marker": "priority-1"}),
    );
    ok(
        &mut s,
        "marker.copyCut",
        json!({"topic": id, "action": "cut", "marker": "priority-1"}),
    );
    assert!(field(&s, &id, "markers").is_none());
    assert!(
        run(
            &mut s,
            "marker.copyCut",
            json!({"topic": id, "action": "cut", "marker": "priority-1"})
        )
        .is_err()
    );
    ok(
        &mut s,
        "marker.copyCut",
        json!({"topic": id, "action": "paste"}),
    );
    let m = field(&s, &id, "markers");
    assert!(m.is_some());
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &id, "markers").is_none());
    ok(&mut s, "edit.redo", json!({}));
    assert!(field(&s, &id, "markers").is_some());
    ok(
        &mut s,
        "marker.copyCut",
        json!({"topic": id, "action": "delete", "marker": "priority-1"}),
    );
    assert!(field(&s, &id, "markers").is_none());
}

#[test]
fn marker_clipboard_survives_rejection_and_switches_tabs() {
    let mut s = from_root(
        r#"{"id":"r","title":"根","markers":[{"markerId":"priority-2","unknown":42}],"children":{"attached":[{"id":"a","title":"来源","markers":[{"markerId":"priority-1"}]}]}}"#,
    );
    let before = s.doc().clone();
    let cmd = "marker.copyCut";
    ok(
        &mut s,
        cmd,
        json!({"topic":"a","action":"copy","marker":"priority-1"}),
    );
    assert!(
        run(
            &mut s,
            cmd,
            json!({"topic":"r","action":"cut","marker":"priority-2"})
        )
        .is_err()
    );
    assert!(run(&mut s, cmd, json!({"topic":"r","action":"paste"})).is_err());
    assert!(s.doc().content_eq(&before));
    assert!(!s.can_undo() && !s.is_dirty());
    ok(&mut s, "file.newTab", json!({}));
    let dest = root(&mut s, 0);
    ok(
        &mut s,
        "insert.marker",
        json!({"topic":dest,"marker":"priority-3"}),
    );
    ok(&mut s, cmd, json!({"topic":dest,"action":"paste"}));
    assert_eq!(markers(&s, &dest), ["priority-1"]);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(markers(&s, &dest), ["priority-3"]);
}
