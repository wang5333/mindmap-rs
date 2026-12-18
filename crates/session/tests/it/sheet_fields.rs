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

#[test]
fn sheet_duplicate_copies_tree_styles_and_resources_with_new_ids_in_one_step() {
    let mut s = from_content(
        r#"[{"id":"s","title":"计划","revisionId":"rev","style":{"id":"style","properties":{"a":1}},"theme":{"map":{"id":"map-style","properties":{"b":2}}},"custom":{"keep":42},
 "rootTopic":{"id":"root","title":"中心","branch":"folded","children":{"attached":[{"id":"a","href":"xap:resources/item.bin","title":"附件"}],"callout":[{"id":"c","title":"注"}]}}},{"id":"other","rootTopic":{"id":"end"}}]"#,
    );
    let before = s.doc().clone();
    let result = ok(&mut s, "sheet.duplicate", json!({"sheet":"s"}));
    assert_eq!(result["sheetIndex"], 1);
    assert_eq!(s.doc().sheets()[2].id, "other");
    let copy = &s.doc().sheets()[1];
    assert_eq!(copy.title.as_deref(), Some("计划 副本"));
    assert_ne!(copy.id, "s");
    assert_eq!(result["id"], copy.id);
    assert_eq!(copy.extra["custom"], json!({"keep":42}));
    assert_ne!(copy.extra["revisionId"], "rev");
    assert_ne!(copy.extra["style"]["id"], "style");
    assert_eq!(copy.extra["style"]["properties"], json!({"a":1}));
    assert_ne!(copy.extra["theme"]["map"]["id"], "map-style");
    let topics: Vec<_> = s
        .doc()
        .walk(copy.root)
        .map(|k| s.doc().topic(k).unwrap())
        .collect();
    assert_eq!(topics.len(), 3);
    assert!(topics[0].folded);
    assert_eq!(result["rootTopic"], topics[0].id);
    assert!(
        topics
            .iter()
            .all(|t| !["root", "a", "c"].contains(&t.id.as_str()))
    );
    assert!(
        topics
            .iter()
            .any(|t| t.title_str() == "附件" && t.extra["href"] == "xap:resources/item.bin")
    );
    assert!(topics.iter().any(|t| t.title_str() == "注"
        && matches!(t.slot(),mm_model::Slot::Aux(name) if name=="callout")));
    let after = s.doc().clone();
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    assert!(!s.can_undo() && !s.is_dirty());
    ok(&mut s, "edit.redo", json!({}));
    assert!(s.doc().content_eq(&after));
    let dir = TempDir::new("duplicate-sheet");
    let path = dir.path("副本.xmind");
    ok(&mut s, "file.saveAs", json!({"path":path}));
    let saved = Session::open(PathBuf::from(path).as_path()).unwrap();
    assert!(saved.doc().content_eq(&after));
}

