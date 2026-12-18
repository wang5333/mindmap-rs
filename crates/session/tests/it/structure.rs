use crate::*;

fn structure_of(s: &mut Session, topic: &str) -> Value {
    ok(s, "topic.get", json!({ "topic": topic }))["structure"].clone()
}

#[test]
fn structure_is_written_with_its_full_id_and_survives_a_save() {
    let dir = TempDir::new("structure");
    let mut s = launch_plan();
    let content = id(&mut s, "内容");
    ok(
        &mut s,
        "structure.set",
        json!({ "topic": content, "structure": "logic.right" }),
    );
    assert_eq!(structure_of(&mut s, &content), "org.xmind.ui.logic.right");
    ok(
        &mut s,
        "structure.set",
        json!({ "topic": content, "structure": "org.xmind.ui.org-chart.down" }),
    );
    ok(
        &mut s,
        "file.saveAs",
        json!({ "path": dir.path("s.xmind") }),
    );
    let mut reopened = Session::open(dir.path("s.xmind").as_ref()).unwrap();
    assert_eq!(
        structure_of(&mut reopened, &content),
        "org.xmind.ui.org-chart.down"
    );

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(structure_of(&mut s, &content), "org.xmind.ui.logic.right");
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(structure_of(&mut s, &content), Value::Null);
}

#[test]
fn unknown_or_legacy_structure_names_are_refused() {
    let mut s = launch_plan();
    let content = id(&mut s, "内容");
    for bad in ["logic-chart.right", "ice-cream-pancake", "map.sideways", ""] {
        assert_eq!(
            run(
                &mut s,
                "structure.set",
                json!({ "topic": content, "structure": bad })
            )
            .unwrap_err()
            .code(),
            "bad-args",
            "{bad}"
        );
    }
    assert_eq!(structure_of(&mut s, &content), Value::Null);
}

#[test]
fn follow_parent_removes_the_topic_own_structure() {
    let mut s = launch_plan();
    let content = id(&mut s, "内容");
    ok(
        &mut s,
        "structure.set",
        json!({ "topic": content, "structure": "brace.right" }),
    );
    ok(
        &mut s,
        "structure.followParent",
        json!({ "topic": content }),
    );
    assert_eq!(structure_of(&mut s, &content), Value::Null);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(structure_of(&mut s, &content), "org.xmind.ui.brace.right");

    let central = root(&mut s, 0);
    assert_eq!(
        run(
            &mut s,
            "structure.followParent",
            json!({ "topic": central })
        )
        .unwrap_err()
        .code(),
        "bad-args"
    );
}

