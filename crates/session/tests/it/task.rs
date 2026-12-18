use crate::*;

fn find_task_ext(s: &Session, topic: &str) -> Option<Value> {
    field(s, topic, "extensions")?
        .as_array()?
        .iter()
        .find(|item| item.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task"))
        .cloned()
}

fn task_content(s: &Session, topic: &str) -> Value {
    find_task_ext(s, topic)
        .and_then(|ext| ext.get("content").cloned())
        .expect("应存在 org.xmind.ui.task 扩展 content")
}

#[test]
fn insert_todo_idempotent_and_undo_redo() {
    let mut s = Session::blank_seeded(101);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "待办");

    let res = ok(&mut s, "insert.todo", json!({ "topic": t }));
    assert_eq!(res["changed"], true);
    assert_eq!(task_content(&s, &t)["status"], "todo");

    // 幂等不产生额外撤销步
    let res2 = ok(&mut s, "insert.todo", json!({ "topic": t }));
    assert_eq!(res2["changed"], false);

    ok(&mut s, "edit.undo", json!({}));
    assert!(find_task_ext(&s, &t).is_none());

    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(task_content(&s, &t)["status"], "todo");
}

#[test]
fn todo_check_uncheck_preserve_unknown_fields() {
    let mut s = from_root(
        r#"{"id":"r","title":"根","extensions":[{"provider":"org.xmind.ui.task","content":{"status":"todo","creator":"alice","assignees":["bob"],"dependencies":[{"type":"FS","id":"t0"}],"customUnknown":{"nested":42}}},{"provider":"org.xmind.ui.other","content":{"keep":true}}]}"#,
    );

    let c1 = ok(&mut s, "todo.check", json!({ "topic": "r" }));
    assert_eq!(c1["changed"], true);
    let content = task_content(&s, "r");
    assert_eq!(content["status"], "done");
    assert_eq!(content["creator"], "alice");
    assert_eq!(content["assignees"], json!(["bob"]));
    assert_eq!(
        content["dependencies"],
        json!([{ "type": "FS", "id": "t0" }])
    );
    assert_eq!(content["customUnknown"], json!({ "nested": 42 }));
    assert_eq!(
        field(&s, "r", "extensions")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2,
        "不破坏其他扩展"
    );

    // 幂等
    assert_eq!(
        ok(&mut s, "todo.check", json!({ "topic": "r" }))["changed"],
        false
    );

    // uncheck
    assert_eq!(
        ok(&mut s, "todo.uncheck", json!({ "topic": "r" }))["changed"],
        true
    );
    assert_eq!(task_content(&s, "r")["status"], "todo");
    assert_eq!(
        ok(&mut s, "todo.uncheck", json!({ "topic": "r" }))["changed"],
        false
    );

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(task_content(&s, "r")["status"], "done");
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(task_content(&s, "r")["status"], "todo");
}

#[test]
fn todo_cancel_marks_unconfirmed_and_undo_restores() {
    let mut s = Session::blank_seeded(102);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "取消项");

    ok(&mut s, "insert.todo", json!({ "topic": t }));
    let res = ok(&mut s, "todo.cancel", json!({ "topic": t }));
    assert_eq!(res["changed"], true);
    assert_eq!(res["status"], "cancelled");
    assert_eq!(res["unconfirmed"], true);
    assert_eq!(task_content(&s, &t)["status"], "cancelled");

    assert_eq!(
        ok(&mut s, "todo.cancel", json!({ "topic": t }))["changed"],
        false
    );

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(task_content(&s, &t)["status"], "todo");
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(task_content(&s, &t)["status"], "cancelled");
}

#[test]
fn todo_remove_and_task_remove_idempotent_and_undo() {
    let mut s = Session::blank_seeded(103);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "移除项");

    ok(&mut s, "insert.todo", json!({ "topic": t }));
    let r1 = ok(&mut s, "todo.remove", json!({ "topic": t }));
    assert_eq!(r1["changed"], true);
    assert_eq!(r1["removed"], true);
    assert!(find_task_ext(&s, &t).is_none());

    let r2 = ok(&mut s, "todo.remove", json!({ "topic": t }));
    assert_eq!(r2["changed"], false);
    assert_eq!(r2["removed"], false);

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(task_content(&s, &t)["status"], "todo");

    ok(&mut s, "insert.task", json!({ "topic": t }));
    let tr1 = ok(&mut s, "task.remove", json!({ "topic": t }));
    assert_eq!(tr1["changed"], true);
    assert!(find_task_ext(&s, &t).is_none());
    assert_eq!(
        ok(&mut s, "task.remove", json!({ "topic": t }))["changed"],
        false
    );
}

