use crate::*;

#[test]
fn search_and_replace_use_the_same_unicode_occurrences() {
    let mut s = from_root(r#"{"id":"r","title":"İ猫🌿中 K猫 k猫","titleUnedited":true}"#);
    let hit = ok(&mut s, "doc.search", json!({"text":"k猫","occurrence":1}));
    assert_eq!(hit["count"], 2);
    assert_eq!(hit["match"]["id"], "r");
    assert_eq!(hit["match"]["field"], "title");
    assert_eq!(hit["match"]["matched"], "k猫");
    assert!(!s.can_undo());
    let result = ok(
        &mut s,
        "edit.findReplace",
        json!({"text":"K猫","occurrence":1,"replacement":"新"}),
    );
    assert_eq!(result["replaced"], 1);
    assert_eq!(tree(&mut s, 0), "İ猫🌿中 K猫 新");
    assert_eq!(field(&s, "r", "titleUnedited"), None);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(field(&s, "r", "titleUnedited"), Some(json!(true)));
    assert_eq!(tree(&mut s, 0), "İ猫🌿中 K猫 k猫");
    // İ 转小写后是两个码点，不能拿半个字符的匹配去改写原文。
    let result = ok(
        &mut s,
        "edit.findReplace",
        json!({"text":"i","replacement":"X"}),
    );
    assert_eq!(result["replaced"], 0);
    assert!(!s.can_undo());
}

#[test]
fn case_and_whole_field_filters_apply_to_titles_and_notes() {
    let mut s = from_root(
        r#"{"id":"r","title":"ABC","children":{"attached":[
        {"id":"a","title":"abc","notes":{"plain":{"content":"ABC","x":1},"other":17}},
        {"id":"b","title":"abc ABC"}
    ]}}"#,
    );
    let args =
        json!({"text":"ABC","exact":true,"caseSensitive":true,"includeNotes":true,"occurrence":1});
    let hit = ok(&mut s, "doc.search", args);
    assert_eq!(hit["count"], 2);
    assert_eq!(hit["match"]["field"], "note");
    assert_eq!(hit["match"]["id"], "a");
    let result = ok(
        &mut s,
        "edit.findReplace",
        json!({"text":"ABC","replacement":"新","exact":true,"caseSensitive":true,"includeNotes":true,"all":true}),
    );
    assert_eq!(result["replaced"], 2);
    assert_eq!(tree(&mut s, 0), "新\n  abc\n  abc ABC");
    assert_eq!(
        field(&s, "a", "notes"),
        Some(json!({"plain":{"content":"新","x":1},"other":17}))
    );
    let dir = TempDir::new("replaced");
    let path = dir.path("replaced.xmind");
    ok(&mut s, "file.saveAs", json!({"path":path}));
    assert!(
        Session::open(path.as_ref())
            .unwrap()
            .doc()
            .content_eq(s.doc())
    );
}

#[test]
fn replace_all_is_one_edit_across_sheets_and_includes_folded_topics() {
    let mut s = from_content(
        r#"[
        {"id":"s1","rootTopic":{"id":"r","title":"aaaaa","branch":"folded",
        "children":{"attached":[{"id":"a","title":"aa","notes":{"plain":{"content":"aa"}}}]}}},
        {"id":"s2","rootTopic":{"id":"b","title":"AA"}}
    ]"#,
    );
    let before = s.doc().clone();
    let result = ok(
        &mut s,
        "edit.findReplace",
        json!({"text":"aa","replacement":"xaa","all":true}),
    );
    assert_eq!(result["replaced"], 4);
    assert_eq!(tree(&mut s, 0), "xaaxaaa\n  xaa");
    assert_eq!(tree(&mut s, 1), "xaa");
    assert_eq!(field(&s, "a", "notes").unwrap()["plain"]["content"], "aa");
    let after = s.doc().clone();
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    assert!(!s.can_undo());
    ok(&mut s, "edit.redo", json!({}));
    assert!(s.doc().content_eq(&after));
}

#[test]
fn protected_matches_refuse_the_entire_replacement() {
    for child in [
        r#"{"id":"b","title":"旧","attributedTitle":[{"text":"旧","fo:color":"red"}]}"#,
        r#"{"id":"b","notes":{"plain":{"content":"旧"},"realHTML":{"content":"<b>旧</b>"}}}"#,
    ] {
        let mut s = from_root(&format!(
            r#"{{"id":"a","title":"旧","children":{{"attached":[{child}]}}}}"#
        ));
        let before = s.doc().clone();
        let hit = ok(
            &mut s,
            "doc.search",
            json!({"text":"旧","includeNotes":true,"occurrence":1}),
        );
        assert_eq!(hit["match"]["protected"], true);
        let error = run(
            &mut s,
            "edit.findReplace",
            json!({"text":"旧","replacement":"新","includeNotes":true,"all":true}),
        )
        .unwrap_err();
        assert!(error.to_string().contains("b"));
        assert!(s.doc().content_eq(&before));
        assert!(!s.can_undo());
        ok(
            &mut s,
            "edit.findReplace",
            json!({"text":"旧","replacement":"","includeNotes":true}),
        );
        assert_eq!(ok(&mut s, "topic.get", json!({"topic":"a"}))["title"], "");
    }
}

#[test]
fn invalid_and_noop_replacements_do_not_create_history() {
    let mut s = Session::blank_seeded(42);
    for args in [
        json!({"text":"","replacement":"新","all":true}),
        json!({"text":"中心","replacement":"新","occurrence":0,"all":true}),
        json!({"text":"中心","replacement":"新","occurrence":4}),
    ] {
        assert_eq!(
            run(&mut s, "edit.findReplace", args).unwrap_err().code(),
            "bad-args"
        );
    }
    for needle in ["中心", "不存在"] {
        let result = ok(
            &mut s,
            "edit.findReplace",
            json!({"text":needle,"replacement":needle,"all":true}),
        );
        assert_eq!(result["replaced"], 0);
    }
    assert!(!s.can_undo() && !s.is_dirty());
}

#[test]
fn notes_without_plain_text_are_reported_and_preserved() {
    let mut s =
        from_root(r#"{"id":"r","title":"售价 $1","notes":{"realHTML":{"content":"<p>$1</p>"}}}"#);
    let before = field(&s, "r", "notes");
    let hit = ok(
        &mut s,
        "doc.search",
        json!({"text":"$1","includeNotes":true,"occurrence":0}),
    );
    assert_eq!(hit["skippedNotes"], 1);
    assert_eq!(hit["count"], 1);
    let result = ok(
        &mut s,
        "edit.findReplace",
        json!({"text":"$1","replacement":"$2","includeNotes":true,"all":true}),
    );
    assert_eq!(result["replaced"], 1);
    assert_eq!(result["skippedNotes"], 1);
    assert_eq!(tree(&mut s, 0), "售价 $2");
    assert_eq!(field(&s, "r", "notes"), before);
}
