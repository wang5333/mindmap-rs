use crate::*;

fn sheet_ext(s: &Session, sheet: usize, provider: &str) -> Option<Value> {
    sheet_field(s, sheet, "extensions")?
        .as_array()?
        .iter()
        .find(|e| e.get("provider").and_then(Value::as_str) == Some(provider))
        .and_then(|e| e.get("content").cloned())
}

#[test]
fn task_display_in_topic_and_global_settings_preserve_fields() {
    let mut s = Session::blank_seeded(301);

    // 默认 true，不传 enabled 切换为 false
    let r1 = ok(&mut s, "task.displayInTopic", json!({}));
    assert_eq!(r1["enabled"], false);
    assert_eq!(r1["changed"], true);
    assert_eq!(
        sheet_ext(&s, 0, "org.xmind.ui.task.settings").unwrap()["displayInTopic"],
        false
    );

    // 幂等
    assert_eq!(
        ok(&mut s, "task.displayInTopic", json!({ "enabled": false }))["changed"],
        false
    );

    // 全局任务设置保留 displayInTopic
    let g1 = ok(
        &mut s,
        "task.globalSettings",
        json!({ "skipNonWorkingDays": true, "hideCreator": true, "calendar": "研发日历" }),
    );
    assert_eq!(g1["changed"], true);
    let ext = sheet_ext(&s, 0, "org.xmind.ui.task.settings").unwrap();
    assert_eq!(ext["displayInTopic"], false);
    assert_eq!(ext["skipNonWorkingDays"], true);
    assert_eq!(ext["hideCreator"], true);
    assert_eq!(ext["calendar"], "研发日历");

    // 空参数拒绝
    assert!(run(&mut s, "task.globalSettings", json!({})).is_err());

    ok(&mut s, "edit.undo", json!({}));
    assert!(
        sheet_ext(&s, 0, "org.xmind.ui.task.settings")
            .unwrap()
            .get("skipNonWorkingDays")
            .is_none()
    );
}

#[test]
fn task_working_days_and_exceptions_validation() {
    let mut s = Session::blank_seeded(302);
    let res = ok(
        &mut s,
        "task.workingDays",
        json!({
            "name": "标准周",
            "workingDays": [5, 1, 2, 3, 4, 1],
            "exceptions": [
                { "date": "2026-05-01", "working": false, "repeat": "yearly" }
            ]
        }),
    );
    assert_eq!(res["changed"], true);
    let cal = sheet_ext(&s, 0, "org.xmind.ui.task.calendar").unwrap();
    assert_eq!(cal["name"], "标准周");
    assert_eq!(cal["workingDays"], json!([1, 2, 3, 4, 5]));
    assert_eq!(
        cal["exceptions"],
        json!([{ "date": "2026-05-01", "working": false, "repeat": "yearly" }])
    );

    // 非法星期与重复周期拒绝
    assert!(run(&mut s, "task.workingDays", json!({ "workingDays": [7] })).is_err());
    assert!(
        run(
            &mut s,
            "task.workingDays",
            json!({ "exceptions": [{ "date": "2026-01-01", "working": false, "repeat": "hourly" }] })
        )
        .is_err()
    );

    ok(&mut s, "edit.undo", json!({}));
    assert!(sheet_ext(&s, 0, "org.xmind.ui.task.calendar").is_none());
}