fn right(s: &Session) -> usize {
    let layout = mm_layout::layout_sheet(
        s.doc(),
        0,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .unwrap();
    let root_x = layout.nodes[0].rect.x;
    layout
        .nodes
        .iter()
        .filter(|nd| nd.parent == Some(0) && nd.rect.x > root_x)
        .count()
}

#[test]
fn balance_even_odd_roundtrip() {
    for &(n, k) in &[(3usize, 2usize), (4, 2), (5, 3)] {
        let children: Vec<Value> = (0..n)
            .map(|i| {
                json!({
                    "id": format!("c{i}"),
                    "title": format!("子{i}"),
                })
            })
            .collect();

        let root_json = json!({
            "id": "r",
            "title": "根",
            "structureClass": "org.xmind.ui.map.unbalanced",
            "extensions": [{
                "provider": "org.xmind.ui.map.unbalanced",
                "content": [{
                    "name": "right-number",
                    "content": n.to_string(),
                }],
            }],
            "children": {
                "attached": children,
            },
        });

        let mut s = from_root(&root_json.to_string());

        assert_eq!(right(&s), n, "初始右侧数不符 n={n}");

        ok(&mut s, "map.balance", json!({"enabled": true}));
        assert_eq!(right(&s), k, "开启后右侧数不符 n={n}");

        ok(&mut s, "edit.undo", json!({}));
        assert_eq!(right(&s), n, "撤销后右侧数不符 n={n}");

        ok(&mut s, "edit.redo", json!({}));
        assert_eq!(right(&s), k, "重做后右侧数不符 n={n}");

        let dir = TempDir::new("balance");
        let path = dir.path("a.xmind");
        ok(&mut s, "file.saveAs", json!({"path": path}));

        let mut s2 = Session::open(std::path::Path::new(&path)).unwrap();
        assert_eq!(right(&s2), k, "重开后右侧数不符 n={n}");

        ok(&mut s2, "map.balance", json!({"enabled": false}));
        assert_eq!(right(&s2), n, "关闭后右侧数不符 n={n}");
    }
}

#[test]
fn balance_respects_ranges_when_distributing_branches() {
    for key in ["summaries", "boundaries"] {
        let mut s=from_root(&json!({"id":"r","title":"根",
            "structureClass":"org.xmind.ui.map.unbalanced",
            "extensions":[{"provider":"org.xmind.ui.map.unbalanced","content":[{"name":"right-number","content":"1"}]}],
            (key):[{"id":"group","range":"(1,2)"}],
            "children":{"attached":[{"id":"a","title":"A"},{"id":"b","title":"B"},{"id":"c","title":"C"}]}
        }).to_string());
        ok(&mut s, "map.balance", json!({}));
        assert_eq!(right(&s), 1);
    }
}

#[test]
fn balance_freeze_preserves_other_entries_and_is_one_edit() {
    let mut s=from_root(&json!({"id":"r","title":"根","structureClass":"org.xmind.ui.map.unbalanced",
        "extensions":[{"provider":"org.xmind.ui.map.unbalanced","x":1,"content":[{"name":"other","data":2}]}],
        "children":{"attached":[{"id":"a","title":"A"},{"id":"b","title":"B"},{"id":"c","title":"C"}]}
    }).to_string());
    let extensions =
        |s: &Session| s.doc().topic(s.doc().sheets()[0].root).unwrap().extra["extensions"].clone();
    let before = extensions(&s);
    assert_eq!(ok(&mut s, "map.balance", json!({}))["enabled"], false);
    let mut expected = before.clone();
    expected[0]["content"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"right-number","content":"2"}));
    assert_eq!(extensions(&s), expected);
    ok(&mut s, "map.balance", json!({"enabled":false}));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(extensions(&s), before);
    assert!(!s.can_undo());
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(extensions(&s), expected);
}

#[test]
fn balance_refuses_unsupported_or_ambiguous_maps() {
    for root in [
        json!({"id":"r","structureClass":"org.xmind.ui.logic.right"}),
        json!({"id":"r","branch":"folded","children":{"attached":[{"id":"a"}]}}),
        json!({"id":"r","extensions":[{"provider":"org.xmind.ui.map.unbalanced","content":[{"name":"right-number","content":"-1"}]}]}),
        json!({"id":"r","extensions":[{"provider":"org.xmind.ui.map.unbalanced","content":[]},{"provider":"org.xmind.ui.map.unbalanced","content":[]}]}),
    ] {
        let mut s = from_root(&root.to_string());
        assert_eq!(
            run(&mut s, "map.balance", json!({})).unwrap_err().code(),
            "bad-args"
        );
        assert!(!s.can_undo());
    }
}

#[test]
fn balance_keeps_overlapping_ranges_and_handles_uneven_heights() {
    let mut root = json!({"id":"r","title":"根","structureClass":"org.xmind.ui.map.unbalanced",
        "extensions":[{"provider":"org.xmind.ui.map.unbalanced","content":[{"name":"right-number","content":"2"}]}],
        "boundaries":[{"range":"(0,2)"}],"summaries":[{"range":"(2,3)"}],
        "children":{"attached":[{"id":"a","title":"A"},{"id":"b","title":"B"},{"id":"c","title":"C"},{"id":"d","title":"D"},{"id":"e","title":"E"}]}
    });
    let mut s = from_root(&root.to_string());
    assert_eq!(right(&s), 4);
    ok(&mut s, "map.balance", json!({}));
    assert_eq!(right(&s), 4);
    root["boundaries"] = json!([]);
    root["summaries"] = json!([]);
    root["children"]["attached"][0]["children"] = json!({"attached":(0..40).map(|i|json!({"id":format!("g{i}"),"title":"高"})).collect::<Vec<_>>()});
    let mut tall = from_root(&root.to_string());
    assert_eq!(right(&tall), 2);
    ok(&mut tall, "map.balance", json!({}));
    assert_eq!(right(&tall), 1);
}