// P1 #352 审计要求受保护引用与复杂范围一步重映射：原「拒绝」预期升级为「复制并重映射」；
// 仍原子拒绝的是指向其他画布的选区外引用。
#[test]
fn sheet_duplicate_remaps_protected_references_and_complex_ranges() {
    // 1. 关系线引用受保护主题：复制成功且端点重映射、副本内重新 pinned
    let mut s = from_content(
        r#"[{"id":"s","relationships":[{"id":"edge","end1Id":"r","end2Id":"c"}],"rootTopic":{"id":"r","children":{"attached":[{"id":"c"}]}}}]"#,
    );
    ok(&mut s, "sheet.duplicate", json!({}));
    let copy = &s.doc().sheets()[1];
    let rels = copy.extra["relationships"].as_array().unwrap();
    let new_root = s.doc().topic(copy.root).unwrap().id.clone();
    let new_child_key = s.doc().topic(copy.root).unwrap().children()[0];
    let new_child = s.doc().topic(new_child_key).unwrap();
    assert_ne!(rels[0]["id"], json!("edge"));
    assert_eq!(rels[0]["end1Id"], json!(new_root));
    assert_eq!(rels[0]["end2Id"], json!(new_child.id));
    assert!(new_child.pinned, "副本中被关系线引用的主题必须重新 pinned");

    // 2. 外框复杂范围：复制成功且范围按下标原样保留、id 换新
    let mut s = from_content(
        r#"[{"id":"s","rootTopic":{"id":"r","children":{"attached":[{"id":"c","boundaries":[{"id":"bd","range":"(0,1)"}],"children":{"attached":[{"id":"c1"},{"id":"c2"}]}}]}}}]"#,
    );
    ok(&mut s, "sheet.duplicate", json!({}));
    let copy = &s.doc().sheets()[1];
    let child_key = s.doc().topic(copy.root).unwrap().children()[0];
    let boundaries = s.doc().topic(child_key).unwrap().extra["boundaries"]
        .as_array()
        .unwrap();
    assert_eq!(boundaries[0]["range"], json!("(0,1)"));
    assert_ne!(boundaries[0]["id"], json!("bd"));

    // 3. 画布内 xmind:# 链接：复制成功且重映射到副本内的新主题
    let mut s = from_content(
        r#"[{"id":"s","rootTopic":{"id":"r","href":"xmind:#c","children":{"attached":[{"id":"c"}]}}}]"#,
    );
    ok(&mut s, "sheet.duplicate", json!({}));
    let copy = &s.doc().sheets()[1];
    let root_href = s.doc().topic(copy.root).unwrap().extra["href"]
        .as_str()
        .unwrap()
        .to_string();
    let child_key = s.doc().topic(copy.root).unwrap().children()[0];
    let child_id = s.doc().topic(child_key).unwrap().id.clone();
    assert_eq!(root_href, format!("xmind:#{child_id}"));

    // 4. 指向同文档其他画布的引用：与 sheet.paste 同文档语义一致，逐字保留
    let mut s = from_content(
        r#"[{"id":"s","rootTopic":{"id":"r","href":"xmind:#other"}},{"id":"s2","rootTopic":{"id":"other"}}]"#,
    );
    ok(&mut s, "sheet.duplicate", json!({}));
    let copy = &s.doc().sheets()[1];
    let root_href = s.doc().topic(copy.root).unwrap().extra["href"]
        .as_str()
        .unwrap();
    assert_eq!(root_href, "xmind:#other");
}

#[test]
fn copy_default_sheet() {
    let mut s = from_content(
        r#"[{"id":"sheet-1","title":"默认画布","rootTopic":{"id":"root-1","title":"根主题","children":{"attached":[{"id":"child-1","title":"子主题 A"},{"id":"child-2","title":"子主题 B"}]}}}]"#,
    );
    let before = s.doc().clone();

    let val = ok(&mut s, "sheet.copy", json!({}));
    assert_eq!(val["id"], json!("sheet-1"));
    assert_eq!(val["title"], json!("默认画布"));
    assert_eq!(val["count"], json!(3));

    assert!(s.has_copied_sheet());
    assert!(!s.has_copied_topics());
    assert!(!s.is_dirty());
    assert!(!s.can_undo());
    assert!(s.doc().content_eq(&before));
}

#[test]
fn copy_non_first_sheet_by_id_with_internal_link() {
    let mut s = from_content(
        r#"[{"id":"sheet-1","title":"第一张","rootTopic":{"id":"root-1","title":"根一"}},{"id":"sheet-2","title":"第二张","rootTopic":{"id":"root-2","title":"根二","children":{"attached":[{"id":"child-2a","title":"子主题","href":"xmind:#root-2"}]}}}]"#,
    );
    let before = s.doc().clone();

    let val = ok(&mut s, "sheet.copy", json!({ "sheet": "sheet-2" }));
    assert_eq!(val["id"], json!("sheet-2"));
    assert_eq!(val["count"], json!(2));

    assert!(s.has_copied_sheet());
    assert!(!s.has_copied_topics());
    assert!(s.doc().content_eq(&before));
}

#[test]
fn copy_sheet_not_found() {
    let mut s = from_content(
        r#"[{"id":"sheet-1","title":"画布一","rootTopic":{"id":"root-1","title":"根"}}]"#,
    );

    let result = run(&mut s, "sheet.copy", json!({ "sheet": "nonexistent" }));
    assert!(result.is_err());
    assert!(!s.has_copied_sheet());
}

