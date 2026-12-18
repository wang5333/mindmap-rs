use crate::*;

/// 中心主题下四个子主题，和 default5 的起始文档一样。
fn four() -> (Session, String, Vec<String>) {
    let mut s = Session::blank_seeded(11);
    let root = root(&mut s, 0);
    let kids = [
        "Main Topic 1",
        "Main Topic 2",
        "Main Topic 3",
        "Main Topic 4",
    ]
    .map(|title| add(&mut s, &root, title))
    .to_vec();
    (s, root, kids)
}

#[test]
fn boundary_add_records_range_on_the_parent_and_locks_child_order() {
    let (mut s, root, kids) = four();
    let before = s.doc().clone();
    let result = ok(&mut s, "boundary.add", json!({ "topic": kids[1] }));
    let id = result["id"].as_str().unwrap().to_string();
    assert!(!id.is_empty());

    let boundaries = field(&s, &root, "boundaries").unwrap();
    let list = boundaries.as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["id"], json!(id));
    assert_eq!(list[0]["rangeType"], json!("children"));
    assert_eq!(list[0]["rangeStart"], json!(1));
    assert_eq!(list[0]["rangeEnd"], json!(1));
    assert_eq!(list[0]["range"], json!("(1,1)"));
    // 外框记在父主题上，不记在被围住的子主题上。
    assert!(field(&s, &kids[1], "boundaries").is_none());
    // 子主题顺序被锁：不能再调整顺序。
    let parent = s.doc().find(&root).unwrap();
    assert!(s.doc().topic(parent).unwrap().order_locked);
    let err = run(&mut s, "topic.moveDown", json!({ "topic": kids[1] }));
    assert!(err.is_err());

    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&before));
    let parent = s.doc().find(&root).unwrap();
    assert!(!s.doc().topic(parent).unwrap().order_locked);
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(
        field(&s, &root, "boundaries")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn boundary_add_accepts_a_range_of_siblings() {
    let (mut s, root, kids) = four();
    ok(
        &mut s,
        "boundary.add",
        json!({ "topic": [kids[1], kids[3]] }),
    );
    let boundaries = field(&s, &root, "boundaries").unwrap();
    assert_eq!(boundaries[0]["rangeStart"], json!(1));
    assert_eq!(boundaries[0]["rangeEnd"], json!(3));
    assert_eq!(boundaries[0]["range"], json!("(1,3)"));
    // 再加一个外框：追加，不覆盖。
    ok(&mut s, "boundary.add", json!({ "topic": kids[0] }));
    assert_eq!(
        field(&s, &root, "boundaries")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // 兄弟必须同父，否则拒绝。
    let extra = add(&mut s, &kids[0], "孙子");
    let before = s.doc().clone();
    let err = run(&mut s, "boundary.add", json!({ "topic": [kids[1], extra] }));
    assert!(err.is_err());
    assert!(s.doc().content_eq(&before));
}

#[test]
fn boundary_add_refuses_the_central_topic() {
    let (mut s, root, _) = four();
    let before = s.doc().clone();
    let err = run(&mut s, "boundary.add", json!({ "topic": root })).unwrap_err();
    assert_eq!(err.code(), "bad-args");
    assert!(s.doc().content_eq(&before));
}
