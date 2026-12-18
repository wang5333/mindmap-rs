use super::*;
fn blank_session() -> (Session, String) {
    let mut s = Session::blank();
    let root_id = root(&mut s, 0);
    (s, root_id)
}

#[test]
fn copy_single_root() {
    let (mut s, root_id) = blank_session();
    let result = ok(&mut s, "edit.copy", json!({"topic": [root_id]}));
    assert_eq!(result["roots"], json!([root_id]));
    assert!(!s.can_undo());
    assert!(!s.is_dirty());
    assert!(!Session::blank().has_copied_topics());
    assert_eq!(result["count"].as_u64().unwrap(), 1);
    assert!(s.has_copied_topics());
}

#[test]
fn copy_multiple_roots_reverse_order() {
    let (mut s, root_id) = blank_session();
    let child_a = add(&mut s, &root_id, "子题A");
    let child_b = add(&mut s, &root_id, "子题B");

    // 逆序多选
    let result = ok(&mut s, "edit.copy", json!({"topic": [child_b, child_a]}));
    assert_eq!(result["roots"], json!([child_a, child_b]));
    assert_eq!(result["count"].as_u64().unwrap(), 2);
}

#[test]
fn copy_ancestor_descendant_no_duplicate() {
    let (mut s, root_id) = blank_session();
    let child = add(&mut s, &root_id, "子题");
    let grandchild = add(&mut s, &child, "孙题");

    // 同时选祖孙：父已收则自动收子，不重复
    let result = ok(&mut s, "edit.copy", json!({"topic": [grandchild, root_id]}));
    // 根只有 root_id（child 和 grandchild 的祖先在选区内）
    assert_eq!(result["roots"].as_array().unwrap().len(), 1);
    // 总节点数 = 3（root + child + grandchild）
    assert_eq!(result["count"].as_u64().unwrap(), 3);
}

#[test]
fn copy_empty_array_fails() {
    let (mut s, _root_id) = blank_session();
    let result = run(&mut s, "edit.copy", json!({"topic": []}));
    assert!(result.is_err());
}

#[test]
fn copy_invalid_id_fails_preserves_clipboard() {
    let (mut s, root_id) = blank_session();
    // 先成功复制一次
    ok(&mut s, "edit.copy", json!({"topic": [root_id]}));
    assert!(s.has_copied_topics());

    assert!(run(&mut s, "edit.copy", json!({"topic":[root_id,root_id]})).is_err());
    // 非法 ID 失败，剪贴板保留
    let result = run(&mut s, "edit.copy", json!({"topic": ["nonexistent"]}));
    assert!(result.is_err());
    assert!(s.has_copied_topics());
}

#[test]
fn paste_multiple_subtrees_across_sheets_from_snapshot() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    add(&mut s, &a, "孙");
    let b = add(&mut s, &r, "乙");

    ok(&mut s, "edit.copy", json!({"topic": [b,a]}));

    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": a, "title": "已改"}),
    );

    ok(&mut s, "sheet.add", json!({}));

    let dest = root(&mut s, 1);
    let before = tree(&mut s, 1);

    let v2 = ok(&mut s, "edit.paste", json!({"topic": dest}));

    assert_eq!(tree(&mut s, 1), before.clone() + "\n  甲\n    孙\n  乙");

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(tree(&mut s, 1), before);

    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(tree(&mut s, 1), before.clone() + "\n  甲\n    孙\n  乙");

    let v1 = ok(&mut s, "edit.paste", json!({"topic":dest}));
    assert_ne!(v1["ids"][0], v2["ids"][0]);
}

#[test]
fn paste_links_between_roots_follow_new_ids_and_protect_target() {
    let mut s = from_root(
        r##"{"id":"r","children":{"attached":[{"id":"a","href":"xmind:#b","style":{"id":"old"},"unknown":{"x":7}},{"id":"b"}]}}"##,
    );
    ok(&mut s, "edit.copy", json!({"topic":["b","a"]}));
    ok(&mut s, "file.newTab", json!({}));
    let dest = root(&mut s, 0);
    let v = ok(&mut s, "edit.paste", json!({"topic":dest}));
    let a = v["ids"][0].as_str().unwrap();
    let b = v["ids"][1].as_str().unwrap();
    assert_eq!(field(&s, a, "href"), Some(json!(format!("xmind:#{b}"))));
    assert_eq!(field(&s, a, "unknown"), Some(json!({"x":7})));
    assert_ne!(field(&s, a, "style").unwrap()["id"], "old");
    assert!(run(&mut s, "topic.delete", json!({"topic":b})).is_err());
    assert!(s.doc().find(b).is_some());
    ok(&mut s, "edit.undo", json!({}));
    assert!(!s.is_dirty());
    ok(&mut s, "edit.redo", json!({}));
    assert!(s.doc().find(b).is_some());
    ok(&mut s, "edit.copy", json!({"topic":a}));
    ok(&mut s, "file.newTab", json!({}));
    let other = root(&mut s, 0);
    assert!(run(&mut s, "edit.paste", json!({"topic":other})).is_err());
    assert!(!s.is_dirty());
}

