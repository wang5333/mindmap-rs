use super::*;

#[test]
fn ai_agent_attachments_limit_and_ops() {
    let mut s = Session::blank();
    for i in 1..=5 {
        let res = ok(
            &mut s,
            "ai.agent.attachments",
            json!({ "action": "add", "name": format!("doc-{i}.md") }),
        );
        assert_eq!(res["count"], i);
    }
    assert!(
        run(
            &mut s,
            "ai.agent.attachments",
            json!({ "action": "add", "name": "doc-6.md" })
        )
        .is_err()
    );
    let rm = ok(
        &mut s,
        "ai.agent.attachments",
        json!({ "action": "remove", "id": "att-1" }),
    );
    assert_eq!(rm["count"], 4);
    let clr = ok(&mut s, "ai.agent.attachments", json!({ "action": "clear" }));
    assert_eq!(clr["cleared"], 4);
}

#[test]
fn ai_agent_sessions_and_connectors_and_review() {
    let mut s = Session::blank();
    let s1 = ok(
        &mut s,
        "ai.agent.sessions",
        json!({ "action": "create", "title": "头脑风暴" }),
    );
    let id1 = s1["activeSessionId"].as_str().unwrap().to_string();
    let s2 = ok(&mut s, "ai.agent.sessions", json!({ "action": "create" }));
    let id2 = s2["activeSessionId"].as_str().unwrap().to_string();
    assert_ne!(id1, id2);

    ok(
        &mut s,
        "ai.agent.sessions",
        json!({ "action": "switch", "id": id1 }),
    );
    let del = ok(
        &mut s,
        "ai.agent.sessions",
        json!({ "action": "delete", "id": id1 }),
    );
    assert_eq!(del["count"], 1);

    let conn = ok(
        &mut s,
        "ai.agent.connectors",
        json!({ "connector": "notion", "enabled": true }),
    );
    assert_eq!(conn["enabled"], true);
    assert!(
        run(
            &mut s,
            "ai.agent.connectors",
            json!({ "connector": "unknown" })
        )
        .is_err()
    );

    let r = root(&mut s, 0);
    ok(&mut s, "ai.growIdeas", json!({ "topic": r, "count": 2 }));
    let rev = ok(&mut s, "ai.agent.review", json!({ "action": "revert" }));
    assert_eq!(rev["undone"], true);
    let fb = ok(
        &mut s,
        "ai.agent.review",
        json!({ "action": "feedback", "rating": "up", "comment": "准确" }),
    );
    assert_eq!(fb["totalFeedbacks"], 1);
}

#[test]
fn ai_create_with_ai_and_undo_redo() {
    let mut s = Session::blank();
    let before_sheets = s.doc().sheets().len();
    let res = ok(
        &mut s,
        "ai.createWithAI",
        json!({
            "source": "text",
            "prompt": "需求分析、架构设计、测试上线",
            "language": "zh-CN",
            "title": "项目全流程"
        }),
    );
    assert_eq!(res["branchCount"], 3);
    assert_eq!(s.doc().sheets().len(), before_sheets + 1);

    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().sheets().len(), before_sheets);

    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(s.doc().sheets().len(), before_sheets + 1);
}

#[test]
fn ai_work_breakdown_grow_ideas_todo_explain_generate() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);

    let wb = ok(
        &mut s,
        "ai.workBreakdown",
        json!({ "topic": r, "prompt": "发布计划", "count": 3 }),
    );
    assert_eq!(wb["createdCount"], 3);
    let first_id = wb["topicIds"][0].as_str().unwrap().to_string();

    let ideas = ok(
        &mut s,
        "ai.growIdeas",
        json!({ "topic": first_id, "count": 2 }),
    );
    assert_eq!(ideas["createdCount"], 2);

    let todos = ok(
        &mut s,
        "ai.todo",
        json!({ "topic": first_id, "prompt": "写文档、跑测试", "count": 2 }),
    );
    assert_eq!(todos["createdCount"], 2);
    let todo_id = todos["todoIds"][0].as_str().unwrap().to_string();
    let exts = field(&s, &todo_id, "extensions").unwrap();
    assert_eq!(exts[0]["provider"], "org.xmind.ui.task");
    assert_eq!(exts[0]["content"]["status"], "todo");

    let exp = ok(
        &mut s,
        "ai.explain",
        json!({ "topic": first_id, "style": "eli5", "destination": "note" }),
    );
    assert!(exp["explanation"].as_str().unwrap().contains("通俗解释"));
    assert!(field(&s, &first_id, "notes").is_some());

    let gen_note = ok(
        &mut s,
        "ai.generateContent",
        json!({ "topic": r, "prompt": "核心亮点总结", "mode": "note" }),
    );
    assert!(
        gen_note["content"]
            .as_str()
            .unwrap()
            .contains("核心亮点总结")
    );

    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &r, "notes").is_none());

    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    for (cmd, args) in [
        ("ai.createWithAI", json!({ "prompt": "p" })),
        ("ai.workBreakdown", json!({ "topic": "x" })),
        ("ai.growIdeas", json!({ "topic": "x" })),
        ("ai.todo", json!({ "topic": "x" })),
        ("ai.explain", json!({ "topic": "x" })),
        ("ai.generateContent", json!({ "topic": "x", "prompt": "p" })),
    ] {
        assert_eq!(
            run(&mut ro, cmd, args).unwrap_err().code(),
            "read-only",
            "{cmd}"
        );
    }
}