#[test]
fn insert_task_and_progress_validation() {
    let mut s = Session::blank_seeded(104);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "任务项");

    assert!(
        run(
            &mut s,
            "task.progress",
            json!({ "topic": t, "progress": 50 })
        )
        .is_err()
    );

    let ins = ok(&mut s, "insert.task", json!({ "topic": t }));
    assert_eq!(ins["changed"], true);
    assert_eq!(task_content(&s, &t)["status"], "todo");
    assert_eq!(task_content(&s, &t)["progress"], 0.0);
    assert_eq!(
        ok(&mut s, "insert.task", json!({ "topic": t }))["changed"],
        false
    );

    let p1 = ok(
        &mut s,
        "task.progress",
        json!({ "topic": t, "progress": 75 }),
    );
    assert_eq!(p1["changed"], true);
    assert_eq!(task_content(&s, &t)["progress"], 0.75);
    assert_eq!(
        ok(
            &mut s,
            "task.progress",
            json!({ "topic": t, "progress": 75 })
        )["changed"],
        false
    );

    for bad in [json!(-1), json!(101), json!("50")] {
        assert!(
            run(
                &mut s,
                "task.progress",
                json!({ "topic": t, "progress": bad })
            )
            .is_err()
        );
    }

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(task_content(&s, &t)["progress"], 0.0);
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(task_content(&s, &t)["progress"], 0.75);
}

#[test]
fn task_priority_validation_and_undo() {
    let mut s = Session::blank_seeded(105);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "优先级项");

    assert!(
        run(
            &mut s,
            "task.priority",
            json!({ "topic": t, "priority": 1 })
        )
        .is_err()
    );

    ok(&mut s, "insert.task", json!({ "topic": t }));
    assert_eq!(
        ok(
            &mut s,
            "task.priority",
            json!({ "topic": t, "priority": 3 })
        )["changed"],
        true
    );
    assert_eq!(task_content(&s, &t)["priority"], 3);

    ok(
        &mut s,
        "task.priority",
        json!({ "topic": t, "priority": 0 }),
    );
    assert_eq!(task_content(&s, &t)["priority"], 0);
    ok(
        &mut s,
        "task.priority",
        json!({ "topic": t, "priority": 9 }),
    );
    assert_eq!(task_content(&s, &t)["priority"], 9);
    assert_eq!(
        ok(
            &mut s,
            "task.priority",
            json!({ "topic": t, "priority": 9 })
        )["changed"],
        false
    );

    for bad in [json!(-1), json!(10), json!(2.5), json!("high")] {
        assert!(
            run(
                &mut s,
                "task.priority",
                json!({ "topic": t, "priority": bad })
            )
            .is_err()
        );
    }

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(task_content(&s, &t)["priority"], 0);
}

#[test]
fn task_dates_validation_defaults_and_clear() {
    let mut s = Session::blank_seeded(106);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "日期项");

    assert!(
        run(
            &mut s,
            "task.dates",
            json!({ "topic": t, "start": 1_700_000_000_000_u64 })
        )
        .is_err()
    );

    ok(&mut s, "insert.task", json!({ "topic": t }));

    // 非法：空参数、start > due、互斥参数
    assert!(run(&mut s, "task.dates", json!({ "topic": t })).is_err());
    assert!(
        run(
            &mut s,
            "task.dates",
            json!({ "topic": t, "start": 2000, "due": 1000 })
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "task.dates",
            json!({ "topic": t, "start": 1000, "clearStart": true })
        )
        .is_err()
    );

    // 仅设 start 时自动补齐默认 1 天 duration = 86_400_000
    let d1 = ok(
        &mut s,
        "task.dates",
        json!({ "topic": t, "start": 1_700_000_000_000_u64, "lockDuration": true }),
    );
    assert_eq!(d1["changed"], true);
    let c1 = task_content(&s, &t);
    assert_eq!(c1["start"], 1_700_000_000_000_u64);
    assert_eq!(c1["duration"], 86_400_000_u64);
    assert_eq!(c1["lockDuration"], true);

    // 幂等
    assert_eq!(
        ok(
            &mut s,
            "task.dates",
            json!({ "topic": t, "start": 1_700_000_000_000_u64, "lockDuration": true })
        )["changed"],
        false
    );

    // 清除 start
    ok(
        &mut s,
        "task.dates",
        json!({ "topic": t, "clearStart": true }),
    );
    assert!(task_content(&s, &t).get("start").is_none());

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(task_content(&s, &t)["start"], 1_700_000_000_000_u64);
}

