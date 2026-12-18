use super::*;

#[test]
fn window_management_and_quick_entry_commands() {
    let mut s = Session::blank_seeded(91);

    let tile = ok(&mut s, "window.tile", json!({ "mode": "left" }));
    assert_eq!(tile["mode"], "left");
    assert_eq!(tile["fullScreen"], false);
    assert!(run(&mut s, "window.tile", json!({ "mode": "diagonal" })).is_err());

    ok(&mut s, "file.newTab", json!({}));
    ok(&mut s, "file.newTab", json!({}));
    assert_eq!(s.tabs().count(), 3);

    let merged = ok(&mut s, "window.mergeAll", json!({}));
    assert_eq!(merged["merged"], true);
    assert_eq!(merged["tabBarVisible"], true);
    assert_eq!(merged["tabs"], 3);

    let sw = ok(&mut s, "window.switch", json!({ "index": 1 }));
    assert_eq!(sw["active"], 1);
    let sw_next = ok(&mut s, "window.switch", json!({ "direction": "next" }));
    assert_eq!(sw_next["active"], 2);
    assert!(run(&mut s, "window.switch", json!({ "index": 99 })).is_err());

    let detach = ok(
        &mut s,
        "window.tabMenu",
        json!({ "action": "moveToNewWindow" }),
    );
    assert_eq!(detach["windowRequested"], true);

    let closed_others = ok(
        &mut s,
        "window.tabMenu",
        json!({ "action": "closeOthers", "index": 1 }),
    );
    assert_eq!(closed_others["closedCount"], 2);
    assert_eq!(s.tabs().count(), 1);

    let qe = ok(
        &mut s,
        "app.openQuickEntry",
        json!({ "enabled": true, "draft": "灵感记录" }),
    );
    assert_eq!(qe["open"], true);
    assert_eq!(qe["draft"], "灵感记录");
    let qe_off = ok(&mut s, "app.openQuickEntry", json!({}));
    assert_eq!(qe_off["open"], false);
    assert!(!s.is_dirty());
}

#[test]
fn general_preferences_validate_and_persist() {
    let mut s = Session::blank_seeded(92);

    assert_eq!(
        ok(&mut s, "pref.toolbarEffect", json!({ "effect": "blur" }))["effect"],
        "blur"
    );
    assert!(run(&mut s, "pref.toolbarEffect", json!({ "effect": "neon" })).is_err());

    assert_eq!(
        ok(&mut s, "pref.language", json!({ "language": "zh-CN" }))["language"],
        "zh-CN"
    );
    assert!(run(&mut s, "pref.language", json!({ "language": "klingon" })).is_err());

    assert_eq!(
        ok(&mut s, "pref.weekStart", json!({ "day": "monday" }))["day"],
        "monday"
    );
    assert!(run(&mut s, "pref.weekStart", json!({ "day": "funday" })).is_err());

    assert_eq!(
        ok(&mut s, "pref.autoOpenAgent", json!({ "enabled": true }))["enabled"],
        true
    );
    assert_eq!(
        ok(&mut s, "pref.autoOpenAgent", json!({}))["enabled"],
        false
    );

    assert_eq!(
        ok(&mut s, "pref.spellCheck", json!({ "enabled": false }))["enabled"],
        false
    );
    assert_eq!(ok(&mut s, "pref.spellCheck", json!({}))["enabled"], true);
    assert!(!s.is_dirty());
}
