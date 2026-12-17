use crate::*;

fn sheet_props(s: &Session, sheet: usize) -> Value {
    sheet_field(s, sheet, "style")
        .map(|style| style["properties"].clone())
        .unwrap_or(Value::Null)
}

fn themed_sheet() -> Session {
    from_content(
        r##"[{"id":"s1","class":"sheet","title":"一","rootTopic":{"id":"r1","class":"topic"},
             "theme":{"map":{"properties":{"line-tapered":"tapered","svg:fill":"#ffffff"}}},
             "style":{"id":"ss","properties":{"zz":"keep"}}},
            {"id":"s2","class":"sheet","title":"二","rootTopic":{"id":"r2","class":"topic"},
             "topicNotesDisplay":"icon"}]"##,
    )
}

#[test]
fn sheet_style_keys_are_set_and_cleared_keeping_the_rest() {
    let mut s = themed_sheet();
    ok(&mut s, "map.background", json!({ "value": "#202020" }));
    ok(&mut s, "text.cjkFont", json!({ "value": "思源黑体" }));
    assert_eq!(
        sheet_props(&s, 0),
        json!({ "zz": "keep", "svg:fill": "#202020", "cjk-font-family": "思源黑体" })
    );
    ok(&mut s, "map.background", json!({}));
    assert_eq!(
        sheet_props(&s, 0),
        json!({ "zz": "keep", "cjk-font-family": "思源黑体" })
    );
    ok(
        &mut s,
        "map.background",
        json!({ "sheet": 1, "value": "#00000080" }),
    );
    assert_eq!(sheet_props(&s, 1), json!({ "svg:fill": "#00000080" }));

    for _ in 0..4 {
        ok(&mut s, "edit.undo", json!({}));
    }
    assert_eq!(sheet_props(&s, 0), json!({ "zz": "keep" }));
    assert_eq!(sheet_field(&s, 1, "style"), None);
    for (command, value) in [("map.background", "white"), ("text.cjkFont", " ")] {
        assert_eq!(
            run(&mut s, command, json!({ "value": value }))
                .unwrap_err()
                .code(),
            "bad-args"
        );
    }
}

#[test]
fn tapered_line_toggles_against_the_theme() {
    let mut s = themed_sheet();
    assert_eq!(ok(&mut s, "map.taperedLine", json!({}))["enabled"], false);
    assert_eq!(sheet_props(&s, 0)["line-tapered"], "none");
    assert_eq!(ok(&mut s, "map.taperedLine", json!({}))["enabled"], true);
    assert_eq!(
        sheet_props(&s, 0),
        json!({ "zz": "keep" }),
        "风格本来就渐细"
    );
    ok(
        &mut s,
        "map.taperedLine",
        json!({ "sheet": 1, "enabled": true }),
    );
    assert_eq!(sheet_props(&s, 1), json!({ "line-tapered": "tapered" }));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(sheet_field(&s, 1, "style"), None);
}

#[test]
fn sheet_switches_write_their_value_and_remove_it_when_off() {
    let cases = [
        ("map.flexibleFloating", "floatingTopicFlexible", json!(true)),
        ("map.topicOverlap", "topicOverlapping", json!("overlap")),
        (
            "map.autoColorFloating",
            "floatingTopicAutoColor",
            json!("follow-color-theme"),
        ),
        (
            "map.relLineFollowTopic",
            "relationshipAutoColor",
            json!("follow-target-topic"),
        ),
        ("note.displayAll", "topicNotesDisplay", json!("block")),
    ];
    for (command, key, on) in cases {
        let mut s = themed_sheet();
        assert_eq!(ok(&mut s, command, json!({}))["enabled"], true, "{command}");
        assert_eq!(sheet_field(&s, 0, key), Some(on.clone()), "{command}");
        assert_eq!(ok(&mut s, command, json!({}))["enabled"], false);
        assert_eq!(sheet_field(&s, 0, key), None);
        ok(&mut s, "edit.undo", json!({}));
        assert_eq!(sheet_field(&s, 0, key), Some(on), "{command}");
        assert_eq!(sheet_props(&s, 0), json!({ "zz": "keep" }), "其他字段不动");
    }
    // 显式写着缺省值 icon 的画布，打开后是 block，关闭后去掉字段。
    let mut s = themed_sheet();
    ok(
        &mut s,
        "note.displayAll",
        json!({ "sheet": 1, "enabled": false }),
    );
    assert_eq!(
        sheet_field(&s, 1, "topicNotesDisplay"),
        Some(json!("icon")),
        "已经是关闭状态"
    );
}

#[test]
fn sheets_can_be_reordered_and_the_move_undone() {
    let mut s = launch_plan();
    ok(&mut s, "sheet.add", json!({ "title": "第三" }));
    ok(&mut s, "sheet.move", json!({ "sheet": 0, "index": 2 }));
    let titles = |s: &mut Session| -> Vec<String> {
        ok(s, "doc.stats", json!({}))["sheets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["title"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(titles(&mut s), ["值班", "第三", "筹备"]);
    assert_eq!(tree(&mut s, 2), PLAN_SHEET_1);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(titles(&mut s), ["筹备", "值班", "第三"]);
    assert_eq!(
        run(&mut s, "sheet.move", json!({ "sheet": 0, "index": 3 }))
            .unwrap_err()
            .code(),
        "bad-args"
    );
}

#[test]
fn a_sheet_with_referenced_topics_is_not_moved() {
    let mut s = Session::open(&fixture("unknown-fields.xmind")).unwrap();
    assert_eq!(
        run(&mut s, "sheet.move", json!({ "sheet": 0, "index": 1 }))
            .unwrap_err()
            .code(),
        "refused"
    );
    assert!(!s.is_dirty());
}

#[test]
fn counts_include_hidden_and_aux_titles_but_not_notes_or_other_sheets() {
    let mut s = from_content(
        r#"[{"id":"one","rootTopic":{"id":"r","title":"计划 Q3\n🙂","branch":"folded",
        "notes":{"plain":{"content":"不统计笔记"}},
        "children":{"attached":[{"id":"a","title":"A-2"}],"callout":[{"id":"co","title":"标注"}]}}},
        {"id":"two","rootTopic":{"id":"z"}}]"#,
    );
    let result = ok(&mut s, "map.topicCount", json!({"sheet":"one"}));
    assert_eq!(result["topics"], 3);
    assert_eq!(result["words"], 7);
    assert_eq!(result["characters"], 12);
    let empty = ok(&mut s, "map.topicCount", json!({"sheet":1,"enabled":false}));
    assert_eq!(empty["topics"], 1);
    assert_eq!(empty["words"], 0);
    assert_eq!(empty["characters"], 0);
    assert!(run(&mut s, "map.topicCount", json!({"sheet":8})).is_err());
    assert!(!s.can_undo() && !s.is_dirty());
}
