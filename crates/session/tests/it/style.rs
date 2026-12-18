use crate::*;

fn props(s: &Session, topic: &str) -> Value {
    field(s, topic, "style")
        .map(|style| style["properties"].clone())
        .unwrap_or(Value::Null)
}

fn styled() -> Session {
    from_content(
        r#"[{"id":"s","class":"sheet","rootTopic":{"id":"r","class":"topic","title":"根",
            "children":{"attached":[
              {"id":"m","title":"主分支","style":{"id":"st","properties":{"zz-unknown":"1"}},
               "children":{"attached":[{"id":"sub","title":"子"}],
                           "callout":[{"id":"co","title":"标注"}]}},
              {"id":"n","title":"空白","class":"minorTopic"}]}},
            "theme":{"mainTopic":{"properties":{"fo:font-weight":"bold"}},
                     "subTopic":{"properties":{"fo:text-decoration":"underline"}},
                     "level3":{"properties":{"fo:font-style":"italic"}}}}]"#,
    )
}

#[test]
fn every_style_setter_writes_its_documented_key() {
    let cases = [
        (
            "text.fontFamily",
            "Noto Sans, sans-serif",
            "fo:font-family",
            "Noto Sans, sans-serif",
        ),
        ("text.fontSize", "14pt", "fo:font-size", "14pt"),
        ("text.fontWeight", "600", "fo:font-weight", "600"),
        (
            "text.transform",
            "uppercase",
            "fo:text-transform",
            "uppercase",
        ),
        ("text.align", "center", "fo:text-align", "center"),
        (
            "style.shape",
            "ellipse",
            "shape-class",
            "org.xmind.topicShape.ellipse",
        ),
        ("style.fillColor", "#FFAA00", "svg:fill", "#FFAA00"),
        ("style.fillPattern", "hachure", "fill-pattern", "hachure"),
        (
            "style.borderColor",
            "#00000080",
            "border-line-color",
            "#00000080",
        ),
        ("style.borderWidth", "0", "border-line-width", "0"),
        (
            "style.borderPattern",
            "dash-dot",
            "border-line-pattern",
            "dash-dot",
        ),
        (
            "style.branchShape",
            "curve",
            "line-class",
            "org.xmind.branchConnection.curve",
        ),
        ("style.branchColor", "none", "line-color", "none"),
        (
            "style.branchPattern",
            "round-dot",
            "line-pattern",
            "round-dot",
        ),
        (
            "style.branchEndArrow",
            "org.xmind.arrowShape.triangle",
            "arrow-end-class",
            "org.xmind.arrowShape.triangle",
        ),
    ];
    for (command, value, key, written) in cases {
        let mut s = styled();
        ok(&mut s, command, json!({ "topic": "n", "value": value }));
        assert_eq!(props(&s, "n"), json!({ key: written }), "{command}");
        ok(&mut s, command, json!({ "topic": "n" }));
        assert_eq!(field(&s, "n", "style"), None, "{command} 清除后不留空样式");
    }
}

#[test]
fn style_values_are_validated_before_writing() {
    let mut s = styled();
    for (command, value) in [
        ("text.fontFamily", " "),
        ("text.fontSize", "0"),
        ("text.fontSize", "12px"),
        ("text.fontWeight", "heavy"),
        ("text.fontWeight", "1001"),
        ("text.transform", "upper"),
        ("text.align", "justify"),
        ("style.shape", "blob"),
        ("style.fillColor", "red"),
        ("style.fillColor", "#12345"),
        ("style.fillPattern", "dots"),
        ("style.borderWidth", "-1"),
        ("style.borderPattern", "wavy"),
        ("style.branchShape", "fishbone"),
        ("style.branchEndArrow", "eye"),
    ] {
        assert_eq!(
            run(&mut s, command, json!({ "topic": "n", "value": value }))
                .unwrap_err()
                .code(),
            "bad-args",
            "{command} {value}"
        );
    }
    assert_eq!(
        run(
            &mut s,
            "style.fillColor",
            json!({ "topic": "n", "value": "#ffffff", "opacity": "1.5" })
        )
        .unwrap_err()
        .code(),
        "bad-args"
    );
    assert_eq!(field(&s, "n", "style"), None, "失败的命令整体回滚");
}