// P1 #123 审计要求「粘贴时资源字节真实复制进目标包」：跨文档粘贴从拒绝升级为
// 真实迁移字节并改写引用，本测试预期按审计文档更新（不再要求拒绝外来包粘贴）。
#[test]
fn paste_preserves_resource_bytes_and_refuses_foreign_package() {
    let content=br#"[{"id":"s","rootTopic":{"id":"r","children":{"attached":[{"id":"a","href":"xap:resources/data.bin","children":{"callout":[{"id":"c","title":"Note"}]}}]}}}]"#;
    let mut s = Session::from_bytes(stored_zip(&[
        ("content.json", content),
        ("metadata.json", b"{}"),
        (
            "manifest.json",
            br#"{"file-entries":{"content.json":{},"metadata.json":{},"resources/data.bin":{}}}"#,
        ),
        ("resources/data.bin", b"\0\xff\n"),
    ]))
    .unwrap();
    ok(&mut s, "edit.copy", json!({"topic":"a"}));
    ok(&mut s, "file.newTab", json!({}));
    let other = root(&mut s, 0);
    // 跨文档粘贴成功：资源字节真实迁移进目标包，引用改写为迁移后的条目。
    let cross = ok(&mut s, "edit.paste", json!({"topic":other}));
    let cross_id = cross["ids"][0].as_str().unwrap().to_string();
    let cross_href = field(&s, &cross_id, "href").unwrap();
    let migrated_entry = cross_href
        .as_str()
        .unwrap()
        .strip_prefix("xap:")
        .unwrap()
        .to_string();
    assert_eq!(
        s.package().entry_bytes(&migrated_entry).unwrap().unwrap(),
        b"\0\xff\n",
        "迁移后的条目必须含原资源字节"
    );
    ok(&mut s, "edit.undo", json!({}));
    assert!(!s.is_dirty());
    ok(&mut s, "window.prevTab", json!({}));
    ok(&mut s, "sheet.add", json!({}));
    let dest = root(&mut s, 1);
    let v = ok(&mut s, "edit.paste", json!({"topic":dest}));
    let id = v["ids"][0].as_str().unwrap();
    let dir = TempDir::new("paste");
    let path = dir.path("copy.xmind");
    ok(&mut s, "file.saveAs", json!({"path":path}));
    let reopened = Session::open(std::path::Path::new(&path)).unwrap();
    assert_eq!(
        field(&reopened, id, "href"),
        Some(json!("xap:resources/data.bin"))
    );
    let key = reopened.doc().find(id).unwrap();
    assert_eq!(reopened.doc().topic(key).unwrap().aux()[0].kind, "callout");
    assert_eq!(
        reopened
            .package()
            .entry_bytes("resources/data.bin")
            .unwrap()
            .unwrap(),
        b"\0\xff\n"
    );
}

#[test]
fn paste_rejects_empty_missing_resource_and_locked_target() {
    let mut s = from_root(
        r#"{"id":"r","boundaries":[{}],"children":{"attached":[{"id":"a","href":"xap:resources/missing"},{"id":"b"}]}}"#,
    );
    assert!(run(&mut s, "edit.paste", json!({"topic":"b"})).is_err());
    ok(&mut s, "edit.copy", json!({"topic":"a"}));
    assert!(run(&mut s, "edit.paste", json!({"topic":"b"})).is_err());
    ok(&mut s, "edit.copy", json!({"topic":"b"}));
    assert!(run(&mut s, "edit.paste", json!({"topic":"r"})).is_err());
    assert!(!s.can_undo() && !s.is_dirty());
}

