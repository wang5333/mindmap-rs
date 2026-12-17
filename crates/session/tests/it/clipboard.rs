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
    assert!(run(&mut s, "edit.paste", json!({"topic":other})).is_err());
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