#[test]
fn changing_one_style_key_keeps_the_rest_of_the_style_object() {
    let mut s = styled();
    ok(
        &mut s,
        "style.fillColor",
        json!({ "topic": "m", "value": "#112233", "opacity": "0.5" }),
    );
    assert_eq!(
        field(&s, "m", "style"),
        Some(json!({ "id": "st", "properties": {
            "zz-unknown": "1", "svg:fill": "#112233", "svg:opacity": "0.5" } }))
    );
    ok(&mut s, "style.fillColor", json!({ "topic": "m" }));
    assert_eq!(
        props(&s, "m"),
        json!({ "zz-unknown": "1", "svg:opacity": "0.5" })
    );
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(props(&s, "m"), json!({ "zz-unknown": "1" }));

    // 新建的样式对象带 id。
    ok(
        &mut s,
        "text.fontSize",
        json!({ "topic": "n", "value": "20" }),
    );
    assert!(
        field(&s, "n", "style").unwrap()["id"]
            .as_str()
            .is_some_and(|id| !id.is_empty())
    );
}

#[test]
fn bold_and_italic_toggle_against_the_effective_style_from_the_theme() {
    let mut s = styled();
    // 主分支在风格里是粗体：切换得到常规，要写明 normal。
    assert_eq!(
        ok(&mut s, "text.bold", json!({ "topic": "m" }))["enabled"],
        false
    );
    assert_eq!(props(&s, "m")["fo:font-weight"], "normal");
    // 再切换回粗体：风格本来就是粗体，只去掉自己的设置。
    assert_eq!(
        ok(&mut s, "text.bold", json!({ "topic": "m" }))["enabled"],
        true
    );
    assert_eq!(props(&s, "m"), json!({ "zz-unknown": "1" }));

    // 第 3 层子主题在风格里是斜体（level3 优先于 subTopic）。
    assert_eq!(
        ok(&mut s, "text.italic", json!({ "topic": "sub" }))["enabled"],
        false
    );
    assert_eq!(props(&s, "sub"), json!({ "fo:font-style": "normal" }));
    ok(
        &mut s,
        "text.italic",
        json!({ "topic": "sub", "enabled": true }),
    );
    assert_eq!(field(&s, "sub", "style"), None);

    // 风格里已经是粗体的主分支，打开粗体不写任何东西；不是粗体的子主题写 bold。
    ok(
        &mut s,
        "text.bold",
        json!({ "topic": "n", "enabled": true }),
    );
    assert_eq!(field(&s, "n", "style"), None);
    ok(
        &mut s,
        "text.bold",
        json!({ "topic": "sub", "enabled": true }),
    );
    assert_eq!(props(&s, "sub"), json!({ "fo:font-weight": "bold" }));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(field(&s, "sub", "style"), None);
}

#[test]
fn underline_and_strikethrough_share_one_key() {
    let mut s = styled();
    ok(&mut s, "text.strikethrough", json!({ "topic": "sub" }));
    assert_eq!(
        props(&s, "sub"),
        json!({ "fo:text-decoration": "line-through underline" })
    );
    assert_eq!(
        ok(&mut s, "text.underline", json!({ "topic": "sub" }))["enabled"],
        false
    );
    assert_eq!(
        props(&s, "sub"),
        json!({ "fo:text-decoration": "line-through" })
    );
    ok(
        &mut s,
        "text.strikethrough",
        json!({ "topic": "sub", "enabled": false }),
    );
    assert_eq!(props(&s, "sub"), json!({ "fo:text-decoration": "none" }));
    ok(&mut s, "text.underline", json!({ "topic": "sub" }));
    assert_eq!(field(&s, "sub", "style"), None, "回到风格给的下划线");
}