#[test]
fn cut_multiple_subtrees_undo_then_paste() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let a1 = add(&mut s, &a, "甲一");
    let b = add(&mut s, &r, "乙");
    let c = add(&mut s, &r, "丙");

    let before = tree(&mut s, 0);

    let result = ok(&mut s, "edit.cut", json!({"topic": [b, a1, a]}));
    assert_eq!(result["roots"], json!([a, b]));
    assert_eq!(result["next"], json!(c));
    assert_eq!(result["count"], json!(3));

    // 剪后 r 下仅剩丙
    let after_cut = tree(&mut s, 0);
    assert!(after_cut.contains("丙"));
    assert!(!after_cut.contains("甲"));
    assert!(!after_cut.contains("乙"));

    // undo 后树恢复
    ok(&mut s, "edit.undo", json!({}));
    let after_undo = tree(&mut s, 0);
    assert_eq!(after_undo, before);

    // 粘贴到 r，树恢复并追加甲甲一乙
    ok(&mut s, "edit.paste", json!({"topic": r}));
    let after_paste = tree(&mut s, 0);
    assert_eq!(after_paste, before + "\n  甲\n    甲一\n  乙");
    assert!(after_paste.contains("甲"));
    assert!(after_paste.contains("甲一"));
    assert!(after_paste.contains("乙"));
}

#[test]
fn cut_missing_resource_keeps_previous_clipboard() {
    let raw = r#"{"id":"r","title":"根","children":{"attached":[
        {"id":"a","href":"xap:resources/missing"},
        {"id":"b","title":"乙"}
    ]}}"#;
    let mut s = from_root(raw);

    let original = tree(&mut s, 0);

    // 先复制 b
    ok(&mut s, "edit.copy", json!({"topic": "b"}));

    // 剪 a 失败（a 无 title 且 href 指向缺失资源）
    assert!(run(&mut s, "edit.cut", json!({"topic": "a"})).is_err());

    // 剪根也失败
    assert!(run(&mut s, "edit.cut", json!({"topic": "r"})).is_err());

    assert!(!s.is_dirty() && !s.can_undo());
    assert_eq!(tree(&mut s, 0), original);
    // 粘贴到 r，树等于原来加乙
    ok(&mut s, "edit.paste", json!({"topic": "r"}));
    let after_paste = tree(&mut s, 0);
    assert!(after_paste.contains("乙"));
    assert!(after_paste.contains("根"));
    assert_eq!(after_paste, original + "\n  乙");
}

#[test]
fn cut_rollback_on_live_link_restores_clipboard_and_history() {
    let mut s = from_root(
        r##"{"id":"r","title":"根","children":{"attached":[
        {"id":"a","title":"甲","href":"xmind:#b"},{"id":"b","title":"乙"},{"id":"c","title":"丙"}
    ]}}"##,
    );
    assert!(run(&mut s, "edit.cut", json!({"topic":"r"})).is_err());
    // 逆序先拆下丙，再遇到受保护的乙，整批恢复。
    let original = tree(&mut s, 0);
    assert!(run(&mut s, "edit.cut", json!({"topic":["b","c"]})).is_err());
    assert_eq!(tree(&mut s, 0), original);
    assert!(!s.can_undo() && !s.has_copied_topics());

    ok(&mut s, "edit.copy", json!({"topic":["a","b"]}));
    let pasted = ok(&mut s, "edit.paste", json!({"topic":"r"}));
    ok(&mut s, "edit.copy", json!({"topic":"c"}));
    let before = tree(&mut s, 0);
    // 新粘贴的乙未标记 pinned，直到事务末尾才发现甲仍引用它。
    assert!(run(&mut s, "edit.cut", json!({"topic":pasted["ids"][1]})).is_err());
    assert_eq!(tree(&mut s, 0), before);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(tree(&mut s, 0), original);
    ok(&mut s, "edit.paste", json!({"topic":"r"}));
    assert_eq!(tree(&mut s, 0), original + "\n  丙");
}

#[test]
fn cut_refuses_locked_parent_and_locked_descendant() {
    let raw = r#"{"id":"r","children":{"attached":[
        {"id":"p","boundaries":[{}],"children":{"attached":[{"id":"a"}]}},
        {"id":"b","children":{"attached":[{"id":"g","summaries":[{}]}]}}
    ]}}"#;

    let mut s = from_root(raw);
    let init = tree(&mut s, 0);
    for target in [json!("a"), json!("b"), json!(["a", "b"])] {
        assert!(run(&mut s, "edit.cut", json!({"topic":target})).is_err());
        assert_eq!(tree(&mut s, 0), init);
        assert!(!s.can_undo() && !s.is_dirty() && !s.has_copied_topics());
    }
}