#[test]
fn invalid_task_extension_without_status_or_progress_is_rejected() {
    let mut s = from_root(
        r#"{"id":"r","title":"根","extensions":[{"provider":"org.xmind.ui.task","content":{"priority":2}}]}"#,
    );

    assert!(run(&mut s, "todo.check", json!({ "topic": "r" })).is_err());
    assert!(
        run(
            &mut s,
            "task.progress",
            json!({ "topic": "r", "progress": 50 })
        )
        .is_err()
    );
    assert!(
        run(
            &mut s,
            "task.priority",
            json!({ "topic": "r", "priority": 3 })
        )
        .is_err()
    );
    assert!(run(&mut s, "task.dates", json!({ "topic": "r", "start": 1000 })).is_err());
    assert!(!s.is_dirty());
}

#[test]
fn task_duration_fixed_and_auto_modes() {
    let mut s = Session::blank_seeded(107);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "工期项");
    ok(&mut s, "insert.task", json!({ "topic": t }));
    ok(
        &mut s,
        "task.dates",
        json!({ "topic": t, "start": 1_000_000, "due": 4_000_000 }),
    );

    // 设为固定时长
    let d1 = ok(
        &mut s,
        "task.duration",
        json!({ "topic": t, "duration": 172_800_000_u64, "mode": "fixed" }),
    );
    assert_eq!(d1["changed"], true);
    assert_eq!(task_content(&s, &t)["duration"], 172_800_000_u64);
    assert_eq!(task_content(&s, &t)["lockDuration"], true);

    // 切回自动计算：重算为 due - start = 3_000_000
    let d2 = ok(
        &mut s,
        "task.duration",
        json!({ "topic": t, "mode": "auto" }),
    );
    assert_eq!(d2["changed"], true);
    assert_eq!(task_content(&s, &t)["lockDuration"], false);
    assert_eq!(task_content(&s, &t)["duration"], 3_000_000_u64);

    assert!(
        run(
            &mut s,
            "task.duration",
            json!({ "topic": t, "mode": "weird" })
        )
        .is_err()
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(task_content(&s, &t)["lockDuration"], true);
}

#[test]
fn task_assignee_set_add_remove_and_undo() {
    let mut s = Session::blank_seeded(108);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "负责人项");
    ok(&mut s, "insert.task", json!({ "topic": t }));

    ok(
        &mut s,
        "task.assignee",
        json!({ "topic": t, "assignees": ["Alice", "Bob", "Alice"] }),
    );
    assert_eq!(task_content(&s, &t)["assignees"], json!(["Alice", "Bob"]));

    ok(
        &mut s,
        "task.assignee",
        json!({ "topic": t, "add": "Carol" }),
    );
    assert_eq!(
        task_content(&s, &t)["assignees"],
        json!(["Alice", "Bob", "Carol"])
    );

    ok(
        &mut s,
        "task.assignee",
        json!({ "topic": t, "remove": "Bob" }),
    );
    assert_eq!(task_content(&s, &t)["assignees"], json!(["Alice", "Carol"]));

    // 清空后移除字段
    ok(
        &mut s,
        "task.assignee",
        json!({ "topic": t, "assignees": [] }),
    );
    assert!(task_content(&s, &t).get("assignees").is_none());

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(task_content(&s, &t)["assignees"], json!(["Alice", "Carol"]));
}

