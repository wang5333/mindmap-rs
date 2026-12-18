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

// ==================== P1 批次：任务显示、全局设置、工作日历（W3） ====================

fn layout_of(s: &Session) -> mm_layout::SheetLayout {
    mm_layout::layout_sheet(
        s.doc(),
        0,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .unwrap()
}

#[test]
fn p1_task_display_in_topic_drives_layout_rows() {
    let mut s = Session::blank_seeded(8301);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "排期任务");
    ok(
        &mut s,
        "insert.task",
        json!({
            "topic": t, "start": 4 * 86_400_000u64, "due": 6 * 86_400_000u64 - 1,
            "progress": 40, "creator": "创建者X",
            "assignees": ["执行人Y"]
        }),
    );

    // 默认显示：布局输出任务行（真实几何与文本）
    let layout = layout_of(&s);
    let key = s.doc().find(&t).unwrap();
    let node = layout.nodes.iter().find(|n| n.topic == key).unwrap();
    let row = node.task.as_ref().expect("默认应输出任务信息行");
    assert!(row.text.contains("01-05"), "任务行含开始日期：{}", row.text);
    assert!(row.text.contains("40%"), "任务行含进度：{}", row.text);
    assert!(row.text.contains("执行人Y"), "任务行含负责人：{}", row.text);
    assert!(row.rect.y > 0.0 && row.rect.w > 0.0, "任务行有真实几何");
    // SVG 导出含任务行文本
    let svg = mm_export::svg(s.doc(), &layout);
    assert!(svg.contains("class=\"task-row\""), "SVG 含任务行元素");

    // 关闭后布局不再输出任务行
    ok(&mut s, "task.displayInTopic", json!({ "enabled": false }));
    let layout2 = layout_of(&s);
    let node2 = layout2.nodes.iter().find(|n| n.topic == key).unwrap();
    assert!(node2.task.is_none(), "关闭后不输出任务行");
    // 画布字段用原版 topicTasksDisplay
    assert_eq!(
        sheet_field(&s, 0, "topicTasksDisplay"),
        Some(json!("none")),
        "关闭状态写入原版画布字段"
    );
    // 撤销恢复
    ok(&mut s, "edit.undo", json!({}));
    let layout3 = layout_of(&s);
    let node3 = layout3.nodes.iter().find(|n| n.topic == key).unwrap();
    assert!(node3.task.is_some(), "撤销后任务行恢复");
}

#[test]
fn p1_task_global_settings_hide_creator_in_layout() {
    let mut s = Session::blank_seeded(8302);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "带创建者");
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": t, "creator": "张三", "start": 4 * 86_400_000u64, "due": 4 * 86_400_000u64 + 86_400_000u64 - 1 }),
    );
    let layout = layout_of(&s);
    let key = s.doc().find(&t).unwrap();
    let before = layout
        .nodes
        .iter()
        .find(|n| n.topic == key)
        .unwrap()
        .task
        .clone();
    assert!(before.unwrap().text.contains("张三"), "默认显示创建者");

    ok(
        &mut s,
        "task.globalSettings",
        json!({ "hideCreator": true }),
    );
    let layout2 = layout_of(&s);
    let after = layout2
        .nodes
        .iter()
        .find(|n| n.topic == key)
        .unwrap()
        .task
        .clone();
    let text = after.unwrap().text;
    assert!(
        !text.contains("张三"),
        "隐藏创建者后任务行不含创建者：{text}"
    );
    assert_eq!(
        sheet_field(&s, 0, "topicTasksCreatorVisibility"),
        Some(json!("hidden")),
        "隐藏状态写入原版画布字段"
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(sheet_field(&s, 0, "topicTasksCreatorVisibility"), None);
}

