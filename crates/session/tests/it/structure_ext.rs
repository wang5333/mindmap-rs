use super::*;

#[test]
fn theme_default_for_new_toggles_and_records_theme() {
    let mut s = Session::blank_seeded(71);
    ok(
        &mut s,
        "theme.skeleton",
        json!({ "skeleton": "logic-right" }),
    );
    ok(&mut s, "theme.colorTheme", json!({ "id": "bay" }));
    let res = ok(&mut s, "theme.defaultForNew", json!({ "enabled": true }));
    assert_eq!(res["enabled"], true);
    assert_eq!(res["skeleton"], "logic-right");
    assert_eq!(res["colorTheme"], "bay");

    let toggled = ok(&mut s, "theme.defaultForNew", json!({}));
    assert_eq!(toggled["enabled"], false);
}

#[test]
fn structure_tree_table_matrix_grid_undo_and_readonly() {
    let mut s = Session::blank_seeded(72);
    let r = root(&mut s, 0);

    let tt = ok(
        &mut s,
        "structure.treeTable",
        json!({ "topic": r, "variant": "topTitle" }),
    );
    assert_eq!(tt["structure"], "org.xmind.ui.treetable.toptitle");
    assert_eq!(tt["changed"], true);

    let mx = ok(&mut s, "structure.matrix", json!({ "variant": "column" }));
    assert_eq!(mx["structure"], "org.xmind.ui.spreadsheet.column");

    let gr = ok(&mut s, "structure.grid", json!({ "variant": "standard" }));
    assert_eq!(gr["structure"], "org.xmind.ui.grid");

    assert!(run(&mut s, "structure.grid", json!({ "variant": "nope" })).is_err());

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["structure"],
        "org.xmind.ui.spreadsheet.column"
    );
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["structure"],
        "org.xmind.ui.grid"
    );

    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    for cmd in ["structure.treeTable", "structure.matrix", "structure.grid"] {
        assert_eq!(
            run(&mut ro, cmd, json!({})).unwrap_err().code(),
            "read-only"
        );
    }
}

#[test]
fn structure_six_core_families_and_variants() {
    let mut s = Session::blank_seeded(73);
    let r = root(&mut s, 0);

    let cases = [
        (
            "structure.mindMap",
            "unbalanced",
            "org.xmind.ui.map.unbalanced",
        ),
        ("structure.logic", "left", "org.xmind.ui.logic.left"),
        ("structure.brace", "left", "org.xmind.ui.brace.left"),
        ("structure.org", "up", "org.xmind.ui.org-chart.up"),
        (
            "structure.tree",
            "branchAlignedRight",
            "org.xmind.ui.tree.branch-aligned.right",
        ),
        (
            "structure.timeline",
            "horizontalRtl",
            "org.xmind.ui.timeline.horizontal.rtl",
        ),
    ];

    for (cmd, variant, expected) in cases {
        let res = ok(&mut s, cmd, json!({ "topic": r, "variant": variant }));
        assert_eq!(res["structure"], expected);
        assert_eq!(
            ok(&mut s, "topic.get", json!({ "topic": r }))["structure"],
            expected
        );
        assert!(run(&mut s, cmd, json!({ "topic": r, "variant": "invalid" })).is_err());
    }

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["structure"],
        "org.xmind.ui.tree.branch-aligned.right"
    );
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["structure"],
        "org.xmind.ui.timeline.horizontal.rtl"
    );

    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    for (cmd, _, _) in cases {
        assert_eq!(
            run(&mut ro, cmd, json!({})).unwrap_err().code(),
            "read-only"
        );
    }
}