#[test]
fn balance_uses_requested_sheet_and_restores_structure_and_extensions() {
    let mut s = from_content(
        r#"[{"id":"first","rootTopic":{"id":"a","structureClass":"org.xmind.ui.logic.right"}},{"id":"second","rootTopic":{"id":"b","structureClass":"org.xmind.ui.map.clockwise","children":{"attached":[{"id":"only","title":"唯一"}]}}}]"#,
    );
    let result = ok(
        &mut s,
        "map.balance",
        json!({"sheet":"second","enabled":false}),
    );
    assert_eq!(result["sheetIndex"], 1);
    let doc = s.doc();
    let second = doc.topic(doc.sheets()[1].root).unwrap();
    assert_eq!(
        second.structure.as_deref(),
        Some("org.xmind.ui.map.unbalanced")
    );
    assert_eq!(second.extra["extensions"][0]["content"][0]["content"], "1");
    assert_eq!(
        doc.topic(doc.sheets()[0].root)
            .unwrap()
            .structure
            .as_deref(),
        Some("org.xmind.ui.logic.right")
    );
    ok(&mut s, "edit.undo", json!({}));
    let second = s.doc().topic(s.doc().sheets()[1].root).unwrap();
    assert_eq!(
        second.structure.as_deref(),
        Some("org.xmind.ui.map.clockwise")
    );
    assert!(!second.extra.contains_key("extensions"));
    assert!(!s.can_undo());
}

#[test]
fn right_count_never_splits_a_group_ending_at_last_branch() {
    let mut s = from_root(&json!({"id":"r","structureClass":"org.xmind.ui.map.unbalanced",
        "extensions":[{"provider":"org.xmind.ui.map.unbalanced","content":[{"name":"right-number","content":"2"}]}],
        "summaries":[{"range":"(1,2)"}],
        "children":{"attached":[{"id":"a"},{"id":"b"},{"id":"c"}]}
    }).to_string());
    assert_eq!(right(&s), 3);
    ok(&mut s, "structure.unbalancedRightCount", json!({"count":1}));
    assert_eq!(right(&s), 1);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(right(&s), 3);
}

#[test]
fn right_count_roundtrip() {
    let mut s = from_root(
        &json!({
            "id": "r", "title": "根",
            "structureClass": "org.xmind.ui.map.clockwise",
            "children": {"attached": [{"id":"a"},{"id":"b"},{"id":"c"}]}
        })
        .to_string(),
    );
    let auto = right(&s);
    ok(&mut s, "structure.unbalancedRightCount", json!({"count":0}));
    assert_eq!(right(&s), 0);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(right(&s), auto);
    assert!(!s.can_undo());
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(right(&s), 0);
    ok(&mut s, "structure.unbalancedRightCount", json!({"count":3}));
    assert_eq!(right(&s), 3);
    ok(&mut s, "map.balance", json!({"enabled":true}));
    assert_eq!(right(&s), auto);
    ok(&mut s, "map.balance", json!({"enabled":false}));
    assert_eq!(right(&s), 3);
    let dir = TempDir::new("right");
    let path = dir.path("test.xmind");
    ok(&mut s, "file.saveAs", json!({"path":path}));
    let reopened = Session::open(std::path::Path::new(&path)).unwrap();
    assert_eq!(right(&reopened), 3);
}

