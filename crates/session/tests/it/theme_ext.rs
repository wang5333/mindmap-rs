use super::*;

#[test]
fn quick_entry_skeleton_color_and_custom_themes() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);

    let qe = ok(
        &mut s,
        "tools.quickEntry",
        json!({ "text": "灵感一\n灵感二" }),
    );
    assert_eq!(qe["count"], 2);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["children"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": r }))["children"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    let sk = ok(
        &mut s,
        "theme.skeleton",
        json!({ "skeleton": "mindMap-handDrawn" }),
    );
    assert_eq!(sk["handDrawn"], true);
    assert_eq!(sk["structure"], "org.xmind.ui.map.clockwise");
    ok(&mut s, "edit.undo", json!({}));

    let ct = ok(&mut s, "theme.colorTheme", json!({ "id": "bay" }));
    assert_eq!(ct["id"], "bay");
    assert_eq!(sheet_field(&s, 0, "theme").unwrap()["colorThemeId"], "bay");

    let smart = ok(
        &mut s,
        "theme.smartColorTheme",
        json!({ "seed": "#10B981" }),
    );
    assert_eq!(smart["colors"].as_array().unwrap().len(), 4);

    let created_color = ok(
        &mut s,
        "theme.createColorTheme",
        json!({
            "id": "my-palette",
            "name": "我的配色",
            "colors": ["#FFFFFF", "#111111", "#FF0000", "#00FF00", "#0000FF", "#FFAA00"]
        }),
    );
    assert_eq!(created_color["count"], 1);
    ok(&mut s, "theme.colorTheme", json!({ "id": "my-palette" }));
    assert_eq!(
        sheet_field(&s, 0, "theme").unwrap()["colorThemeId"],
        "my-palette"
    );

    let fav = ok(&mut s, "theme.favoriteColor", json!({ "id": "my-palette" }));
    assert_eq!(fav["favorited"], true);
    let unfav = ok(&mut s, "theme.favoriteColor", json!({ "id": "my-palette" }));
    assert_eq!(unfav["favorited"], false);

    let custom = ok(
        &mut s,
        "theme.customTheme",
        json!({ "id": "corp-dark", "name": "企业深色", "background": "#1E293B", "primaryColor": "#38BDF8" }),
    );
    assert_eq!(custom["applied"], true);

    let snap = ok(
        &mut s,
        "theme.createFromCurrent",
        json!({ "name": "当前快照" }),
    );
    assert_eq!(snap["count"], 2);

    let listed = ok(&mut s, "theme.customList", json!({}));
    assert_eq!(listed["count"], 2);
    let switched = ok(
        &mut s,
        "theme.customList",
        json!({ "applyId": "corp-dark" }),
    );
    assert_eq!(switched["applied"], "corp-dark");
    ok(&mut s, "edit.undo", json!({}));

    let prev = ok(
        &mut s,
        "theme.themeEditor.preview",
        json!({ "category": "boundary", "enabled": true, "properties": { "svg:fill": "#EEF2FF" } }),
    );
    assert_eq!(prev["category"], "boundary");
    assert_eq!(prev["enabled"], true);

    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(&mut ro, "tools.quickEntry", json!({ "text": "a" }))
            .unwrap_err()
            .code(),
        "read-only"
    );
    assert_eq!(
        run(
            &mut ro,
            "theme.skeleton",
            json!({ "skeleton": "logic-right" })
        )
        .unwrap_err()
        .code(),
        "read-only"
    );
}
