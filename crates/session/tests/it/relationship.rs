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

#[test]
fn rel_drag_control_point_updates_points_undoes_and_rejects_unknown_shapes() {
    let mut s = Session::blank_seeded(23);
    let root_id = root(&mut s, 0);
    let a = add(&mut s, &root_id, "甲");
    let b = add(&mut s, &root_id, "乙");
    let id = ok(&mut s, "rel.add", json!({ "topic": [a, b] }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    let after_add = s.doc().clone();

    // 拖动控制点 0
    let r0 = ok(
        &mut s,
        "rel.dragControlPoint",
        json!({ "relationship": id, "point": "0", "x": 12.5, "y": -24.0 }),
    );
    assert_eq!(r0["changed"], true);
    assert_eq!(
        r0["controlPoints"],
        json!({ "0": { "x": 12.5, "y": -24.0 } })
    );

    // 拖动控制点 1，保留控制点 0
    let r1 = ok(
        &mut s,
        "rel.dragControlPoint",
        json!({ "relationship": id, "point": "1", "x": -30.0, "y": 40.5 }),
    );
    assert_eq!(r1["changed"], true);
    assert_eq!(
        r1["controlPoints"],
        json!({ "0": { "x": 12.5, "y": -24.0 }, "1": { "x": -30.0, "y": 40.5 } })
    );

    // 幂等重复拖动：changed 为 false
    let r_same = ok(
        &mut s,
        "rel.dragControlPoint",
        json!({ "relationship": id, "point": "1", "x": -30.0, "y": 40.5 }),
    );
    assert_eq!(r_same["changed"], false);

    // 撤销两步回到刚添加联系时的状态
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        s.doc().sheets()[0].extra["relationships"][0]["controlPoints"],
        json!({ "0": { "x": 12.5, "y": -24.0 } })
    );
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().content_eq(&after_add));

    // 重做并配合 rel.resetPoints 清空
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(
        ok(&mut s, "rel.resetPoints", json!({ "relationship": id }))["changed"],
        true
    );
    assert!(
        s.doc().sheets()[0].extra["relationships"][0]
            .get("controlPoints")
            .is_none()
    );

    // 非法参数拒绝
    for bad in [
        json!({ "relationship": id, "point": "2", "x": 0.0, "y": 0.0 }),
        json!({ "relationship": id, "point": "0", "x": 1e8, "y": 0.0 }),
        json!({ "relationship": "missing", "point": "0", "x": 0.0, "y": 0.0 }),
    ] {
        assert!(run(&mut s, "rel.dragControlPoint", bad).is_err());
    }

    // 含极坐标或未知键的 controlPoints 拒绝静默覆写
    let mut polar = from_content(
        r#"[{"id":"p","rootTopic":{"id":"r"},"relationships":[{"id":"rel1","controlPoints":{"0":{"angle":0.5,"amount":0.33}}}]}]"#,
    );
    let before_polar = polar.doc().clone();
    assert!(
        run(
            &mut polar,
            "rel.dragControlPoint",
            json!({ "relationship": "rel1", "point": "1", "x": 10.0, "y": 20.0 })
        )
        .is_err()
    );
    assert!(polar.doc().content_eq(&before_polar));
    assert!(!polar.is_dirty());
}
