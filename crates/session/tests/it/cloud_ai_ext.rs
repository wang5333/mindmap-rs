use super::*;

#[test]
fn cloud_shared_with_me_lifecycle() {
    let mut s = Session::blank();
    let added = ok(
        &mut s,
        "cloud.sharedWithMe",
        json!({
            "action": "add",
            "title": "季度规划",
            "owner": "lead@example.com",
            "role": "editor"
        }),
    );
    let id = added["item"]["id"].as_str().unwrap().to_string();
    assert_eq!(added["count"], 1);

    let acc = ok(
        &mut s,
        "cloud.sharedWithMe",
        json!({ "action": "accept", "id": id }),
    );
    assert_eq!(acc["accepted"], true);

    let list = ok(&mut s, "cloud.sharedWithMe", json!({ "role": "editor" }));
    assert_eq!(list["count"], 1);
    assert_eq!(list["items"][0]["accepted"], true);

    let rm = ok(
        &mut s,
        "cloud.sharedWithMe",
        json!({ "action": "remove", "id": id }),
    );
    assert_eq!(rm["removed"], true);
    assert_eq!(rm["count"], 0);

    assert!(run(&mut s, "cloud.sharedWithMe", json!({ "action": "bad" })).is_err());
}

#[test]
fn cloud_team_and_spaces_and_members() {
    let mut s = Session::blank();
    let created = ok(
        &mut s,
        "cloud.team",
        json!({ "action": "createTeam", "name": "研发团队" }),
    );
    let team_id = created["team"]["id"].as_str().unwrap().to_string();

    let sp = ok(
        &mut s,
        "cloud.team",
        json!({ "action": "createSpace", "teamId": team_id, "space": "架构设计" }),
    );
    assert_eq!(sp["spaces"].as_array().unwrap().len(), 2);

    let inv = ok(
        &mut s,
        "cloud.team",
        json!({
            "action": "inviteMember",
            "teamId": team_id,
            "email": "dev@example.com",
            "role": "admin"
        }),
    );
    assert_eq!(inv["memberCount"], 1);

    let list = ok(&mut s, "cloud.team", json!({}));
    assert_eq!(list["count"], 1);

    assert!(
        run(
            &mut s,
            "cloud.team",
            json!({ "action": "inviteMember", "teamId": team_id, "email": "invalid" })
        )
        .is_err()
    );
}

#[test]
fn cloud_move_file_and_folder() {
    let mut s = Session::blank();
    ok(
        &mut s,
        "cloud.myWorks",
        json!({ "action": "createFolder", "folder": "/项目" }),
    );
    let saved = ok(
        &mut s,
        "cloud.saveToCloud",
        json!({ "title": "旧名", "folder": "/项目" }),
    );
    let fid = saved["fileId"].as_str().unwrap().to_string();

    let moved = ok(
        &mut s,
        "cloud.moveFile",
        json!({ "fileId": fid, "title": "新名", "folder": "/归档" }),
    );
    assert_eq!(moved["title"], "新名");
    assert_eq!(moved["folder"], "/归档");

    let fld = ok(
        &mut s,
        "cloud.moveFile",
        json!({ "fromFolder": "/归档", "toFolder": "/2026归档" }),
    );
    assert_eq!(fld["movedFiles"], 1);
    assert!(
        run(
            &mut s,
            "cloud.moveFile",
            json!({ "fileId": "missing", "title": "x" })
        )
        .is_err()
    );
}

#[test]
fn cloud_multi_sheet_upload_splits_over_three() {
    let mut s = Session::blank();
    for i in 2..=5 {
        ok(&mut s, "sheet.add", json!({ "title": format!("画布 {i}") }));
    }
    let res = ok(
        &mut s,
        "cloud.multiSheetUpload",
        json!({ "mode": "split", "chunkSize": 3, "title": "大项目" }),
    );
    assert_eq!(res["sheetCount"], 5);
    assert_eq!(res["exceedsThree"], true);
    assert_eq!(res["uploadedCount"], 2);

    let combined = ok(
        &mut s,
        "cloud.multiSheetUpload",
        json!({ "mode": "combined", "title": "整包" }),
    );
    assert_eq!(combined["uploadedCount"], 1);
    assert!(run(&mut s, "cloud.multiSheetUpload", json!({ "mode": "bad" })).is_err());
}