#[test]
fn task_dependency_add_update_remove_and_reject_self() {
    let mut s = Session::blank_seeded(109);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "前置任务");
    let b = add(&mut s, &r, "后续任务");
    ok(&mut s, "insert.task", json!({ "topic": a }));
    ok(&mut s, "insert.task", json!({ "topic": b }));

    // 禁止依赖自身
    assert!(
        run(
            &mut s,
            "task.dependency",
            json!({ "topic": b, "target": b })
        )
        .is_err()
    );

    // 添加默认 FS 依赖
    ok(
        &mut s,
        "task.dependency",
        json!({ "topic": b, "target": a }),
    );
    assert_eq!(
        task_content(&s, &b)["dependencies"],
        json!([{ "type": "FS", "id": a }])
    );

    // 更新为 SS
    ok(
        &mut s,
        "task.dependency",
        json!({ "topic": b, "target": a, "type": "SS" }),
    );
    assert_eq!(
        task_content(&s, &b)["dependencies"],
        json!([{ "type": "SS", "id": a }])
    );

    // 移除依赖
    ok(
        &mut s,
        "task.dependency",
        json!({ "topic": b, "target": a, "remove": true }),
    );
    assert!(task_content(&s, &b).get("dependencies").is_none());

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        task_content(&s, &b)["dependencies"],
        json!([{ "type": "SS", "id": a }])
    );
}

#[test]
fn task_highlight_filters_done_todo_and_all() {
    let mut s = Session::blank_seeded(110);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "已完成");
    let b = add(&mut s, &r, "进行中");
    let _c = add(&mut s, &r, "普通主题");

    ok(&mut s, "insert.todo", json!({ "topic": a }));
    ok(&mut s, "todo.check", json!({ "topic": a }));
    ok(&mut s, "insert.task", json!({ "topic": b }));

    let done = ok(&mut s, "task.highlight", json!({ "filter": "done" }));
    assert_eq!(done["topics"], json!([a]));

    let todo = ok(&mut s, "task.highlight", json!({ "filter": "todo" }));
    assert_eq!(todo["topics"], json!([b]));

    let all = ok(&mut s, "task.highlight", json!({ "filter": "all" }));
    assert_eq!(all["topics"], json!([a, b]));

    assert!(run(&mut s, "task.highlight", json!({ "filter": "invalid" })).is_err());
}

// ==================== P1 批次：任务体系真实化（W3） ====================
// 以下测试覆盖 #230 insert.task / #228 todo.cancel / #236 task.assignee /
// #237 task.dependency 的行为闭环：包内往返、循环拒绝、依赖推算、撤销还原。

/// 一天的毫秒数，测试日期推算用。
const DAY: u64 = 86_400_000;
/// day 0 = 1970-01-01 周四。day 4 = 1970-01-05 周一，day 7 = 周四，day 10 = 周日。
const MON: u64 = 4;

#[test]
fn p1_insert_task_full_panel_fields_and_rollup() {
    let mut s = Session::blank_seeded(8201);
    let r = root(&mut s, 0);
    let parent = add(&mut s, &r, "汇总任务");
    let child1 = add(&mut s, &parent, "子任务一");
    let child2 = add(&mut s, &parent, "子任务二");

    // 完整任务面板：主题关联、开始/截止、优先级、进度、负责人、创建者
    let start = MON * DAY;
    let due = (MON + 2) * DAY; // 周一到周三
    let res = ok(
        &mut s,
        "insert.task",
        json!({
            "topic": child1,
            "start": start, "due": due,
            "priority": 3, "progress": 50,
            "creator": "张三",
            "assignees": [{"name": "李四", "role": "owner", "status": "accepted"}, "王五"]
        }),
    );
    let content = task_content(&s, &child1);
    assert_eq!(content["status"], "todo");
    assert_eq!(content["start"], json!(start));
    assert_eq!(content["due"], json!(due));
    assert_eq!(
        content["duration"],
        json!(due - start),
        "start/due 互补算时长"
    );
    assert_eq!(content["priority"], 3);
    assert_eq!(content["progress"], 0.5);
    assert_eq!(content["creator"], "张三");
    assert_eq!(
        content["assignees"],
        json!([{ "name": "李四", "role": "owner", "status": "accepted" }, "王五"]),
        "负责人对象与字符串形态共存"
    );
    assert!(res["changed"] == true || res["content"].is_object());

    // 非法组合拒绝且不留半次修改
    assert!(
        run(
            &mut s,
            "insert.task",
            json!({ "topic": child2, "start": due, "due": start })
        )
        .is_err(),
        "start 晚于 due 必须拒绝"
    );
    assert!(
        find_task_ext(&s, &child2).is_none(),
        "拒绝后子任务二没有任何任务扩展（原子回滚）"
    );

    // 父主题汇总进度：插入不带进度的任务，由子任务汇总
    ok(&mut s, "insert.task", json!({ "topic": child1 }));
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": child2, "progress": 100 }),
    );
    ok(&mut s, "insert.task", json!({ "topic": parent }));
    let info = ok(
        &mut s,
        "insert.task",
        json!({ "topic": parent, "panel": true }),
    );
    let rollup = info["rollupProgress"].as_f64().expect("应返回汇总进度");
    // child1 50%、child2 100% → 平均 0.75
    assert!((rollup - 0.75).abs() < 1e-9, "汇总进度 0.75，实际 {rollup}");

    // 撤销还原
    let before = task_content(&s, &child1);
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "edit.redo", json!({}));
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(task_content(&s, &child1), before);
}