#[test]
fn p1_task_skip_non_working_days_reschedules_over_weekend() {
    let mut s = Session::blank_seeded(8303);
    let r = root(&mut s, 0);
    let pred = add(&mut s, &r, "周五完成的前置");
    let succ = add(&mut s, &r, "跨周末的后续");
    // day 8 = 1970-01-09 周五。前置周五截止（当天末），后续原本排在周六。
    let fri_end = 8u64 * 86_400_000 + 86_400_000 - 1; // 周五 23:59:59.999
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": pred, "start": 8u64 * 86_400_000, "due": fri_end }),
    );
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": succ, "start": 8u64 * 86_400_000, "due": fri_end }),
    );
    // 周一到周五工作日 + 跳过非工作日
    ok(
        &mut s,
        "task.workingDays",
        json!({ "workingDays": [1, 2, 3, 4, 5], "name": "标准周" }),
    );
    ok(
        &mut s,
        "task.globalSettings",
        json!({ "skipNonWorkingDays": true }),
    );

    ok(
        &mut s,
        "task.dependency",
        json!({ "topic": succ, "target": pred }),
    );
    let content = ok(
        &mut s,
        "insert.task",
        json!({ "topic": succ, "panel": true }),
    );
    let _ = content;
    let ext = {
        let arr = field(&s, &succ, "extensions").unwrap();
        arr.as_array()
            .unwrap()
            .iter()
            .find(|e| e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task"))
            .unwrap()
            .get("content")
            .cloned()
            .unwrap()
    };
    let start_day = ext["start"].as_u64().unwrap() / 86_400_000;
    // 周六(day9)/周日(day10)不是工作日：后续开始必须落在周一(day11)
    assert_eq!(
        start_day, 11,
        "跳过非工作日：后续开始顺推到周一，实际 day {start_day}"
    );

    // 关闭跳过后新建一对任务：后续紧贴前置截止（周六开工），不跳工作日
    ok(
        &mut s,
        "task.globalSettings",
        json!({ "skipNonWorkingDays": false }),
    );
    assert_eq!(
        sheet_field(&s, 0, "nonWorkingDaysSkipping"),
        None,
        "关闭跳过后原版画布字段被移除"
    );
    let pred2 = add(&mut s, &r, "前置二");
    let succ2 = add(&mut s, &r, "后续二");
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": pred2, "start": 8u64 * 86_400_000, "due": fri_end }),
    );
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": succ2, "start": 8u64 * 86_400_000, "due": fri_end }),
    );
    ok(
        &mut s,
        "task.dependency",
        json!({ "topic": succ2, "target": pred2 }),
    );
    let arr2 = field(&s, &succ2, "extensions").unwrap();
    let content2 = arr2
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task"))
        .unwrap()
        .get("content")
        .cloned()
        .unwrap();
    assert_eq!(
        content2["start"].as_u64().unwrap(),
        fri_end + 1,
        "关闭跳过后后续紧贴前置截止（周六开工），不跳工作日"
    );
}

#[test]
fn p1_task_working_days_exception_rules_affect_scheduling() {
    let mut s = Session::blank_seeded(8304);
    let r = root(&mut s, 0);
    let pred = add(&mut s, &r, "前置");
    let succ = add(&mut s, &r, "后续");
    // 1970-01-05 周一(day4) 到 1970-01-07 周三(day6)
    let mon = 4u64 * 86_400_000;
    let wed_end = 6u64 * 86_400_000 + 86_400_000 - 1;
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": pred, "start": mon, "due": wed_end }),
    );
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": succ, "start": mon, "due": wed_end }),
    );

    // 周中假期：1970-01-08 周四 每年都是非工作日（yearly 例外）
    ok(
        &mut s,
        "task.workingDays",
        json!({
            "workingDays": [0, 1, 2, 3, 4, 5, 6],
            "exceptions": [{ "date": "1970-01-08", "working": false, "repeat": "yearly" }]
        }),
    );
    ok(
        &mut s,
        "task.globalSettings",
        json!({ "skipNonWorkingDays": true }),
    );
    ok(
        &mut s,
        "task.dependency",
        json!({ "topic": succ, "target": pred }),
    );
    let arr = field(&s, &succ, "extensions").unwrap();
    let content = arr
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task"))
        .unwrap()
        .get("content")
        .cloned()
        .unwrap();
    let start_day = content["start"].as_u64().unwrap() / 86_400_000;
    // 周四(day7)是节假日：后续开始应顺推到周五(day8)
    assert_eq!(
        start_day, 8,
        "年度例外：节假日周四被跳过，实际 day {start_day}"
    );
}

