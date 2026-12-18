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