#[test]
fn p1_task_panel_roundtrips_through_xmind_package() {
    let dir = TempDir::new("p1-task-panel");
    let mut s = Session::blank_seeded(8202);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "面板任务");
    ok(
        &mut s,
        "insert.task",
        json!({
            "topic": t, "start": MON * DAY, "due": (MON + 4) * DAY,
            "priority": 7, "progress": 25, "creator": "创建者A",
            "assignees": [{"name": "受邀者", "role": "assignee", "status": "invited"}]
        }),
    );
    let before = task_content(&s, &t);

    // 真实 .xmind 往返：保存 → 重开 → 逐字段断言
    let path = dir.path("panel.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": path }));
    let reopened = Session::open(std::path::Path::new(&path)).unwrap();
    let back =
        reopened
            .doc()
            .topic(reopened.doc().find(&t).unwrap())
            .and_then(|topic| {
                topic.extra.get("extensions")?.as_array()?.iter().find(|e| {
                    e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task")
                })
            })
            .and_then(|e| e.get("content").cloned())
            .expect("往返后任务扩展必须存在");
    for key in [
        "status",
        "start",
        "due",
        "duration",
        "priority",
        "progress",
        "creator",
        "assignees",
    ] {
        assert_eq!(back.get(key), before.get(key), "字段 {key} 往返不一致");
    }
}