#[test]
fn p1_task_working_days_import_export_ics() {
    let dir = TempDir::new("p1-ics");
    let mut s = Session::blank_seeded(8305);
    // 手工构造一份最小 ICS：两个假期事件
    let ics_content = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
        BEGIN:VEVENT\r\nUID:holiday-1\r\nDTSTART;VALUE=DATE:20260501\r\nSUMMARY:劳动节\r\nEND:VEVENT\r\n\
        BEGIN:VEVENT\r\nUID:holiday-2\r\nDTSTART;VALUE=DATE:20261001\r\nSUMMARY:国庆节\r\nEND:VEVENT\r\n\
        END:VCALENDAR\r\n";
    let import_path = dir.path("holidays.ics");
    std::fs::write(&import_path, ics_content).unwrap();

    let res = ok(
        &mut s,
        "task.workingDays",
        json!({ "importIcs": import_path, "workingDays": [1, 2, 3, 4, 5] }),
    );
    assert_eq!(res["imported"], 2, "导入两条假期事件");
    let arr = sheet_field(&s, 0, "extensions").unwrap();
    let cal = arr
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task.calendar"))
        .unwrap()
        .get("content")
        .cloned()
        .unwrap();
    let exceptions = cal["exceptions"].as_array().unwrap();
    assert!(
        exceptions
            .iter()
            .any(|e| e["date"] == "2026-05-01" && e["working"] == false),
        "例外规则含劳动节：{exceptions:?}"
    );

    // 保存为日历：导出 ICS 并真实读回验证内容
    let export_path = dir.path("exported.ics");
    let out = ok(
        &mut s,
        "task.workingDays",
        json!({ "exportIcs": export_path }),
    );
    assert_eq!(out["exported"].as_u64().unwrap(), 2);
    let written = std::fs::read_to_string(&export_path).unwrap();
    assert!(written.contains("BEGIN:VCALENDAR"), "导出是合法 ICS 开头");
    assert!(written.contains("20260501"), "导出含劳动节日期");
    assert!(written.contains("SUMMARY"), "导出含事件摘要");

    // 损坏 ICS 拒绝且不留半次修改
    let bad_path = dir.path("bad.ics");
    std::fs::write(&bad_path, "这不是日历文件").unwrap();
    assert!(
        run(&mut s, "task.workingDays", json!({ "importIcs": bad_path })).is_err(),
        "损坏 ICS 必须拒绝"
    );
}

#[test]
fn p1_task_highlight_writes_marker_and_exports() {
    let mut s = Session::blank_seeded(8306);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "已完成任务");
    let b = add(&mut s, &r, "未完成任务");
    ok(&mut s, "insert.todo", json!({ "topic": a }));
    ok(&mut s, "todo.check", json!({ "topic": a }));
    ok(&mut s, "insert.task", json!({ "topic": b }));

    // highlight 返回匹配集合并把样式标记落到画布（真实导出）
    let res = ok(&mut s, "task.highlight", json!({ "filter": "done" }));
    assert_eq!(res["topics"], json!([a]));
    assert_eq!(res["marked"], true, "标记真实写入画布");

    let arr = sheet_field(&s, 0, "extensions").expect("画布扩展存在");
    let hl = arr
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task.highlight"))
        .expect("highlight 扩展已写入")
        .get("content")
        .cloned()
        .unwrap();
    assert_eq!(hl["filter"], "done");
    assert_eq!(hl["topics"], json!([a]));

    // 布局输出高亮标记，SVG 导出高亮元素
    let layout = layout_of(&s);
    let key_a = s.doc().find(&a).unwrap();
    let key_b = s.doc().find(&b).unwrap();
    let node_a = layout.nodes.iter().find(|n| n.topic == key_a).unwrap();
    let node_b = layout.nodes.iter().find(|n| n.topic == key_b).unwrap();
    assert!(node_a.highlighted, "已完成主题被高亮");
    assert!(!node_b.highlighted, "未完成主题不在 done 集合");
    let svg = mm_export::svg(s.doc(), &layout);
    assert!(svg.contains("class=\"task-highlight\""), "SVG 含高亮元素");

    // 换成 todo：集合更新且可撤销
    ok(&mut s, "task.highlight", json!({ "filter": "todo" }));
    let layout2 = layout_of(&s);
    let node_a2 = layout2.nodes.iter().find(|n| n.topic == key_a).unwrap();
    let node_b2 = layout2.nodes.iter().find(|n| n.topic == key_b).unwrap();
    assert!(!node_a2.highlighted);
    assert!(node_b2.highlighted);
    ok(&mut s, "edit.undo", json!({}));
    let arr2 = sheet_field(&s, 0, "extensions").unwrap();
    let hl2 = arr2
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task.highlight"))
        .unwrap()
        .get("content")
        .cloned()
        .unwrap();
    assert_eq!(hl2["topics"], json!([a]), "撤销后高亮集合还原为 done");
}

