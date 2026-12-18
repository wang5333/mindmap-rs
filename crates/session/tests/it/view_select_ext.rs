use super::*;

#[test]
fn structure_fishbone_variants_undo_and_readonly() {
    let mut s = Session::blank_seeded(81);
    let r = root(&mut s, 0);
    let left = ok(&mut s, "structure.fishbone", json!({ "topic": r }));
    assert_eq!(left["structure"], "org.xmind.ui.fishbone.leftHeaded");

    let right = ok(
        &mut s,
        "structure.fishbone",
        json!({ "topic": r, "variant": "rightHeaded" }),
    );
    assert_eq!(right["structure"], "org.xmind.ui.fishbone.rightHeaded");
    assert!(run(&mut s, "structure.fishbone", json!({ "variant": "up" })).is_err());

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["structure"],
        "org.xmind.ui.fishbone.leftHeaded"
    );
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["structure"],
        "org.xmind.ui.fishbone.rightHeaded"
    );

    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(&mut ro, "structure.fishbone", json!({}))
            .unwrap_err()
            .code(),
        "read-only"
    );
}

#[test]
fn select_boundaries_equations_and_view_filter() {
    let mut s = Session::blank_seeded(82);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "分支 A");
    let b = add(&mut s, &r, "分支 B");

    ok(&mut s, "boundary.add", json!({ "topic": a }));
    let bs = ok(&mut s, "select.boundaries", json!({}));
    assert_eq!(bs["count"], 1);
    assert_eq!(bs["boundaries"][0]["topic"], r);

    ok(
        &mut s,
        "insert.equation",
        json!({ "topic": b, "latex": "E=mc^2" }),
    );
    let eqs = ok(&mut s, "select.equations", json!({}));
    assert_eq!(eqs["count"], 1);
    assert_eq!(eqs["topics"], json!([b]));

    ok(
        &mut s,
        "insert.label",
        json!({ "topic": a, "label": "重点" }),
    );
    ok(&mut s, "insert.todo", json!({ "topic": a }));
    ok(&mut s, "todo.check", json!({ "topic": a }));

    let filtered = ok(
        &mut s,
        "view.filter",
        json!({ "label": "重点", "taskStatus": "done" }),
    );
    assert_eq!(filtered["active"], true);
    assert_eq!(filtered["topics"], json!([a]));

    let cleared = ok(&mut s, "view.filter", json!({ "clear": true }));
    assert_eq!(cleared["active"], false);
    assert_eq!(cleared["count"], 0);
    assert!(run(&mut s, "view.filter", json!({ "taskStatus": "unknown" })).is_err());
}

#[test]
fn format_panels_and_home_catalogs() {
    let mut s = Session::blank_seeded(83);
    for (cmd, name) in [
        ("view.formatPanel.pitch", "pitch"),
        ("view.formatPanel.skeleton", "skeleton"),
        ("view.stickerPanel", "sticker"),
        ("view.illustrationPanel", "illustration"),
    ] {
        let on = ok(&mut s, cmd, json!({ "enabled": true }));
        assert_eq!(on["enabled"], true);
        assert_eq!(on["formatPanel"], name);
        let off = ok(&mut s, cmd, json!({ "enabled": false }));
        assert_eq!(off["enabled"], false);
    }
    assert!(!s.is_dirty());

    let all_tpl = ok(&mut s, "home.templates", json!({}));
    assert!(all_tpl["count"].as_u64().unwrap() >= 5);
    let swot = ok(&mut s, "home.templates", json!({ "query": "swot" }));
    assert_eq!(swot["count"], 1);

    let all_lib = ok(&mut s, "home.library", json!({}));
    assert!(all_lib["count"].as_u64().unwrap() >= 3);
    let retro = ok(&mut s, "home.library", json!({ "category": "研发" }));
    assert_eq!(retro["count"], 1);
}
