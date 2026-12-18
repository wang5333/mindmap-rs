use crate::*;

#[test]
fn rel_add_creates_relationship_and_pins_endpoints() {
    let mut s = Session::blank_seeded(21);
    let root = root(&mut s, 0);
    let a = add(&mut s, &root, "甲");
    let b = add(&mut s, &root, "乙");
    let before = s.doc().clone();
    let out = ok(&mut s, "rel.add", json!({ "topic": [a, b] }));
    let id = out["id"].as_str().unwrap().to_string();
    assert!(!id.is_empty());

    let rels = s.doc().sheets()[0].extra["relationships"]
        .as_array()
        .unwrap();
    assert_eq!(rels.len(), 1);
    assert_eq!(rels[0]["id"], json!(id));
    assert_eq!(rels[0]["end1Id"], json!(a));
    assert_eq!(rels[0]["end2Id"], json!(b));

    let key_a = s.doc().find(&a).unwrap();
    assert!(s.doc().topic(key_a).unwrap().pinned);
    let err = run(&mut s, "topic.delete", json!({ "topic": a })).unwrap_err();
    assert!(err.to_string().contains("关系线"));

    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    let key_a = s.doc().find(&a).unwrap();
    assert!(!s.doc().topic(key_a).unwrap().pinned);
    assert!(s.doc().sheets()[0].extra.get("relationships").is_none());
}

#[test]
fn rel_add_needs_two_distinct_topics_on_the_same_sheet() {
    let mut s = Session::blank_seeded(22);
    let root_id = root(&mut s, 0);
    let a = add(&mut s, &root_id, "甲");
    let b = add(&mut s, &root_id, "乙");
    let before = s.doc().clone();
    for topic in [json!(a), json!([a]), json!([a, a]), json!([a, b, a])] {
        let err = run(&mut s, "rel.add", json!({ "topic": topic })).unwrap_err();
        assert!(err.to_string().contains("两个主题") || err.to_string().contains("同一个"));
    }
    assert!(s.doc().content_eq(&before));
    // 另一张画布上的主题不能连。
    ok(&mut s, "sheet.add", json!({}));
    let other_root = root(&mut s, 1);
    let other = add(&mut s, &other_root, "丙");
    let err = run(&mut s, "rel.add", json!({ "topic": [a, other] })).unwrap_err();
    assert!(err.to_string().contains("同一张画布"));
    ok(&mut s, "rel.add", json!({ "topic": [a, b] }));
    assert_eq!(
        s.doc().sheets()[0].extra["relationships"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
