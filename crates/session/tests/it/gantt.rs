use super::*;

#[test]
fn gantt_open_columns_and_navigate() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let t1 = add(&mut s, &r, "需求评审");
    let t2 = add(&mut s, &r, "开发实现");
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": t1, "progress": 20 }),
    );
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": t2, "progress": 50 }),
    );

    // gantt.open
    let v = ok(&mut s, "gantt.open", json!({}));
    assert_eq!(v["enabled"], true);
    assert_eq!(v["rows"].as_array().unwrap().len(), 2);
    assert!(s.view().gantt_open);

    // gantt.columns
    let v = ok(
        &mut s,
        "gantt.columns",
        json!({ "columns": ["title", "start", "due", "progress"] }),
    );
    assert_eq!(v["columns"], json!(["title", "start", "due", "progress"]));
    assert!(run(&mut s, "gantt.columns", json!({ "columns": ["unknown"] })).is_err());

    // gantt.navigate 移动与全选
    let v = ok(
        &mut s,
        "gantt.navigate",
        json!({ "row": 0, "column": "title", "direction": "down" }),
    );
    assert_eq!(v["row"], 1);
    assert_eq!(v["topic"], t2);

    let v = ok(
        &mut s,
        "gantt.navigate",
        json!({ "row": 0, "column": "title", "direction": "right" }),
    );
    assert_eq!(v["column"], "start");

    let v = ok(&mut s, "gantt.navigate", json!({ "selectAll": true }));
    assert_eq!(v["selectedTopics"], json!([t1, t2]));
}

#[test]
fn gantt_edit_quick_edit_and_panel() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "原始任务");

    // gantt.edit
    let v = ok(
        &mut s,
        "gantt.edit",
        json!({
            "topic": t,
            "title": "重构引擎",
            "start": 1_700_000_000_000u64,
            "due": 1_700_086_400_000u64,
            "duration": 86_400_000u64,
            "progress": 40,
            "priority": 2,
            "status": "todo"
        }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(
        ok(&mut s, "topic.get", json!({ "topic": t }))["title"],
        "重构引擎"
    );

    // gantt.quickEditDuration（增量 +1 天）
    let v = ok(
        &mut s,
        "gantt.quickEditDuration",
        json!({ "topic": t, "delta": 86_400_000i64 }),
    );
    assert_eq!(v["duration"], 172_800_000u64);
    assert_eq!(v["task"]["due"], 1_700_172_800_000u64);

    // gantt.quickEditStart（平移 +1 天，保持 2 天时长）
    let v = ok(
        &mut s,
        "gantt.quickEditStart",
        json!({ "topic": t, "delta": 86_400_000i64 }),
    );
    assert_eq!(v["start"], 1_700_086_400_000u64);
    assert_eq!(v["task"]["due"], 1_700_259_200_000u64);

    // gantt.editByPanel（含负责人）
    let v = ok(
        &mut s,
        "gantt.editByPanel",
        json!({
            "topic": t,
            "assignees": ["张三", "李四"],
            "progress": 80,
            "status": "todo"
        }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["task"]["assignees"], json!(["张三", "李四"]));
    assert_eq!(v["task"]["progress"], 0.8);
}

#[test]
fn gantt_link_tasks_and_summary_task() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let parent = add(&mut s, &r, "阶段一");
    let c1 = add(&mut s, &parent, "设计");
    let c2 = add(&mut s, &parent, "编码");

    ok(
        &mut s,
        "gantt.edit",
        json!({ "topic": c1, "start": 1000u64, "due": 3000u64, "progress": 100 }),
    );
    ok(
        &mut s,
        "gantt.edit",
        json!({ "topic": c2, "start": 3000u64, "due": 7000u64, "progress": 50 }),
    );

    // gantt.linkTasks 串联 c1 -> c2
    let v = ok(
        &mut s,
        "gantt.linkTasks",
        json!({ "from": c1, "to": c2, "type": "FS" }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["dependencies"], json!([{ "id": c1, "type": "FS" }]));

    // gantt.summaryTask 汇总 parent
    let v = ok(&mut s, "gantt.summaryTask", json!({ "topic": parent }));
    assert_eq!(v["start"], 1000u64);
    assert_eq!(v["due"], 7000u64);
    assert_eq!(v["duration"], 6000u64);
    assert_eq!(v["progress"], 0.75);
    assert_eq!(v["task"]["summary"], true);

    // 如果父任务有依赖则拒绝汇总
    ok(
        &mut s,
        "gantt.linkTasks",
        json!({ "from": c1, "to": parent }),
    );
    assert!(run(&mut s, "gantt.summaryTask", json!({ "topic": parent })).is_err());

    // 解除串联
    let v = ok(
        &mut s,
        "gantt.linkTasks",
        json!({ "from": c1, "to": parent, "unlink": true }),
    );
    assert_eq!(v["changed"], true);
    assert_eq!(v["dependencies"], json!([]));
}

#[test]
fn gantt_export_pdf_writes_valid_pdf() {
    let dir = TempDir::new("gantt-pdf");
    let path = dir.path("schedule.pdf");

    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "上线发布");
    ok(
        &mut s,
        "gantt.edit",
        json!({ "topic": t, "start": 1000u64, "due": 5000u64, "progress": 50 }),
    );

    let v = ok(&mut s, "gantt.exportPdf", json!({ "path": path }));
    assert_eq!(v["tasks"], 1);
    assert_eq!(v["pages"], 1);
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));

    // 未指定 overwrite 时拒绝覆盖
    assert!(run(&mut s, "gantt.exportPdf", json!({ "path": path })).is_err());
    ok(
        &mut s,
        "gantt.exportPdf",
        json!({ "path": path, "overwrite": true }),
    );
}
