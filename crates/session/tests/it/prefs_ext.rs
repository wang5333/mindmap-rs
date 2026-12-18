use super::*;

#[test]
fn boolean_font_and_theme_change_preferences() {
    let mut s = Session::blank_seeded(101);

    for cmd in [
        "pref.quickEntryAtLogin",
        "pref.autoUpdate",
        "pref.usageStats",
        "pref.lastTheme",
        "pref.watermark",
    ] {
        let on = ok(&mut s, cmd, json!({ "enabled": true }));
        assert_eq!(on["enabled"], true);
        let toggled = ok(&mut s, cmd, json!({}));
        assert_eq!(toggled["enabled"], false);
    }

    assert_eq!(
        ok(&mut s, "pref.cjkFont", json!({ "font": "PingFang SC" }))["font"],
        "PingFang SC"
    );
    assert_eq!(
        ok(&mut s, "pref.cjkFont", json!({ "font": "" }))["font"],
        Value::Null
    );

    assert_eq!(
        ok(
            &mut s,
            "pref.themeChangeAction",
            json!({ "action": "keepCustom" })
        )["action"],
        "keepCustom"
    );
    assert!(run(&mut s, "pref.themeChangeAction", json!({ "action": "bad" })).is_err());

    let share = ok(
        &mut s,
        "pref.shareItems",
        json!({ "items": ["copyLink", "email"], "evernoteConnected": true }),
    );
    assert_eq!(share["items"], json!(["copyLink", "email"]));
    assert_eq!(share["evernoteConnected"], true);
    let toggled = ok(&mut s, "pref.shareItems", json!({ "toggle": "email" }));
    assert_eq!(toggled["items"], json!(["copyLink"]));
    assert!(!s.is_dirty());
}

#[test]
fn calendars_and_shortcuts_preferences() {
    let mut s = Session::blank_seeded(102);

    let list0 = ok(&mut s, "pref.calendars", json!({}));
    assert_eq!(list0["count"], 1);

    let created = ok(
        &mut s,
        "pref.calendars",
        json!({ "action": "create", "name": "研发排期" }),
    );
    let cal_id = created["calendar"]["id"].as_str().unwrap().to_string();
    assert_eq!(created["count"], 2);

    let dup = ok(
        &mut s,
        "pref.calendars",
        json!({ "action": "duplicate", "id": cal_id }),
    );
    assert_eq!(dup["count"], 3);

    let ren = ok(
        &mut s,
        "pref.calendars",
        json!({ "action": "rename", "id": cal_id, "name": "发布排期" }),
    );
    assert_eq!(ren["calendar"]["name"], "发布排期");

    let wd = ok(
        &mut s,
        "pref.calendars",
        json!({ "action": "setWorkingDays", "id": cal_id, "workingDays": [1, 2, 3, 4, 5, 6] }),
    );
    assert_eq!(wd["calendar"]["workingDays"], json!([1, 2, 3, 4, 5, 6]));

    let ex = ok(
        &mut s,
        "pref.calendars",
        json!({ "action": "setExceptions", "id": cal_id, "exceptions": [{"date": "2026-10-01", "working": false}] }),
    );
    assert_eq!(ex["calendar"]["exceptions"].as_array().unwrap().len(), 1);

    let del = ok(
        &mut s,
        "pref.calendars",
        json!({ "action": "delete", "id": cal_id }),
    );
    assert_eq!(del["count"], 2);

    let set_sc = ok(
        &mut s,
        "pref.shortcuts",
        json!({ "action": "set", "command": "topic.addChild", "shortcut": "⌘S" }),
    );
    assert!(
        set_sc["conflicts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "file.save")
    );

    let found = ok(
        &mut s,
        "pref.shortcuts",
        json!({ "action": "search", "query": "topic.addChild" }),
    );
    assert_eq!(found["items"][0]["shortcut"], "⌘S");
    assert_eq!(found["items"][0]["customized"], true);

    let reset_one = ok(
        &mut s,
        "pref.shortcuts",
        json!({ "action": "reset", "command": "topic.addChild" }),
    );
    assert_eq!(reset_one["reset"], true);

    ok(
        &mut s,
        "pref.shortcuts",
        json!({ "action": "set", "command": "topic.addChild", "shortcut": "⌥T" }),
    );
    let reset_all = ok(&mut s, "pref.shortcuts", json!({ "action": "resetAll" }));
    assert_eq!(reset_all["cleared"], 1);
    assert!(!s.is_dirty());
}