#[test]
fn map_watermark_set_update_and_clear() {
    let mut s = Session::blank_seeded(303);
    let r1 = ok(
        &mut s,
        "map.watermark",
        json!({
            "kind": "text",
            "text": "内部资料",
            "fontFamily": "PingFang SC",
            "fontSize": 24,
            "color": "#333333",
            "opacity": 0.25,
            "rotation": -30,
            "scale": 1.2,
            "density": "sparse"
        }),
    );
    assert_eq!(r1["changed"], true);
    let wm = sheet_ext(&s, 0, "org.xmind.ui.watermark").unwrap();
    assert_eq!(wm["text"], "内部资料");
    assert_eq!(wm["density"], "sparse");
    assert_eq!(wm["opacity"], 0.25);

    // 非法范围拒绝
    assert!(run(&mut s, "map.watermark", json!({ "opacity": 1.5 })).is_err());
    assert!(run(&mut s, "map.watermark", json!({ "color": "red" })).is_err());
    assert!(run(&mut s, "map.watermark", json!({ "density": "ultra" })).is_err());

    // 关闭移除扩展
    let off = ok(&mut s, "map.watermark", json!({ "enabled": false }));
    assert_eq!(off["changed"], true);
    assert!(sheet_ext(&s, 0, "org.xmind.ui.watermark").is_none());

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        sheet_ext(&s, 0, "org.xmind.ui.watermark").unwrap()["text"],
        "内部资料"
    );
}

#[test]
fn map_global_font_and_branch_line_width() {
    let mut s = Session::blank_seeded(304);
    ok(&mut s, "map.globalFont", json!({ "value": "Inter" }));
    assert_eq!(
        sheet_field(&s, 0, "style").unwrap()["properties"]["fo:font-family"],
        "Inter"
    );

    // 空字符串清除
    ok(&mut s, "map.globalFont", json!({ "value": "" }));
    assert!(sheet_field(&s, 0, "style").is_none());

    // 分支线粗细 + 渐细
    ok(
        &mut s,
        "map.branchLineWidth",
        json!({ "value": "thick", "tapered": true }),
    );
    let props = &sheet_field(&s, 0, "style").unwrap()["properties"];
    assert_eq!(props["line-width"], "4pt");
    assert_eq!(props["line-tapered"], "tapered");

    assert!(run(&mut s, "map.branchLineWidth", json!({ "value": "-2pt" })).is_err());

    ok(&mut s, "edit.undo", json!({}));
    assert!(sheet_field(&s, 0, "style").is_none());
}

#[test]
fn map_switches_uniform_free_hand_drawn_and_boundary_title() {
    let mut s = Session::blank_seeded(305);

    // uniformLength
    assert_eq!(ok(&mut s, "map.uniformLength", json!({}))["enabled"], true);
    assert_eq!(sheet_field(&s, 0, "uniformTopicWidth"), Some(json!(true)));
    assert_eq!(
        ok(&mut s, "map.uniformLength", json!({ "enabled": false }))["enabled"],
        false
    );
    assert!(sheet_field(&s, 0, "uniformTopicWidth").is_none());

    // freeBranch
    assert_eq!(ok(&mut s, "map.freeBranch", json!({}))["enabled"], true);
    assert_eq!(sheet_field(&s, 0, "topicPositioning"), Some(json!("free")));
    assert_eq!(ok(&mut s, "map.freeBranch", json!({}))["enabled"], false);
    assert!(sheet_field(&s, 0, "topicPositioning").is_none());

    // handDrawn
    assert_eq!(ok(&mut s, "map.handDrawn", json!({}))["enabled"], true);
    assert_eq!(
        sheet_field(&s, 0, "style").unwrap()["properties"]["line-pattern"],
        "handdrawn-solid"
    );
    assert_eq!(ok(&mut s, "map.handDrawn", json!({}))["enabled"], false);
    assert!(sheet_field(&s, 0, "style").is_none());

    // showBoundaryTitle（默认 true，切换为 false 写入 false，再切回 true 删除）
    assert_eq!(
        ok(&mut s, "map.showBoundaryTitle", json!({}))["enabled"],
        false
    );
    assert_eq!(sheet_field(&s, 0, "showBoundaryTitle"), Some(json!(false)));
    assert_eq!(
        ok(&mut s, "map.showBoundaryTitle", json!({}))["enabled"],
        true
    );
    assert!(sheet_field(&s, 0, "showBoundaryTitle").is_none());
}