#[test]
fn p1_ics_rrule_count_until_exdate_hit_logic() {
    // 日期参考：day4=1970-01-05周一，day7=周四，day8=周五，day15=01-16周五，
    // day18=01-19周一，day22=01-23周五，day25=01-26周一，day29=01-30周五，day32=02-02周一。
    let dir = TempDir::new("p1-ics-advanced");
    let mut s = Session::blank_seeded(8307);
    let r = root(&mut s, 0);

    let task_start_day = |s: &Session, topic: &str| -> u64 {
        let arr = field(s, topic, "extensions").unwrap();
        arr.as_array()
            .unwrap()
            .iter()
            .find(|e| e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task"))
            .unwrap()
            .get("content")
            .cloned()
            .unwrap()["start"]
            .as_u64()
            .unwrap()
            / 86_400_000
    };
    let calendar_ext = |s: &Session| -> Value {
        let arr = sheet_field(s, 0, "extensions").unwrap();
        arr.as_array()
            .unwrap()
            .iter()
            .find(|e| {
                e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task.calendar")
            })
            .unwrap()
            .get("content")
            .cloned()
            .unwrap()
    };

    // ---- COUNT=3：锚定 day4 周一，daily 前三次(day4/5/6)是假期，day7 周四恢复工作日 ----
    let ics_count = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
        BEGIN:VEVENT\r\nUID:count-test\r\nDTSTART;VALUE=DATE:19700105\r\n\
        RRULE:FREQ=DAILY;COUNT=3\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let count_path = dir.path("count.ics");
    std::fs::write(&count_path, ics_count).unwrap();
    ok(
        &mut s,
        "task.workingDays",
        json!({ "workingDays": [1, 2, 3, 4, 5], "importIcs": count_path }),
    );
    let pred = add(&mut s, &r, "前置COUNT");
    let succ = add(&mut s, &r, "后续COUNT");
    let sun_end = 3u64 * 86_400_000 + 86_400_000 - 1;
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": pred, "start": 3u64 * 86_400_000, "due": sun_end }),
    );
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": succ, "start": 3u64 * 86_400_000, "due": sun_end }),
    );
    ok(
        &mut s,
        "task.globalSettings",
        json!({ "skipNonWorkingDays": true }),
    );
    ok(
        &mut s,
        "task.dependency",
        json!({ "topic": succ, "target": pred }),
    );
    assert_eq!(
        task_start_day(&s, &succ),
        7,
        "COUNT=3：day4/5/6 假期占用，day7 恢复工作日（周一到周五工作周）"
    );

    // ---- UNTIL=19700126：weekly 周一假期到 day25 为止 ----
    let ics_until = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
        BEGIN:VEVENT\r\nUID:until-test\r\nDTSTART;VALUE=DATE:19700105\r\n\
        RRULE:FREQ=WEEKLY;UNTIL=19700126\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let until_path = dir.path("until.ics");
    std::fs::write(&until_path, ics_until).unwrap();
    ok(&mut s, "task.workingDays", json!({ "exceptions": [] }));
    ok(
        &mut s,
        "task.workingDays",
        json!({ "importIcs": until_path }),
    );
    let exc = calendar_ext(&s)["exceptions"][0].clone();
    assert_eq!(exc["date"], "1970-01-05");
    assert_eq!(exc["repeat"], "weekly");
    assert_eq!(exc["until"], "1970-01-26", "UNTIL 解析为 ISO 日期存储");

    // 命中验证 A：前置 day22(01-23周五) 截止 → 周末非工作日 + day25 周一假期(UNTIL 内)
    //   → 后续落在 day26 周二
    let pred_a = add(&mut s, &r, "前置A");
    let succ_a = add(&mut s, &r, "后续A");
    let fri_a_end = 22u64 * 86_400_000 + 86_400_000 - 1;
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": pred_a, "start": 22u64 * 86_400_000, "due": fri_a_end }),
    );
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": succ_a, "start": 22u64 * 86_400_000, "due": fri_a_end }),
    );
    ok(
        &mut s,
        "task.dependency",
        json!({ "topic": succ_a, "target": pred_a }),
    );
    assert_eq!(
        task_start_day(&s, &succ_a),
        26,
        "UNTIL 内：day25 周一仍是假期，后续落周二 day26"
    );

    // 命中验证 B：前置 day29(01-30周五) 截止 → UNTIL 已过，day32 周一不再是假期
    let pred_b = add(&mut s, &r, "前置B");
    let succ_b = add(&mut s, &r, "后续B");
    let fri_b_end = 29u64 * 86_400_000 + 86_400_000 - 1;
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": pred_b, "start": 29u64 * 86_400_000, "due": fri_b_end }),
    );
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": succ_b, "start": 29u64 * 86_400_000, "due": fri_b_end }),
    );
    ok(
        &mut s,
        "task.dependency",
        json!({ "topic": succ_b, "target": pred_b }),
    );
    assert_eq!(
        task_start_day(&s, &succ_b),
        32,
        "UNTIL 过期后：day32 周一恢复工作日"
    );

    // ---- EXDATE=19700119：weekly 周一假期但 day18(01-19周一) 被排除 → 当天恢复工作 ----
    // 对照组：无 EXDATE 的同频率规则，day18 是假期 → 落 day19。
    let ics_exdate = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
        BEGIN:VEVENT\r\nUID:exdate-test\r\nDTSTART;VALUE=DATE:19700105\r\n\
        RRULE:FREQ=WEEKLY\r\nEXDATE;VALUE=DATE:19700119\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let exdate_path = dir.path("exdate.ics");
    std::fs::write(&exdate_path, ics_exdate).unwrap();
    ok(&mut s, "task.workingDays", json!({ "exceptions": [] }));
    ok(
        &mut s,
        "task.workingDays",
        json!({ "importIcs": exdate_path }),
    );
    assert_eq!(
        calendar_ext(&s)["exceptions"][0]["excludeDates"],
        json!(["1970-01-19"]),
        "EXDATE 解析为排除日期存储"
    );
    let pred_c = add(&mut s, &r, "前置C");
    let succ_c = add(&mut s, &r, "后续C");
    let fri_c_end = 15u64 * 86_400_000 + 86_400_000 - 1;
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": pred_c, "start": 15u64 * 86_400_000, "due": fri_c_end }),
    );
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": succ_c, "start": 15u64 * 86_400_000, "due": fri_c_end }),
    );
    ok(
        &mut s,
        "task.dependency",
        json!({ "topic": succ_c, "target": pred_c }),
    );
    assert_eq!(
        task_start_day(&s, &succ_c),
        18,
        "EXDATE 排除 day18 周一假期：后续落周一 day18（该次假期被豁免）"
    );

    // 对照组：无 EXDATE 的同频率 weekly 规则 → day18 周一假期生效，落 day19 周二
    let ics_no_exdate = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
        BEGIN:VEVENT\r\nUID:noex-test\r\nDTSTART;VALUE=DATE:19700105\r\n\
        RRULE:FREQ=WEEKLY\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let noex_path = dir.path("noex.ics");
    std::fs::write(&noex_path, ics_no_exdate).unwrap();
    ok(&mut s, "task.workingDays", json!({ "exceptions": [] }));
    ok(
        &mut s,
        "task.workingDays",
        json!({ "importIcs": noex_path }),
    );
    let pred_d = add(&mut s, &r, "前置D");
    let succ_d = add(&mut s, &r, "后续D");
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": pred_d, "start": 15u64 * 86_400_000, "due": fri_c_end }),
    );
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": succ_d, "start": 15u64 * 86_400_000, "due": fri_c_end }),
    );
    ok(
        &mut s,
        "task.dependency",
        json!({ "topic": succ_d, "target": pred_d }),
    );
    assert_eq!(
        task_start_day(&s, &succ_d),
        19,
        "对照组（无 EXDATE）：day18 周一假期生效，后续落周二 day19"
    );

    // ---- 手工例外参数的 count/until/excludeDates 校验 ----
    assert!(
        run(
            &mut s,
            "task.workingDays",
            json!({ "exceptions": [{ "date": "2026-01-01", "working": false, "until": "不是日期" }] })
        )
        .is_err(),
        "非法 until 必须拒绝"
    );
    assert!(
        run(
            &mut s,
            "task.workingDays",
            json!({ "exceptions": [{ "date": "2026-01-01", "working": false, "excludeDates": ["2026-13-45"] }] })
        )
        .is_err(),
        "非法 excludeDates 必须拒绝"
    );
    assert!(
        run(
            &mut s,
            "task.workingDays",
            json!({ "exceptions": [{ "date": "2026-01-01", "working": false, "count": 0 }] })
        )
        .is_err(),
        "count 为 0 必须拒绝"
    );
}