#[test]
fn cloud_comments_edit_undo_redo_and_readonly() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let added = ok(
        &mut s,
        "cloud.comments",
        json!({ "topic": r, "action": "add", "author": "张三", "content": "初稿意见" }),
    );
    let cid = added["comment"]["id"].as_str().unwrap().to_string();
    assert_eq!(added["count"], 1);

    let edited = ok(
        &mut s,
        "cloud.comments",
        json!({ "topic": r, "action": "edit", "commentId": cid, "content": "修订意见" }),
    );
    assert_eq!(edited["content"], "修订意见");

    ok(&mut s, "edit.undo", json!({}));
    let list_after_undo = ok(&mut s, "cloud.comments", json!({ "topic": r }));
    assert_eq!(list_after_undo["comments"][0]["content"], "初稿意见");

    ok(&mut s, "edit.redo", json!({}));
    let list_after_redo = ok(&mut s, "cloud.comments", json!({ "topic": r }));
    assert_eq!(list_after_redo["comments"][0]["content"], "修订意见");

    ok(
        &mut s,
        "cloud.comments",
        json!({ "topic": r, "action": "delete", "commentId": cid }),
    );
    assert_eq!(
        ok(&mut s, "cloud.comments", json!({ "topic": r }))["count"],
        0
    );

    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(
            &mut ro,
            "cloud.comments",
            json!({ "topic": "x", "action": "list" })
        )
        .unwrap_err()
        .code(),
        "read-only"
    );
}

#[test]
fn cloud_sync_status_and_ai_agent_modes() {
    let mut s = Session::blank();
    let off = ok(&mut s, "cloud.syncStatus", json!({ "action": "offline" }));
    assert_eq!(off["online"], false);
    let on = ok(&mut s, "cloud.syncStatus", json!({ "action": "reconnect" }));
    assert_eq!(on["online"], true);

    // 审计依据：模板拼接冒充回答是模拟结果；未配置 provider 必须明确报错。
    let err = run(&mut s, "ai.agent", json!({ "prompt": "总结当前结构" })).unwrap_err();
    assert!(err.to_string().contains("ai.provider") || err.to_string().contains("提供方"));
    // 配置真实进程适配器后对话真实往返
    let script = "cat >/dev/null; printf '%s' '{\"text\":\"真实模型回答\"}'";
    ok(
        &mut s,
        "ai.provider",
        json!({
            "action": "configure",
            "protocol": "command",
            "command": "/bin/sh",
            "args": ["-c", script],
            "timeoutMs": 4000
        }),
    );
    let ag = ok(&mut s, "ai.agent", json!({ "prompt": "总结当前结构" }));
    assert_eq!(ag["open"], true);
    assert_eq!(ag["reply"], "真实模型回答");
    assert_eq!(ag["modelUsed"], true);

    let disc = ok(&mut s, "ai.agent.discussion", json!({ "enabled": true }));
    assert_eq!(disc["discussionMode"], true);
    assert_eq!(disc["canMutateMap"], false);

    let idea = ok(
        &mut s,
        "ai.agent.idea",
        json!({ "enabled": true, "mood": "playful" }),
    );
    assert_eq!(idea["enabled"], true);
    assert_eq!(idea["mood"], "playful");
    assert!(run(&mut s, "ai.agent.idea", json!({ "mood": "unknown" })).is_err());

    let depth = ok(&mut s, "ai.agent.depth", json!({ "mode": "deep" }));
    assert_eq!(depth["mode"], "deep");
    let toggled = ok(&mut s, "ai.agent.depth", json!({}));
    assert_eq!(toggled["mode"], "fast");
    assert!(run(&mut s, "ai.agent.depth", json!({ "mode": "turbo" })).is_err());
}