#[test]
fn font_weight_can_set_italic_at_the_same_time() {
    let mut s = styled();
    ok(
        &mut s,
        "text.fontWeight",
        json!({ "topic": "n", "value": "300", "italic": true }),
    );
    assert_eq!(
        props(&s, "n"),
        json!({ "fo:font-weight": "300", "fo:font-style": "italic" })
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(field(&s, "n", "style"), None);
}

#[test]
fn callouts_have_their_own_shape_command() {
    let mut s = styled();
    ok(
        &mut s,
        "style.callout.shape",
        json!({ "topic": "co", "value": "rect" }),
    );
    assert_eq!(
        props(&s, "co"),
        json!({ "callout-shape-class": "org.xmind.calloutTopicShape.balloon.rectangle" })
    );
    for (command, topic, value) in [
        ("style.shape", "co", "rect"),
        ("style.callout.shape", "n", "rect"),
        ("style.callout.shape", "co", "diamond"),
    ] {
        assert_eq!(
            run(&mut s, command, json!({ "topic": topic, "value": value }))
                .unwrap_err()
                .code(),
            "bad-args",
            "{command} {topic} {value}"
        );
    }
}

#[test]
fn quick_style_swaps_the_preset_class_and_keeps_others() {
    let mut s = styled();
    ok(
        &mut s,
        "style.preset",
        json!({ "topic": "r", "value": "important" }),
    );
    assert_eq!(field(&s, "r", "class"), Some(json!("topic importantTopic")));
    ok(
        &mut s,
        "style.preset",
        json!({ "topic": "r", "value": "expired" }),
    );
    assert_eq!(field(&s, "r", "class"), Some(json!("topic expiredTopic")));
    ok(
        &mut s,
        "style.preset",
        json!({ "topic": "n", "value": "default" }),
    );
    assert_eq!(field(&s, "n", "class"), None);
    ok(
        &mut s,
        "style.preset",
        json!({ "topic": "sub", "value": "minor" }),
    );
    assert_eq!(field(&s, "sub", "class"), Some(json!("minorTopic")));
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(field(&s, "n", "class"), Some(json!("minorTopic")));
    assert_eq!(
        run(
            &mut s,
            "style.preset",
            json!({ "topic": "n", "value": "loud" })
        )
        .unwrap_err()
        .code(),
        "bad-args"
    );
}

#[test]
fn reset_style_drops_the_topic_own_style_only() {
    let mut s = styled();
    ok(
        &mut s,
        "text.fontSize",
        json!({ "topic": "n", "value": "30" }),
    );
    ok(&mut s, "edit.resetStyle", json!({ "topic": "n" }));
    assert_eq!(field(&s, "n", "style"), None);
    assert_eq!(field(&s, "n", "class"), Some(json!("minorTopic")));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(props(&s, "n"), json!({ "fo:font-size": "30" }));
}

#[test]
fn text_color_writes_fo_color_and_refuses_none() {
    let mut s = styled();
    ok(
        &mut s,
        "text.color",
        json!({ "topic": "m", "value": "#C0392B" }),
    );
    assert_eq!(
        props(&s, "m"),
        json!({ "zz-unknown": "1", "fo:color": "#C0392B" }),
        "只加一个键，不认识的键原样保留"
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(props(&s, "m"), json!({ "zz-unknown": "1" }));

    // 文字没有「无颜色」；颜色名也不认。失败时文档不变。
    for value in ["none", "red", "#12345"] {
        assert_eq!(
            run(
                &mut s,
                "text.color",
                json!({ "topic": "n", "value": value })
            )
            .unwrap_err()
            .code(),
            "bad-args",
            "{value}"
        );
    }
    assert_eq!(field(&s, "n", "style"), None);

    ok(
        &mut s,
        "text.color",
        json!({ "topic": "n", "value": "#00000080" }),
    );
    ok(&mut s, "text.color", json!({ "topic": "n" }));
    assert_eq!(field(&s, "n", "style"), None, "清除后不留空样式");
}

#[test]
fn copy_style_no_side_effect_and_empty() {
    let mut s = styled();

    let before = props(&s, "m");
    for topic in ["m", "n"] {
        assert_eq!(
            ok(&mut s, "edit.copyStyle", json!({"topic":topic})),
            json!({"properties":{}})
        );
        assert!(s.has_copied_style());
    }
    assert_eq!(props(&s, "m"), before);
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn copy_style_filters_unknown_inherited_id() {
    let mut s = styled();
    ok(
        &mut s,
        "style.fillColor",
        json!({"topic":"m","value":"#123456"}),
    );
    let before = props(&s, "m");
    assert_eq!(
        ok(&mut s, "edit.copyStyle", json!({"topic":"m"})),
        json!({"properties":{"svg:fill":"#123456"}})
    );
    assert_eq!(props(&s, "m"), before);
    assert!(run(&mut s, "edit.copyStyle", json!({"topic":"zzz"})).is_err());
    assert!(s.has_copied_style());
    ok(&mut s, "edit.undo", json!({}));
    assert!(!s.is_dirty());
}

#[test]
fn copy_style_rejects_malformed_values() {
    for style in [
        json!(42),
        json!({"properties":"bad"}),
        json!({"properties":{"svg:fill":123,"fo:font-size":"12px"}}),
    ] {
        let mut s = from_content(
            &json!([{"id":"s","class":"sheet","rootTopic":{"id":"r","title":"根","style":style}}])
                .to_string(),
        );
        assert!(run(&mut s, "edit.copyStyle", json!({"topic":"r"})).is_err());
        assert!(!s.has_copied_style());
    }
}

#[test]
fn copy_style_includes_callout_shape() {
    let mut s = styled();
    ok(
        &mut s,
        "style.callout.shape",
        json!({"topic":"co","value":"rect"}),
    );
    let copied = ok(&mut s, "edit.copyStyle", json!({"topic":"co"}));
    assert_eq!(
        copied["properties"],
        json!({"callout-shape-class":"org.xmind.calloutTopicShape.balloon.rectangle"})
    );
}

#[test]
fn paste_style_snapshot_across_tabs() {
    let mut s = styled();
    ok(
        &mut s,
        "style.fillColor",
        json!({"topic":"m","value":"#123456"}),
    );
    ok(&mut s, "edit.copyStyle", json!({"topic":"m"}));
    ok(
        &mut s,
        "style.fillColor",
        json!({"topic":"m","value":"#654321"}),
    );
    ok(&mut s, "file.newTab", json!({}));
    let target = root(&mut s, 0);
    ok(&mut s, "edit.pasteStyle", json!({"topic":target}));
    assert_eq!(props(&s, &target), json!({"svg:fill":"#123456"}));
    ok(&mut s, "edit.undo", json!({}));
    assert!(!s.is_dirty());
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(props(&s, &target), json!({"svg:fill":"#123456"}));
}

#[test]
fn paste_style_empty_clears_known_only() {
    let mut s = styled();
    ok(&mut s, "edit.copyStyle", json!({"topic":"n"}));
    ok(
        &mut s,
        "style.fillColor",
        json!({"topic":"m","value":"#123456"}),
    );
    ok(&mut s, "edit.pasteStyle", json!({"topic":"m"}));
    let st = field(&s, "m", "style").unwrap();
    assert_eq!(st, json!({"id":"st","properties":{"zz-unknown":"1"}}));
    ok(&mut s, "edit.undo", json!({}));
    let st2 = field(&s, "m", "style").unwrap();
    assert_eq!(st2["properties"]["svg:fill"].as_str().unwrap(), "#123456");
}

#[test]
fn paste_style_is_atomic_for_incompatible_shapes_and_bad_selections() {
    let mut s = styled();
    assert!(run(&mut s, "edit.pasteStyle", json!({"topic":"n"})).is_err());
    ok(
        &mut s,
        "style.shape",
        json!({"topic":"m","value":"ellipse"}),
    );
    ok(&mut s, "edit.copyStyle", json!({"topic":"m"}));
    for targets in [
        json!(["n", "co"]),
        json!(["n", "n"]),
        json!(["n", "unknown"]),
        json!([]),
    ] {
        assert!(run(&mut s, "edit.pasteStyle", json!({"topic":targets})).is_err());
        assert_eq!(field(&s, "n", "style"), None);
    }
    ok(&mut s, "edit.undo", json!({}));
    assert!(!s.is_dirty());
}

#[test]
fn paste_style_protects_read_only_file_with_populated_clipboard() {
    let mut s = styled();
    ok(&mut s, "edit.copyStyle", json!({"topic":"m"}));
    ok(
        &mut s,
        "file.open",
        json!({"path":fixture("legacy-xml-only.xmind")}),
    );
    assert!(s.has_copied_style());
    assert_eq!(
        run(&mut s, "edit.pasteStyle", json!({"topic":"m"}))
            .unwrap_err()
            .code(),
        "read-only"
    );
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
}

#[test]
fn paste_style_across_sheets_preserves_target_metadata_and_roundtrips() {
    let mut s = from_content(
        r##"[
        {"id":"one","class":"sheet","rootTopic":{"id":"a","title":"源","style":{"id":"src","properties":{"fo:color":"#112233","source-only":"x"}}}},
        {"id":"two","class":"sheet","rootTopic":{"id":"b","title":"目的","class":"minorTopic","style":{"id":"dst","ext":[1,2],"properties":{"fo:font-style":"italic","future":{"x":true}}},"children":{"attached":[{"id":"c","title":"子"}]}}}
    ]"##,
    );
    let before = field(&s, "b", "style");
    ok(&mut s, "edit.copyStyle", json!({"topic":"a"}));
    assert!(run(&mut s, "edit.pasteStyle", json!({"topic":["a","b"]})).is_err());
    assert!(run(&mut s, "edit.copyStyle", json!({"topic":"invalid"})).is_err());
    let args = json!({"topic":["b","c"]});
    assert_eq!(ok(&mut s, "edit.pasteStyle", args.clone())["changed"], 2);
    let expected =
        json!({"id":"dst","ext":[1,2],"properties":{"fo:color":"#112233","future":{"x":true}}});
    assert_eq!(field(&s, "b", "style"), Some(expected.clone()));
    assert_eq!(field(&s, "b", "class"), Some(json!("minorTopic")));
    assert_eq!(props(&s, "c"), json!({"fo:color":"#112233"}));
    let child = field(&s, "c", "style").unwrap();
    assert!(child["id"].is_string());
    assert_ne!(child["id"], "src");
    assert_eq!(ok(&mut s, "edit.pasteStyle", args)["changed"], 0);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(field(&s, "b", "style"), before);
    assert_eq!(field(&s, "c", "style"), None);
    assert!(!s.is_dirty());
    ok(&mut s, "edit.redo", json!({}));
    let dir = TempDir::new("paste-style");
    let path = dir.path("style.xmind");
    ok(&mut s, "file.saveAs", json!({"path":path}));
    let reopened = Session::open(std::path::Path::new(&path)).unwrap();
    assert_eq!(field(&reopened, "b", "style"), Some(expected));
    assert_eq!(field(&reopened, "c", "style"), Some(child));
}

fn batch_doc(bad: bool) -> Session {
    let content = r##"[
    {"id":"one","class":"sheet","rootTopic":{"id":"r","title":"根","children":{"attached":[
        {"id":"A","title":"甲","children":{"attached":[
            {"id":"a","title":"源","style":{"id":"sa","properties":{"fo:color":"#112233","private":"x"}}},
            {"id":"b","title":"乙"}]}},
        {"id":"B","title":"丙","children":{"attached":[
            {"id":"c","title":"丁","style":{"id":"sc","properties":{"future":true}},
            "children":{"attached":[{"id":"d","title":"深"}]}}]}}
    ],"callout":[{"id":"co","title":"标注"}]}}},
    {"id":"two","class":"sheet","rootTopic":{"id":"s","title":"另页","children":{"attached":[
        {"id":"E","title":"戊","children":{"attached":[{"id":"e","title":"己"}]}}]}}}
    ]"##;
    if bad {
        from_content(&content.replace(r#""future":true"#, r#""future":true,"fo:color":123"#))
    } else {
        from_content(content)
    }
}

#[test]
fn update_same_level() {
    let mut s = batch_doc(false);

    ok(&mut s, "edit.copyStyle", json!({"topic": "r"}));

    let v = ok(&mut s, "style.updateSameLevel", json!({"topic": "a"}));
    assert_eq!(v["changed"], 2);

    let bp = field(&s, "b", "style").unwrap()["properties"].clone();
    assert_eq!(bp, json!({"fo:color":"#112233"}));

    let cp = field(&s, "c", "style").unwrap()["properties"].clone();
    assert_eq!(cp["fo:color"], "#112233");
    assert_eq!(cp["future"], true);

    assert!(field(&s, "d", "style").is_none());
    assert!(field(&s, "e", "style").is_none());

    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, "b", "style").is_none());
    let cp2 = field(&s, "c", "style").unwrap()["properties"].clone();
    assert_eq!(cp2["future"], true);
    assert!(cp2.get("fo:color").is_none());

    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(
        field(&s, "b", "style").unwrap()["properties"]["fo:color"],
        "#112233"
    );

    ok(&mut s, "edit.pasteStyle", json!({"topic": "b"}));
    let bp2 = field(&s, "b", "style");
    assert!(bp2.is_none());
}

#[test]
fn update_same_level_bad() {
    let mut s = batch_doc(true);

    assert!(run(&mut s, "style.updateSameLevel", json!({"topic":"a"})).is_err());
    assert!(!s.can_undo());
    assert!(field(&s, "b", "style").is_none());
    assert!(!s.is_dirty());
}

#[test]
fn update_same_type() {
    let mut s = batch_doc(false);
    ok(&mut s, "edit.copyStyle", json!({"topic":"r"}));
    let r = ok(&mut s, "style.updateSameType", json!({"topic":"a"}));
    assert_eq!(r["changed"], 3);
    assert_eq!(props(&s, "b"), json!({"fo:color":"#112233"}));
    assert_eq!(props(&s, "d"), json!({"fo:color":"#112233"}));
    assert_eq!(
        field(&s, "c", "style"),
        Some(json!({"id":"sc","properties":{"fo:color":"#112233","future":true}}))
    );
    assert!(field(&s, "A", "style").is_none());
    assert!(field(&s, "e", "style").is_none());
    assert!(field(&s, "co", "style").is_none());
    ok(&mut s, "edit.undo", json!({}));
    assert!(!s.is_dirty());
    ok(&mut s, "edit.redo", json!({}));
    ok(&mut s, "edit.pasteStyle", json!({"topic":"b"}));
    assert!(field(&s, "b", "style").is_none());
}

#[test]
fn update_same_type_rollback() {
    let mut s = batch_doc(true);
    let r = run(&mut s, "style.updateSameType", json!({"topic":"a"}));
    assert!(r.is_err());
    assert!(field(&s, "b", "style").is_none());
    assert!(!s.can_undo());
}

#[test]
fn update_same_type_separates_main_topics_and_callouts() {
    let mut s = batch_doc(false);
    ok(
        &mut s,
        "style.fillColor",
        json!({"topic":"A","value":"#123456"}),
    );
    assert_eq!(
        ok(&mut s, "style.updateSameType", json!({"topic":"A"}))["changed"],
        1
    );
    assert_eq!(props(&s, "B"), json!({"svg:fill":"#123456"}));
    assert!(field(&s, "co", "style").is_none());
    assert_eq!(
        ok(&mut s, "style.updateSameType", json!({"topic":"co"}))["changed"],
        0
    );
    assert_eq!(props(&s, "A"), json!({"svg:fill":"#123456"}));
}

#[test]
fn update_subtopics_session() {
    let mut s = batch_doc(false);
    ok(&mut s, "edit.copyStyle", json!({"topic":"b"}));
    ok(
        &mut s,
        "style.fillColor",
        json!({"topic":"B","value":"#123456"}),
    );
    let r = ok(&mut s, "style.updateSubtopics", json!({"topic":"B"}));
    assert_eq!(r["changed"], 2);
    let c = field(&s, "c", "style").unwrap();
    assert_eq!(c["properties"]["svg:fill"], "#123456");
    assert_eq!(c["properties"]["future"], true);
    let d = field(&s, "d", "style").unwrap();
    assert_eq!(d["properties"]["svg:fill"], "#123456");
    assert_eq!(props(&s, "a")["fo:color"], "#112233");
    assert!(field(&s, "e", "style").is_none());
    ok(&mut s, "edit.undo", json!({}));
    assert!(
        field(&s, "c", "style").unwrap()["properties"]
            .get("svg:fill")
            .is_none()
    );
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(
        field(&s, "c", "style").unwrap()["properties"]["svg:fill"],
        "#123456"
    );
    ok(&mut s, "edit.pasteStyle", json!({"topic":"d"}));
    assert!(field(&s, "d", "style").is_none());
}

#[test]
fn update_subtopics_rollback() {
    let mut s2 = batch_doc(true);
    ok(&mut s2, "edit.copyStyle", json!({"topic":"r"}));
    let res = run(&mut s2, "style.updateSubtopics", json!({"topic":"r"}));
    assert!(res.is_err());
    assert!(!s2.can_undo());
    assert!(!s2.is_dirty());
    assert_eq!(
        field(&s2, "a", "style").unwrap()["properties"]["fo:color"],
        "#112233"
    );
}

#[test]
fn update_subtopics_skips_auxiliary_branches_and_leaves() {
    let mut s = batch_doc(false);
    ok(
        &mut s,
        "style.fillColor",
        json!({"topic":"r","value":"#123456"}),
    );
    assert_eq!(
        ok(&mut s, "style.updateSubtopics", json!({"topic":"r"}))["changed"],
        6
    );
    assert!(field(&s, "co", "style").is_none());
    assert_eq!(props(&s, "a"), json!({"private":"x","svg:fill":"#123456"}));
    assert_eq!(
        ok(&mut s, "style.updateSubtopics", json!({"topic":"a"}))["changed"],
        0
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(props(&s, "a")["fo:color"], "#112233");
}

#[test]
fn batch_style_updates_reject_read_only_files_and_multiple_sources() {
    let mut editable = batch_doc(false);
    let mut locked = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    for command in [
        "style.updateSameLevel",
        "style.updateSameType",
        "style.updateSubtopics",
    ] {
        assert!(run(&mut editable, command, json!({"topic":["a","b"]})).is_err());
        assert_eq!(
            run(&mut locked, command, json!({"topic":"a"}))
                .unwrap_err()
                .code(),
            "read-only"
        );
    }
    assert!(!editable.can_undo() && !locked.can_undo());
}

#[test]
fn test_font_size_up_session() {
    let mut s = styled();
    let v = ok(
        &mut s,
        "text.fontSize",
        json!({"topic": "sub", "value": "12.5pt"}),
    );
    assert_eq!(v, json!({"value":"12.5pt"}));
    let v = ok(&mut s, "text.fontSizeUp", json!({"topic": ["m", "sub"]}));
    assert_eq!(v, json!({"count":2}));
    let p = props(&s, "m");
    assert_eq!(p["fo:font-size"], json!("19pt"));
    assert_eq!(p["zz-unknown"], json!("1"));
    let p = props(&s, "sub");
    assert_eq!(p["fo:font-size"], json!("13.5pt"));
    ok(&mut s, "edit.undo", json!({}));
    let p = props(&s, "m");
    assert_eq!(p, json!({"zz-unknown":"1"}));
    assert_eq!(props(&s, "sub")["fo:font-size"], "12.5pt");
    assert_eq!(p["zz-unknown"], json!("1"));
    ok(&mut s, "edit.redo", json!({}));
    let p = props(&s, "m");
    assert_eq!(p["fo:font-size"], json!("19pt"));
}

#[test]
fn font_size_down_two_topics() {
    let mut s = styled();
    ok(
        &mut s,
        "text.fontSize",
        json!({"topic":"sub","value":"12.5"}),
    );
    assert_eq!(
        ok(&mut s, "text.fontSizeDown", json!({"topic":["m","sub"]})),
        json!({"count":2})
    );
    assert_eq!(props(&s, "m")["fo:font-size"], json!("17pt"));
    assert_eq!(props(&s, "sub")["fo:font-size"], json!("11.5pt"));
    assert_eq!(props(&s, "m")["zz-unknown"], json!("1"));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(props(&s, "m")["zz-unknown"], json!("1"));
    assert!(props(&s, "m").get("fo:font-size").is_none());
    assert_eq!(props(&s, "sub")["fo:font-size"], json!("12.5"));
}

#[test]
fn font_size_down_fails_when_smallest() {
    let mut s = styled();
    ok(
        &mut s,
        "text.fontSize",
        json!({"topic":"sub","value":"1pt"}),
    );
    let before = s.doc().clone();
    assert!(run(&mut s, "text.fontSizeDown", json!({"topic":["m","sub"]})).is_err());
    assert!(s.doc().content_eq(&before));
}