#[test]
fn p1_ics_export_serializes_count_until_exdate_roundtrip() {
    let dir = TempDir::new("p1-ics-roundtrip");
    let mut s = Session::blank_seeded(8308);
    ok(
        &mut s,
        "task.workingDays",
        json!({
            "workingDays": [1, 2, 3, 4, 5],
            "exceptions": [{
                "date": "2026-05-01", "working": false, "repeat": "weekly",
                "count": 8, "until": "2026-12-31", "excludeDates": ["2026-05-08"]
            }]
        }),
    );
    let export_path = dir.path("full.ics");
    ok(
        &mut s,
        "task.workingDays",
        json!({ "exportIcs": export_path }),
    );
    let written = std::fs::read_to_string(&export_path).unwrap();
    assert!(written.contains("COUNT=8"), "导出含 COUNT：{written}");
    assert!(
        written.contains("UNTIL=20261231"),
        "导出含 UNTIL：{written}"
    );
    assert!(written.contains("EXDATE"), "导出含 EXDATE 行：{written}");
    assert!(written.contains("20260508"), "导出含排除日期：{written}");

    // 完整往返：导入刚导出的文件，命中语义保持一致
    let mut s2 = Session::blank_seeded(8309);
    ok(
        &mut s2,
        "task.workingDays",
        json!({ "workingDays": [1, 2, 3, 4, 5], "importIcs": export_path }),
    );
    let arr = sheet_field(&s2, 0, "extensions").unwrap();
    let cal = arr
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task.calendar"))
        .unwrap()
        .get("content")
        .cloned()
        .unwrap();
    let exc = &cal["exceptions"][0];
    assert_eq!(exc["repeat"], "weekly", "往返保留频率");
    assert_eq!(exc["count"], 8, "往返保留 COUNT");
    assert_eq!(exc["until"], "2026-12-31", "往返保留 UNTIL");
    assert_eq!(
        exc["excludeDates"],
        json!(["2026-05-08"]),
        "往返保留 EXDATE"
    );
}