#[test]
fn p1_todo_cancel_is_independent_third_state() {
    let mut s = Session::blank_seeded(8203);
    let r = root(&mut s, 0);
    let done_t = add(&mut s, &r, "完成项");
    let todo_t = add(&mut s, &r, "进行项");
    let cancel_t = add(&mut s, &r, "取消项");
    ok(&mut s, "insert.todo", json!({ "topic": done_t }));
    ok(&mut s, "todo.check", json!({ "topic": done_t }));
    ok(&mut s, "insert.todo", json!({ "topic": todo_t }));
    ok(&mut s, "insert.todo", json!({ "topic": cancel_t }));
    ok(&mut s, "todo.cancel", json!({ "topic": cancel_t }));

    // 取消态贯穿筛选：done 与 todo 都不含取消项，all 含
    let done = ok(&mut s, "task.highlight", json!({ "filter": "done" }));
    assert_eq!(done["topics"], json!([done_t]));
    let todo = ok(&mut s, "task.highlight", json!({ "filter": "todo" }));
    assert_eq!(todo["topics"], json!([todo_t]), "取消态不算未完成");
    let all = ok(&mut s, "task.highlight", json!({ "filter": "all" }));
    assert_eq!(all["topics"], json!([done_t, todo_t, cancel_t]));

    // 布局输出：取消项的任务行带 cancelled 状态与删除线语义
    let layout = mm_layout::layout_sheet(
        s.doc(),
        0,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .unwrap();
    let key = s.doc().find(&cancel_t).unwrap();
    let node = layout.nodes.iter().find(|n| n.topic == key).unwrap();
    let task_row = node.task.as_ref().expect("取消项应有任务行");
    assert_eq!(task_row.status.as_deref(), Some("cancelled"));
    // 取消标记真实出现在 SVG 导出（删除线 class）与标记画法
    assert!(
        node.markers.iter().any(|m| m.id == "mm-task-cancelled"),
        "取消项主题带 mm-task-cancelled 伪标记"
    );
    assert!(
        !layout
            .nodes
            .iter()
            .find(|n| n.topic == s.doc().find(&todo_t).unwrap())
            .unwrap()
            .markers
            .iter()
            .any(|m| m.id == "mm-task-cancelled"),
        "未取消主题不带取消标记"
    );
    let svg = mm_export::svg(s.doc(), &layout);
    assert!(
        svg.contains("text-decoration=\"line-through\""),
        "取消项任务行画删除线"
    );
    assert!(
        svg.contains("class=\"task-cancelled-icon\""),
        "SVG 含取消标记画法"
    );

    // 取消后不能 check 成 done 再 cancel 回 todo 的状态机混乱：cancel 覆盖 status，uncheck 恢复 todo
    ok(&mut s, "todo.uncheck", json!({ "topic": cancel_t }));
    assert_eq!(task_content(&s, &cancel_t)["status"], "todo");
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(task_content(&s, &cancel_t)["status"], "cancelled");
}

#[test]
fn p1_task_dependency_cycle_detected_and_rejected_iteratively() {
    let mut s = Session::blank_seeded(8204);
    let r = root(&mut s, 0);
    // 造一条较长的链，验证显式栈迭代检测而不是只查直接前置
    let mut chain = Vec::new();
    let mut parent = r.clone();
    for i in 0..6 {
        let t = add(&mut s, &parent, &format!("任务{i}"));
        ok(&mut s, "insert.task", json!({ "topic": t }));
        chain.push(t.clone());
        parent = t;
    }
    // 链式依赖：t5→t4→t3→t2→t1→t0（后者依赖前者）
    for w in chain.windows(2) {
        ok(
            &mut s,
            "task.dependency",
            json!({ "topic": w[1], "target": w[0] }),
        );
    }
    // 直接环：让 t0 依赖 t5 —— 必须拒绝且原子回滚
    let err = run(
        &mut s,
        "task.dependency",
        json!({ "topic": chain[0], "target": chain[5] }),
    )
    .unwrap_err();
    assert!(
        format!("{err}").contains("循环"),
        "错误信息要说明循环依赖，实际：{err}"
    );
    assert!(
        task_content(&s, &chain[0]).get("dependencies").is_none(),
        "拒绝后不留半次写入"
    );

    // 自环已通过既有测试覆盖；跨分支环也要抓住
    let x = add(&mut s, &r, "分支X");
    let y = add(&mut s, &r, "分支Y");
    ok(&mut s, "insert.task", json!({ "topic": x }));
    ok(&mut s, "insert.task", json!({ "topic": y }));
    ok(
        &mut s,
        "task.dependency",
        json!({ "topic": y, "target": x }),
    );
    assert!(
        run(
            &mut s,
            "task.dependency",
            json!({ "topic": x, "target": y })
        )
        .is_err(),
        "两任务互依构成环必须拒绝"
    );

    // 双向索引：predecessors/successors 在返回值里
    let res = ok(
        &mut s,
        "task.dependency",
        json!({ "topic": y, "target": x }),
    );
    assert_eq!(res["predecessors"], json!([x]), "前置索引");
    let inverse = ok(
        &mut s,
        "task.dependency",
        json!({ "topic": x, "target": chain[0], "type": "FF" }),
    );
    assert!(
        inverse["successors"]
            .as_array()
            .unwrap()
            .contains(&json!(y)),
        "后继索引含 y"
    );
}

#[test]
fn p1_task_dependency_fs_reschedules_successor_dates() {
    let mut s = Session::blank_seeded(8205);
    let r = root(&mut s, 0);
    let pred = add(&mut s, &r, "前置");
    let succ = add(&mut s, &r, "后续");
    // 前置：周一(day4) 开始，周三(day6) 截止
    let pred_start = MON * DAY;
    let pred_due = (MON + 2) * DAY + DAY - 1; // 周三末
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": pred, "start": pred_start, "due": pred_due }),
    );
    // 后续：一开始排得很早（在开始前置之前），时长一天
    let succ_start = MON * DAY;
    let succ_due = succ_start + DAY - 1;
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": succ, "start": succ_start, "due": succ_due }),
    );
    ok(
        &mut s,
        "task.dependency",
        json!({ "topic": succ, "target": pred }),
    );
    // 建立 FS 依赖时立即重排：后续开始 >= 前置截止后的下一时刻（不跳工作日时 = due+1ms 对齐次日 00:00）
    let content = task_content(&s, &succ);
    let new_start = content["start"].as_u64().unwrap();
    let new_due = content["due"].as_u64().unwrap();
    assert!(
        new_start > pred_due,
        "FS 依赖：后续开始 {new_start} 必须晚于前置截止 {pred_due}"
    );
    assert_eq!(
        new_due - new_start,
        succ_due - succ_start,
        "重排保持时长不变"
    );

    // 前置日期后移 → 后续跟着后移（真实联动）
    let pred_due2 = (MON + 4) * DAY + DAY - 1; // 移到周五末
    ok(
        &mut s,
        "task.dates",
        json!({ "topic": pred, "due": pred_due2 }),
    );
    let content2 = task_content(&s, &succ);
    assert!(
        content2["start"].as_u64().unwrap() > pred_due2,
        "前置后移后后续必须跟着后移"
    );

    // 撤销 task.dates：后续任务日期一并还原（同一事务的联动重排也回滚）
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        task_content(&s, &succ)["start"],
        content["start"],
        "撤销后后续日期还原"
    );
}