// P1 #350 审计要求画布拷贝支持关系线、层序与复杂范围：以下两项原「拒绝」预期
// 升级为「成功拷贝并在粘贴时重映射」，依据 docs/audit-543/remaining.tsv 的待补动作。
#[test]
fn copy_sheet_with_relationships_remaps_endpoints_on_paste() {
    let mut s = from_content(
        r#"[{"id":"sheet-1","title":"画布","rootTopic":{"id":"root-1","title":"根","children":{"attached":[{"id":"x-1","title":"子"}]}},"relationships":[{"id":"rel-1","end1Id":"root-1","end2Id":"x-1","title":"关系"}]}]"#,
    );

    let result = ok(&mut s, "sheet.copy", json!({}));
    assert_eq!(result["count"], 2);
    assert!(s.has_copied_sheet());
    ok(&mut s, "sheet.paste", json!({}));
    let copy_sheet = &s.doc().sheets()[1];
    let rels = copy_sheet.extra["relationships"].as_array().unwrap();
    assert_eq!(rels.len(), 1);
    assert_ne!(rels[0]["id"], json!("rel-1"));
    let new_root = s.doc().topic(copy_sheet.root).unwrap().id.clone();
    let child_key = s.doc().topic(copy_sheet.root).unwrap().children()[0];
    let new_child = s.doc().topic(child_key).unwrap().id.clone();
    assert_eq!(rels[0]["end1Id"], json!(new_root));
    assert_eq!(rels[0]["end2Id"], json!(new_child));
}

#[test]
fn copy_sheet_with_boundaries_copies_ranges() {
    let mut s = from_content(
        r#"[{"id":"sheet-1","title":"画布","rootTopic":{"id":"root-1","title":"根","children":{"attached":[{"id":"child-1","title":"子","boundaries":[{"id":"b1","range":"(0,0)"}],"children":{"attached":[{"id":"grand-1","title":"孙"}]}}]}}}]"#,
    );

    let result = ok(&mut s, "sheet.copy", json!({}));
    assert!(result["count"].as_u64().unwrap() >= 3);
    assert!(s.has_copied_sheet());
    ok(&mut s, "sheet.paste", json!({}));
    let copy_sheet = &s.doc().sheets()[1];
    let child_key = s.doc().topic(copy_sheet.root).unwrap().children()[0];
    let child = s.doc().topic(child_key).unwrap();
    let boundaries = child.extra["boundaries"].as_array().unwrap();
    assert_eq!(boundaries[0]["range"], json!("(0,0)"));
    assert_ne!(boundaries[0]["id"], json!("b1"), "外框 id 必须换新避免重复");
}

#[test]
fn copy_sheet_with_missing_resource_rejected() {
    let mut s = from_content(
        r#"[{"id":"sheet-1","title":"画布","rootTopic":{"id":"root-1","title":"根","image":{"src":"xap:resources/missing.png"}}}]"#,
    );

    let result = run(&mut s, "sheet.copy", json!({}));
    assert!(result.is_err());
    assert!(!s.has_copied_sheet());
}

#[test]
fn paste_sheet_remaps_links_across_tabs_and_round_trips() {
    let mut s = from_content(
        r#"[{"id":"s","title":"方案","rootTopic":{"id":"r","children":{"attached":[{"id":"a","href":"xmind:#b"},{"id":"b"}]}}}]"#,
    );
    ok(&mut s, "sheet.copy", json!({}));
    ok(&mut s, "file.newTab", json!({}));
    let before = s.doc().clone();
    let v = ok(&mut s, "sheet.paste", json!({}));
    assert_eq!(v["sheetIndex"], 1);
    let root = s.doc().sheets()[1].root;
    let topic = s.doc().topic(root).unwrap();
    let children = topic.children();
    assert_eq!(children.len(), 2);
    let first = s.doc().topic(children[0]).unwrap();
    let second_id = s.doc().topic(children[1]).unwrap().id.clone();
    assert_ne!(first.id, "a");
    assert_ne!(second_id, "b");
    assert_eq!(
        first.extra.get("href").unwrap(),
        &format!("xmind:#{}", second_id)
    );
    let after = s.doc().clone();
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    ok(&mut s, "edit.redo", json!({}));
    assert!(s.doc().content_eq(&after));
    let dir = TempDir::new("paste-sheet");
    let path = dir.path("doc.xmind");
    ok(&mut s, "file.saveAs", json!({"path": path}));
    let s2 = Session::open(std::path::Path::new(&path)).unwrap();
    assert!(s2.doc().content_eq(&after));
}

