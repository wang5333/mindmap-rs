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