#[test]
fn p1_task_dependency_ss_ff_sf_reschedule_rules() {
    let mut s = Session::blank_seeded(8206);
    let r = root(&mut s, 0);
    // SS：后续开始不早于前置开始
    let p = add(&mut s, &r, "P");
    let q = add(&mut s, &r, "Q");
    let p_start = (MON + 7) * DAY; // 下周一
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": p, "start": p_start, "due": p_start + 2 * DAY - 1 }),
    );
    ok(
        &mut s,
        "insert.task",
        json!({ "topic": q, "start": MON * DAY, "due": MON * DAY + DAY - 1 }),
    );
    ok(
        &mut s,
        "task.dependency",
        json!({ "topic": q, "target": p, "type": "SS" }),
    );
    let qc = task_content(&s, &q);
    assert!(
        qc["start"].as_u64().unwrap() >= p_start,
        "SS：后续开始不早于前置开始"
    );
    assert_eq!(
        qc["due"].as_u64().unwrap() - qc["start"].as_u64().unwrap(),
        DAY - 1,
        "SS 保持时长"
    );

    // FF：后续截止不早于前置截止
    let f_start = (MON + 14) * DAY;
    let f_due = f_start + 3 * DAY - 1;
    ok(
        &mut s,
        "task.dates",
        json!({ "topic": p, "start": f_start, "due": f_due }),
    );
    ok(
        &mut s,
        "task.dependency",
        json!({ "topic": q, "target": p, "type": "FF", "remove": true }),
    );
    // 先移除再按 FF 重建
    ok(
        &mut s,
        "task.dependency",
        json!({ "topic": q, "target": p, "type": "FF" }),
    );
    let qc2 = task_content(&s, &q);
    assert!(
        qc2["due"].as_u64().unwrap() >= f_due,
        "FF：后续截止不早于前置截止"
    );

    // SF：后续截止不早于前置开始
    ok(
        &mut s,
        "task.dependency",
        json!({ "topic": q, "target": p, "type": "SF" }),
    );
    let qc3 = task_content(&s, &q);
    assert!(
        qc3["due"].as_u64().unwrap() >= f_start,
        "SF：后续截止不早于前置开始"
    );
}

#[test]
fn p1_task_assignee_object_form_with_invitation_status() {
    let mut s = Session::blank_seeded(8207);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "协作任务");
    ok(&mut s, "insert.task", json!({ "topic": t }));

    // 创建负责人：带角色与邀请状态的对象形态
    ok(
        &mut s,
        "task.assignee",
        json!({ "topic": t, "add": "新人", "role": "assignee", "status": "invited" }),
    );
    let assignees = task_content(&s, &t)["assignees"].clone();
    assert_eq!(
        assignees,
        json!([{ "name": "新人", "role": "assignee", "status": "invited" }]),
        "负责人记录邀请协作状态"
    );

    // 邀请状态变更：接受协作
    ok(
        &mut s,
        "task.assignee",
        json!({ "topic": t, "setStatus": "accepted", "name": "新人" }),
    );
    assert_eq!(
        task_content(&s, &t)["assignees"][0]["status"],
        "accepted",
        "邀请状态流转为已接受"
    );

    // 非法状态拒绝
    assert!(
        run(
            &mut s,
            "task.assignee",
            json!({ "topic": t, "add": "坏人", "status": "hacked" })
        )
        .is_err()
    );

    // 撤销还原
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(
        task_content(&s, &t)["assignees"][0]["status"],
        "invited",
        "撤销后邀请状态还原"
    );
}