#[test]
fn right_count_reject_negative_float_overflow() {
    let mut s = from_root(r#"{"id":"r","children":{"attached":[{"id":"a"}]}}"#);
    assert!(
        run(
            &mut s,
            "structure.unbalancedRightCount",
            json!({"count": -1})
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "structure.unbalancedRightCount",
            json!({"count": 1.5})
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "structure.unbalancedRightCount",
            json!({"count": 999})
        )
        .is_err()
    );
    assert!(!s.can_undo());
}

#[test]
fn right_count_reject_folded() {
    let mut s = from_root(
        &json!({
            "id":"r","title":"R","branch":"folded",
            "children":{"attached":[{"id":"c","title":"C"}]}
        })
        .to_string(),
    );
    assert!(
        run(
            &mut s,
            "structure.unbalancedRightCount",
            json!({"count": 0})
        )
        .is_err()
    );
}

#[test]
fn right_count_reject_non_map() {
    let mut s = from_root(
        &json!({
            "id":"r","title":"R",
            "structureClass":"org.xmind.ui.logic.right",
            "children":{"attached":[{"id":"c","title":"C"}]}
        })
        .to_string(),
    );
    assert!(
        run(
            &mut s,
            "structure.unbalancedRightCount",
            json!({"count": 0})
        )
        .is_err()
    );
}

#[test]
fn right_count_reject_overlapping_boundaries_summaries() {
    let mut s = from_root(
        &json!({
            "id":"r","title":"R",
            "structureClass":"org.xmind.ui.map.unbalanced",
            "children":{"attached":[
                {"id":"a","title":"A"},
                {"id":"b","title":"B"},
                {"id":"c","title":"C"}
            ]},
            "boundaries":[{"range":"(0,1)"}],
            "summaries":[{"range":"(1,2)"}]
        })
        .to_string(),
    );
    assert!(
        run(
            &mut s,
            "structure.unbalancedRightCount",
            json!({"count": 1})
        )
        .is_err()
    );
    assert!(!s.can_undo());
}

#[test]
fn right_count_second_sheet() {
    let mut s = Session::open(
        &std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/sdk-swift-example0-two-sheets-image.xmind"),
    )
    .unwrap();
    let root0 = s.doc().sheets()[0].root;
    let saved_root = s.doc().topic(root0).unwrap().clone();
    let root1 = s.doc().sheets()[1].root;
    let saved_root1 = s.doc().topic(root1).unwrap().clone();
    let r = ok(
        &mut s,
        "structure.unbalancedRightCount",
        json!({"sheet":1,"count":1}),
    );
    assert_eq!(r["sheetIndex"], 1);
    assert_eq!(*s.doc().topic(root0).unwrap(), saved_root);
    let layout = mm_layout::layout_sheet(
        s.doc(),
        1,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .unwrap();
    assert_eq!(
        layout
            .nodes
            .iter()
            .filter(|n| n.parent == Some(0) && n.side == mm_layout::Side::Right)
            .count(),
        1
    );
    ok(
        &mut s,
        "structure.unbalancedRightCount",
        json!({"sheet":1,"count":1}),
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(*s.doc().topic(root1).unwrap(), saved_root1);
    assert!(!s.can_undo());
}

#[test]
fn right_count_preserves_other_extensions_and_symmetric_structure() {
    let mut s=from_root(&json!({"id":"root","structureClass":"org.xmind.ui.map.unbalanced.symmetric",
        "extensions":[{"provider":"other","extra":1},{"provider":"org.xmind.ui.map.unbalanced","keep":true,
        "content":[{"name":"a"},{"name":"right-number","content":"2","other":3}]}],
        "children":{"attached":[{"id":"a"},{"id":"b"}],"detached":[{"id":"c"}]}}).to_string());
    let root = s.doc().sheets()[0].root;
    let mut expected = s.doc().topic(root).unwrap().clone();
    assert!(run(&mut s, "structure.unbalancedRightCount", json!({"count":3})).is_err());
    ok(&mut s, "structure.unbalancedRightCount", json!({"count":1}));
    expected.extra.get_mut("extensions").unwrap()[1]["content"][1]["content"] = json!("1");
    assert_eq!(s.doc().topic(root).unwrap(), &expected);
    assert_eq!(right(&s), 1);
}