#[test]
fn paste_sheet_uses_snapshot() {
    let mut s = from_content(r#"[{"id":"s","title":"旧","rootTopic":{"id":"r"}}]"#);
    assert!(run(&mut s, "sheet.paste", json!({})).is_err());
    ok(&mut s, "sheet.copy", json!({}));
    ok(&mut s, "sheet.rename", json!({"sheet": 0, "title": "新"}));
    assert!(run(&mut s, "sheet.copy", json!({"sheet":99})).is_err());
    assert!(run(&mut s, "sheet.paste", json!({"sheet": 99})).is_err());
    ok(&mut s, "sheet.paste", json!({}));
    ok(&mut s, "sheet.paste", json!({}));
    let sheets = s.doc().sheets();
    assert_eq!(sheets.len(), 3);
    assert_eq!(sheets[0].title.as_deref(), Some("新"));
    assert_eq!(sheets[1].title.as_deref(), Some("旧"));
    assert_eq!(sheets[2].title.as_deref(), Some("旧"));
    assert_ne!(sheets[1].id, sheets[2].id);
}

// P1 #351 审计要求跨文档资源真实迁移：原「跨包拒绝」预期升级为「迁移并改写引用」。
#[test]
fn paste_sheet_preserves_real_resources_in_the_same_package_only() {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/real/xmindparser-zen-attachment-callout.xmind");
    let mut s = Session::open(&source).unwrap();
    ok(&mut s, "sheet.copy", json!({}));
    ok(&mut s, "file.newTab", json!({}));
    // 跨文档粘贴成功：四个真实资源字节全部迁移进目标包
    let cross = ok(&mut s, "sheet.paste", json!({}));
    let cross_sheet = &s.doc().sheets()[1];
    let mut migrated = 0usize;
    for key in s.doc().walk(cross_sheet.root) {
        let t = s.doc().topic(key).unwrap();
        let href = t
            .extra
            .get("href")
            .or_else(|| t.extra.get("image")?.get("src"));
        if let Some(h) = href
            .and_then(Value::as_str)
            .and_then(|v| v.strip_prefix("xap:"))
            && s.package().entry_bytes(h).unwrap().is_some()
        {
            migrated += 1;
        }
    }
    assert_eq!(migrated, 4, "四个资源引用必须全部迁移进目标包");
    assert!(cross["sheetIndex"].as_u64().unwrap() == 1);
    ok(&mut s, "window.prevTab", json!({}));
    ok(&mut s, "sheet.paste", json!({}));
    let dir = TempDir::new("paste-real-sheet");
    let path = dir.path("资源.xmind");
    ok(&mut s, "file.saveAs", json!({"path":path}));
    let saved = Session::open(std::path::Path::new(&path)).unwrap();
    let original = Session::open(&source).unwrap();
    let resources = |session: &Session, index: usize| {
        let doc = session.doc();
        doc.walk(doc.sheets()[index].root)
            .filter_map(|key| {
                let t = doc.topic(key).unwrap();
                let href = t
                    .extra
                    .get("href")
                    .or_else(|| t.extra.get("image")?.get("src"))?;
                let name = href.as_str()?.strip_prefix("xap:")?;
                Some((
                    name.to_owned(),
                    session.package().entry_bytes(name).unwrap().unwrap(),
                ))
            })
            .collect::<Vec<_>>()
    };
    let expected = resources(&original, 0);
    assert_eq!(expected.len(), 4);
    assert_eq!(resources(&saved, 1), expected);
    assert!(saved.doc().content_eq(s.doc()));
}

#[test]
fn paste_sheet_keeps_external_links_only_in_their_document() {
    let mut s = from_content(
        r#"[{"id":"s","rootTopic":{"id":"r","href":"xmind:#other"}},{"id":"s2","rootTopic":{"id":"other"}}]"#,
    );
    ok(&mut s, "sheet.copy", json!({}));
    let v = ok(&mut s, "sheet.paste", json!({"sheet":"s2"}));
    assert_eq!(
        field(&s, v["rootTopic"].as_str().unwrap(), "href"),
        Some(json!("xmind:#other"))
    );
    ok(&mut s, "file.newTab", json!({}));
    assert!(run(&mut s, "sheet.paste", json!({})).is_err());
    assert!(!s.is_dirty() && !s.can_undo());
}

#[test]
fn file_properties_reports_counts_metadata_and_disk_info() {
    let mut s = from_content(
        r#"[{"id":"s1","title":"第一","rootTopic":{"id":"r1","title":"计划 Q1","children":{"attached":[{"id":"a","title":"子项"}]}}},
            {"id":"s2","title":"第二","rootTopic":{"id":"r2","title":"总结"}}]"#,
    );
    let unsaved = ok(&mut s, "file.properties", json!({}));
    assert_eq!(unsaved["path"], Value::Null);
    assert_eq!(unsaved["sheets"], 2);
    assert_eq!(unsaved["topics"], 3);
    assert_eq!(unsaved["words"], 7);
    assert_eq!(unsaved["characters"], 9);
    assert_eq!(unsaved["sizeBytes"], Value::Null);
    assert_eq!(unsaved["dirty"], false);

    let dir = TempDir::new("file-props");
    let path = dir.path("props.xmind");
    ok(&mut s, "file.saveAs", json!({"path": path}));
    let saved = ok(&mut s, "file.properties", json!({}));
    assert_eq!(saved["path"], path);
    assert!(saved["sizeBytes"].as_u64().unwrap_or(0) > 0);
    assert!(saved["modified"].as_u64().is_some());
    assert!(!s.is_dirty() && !s.can_undo());
}

