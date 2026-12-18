use super::*;

/// 配置本地进程适配器：真实进程管线（cat 吞请求，printf 输出固定 JSON），
/// 供需要真实模型结果的命令测试使用。
fn configure_local_model(s: &mut Session, output_json: &str) {
    let script = format!("cat >/dev/null; printf '%s' '{output_json}'");
    ok(
        s,
        "ai.provider",
        json!({
            "action": "configure",
            "protocol": "command",
            "command": "/bin/sh",
            "args": ["-c", script],
            "timeoutMs": 4000
        }),
    );
}

#[test]
fn ai_agent_attachments_limit_and_ops() {
    // 附件必须真实存在且可读：add 真实读取授权文件内容
    let dir = TempDir::new("legacy-att");
    let mut s = Session::blank();
    let mut first_id = String::new();
    for i in 1..=5 {
        let path = dir.path(&format!("doc-{i}.md"));
        std::fs::write(&path, format!("文档{i}正文")).unwrap();
        let res = ok(
            &mut s,
            "ai.agent.attachments",
            json!({ "action": "add", "path": path, "name": format!("doc-{i}.md") }),
        );
        assert_eq!(res["count"], i);
        if i == 1 {
            first_id = res["attachment"]["id"].as_str().unwrap().to_string();
        }
    }
    // 不存在的文件明确拒绝
    assert!(
        run(
            &mut s,
            "ai.agent.attachments",
            json!({ "action": "add", "path": dir.path("missing.md") })
        )
        .is_err()
    );
    // 超上限明确拒绝
    let extra = dir.path("doc-6.md");
    std::fs::write(&extra, "x").unwrap();
    assert!(
        run(
            &mut s,
            "ai.agent.attachments",
            json!({ "action": "add", "path": extra })
        )
        .is_err()
    );
    let rm = ok(
        &mut s,
        "ai.agent.attachments",
        json!({ "action": "remove", "id": first_id }),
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
        json!({ "action": "configure", "connector": "notion", "enabled": true }),
    );
    assert_eq!(conn["enabled"], true);
    assert!(
        run(
            &mut s,
            "ai.agent.connectors",
            json!({ "action": "configure", "connector": "unknown" })
        )
        .is_err()
    );

    let r = root(&mut s, 0);
    configure_local_model(&mut s, r#"{"items":["候选甲","候选乙"]}"#);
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
fn ai_agent_review_protects_manual_edits_and_tracks_transactions() {
    // 1. 只有人工修改时拒绝 AI 撤回，画布、历史和脏状态保持不变。
    let mut s = Session::blank();
    ok(&mut s, "sheet.add", json!({ "title": "人工新增" }));
    assert_eq!(s.doc().sheets().len(), 2);
    assert!(s.is_dirty());
    assert!(s.can_undo());

    let err = run(&mut s, "ai.agent.review", json!({ "action": "revert" })).unwrap_err();
    assert_eq!(err.code(), "conflict");
    assert_eq!(s.doc().sheets().len(), 2);
    assert!(s.is_dirty());
    assert!(s.can_undo());

    // 2. 紧邻 AI 编辑时可预览事务标识，仅撤回该 AI 编辑，保留人工修改和普通撤销重做。
    let root_children_len = |session: &Session| {
        session
            .doc()
            .topic(session.doc().sheets()[0].root)
            .unwrap()
            .children()
            .len()
    };
    let r = root(&mut s, 0);
    configure_local_model(&mut s, r#"{"items":["候选甲","候选乙"]}"#);
    ok(&mut s, "ai.growIdeas", json!({ "topic": r, "count": 2 }));
    assert_eq!(root_children_len(&s), 2);

    let preview = ok(&mut s, "ai.agent.review", json!({ "action": "preview" }));
    assert_eq!(preview["pendingCount"], 1);
    let latest = &preview["latestPending"];
    let txn_id = latest["txnId"].as_str().unwrap().to_string();
    assert_eq!(latest["commandId"], "ai.growIdeas");
    assert_eq!(latest["canRevertSafely"], true);

    let rev = ok(
        &mut s,
        "ai.agent.review",
        json!({ "action": "revert", "txnId": txn_id }),
    );
    assert_eq!(rev["undone"], true);
    assert_eq!(rev["commandId"], "ai.growIdeas");
    assert_eq!(root_children_len(&s), 0);
    // 人工新增的画布丝毫未受影响，且普通重做/撤销仍正常。
    assert_eq!(s.doc().sheets().len(), 2);
    assert!(s.can_redo());
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(root_children_len(&s), 2);

    // 3. AI 编辑之后又有人工修改时，不得盲目撤销栈顶，明确报告冲突。
    ok(&mut s, "sheet.add", json!({ "title": "后续人工画布" }));
    assert_eq!(s.doc().sheets().len(), 3);

    let preview_conflict = ok(&mut s, "ai.agent.review", json!({ "action": "preview" }));
    assert_eq!(preview_conflict["latestPending"]["canRevertSafely"], false);

    let err_after_manual =
        run(&mut s, "ai.agent.review", json!({ "action": "revert" })).unwrap_err();
    assert_eq!(err_after_manual.code(), "conflict");
    assert_eq!(s.doc().sheets().len(), 3);
    assert_eq!(root_children_len(&s), 2);

    // 4. 指定过期的期望版本号时拒绝撤回。
    ok(&mut s, "edit.undo", json!({})); // 先人工撤销“后续人工画布”，此时栈顶重新是 AI 编辑
    let err_stale = run(
        &mut s,
        "ai.agent.review",
        json!({ "action": "revert", "expectedState": 999 }),
    )
    .unwrap_err();
    assert_eq!(err_stale.code(), "conflict");
    assert_eq!(root_children_len(&s), 2);

    // 5. 确认后的 AI 事务不会被无参 revert 再次撤回。
    let accepted = ok(
        &mut s,
        "ai.agent.review",
        json!({ "action": "accept", "feedback": "通过" }),
    );
    assert_eq!(accepted["decision"], "accepted");
    assert!(accepted["txnId"].as_str().is_some());
    let err_accepted = run(&mut s, "ai.agent.review", json!({ "action": "revert" })).unwrap_err();
    assert_eq!(err_accepted.code(), "conflict");

    // 6. 切换新文档标签页后，旧文档的 AI 事务不可在新文档被撤回。
    ok(&mut s, "file.newTab", json!({}));
    ok(&mut s, "sheet.add", json!({ "title": "新文档人工画布" }));
    let err_other_doc = run(
        &mut s,
        "ai.agent.review",
        json!({ "action": "revert", "txnId": txn_id }),
    )
    .unwrap_err();
    assert_eq!(err_other_doc.code(), "conflict");
    assert_eq!(s.doc().sheets().len(), 2);

    // 7. 外部 Agent 通过 run_as_agent 执行的普通编辑同样被标记为智能体事务，可预览和安全撤回。
    let r2 = root(&mut s, 0);
    let mut agent_args = mm_session::Args::new();
    agent_args.insert("parent".into(), json!(r2));
    agent_args.insert("title".into(), json!("外部Agent节点"));
    s.run_as_agent("topic.addChild", &agent_args).unwrap();
    let p_agent = ok(&mut s, "ai.agent.review", json!({ "action": "preview" }));
    assert_eq!(p_agent["pendingCount"], 1);
    assert_eq!(p_agent["latestPending"]["commandId"], "topic.addChild");
    let rev_agent = ok(&mut s, "ai.agent.review", json!({ "action": "revert" }));
    assert_eq!(rev_agent["undone"], true);
    assert_eq!(rev_agent["commandId"], "topic.addChild");
    assert_eq!(s.doc().sheets().len(), 2);
}

#[test]
fn ai_create_with_ai_and_undo_redo() {
    let mut s = Session::blank();
    configure_local_model(&mut s, r#"{"items":["需求分析","架构设计","测试上线"]}"#);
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
    configure_local_model(&mut s, r#"{"items":["阶段甲","阶段乙","阶段丙"]}"#);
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
        json!({ "topic": first_id, "prompt": "写文档、跑测试", "count": 2, "confirm": true }),
    );
    assert_eq!(todos["createdCount"], 2);
    let todo_id = todos["todoIds"][0].as_str().unwrap().to_string();
    let exts = field(&s, &todo_id, "extensions").unwrap();
    assert_eq!(exts[0]["provider"], "org.xmind.ui.task");
    assert_eq!(exts[0]["content"]["status"], "todo");

    // 默认预览不落笔；确认后真实写入笔记
    let preview = ok(
        &mut s,
        "ai.explain",
        json!({ "topic": first_id, "style": "eli5", "destination": "note" }),
    );
    assert_eq!(preview["mode"], "preview");
    assert!(field(&s, &first_id, "notes").is_none());
    let exp = ok(
        &mut s,
        "ai.explain",
        json!({ "topic": first_id, "style": "eli5", "destination": "note", "confirm": true }),
    );
    assert!(exp["explanation"].as_str().unwrap().contains("阶段"));
    assert!(field(&s, &first_id, "notes").is_some());

    let gen_note = ok(
        &mut s,
        "ai.generateContent",
        json!({ "topic": r, "prompt": "核心亮点总结", "mode": "note" }),
    );
    // 审计依据：内容必须是真实模型产出而非把提示语模板拼接回去
    assert_eq!(gen_note["modelUsed"], true);
    assert!(
        gen_note["content"].as_str().unwrap().contains("阶段甲"),
        "内容须来自真实模型产出：{}",
        gen_note["content"]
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