#[test]
fn p1_task_sheet_settings_roundtrip_through_xmind_package() {
    // 规格核心要求：原版字段与扩展必须随真实 .xmind 包往返。
    let dir = TempDir::new("p1-task-sheet-roundtrip");
    let mut s = Session::blank_seeded(8310);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "往返任务");
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": t, "start": 4u64 * 86_400_000, "due": 5u64 * 86_400_000 - 1 }),
    );
    ok(&mut s, "task.displayInTopic", json!({ "enabled": true }));
    ok(
        &mut s,
        "task.globalSettings",
        json!({ "skipNonWorkingDays": true, "hideCreator": true }),
    );
    ok(
        &mut s,
        "task.workingDays",
        json!({
            "workingDays": [1, 2, 3, 4, 5],
            "name": "往返日历",
            "exceptions": [{ "date": "2026-10-01", "working": false, "repeat": "yearly", "count": 5, "until": "2030-10-01" }]
        }),
    );
    ok(&mut s, "insert.todo", json!({ "topic": t }));
    ok(&mut s, "todo.check", json!({ "topic": t }));
    ok(&mut s, "task.highlight", json!({ "filter": "done" }));

    let path = dir.path("task-sheet.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": path }));
    let reopened = Session::open(std::path::Path::new(&path)).unwrap();

    // 原版画布字段往返
    let sheet0 = &reopened.doc().sheets()[0];
    assert_eq!(
        sheet0
            .extra
            .get("nonWorkingDaysSkipping")
            .and_then(Value::as_str),
        Some("skip"),
        "nonWorkingDaysSkipping 随包往返"
    );
    assert_eq!(
        sheet0
            .extra
            .get("topicTasksCreatorVisibility")
            .and_then(Value::as_str),
        Some("hidden"),
        "topicTasksCreatorVisibility 随包往返"
    );
    // 画布扩展往返：日历与 highlight
    let exts = sheet0
        .extra
        .get("extensions")
        .and_then(Value::as_array)
        .expect("画布扩展随包往返");
    let cal = exts
        .iter()
        .find(|e| e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task.calendar"))
        .and_then(|e| e.get("content").cloned())
        .expect("日历扩展往返");
    assert_eq!(cal["name"], "往返日历");
    assert_eq!(cal["exceptions"][0]["count"], 5, "例外 count 往返");
    assert_eq!(
        cal["exceptions"][0]["until"], "2030-10-01",
        "例外 until 往返"
    );
    let hl = exts
        .iter()
        .find(|e| e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task.highlight"))
        .and_then(|e| e.get("content").cloned())
        .expect("highlight 扩展往返");
    assert_eq!(hl["filter"], "done");
    assert_eq!(hl["topics"], json!([t]), "highlight 主题集合往返");
}