#[test]
fn file_save_sheet_as_exports_single_sheet_preserves_resources_and_guards_overwrite() {
    let dir = TempDir::new("save-sheet-as");
    let src_path = dir.path("multi.xmind");
    let pkg = stored_zip(&[
        (
            "content.json",
            r#"[{"id":"s1","title":"第一页","rootTopic":{"id":"r1","title":"根1","children":{"attached":[{"id":"a1","title":"分支1"}]}}},{"id":"s2","title":"第二页","rootTopic":{"id":"r2","title":"根2","image":{"src":"xap:resources/pic.bin"},"unknown":{"k":7},"children":{"attached":[{"id":"a2","title":"分支2"}]}}}]"#
                .as_bytes(),
        ),
        ("metadata.json", b"{}"),
        (
            "manifest.json",
            br#"{"file-entries":{"content.json":{},"metadata.json":{},"resources/pic.bin":{}}}"#,
        ),
        ("resources/pic.bin", b"PNGDATA"),
    ]);
    std::fs::write(&src_path, &pkg).unwrap();
    let mut s = Session::open(PathBuf::from(&src_path).as_path()).unwrap();

    // 导出第二张画布
    let out = dir.path("sheet2.xmind");
    let res = ok(&mut s, "file.saveSheetAs", json!({"path": out, "sheet": 1}));
    assert_eq!(res["sheet"], "s2");
    assert_eq!(res["sheetIndex"], 1);
    assert_eq!(res["title"], "第二页");
    assert_eq!(res["topics"], 2);
    assert!(!s.is_dirty() && !s.can_undo());
    // 当前会话仍是两张画布
    assert_eq!(s.doc().sheets().len(), 2);

    // 重新打开导出的单画布文件：只有第二页，且保留了包内资源和未知字段
    let exported = Session::open(PathBuf::from(&out).as_path()).unwrap();
    assert_eq!(exported.doc().sheets().len(), 1);
    assert_eq!(exported.doc().sheets()[0].id, "s2");
    assert_eq!(exported.doc().sheets()[0].title.as_deref(), Some("第二页"));
    assert_eq!(exported.doc().live_count(), 2);
    assert_eq!(field(&exported, "r2", "unknown"), Some(json!({"k":7})));
    assert_eq!(
        exported
            .package()
            .entry_bytes("resources/pic.bin")
            .unwrap()
            .unwrap(),
        b"PNGDATA"
    );

    // 隐式覆盖拒绝
    assert!(run(&mut s, "file.saveSheetAs", json!({"path": out, "sheet": 0})).is_err());
    // 禁止覆盖当前导图本身
    assert!(
        run(
            &mut s,
            "file.saveSheetAs",
            json!({"path": src_path, "sheet": 0, "overwrite": true})
        )
        .is_err()
    );
    assert_eq!(std::fs::read(&src_path).unwrap(), pkg);

    // 显式 overwrite=true 覆盖为第一页成功
    let res2 = ok(
        &mut s,
        "file.saveSheetAs",
        json!({"path": out, "sheet": "s1", "overwrite": true}),
    );
    assert_eq!(res2["sheet"], "s1");
    let exported2 = Session::open(PathBuf::from(&out).as_path()).unwrap();
    assert_eq!(exported2.doc().sheets().len(), 1);
    assert_eq!(exported2.doc().sheets()[0].id, "s1");

    // 只读文件拒绝
    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(
            &mut ro,
            "file.saveSheetAs",
            json!({"path": dir.path("ro.xmind")})
        )
        .unwrap_err()
        .code(),
        "read-only"
    );
}
